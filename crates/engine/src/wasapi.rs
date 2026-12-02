//! WASAPI shared-mode streams, all event-driven on one high-priority thread.
//!
//! The mic's event delivers packets; they are processed and queued in each output's
//! [`Feeder`]. Each output's own event pulls small slices from its feeder on that device's
//! clock. Outputs open in Windows' low-latency mode (smallest period the driver allows)
//! when the device mixes at 48 kHz; otherwise in standard mode, where Windows converts.

use crate::dsp::peak;
use crate::voicebox::Voicebox;
use crate::timing::{latency_ms, Feeder, LatencyTrack, Pull};
use crate::{Config, Controls, DeviceInfo, Devices, SharedStats, RATE};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::core::{w, Interface, HSTRING};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IAudioCaptureClient, IAudioClient, IAudioClient3, IAudioClock, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, WaitForMultipleObjects,
};

const SILENT: u32 = 0x2; // AUDCLNT_BUFFERFLAGS_SILENT
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// Longest mic packet we accept in one go (frames). Ten times a normal 10 ms packet.
const MAX_PACKET: usize = 4800;
/// Each output's ring holds up to 200 ms; anything older is dropped.
const RING_FRAMES: usize = RATE as usize / 5;

type WinResult<T> = windows::core::Result<T>;

struct Com;
impl Com {
    fn init() -> Com {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        Com
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn float_format(channels: u16) -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
        nChannels: channels,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4 * channels as u32,
        nBlockAlign: 4 * channels,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

fn ms(frames: u32) -> f64 {
    frames as f64 * 1000.0 / RATE as f64
}

unsafe fn device_id(dev: &IMMDevice) -> String {
    match dev.GetId() {
        Ok(p) => {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        }
        Err(_) => String::new(),
    }
}

unsafe fn device_name(dev: &IMMDevice) -> String {
    dev.OpenPropertyStore(STGM_READ)
        .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
        .map(|v| v.to_string())
        .unwrap_or_else(|_| "Unknown device".into())
}

unsafe fn list(en: &IMMDeviceEnumerator, flow: EDataFlow) -> WinResult<Vec<DeviceInfo>> {
    let default = en.GetDefaultAudioEndpoint(flow, eConsole).map(|d| device_id(&d)).unwrap_or_default();
    let all = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
    let mut out = Vec::new();
    for i in 0..all.GetCount()? {
        let dev = all.Item(i)?;
        let id = device_id(&dev);
        out.push(DeviceInfo { is_default: id == default, name: device_name(&dev), id });
    }
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

pub fn list_devices() -> Result<Devices, String> {
    let _com = Com::init();
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.message())?;
        Ok(Devices { inputs: list(&en, eCapture).map_err(|e| e.message())?, outputs: list(&en, eRender).map_err(|e| e.message())? })
    }
}

unsafe fn open(en: &IMMDeviceEnumerator, id: Option<&str>, flow: EDataFlow) -> Result<IMMDevice, String> {
    match id {
        Some(id) => en.GetDevice(&HSTRING::from(id)).map_err(|_| "That device is gone. Pick another one.".to_string()),
        None => en.GetDefaultAudioEndpoint(flow, eConsole).map_err(|_| "Windows has no default device of that kind.".to_string()),
    }
}

/// Now on the QPC clock, in the 100 ns units WASAPI timestamps use.
fn qpc_100ns() -> u64 {
    let (mut count, mut freq) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    (count as i128 * 10_000_000 / freq.max(1) as i128) as u64
}

/// Shared-mode engine periods the driver allows, in frames at its mix rate:
/// (mix rate, default, min). `None` before Windows 10 or when the driver won't say.
unsafe fn engine_periods(dev: &IMMDevice) -> Option<(u32, u32, u32)> {
    let c3: IAudioClient3 = dev.Activate(CLSCTX_ALL, None).ok()?;
    let mix = c3.GetMixFormat().ok()?;
    let rate = std::ptr::read_unaligned(mix).nSamplesPerSec;
    let (mut def, mut fun, mut min, mut max) = (0u32, 0u32, 0u32, 0u32);
    let r = c3.GetSharedModeEnginePeriod(mix, &mut def, &mut fun, &mut min, &mut max);
    CoTaskMemFree(Some(mix as *const _));
    r.ok()?;
    Some((rate, def, min))
}

/// Default device period in frames at 48 kHz.
unsafe fn period_frames(client: &IAudioClient) -> WinResult<u32> {
    let mut default = 0i64;
    client.GetDevicePeriod(Some(&mut default), None)?;
    Ok(((default as u64 * RATE as u64) / 10_000_000) as u32)
}

/// One output: the cable, or headphones for "Hear myself". Stereo float.
struct Sink {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClock,
    clock_freq: f64,
    event: HANDLE,
    period: u32,
    capacity: u32,
    /// Device buffer fill to keep: two periods, or the whole buffer if smaller.
    device_target: u32,
    low_latency: bool,
    written: u64,
    feeder: Feeder,
    scratch: Vec<f32>,
}

impl Sink {
    unsafe fn open(dev: &IMMDevice, cushion: usize) -> WinResult<Sink> {
        let fmt = float_format(2);
        let (client, period, low_latency) = match Self::open_low_latency(dev, &fmt) {
            Some((c, p)) => (c, p, true),
            None => {
                let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
                client.Initialize(
                    AUDCLNT_SHAREMODE_SHARED,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                    0,
                    0,
                    &fmt,
                    None,
                )?;
                let period = period_frames(&client)?;
                (client, period, false)
            }
        };
        let event = CreateEventW(None, false, false, None)?;
        let sink = (|| -> WinResult<Sink> {
            client.SetEventHandle(event)?;
            let capacity = client.GetBufferSize()?;
            let render: IAudioRenderClient = client.GetService()?;
            let clock: IAudioClock = client.GetService()?;
            let clock_freq = clock.GetFrequency()? as f64;
            let period = period.max(1);
            let mut sink = Sink {
                client: client.clone(),
                render,
                clock,
                clock_freq,
                event,
                period,
                capacity,
                device_target: (2 * period).min(capacity),
                low_latency,
                written: 0,
                feeder: Feeder::new(RING_FRAMES, cushion, (RATE / period).max(1)),
                scratch: vec![0.0; capacity as usize],
            };
            sink.prefill()?;
            sink.client.Start()?;
            Ok(sink)
        })();
        if sink.is_err() {
            let _ = CloseHandle(event);
        }
        sink
    }

    /// Windows 10+ low-latency mode at the driver's smallest period. Only when the device
    /// mixes at our rate, since this mode can't convert formats.
    unsafe fn open_low_latency(dev: &IMMDevice, fmt: &WAVEFORMATEX) -> Option<(IAudioClient, u32)> {
        let (rate, def, min) = engine_periods(dev)?;
        if rate != RATE || min == 0 || min >= def {
            return None;
        }
        let c3: IAudioClient3 = dev.Activate(CLSCTX_ALL, None).ok()?;
        c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, fmt, None).ok()?;
        // Another app already on this device can hold the engine at its own period.
        let mut granted = min;
        let mut cur_fmt = std::ptr::null_mut();
        if c3.GetCurrentSharedModeEnginePeriod(&mut cur_fmt, &mut granted).is_ok() && !cur_fmt.is_null() {
            CoTaskMemFree(Some(cur_fmt as *const _));
        }
        Some((c3.cast().ok()?, granted.max(min)))
    }

    unsafe fn prefill(&mut self) -> WinResult<()> {
        let n = self.device_target;
        if n > 0 {
            self.render.GetBuffer(n)?;
            self.render.ReleaseBuffer(n, SILENT)?;
            self.written += n as u64;
        }
        Ok(())
    }

    /// The device asked for more: top its buffer back up to `device_target` from the feeder.
    unsafe fn service(&mut self) -> WinResult<Pull> {
        let padding = self.client.GetCurrentPadding()?;
        let want = self.device_target.saturating_sub(padding).min(self.capacity - padding);
        if want == 0 {
            return Ok(Pull::default());
        }
        let mono = &mut self.scratch[..want as usize];
        let pull = self.feeder.pull(mono);
        let buf = self.render.GetBuffer(want)? as *mut f32;
        let out = std::slice::from_raw_parts_mut(buf, want as usize * 2);
        for (frame, &s) in out.chunks_exact_mut(2).zip(mono.iter()) {
            frame[0] = s;
            frame[1] = s;
        }
        self.render.ReleaseBuffer(want, 0)?;
        self.written += want as u64;
        Ok(pull)
    }

    /// Seconds of audio between the newest queued frame and the speaker (or the cable):
    /// what the device still holds plus what waits in our ring. With the clock's QPC time.
    unsafe fn queued(&self) -> WinResult<(u64, f64, f64, f64)> {
        let (mut pos, mut qpc) = (0u64, 0u64);
        self.clock.GetPosition(&mut pos, Some(&mut qpc))?;
        let played = pos as f64 / self.clock_freq;
        let written = self.written as f64 / RATE as f64;
        let waiting = self.feeder.queued() as f64 / RATE as f64;
        Ok((qpc, played, written, waiting))
    }

    fn describe(&self) -> String {
        format!(
            "{} mode, period {:.2} ms, device buffer {:.2} ms (kept {:.2} ms)",
            if self.low_latency { "low-latency" } else { "standard" },
            ms(self.period),
            ms(self.capacity),
            ms(self.device_target)
        )
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

struct Source {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    event: HANDLE,
    period: u32,
}

impl Source {
    unsafe fn open(dev: &IMMDevice) -> WinResult<Source> {
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt = float_format(1);
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            0, // event-driven: Windows picks the buffer, one device period
            0,
            &fmt,
            None,
        )?;
        let event = CreateEventW(None, false, false, None)?;
        if let Err(e) = client.SetEventHandle(event) {
            let _ = CloseHandle(event);
            return Err(e);
        }
        let period = period_frames(&client)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        Ok(Source { client, capture, event, period })
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.event);
        }
    }
}

struct Streams {
    source: Source,
    cable: Sink,
    monitor: Option<Sink>,
    info: String,
}

unsafe fn setup(config: &Config) -> Result<Streams, String> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.message())?;
    let output_id = match &config.output {
        Some(id) => id.clone(),
        None => list(&en, eRender)
            .ok()
            .and_then(|l| crate::find(&l, "CABLE Input").map(|d| d.id.clone()))
            .ok_or("VB-CABLE isn't installed, so there is no virtual mic to send your voice to.")?,
    };
    let mic = open(&en, config.input.as_deref(), eCapture)?;
    let out = open(&en, Some(&output_id), eRender)?;
    let source = Source::open(&mic).map_err(|e| format!("Couldn't open the mic: {}", e.message()))?;
    let cushion = (config.safety_ms * RATE / 1000) as usize;
    let cable = Sink::open(&out, cushion).map_err(|e| format!("Couldn't open the virtual mic output: {}", e.message()))?;
    let monitor = match &config.monitor {
        Some(id) => {
            let dev = open(&en, Some(id), eRender)?;
            Some(Sink::open(&dev, cushion).map_err(|e| format!("Couldn't open your headphones: {}", e.message()))?)
        }
        None => None,
    };
    source.client.Start().map_err(|e| format!("Couldn't start the mic: {}", e.message()))?;
    let mic_driver = match engine_periods(&mic) {
        Some((rate, def, min)) => format!("driver {rate} Hz, min period {:.2} ms of {:.2} ms", min as f64 * 1000.0 / rate as f64, def as f64 * 1000.0 / rate as f64),
        None => "driver periods unknown".into(),
    };
    let mut info = format!(
        "mic: period {:.2} ms ({mic_driver})\ncable: {}\ncushion {:.1} ms",
        ms(source.period),
        cable.describe(),
        ms(cushion as u32)
    );
    if let Some(m) = &monitor {
        info.push_str(&format!("\nmonitor: {}", m.describe()));
    }
    Ok(Streams { source, cable, monitor, info })
}

pub fn run(config: Config, controls: &Controls, stats: &SharedStats, stop: &AtomicBool, ready: Sender<Result<(), String>>) {
    let _com = Com::init();
    let mut task = 0u32;
    let mmcss = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) }.ok();

    // Every voice's rack is built before the streams start, so the first packets aren't late.
    let mut voicebox = Voicebox::new(RATE);
    let mut s = match unsafe { setup(&config) } {
        Ok(s) => s,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    stats.capture_period_us.store(s.source.period * 1_000_000 / RATE, Ordering::Relaxed);
    stats.render_period_us.store(s.cable.period * 1_000_000 / RATE, Ordering::Relaxed);
    *stats.info.lock().unwrap() = s.info.clone();
    stats.running.store(true, Ordering::Relaxed);
    let _ = ready.send(Ok(()));

    if let Err(e) = unsafe { pump(&mut s, &mut voicebox, controls, stats, stop) } {
        *stats.error.lock().unwrap() = Some(format!("Audio stopped: {}", e.message()));
    }
    stats.running.store(false, Ordering::Relaxed);
    drop(s);
    if let Some(h) = mmcss {
        unsafe {
            let _ = AvRevertMmThreadCharacteristics(h);
        }
    }
}

/// Smooths a stat for display; the first value is taken as is.
fn ema(avg: &mut f64, v: f64) {
    *avg = if *avg < 0.0 { v } else { *avg + (v - *avg) * 0.05 };
}

unsafe fn pump(s: &mut Streams, voicebox: &mut Voicebox, controls: &Controls, stats: &SharedStats, stop: &AtomicBool) -> WinResult<()> {
    let mut buf = vec![0.0f32; MAX_PACKET];
    let mut latency = LatencyTrack::new((RATE / s.source.period.max(1)).max(1));
    let (mut busy, mut busy_audio) = (0.0f64, 0.0f64);
    let (mut age_avg, mut queue_avg, mut ring_avg) = (-1.0f64, -1.0f64, -1.0f64);

    let mut handles = vec![s.source.event, s.cable.event];
    if let Some(m) = &s.monitor {
        handles.push(m.event);
    }

    while !stop.load(Ordering::Relaxed) {
        let r = WaitForMultipleObjects(&handles, false, 200);
        let which = r.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        match which {
            1 => {
                let p = s.cable.service()?;
                if p.underrun {
                    stats.dropouts.fetch_add(1, Ordering::Relaxed);
                }
                if p.trimmed {
                    stats.trims.fetch_add(1, Ordering::Relaxed);
                }
            }
            2 => {
                if let Some(m) = &mut s.monitor {
                    m.service()?;
                }
            }
            0 => loop {
                let available = s.source.capture.GetNextPacketSize()?;
                if available == 0 {
                    break;
                }
                let started = Instant::now();
                let arrived = qpc_100ns();
                let (mut data, mut frames, mut flags, mut qpc) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                s.source.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut qpc))?;
                let n = (frames as usize).min(MAX_PACKET);
                if flags & SILENT != 0 || data.is_null() {
                    buf[..n].fill(0.0);
                } else {
                    buf[..n].copy_from_slice(std::slice::from_raw_parts(data as *const f32, n));
                }
                s.source.capture.ReleaseBuffer(frames)?;
                let block = &mut buf[..n];

                SharedStats::raise_peak(&stats.input_peak, peak(block));
                voicebox.process(block, controls);
                stats.voice_ms.store(voicebox.latency_ms().to_bits(), Ordering::Relaxed);
                if controls.muted() {
                    s.cable.feeder.push_silence(n);
                } else {
                    SharedStats::raise_peak(&stats.output_peak, peak(block));
                    s.cable.feeder.push(block);
                }
                if let Some(m) = &mut s.monitor {
                    if controls.hear_myself() {
                        m.feeder.push(block);
                    } else {
                        m.feeder.push_silence(n);
                    }
                }

                // The newest frame of this packet was captured (n - 1) frames after the first.
                let captured = qpc + (n.saturating_sub(1) as u64 * 10_000_000) / RATE as u64;
                let (clock_qpc, played, written, waiting) = s.cable.queued()?;
                latency.push(latency_ms(captured, clock_qpc, played, written, waiting));
                SharedStats::set_f64(&stats.latency_avg, latency.avg());
                SharedStats::set_f64(&stats.latency_peak, latency.peak());
                ema(&mut age_avg, arrived.saturating_sub(captured) as f64 / 10_000.0);
                ema(&mut queue_avg, ((written - played).max(0.0) + waiting) * 1000.0);
                ema(&mut ring_avg, waiting * 1000.0);
                SharedStats::set_f64(&stats.capture_age, age_avg);
                SharedStats::set_f64(&stats.queue, queue_avg);
                SharedStats::set_f64(&stats.fill, ring_avg);

                busy += started.elapsed().as_secs_f64();
                busy_audio += n as f64 / RATE as f64;
                if busy_audio >= 0.5 {
                    SharedStats::set_f32(&stats.load, (busy / busy_audio) as f32);
                    busy = 0.0;
                    busy_audio = 0.0;
                }
            },
            _ => {} // timeout: check stop, wait again
        }
    }
    Ok(())
}
