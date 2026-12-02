//! Sonic Mask voice engine.
//!
//! One dedicated, high-priority thread: wait for a mic packet, run the voice chain on it,
//! write it to the virtual cable (and to headphones when "Hear myself" is on). The UI never
//! touches audio; it sets [`Controls`] (atomics) and reads [`Stats`].

pub mod dsp;
pub mod timing;

#[cfg(windows)]
mod wasapi;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

/// The engine always runs at this rate; Windows converts from each device's own rate.
pub const RATE: u32 = 48_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

impl Devices {
    /// The VB-CABLE playback side ("CABLE Input"), which Discord hears as "CABLE Output".
    pub fn cable(&self) -> Option<&DeviceInfo> {
        find(&self.outputs, "CABLE Input")
    }
}

/// First device whose id matches exactly, else whose name contains `query` (any case).
pub fn find<'a>(list: &'a [DeviceInfo], query: &str) -> Option<&'a DeviceInfo> {
    let q = query.to_lowercase();
    list.iter().find(|d| d.id == query).or_else(|| list.iter().find(|d| d.name.to_lowercase().contains(&q)))
}

pub fn list_devices() -> Result<Devices, String> {
    #[cfg(windows)]
    {
        wasapi::list_devices()
    }
    #[cfg(not(windows))]
    {
        Err("Sonic Mask v1 runs on Windows only.".into())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Config {
    /// Mic device id; `None` = the Windows default mic.
    pub input: Option<String>,
    /// Virtual mic device id; `None` = VB-CABLE's "CABLE Input".
    pub output: Option<String>,
    /// Headphones for "Hear myself"; `None` = no monitor stream.
    pub monitor: Option<String>,
    /// Extra output buffer in milliseconds. Raise it if there are dropouts.
    pub safety_ms: u32,
}

/// Live settings the UI changes while the engine runs. All lock-free.
pub struct Controls {
    gain_bits: AtomicU32,
    voice: AtomicU32,
    muted: AtomicBool,
    hear_myself: AtomicBool,
}

impl Default for Controls {
    fn default() -> Self {
        Controls {
            gain_bits: AtomicU32::new(1.0f32.to_bits()),
            voice: AtomicU32::new(dsp::Voice::Clean as u32),
            muted: AtomicBool::new(false),
            hear_myself: AtomicBool::new(false),
        }
    }
}

impl Controls {
    pub fn set_gain_db(&self, db: f32) {
        let db = if db.is_finite() { db.clamp(-60.0, 24.0) } else { 0.0 };
        self.gain_bits.store(dsp::db_to_gain(db).to_bits(), Ordering::Relaxed);
    }
    pub fn gain(&self) -> f32 {
        f32::from_bits(self.gain_bits.load(Ordering::Relaxed))
    }
    pub fn set_voice(&self, v: dsp::Voice) {
        self.voice.store(v as u32, Ordering::Relaxed);
    }
    pub fn voice(&self) -> dsp::Voice {
        dsp::Voice::from_u32(self.voice.load(Ordering::Relaxed))
    }
    pub fn set_muted(&self, on: bool) {
        self.muted.store(on, Ordering::Relaxed);
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }
    pub fn set_hear_myself(&self, on: bool) {
        self.hear_myself.store(on, Ordering::Relaxed);
    }
    pub fn hear_myself(&self) -> bool {
        self.hear_myself.load(Ordering::Relaxed)
    }
}

/// What the audio thread publishes. Floats travel as bits in atomics.
#[derive(Default)]
pub(crate) struct SharedStats {
    running: AtomicBool,
    input_peak: AtomicU32,
    output_peak: AtomicU32,
    latency_avg: AtomicU64,
    latency_peak: AtomicU64,
    load: AtomicU32,
    dropouts: AtomicU32,
    trims: AtomicU32,
    capture_period_us: AtomicU32,
    render_period_us: AtomicU32,
    capture_age: AtomicU64,
    queue: AtomicU64,
    fill: AtomicU64,
    info: std::sync::Mutex<String>,
    error: std::sync::Mutex<Option<String>>,
}

impl SharedStats {
    pub(crate) fn set_f32(a: &AtomicU32, v: f32) {
        a.store(v.to_bits(), Ordering::Relaxed);
    }
    pub(crate) fn set_f64(a: &AtomicU64, v: f64) {
        a.store(v.to_bits(), Ordering::Relaxed);
    }
    fn f32(a: &AtomicU32) -> f32 {
        f32::from_bits(a.load(Ordering::Relaxed))
    }
    fn f64(a: &AtomicU64) -> f64 {
        f64::from_bits(a.load(Ordering::Relaxed))
    }
    /// Peaks hold the max since the last read so short bursts still reach the meter.
    pub(crate) fn raise_peak(a: &AtomicU32, v: f32) {
        let _ = a.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| (v > f32::from_bits(old)).then_some(v.to_bits()));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub running: bool,
    /// Peak level (0..1) since the last read.
    pub input_peak: f32,
    pub output_peak: f32,
    /// Added latency, mic capture to the virtual cable, smoothed (ms).
    pub latency_ms: f64,
    /// Worst latency over the last second (ms).
    pub latency_peak_ms: f64,
    /// Time spent processing as a share of real time (0..1).
    pub load: f32,
    /// Times the cable output ran dry (an audible gap).
    pub dropouts: u32,
    /// Times frames were dropped to stop delay building up (clock drift).
    pub trims: u32,
    pub capture_period_ms: f32,
    pub render_period_ms: f32,
    /// Latency breakdown: how old a mic packet is when the engine gets it (ms, smoothed).
    pub capture_age_ms: f64,
    /// Latency breakdown: audio queued in the cable output after a write (ms, smoothed).
    pub queue_ms: f64,
    /// Part of `queue_ms` still in our own output buffer, the rest is past it (ms, smoothed).
    pub fill_ms: f64,
    /// Stream details found at start (device formats, Windows-reported latencies).
    pub info: String,
    /// Why the engine stopped, if it stopped on its own.
    pub error: Option<String>,
}

pub struct Engine {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    controls: Arc<Controls>,
    stats: Arc<SharedStats>,
}

impl Engine {
    /// Open the devices and start processing. Returns once audio is flowing or setup failed.
    pub fn start(config: Config, controls: Arc<Controls>) -> Result<Engine, String> {
        #[cfg(windows)]
        {
            let stop = Arc::new(AtomicBool::new(false));
            let stats = Arc::new(SharedStats::default());
            let (tx, rx) = std::sync::mpsc::channel();
            let thread = {
                let (stop, stats, controls) = (stop.clone(), stats.clone(), controls.clone());
                std::thread::Builder::new()
                    .name("sonic-mask-audio".into())
                    .spawn(move || wasapi::run(config, &controls, &stats, &stop, tx))
                    .map_err(|e| e.to_string())?
            };
            match rx.recv() {
                Ok(Ok(())) => Ok(Engine { stop, thread: Some(thread), controls, stats }),
                Ok(Err(e)) => {
                    let _ = thread.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = thread.join();
                    Err("The audio thread stopped while starting.".into())
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (config, controls);
            Err("Sonic Mask v1 runs on Windows only.".into())
        }
    }

    pub fn controls(&self) -> &Arc<Controls> {
        &self.controls
    }

    /// Read and reset the peak meters.
    pub fn stats(&self) -> Stats {
        let s = &self.stats;
        Stats {
            running: s.running.load(Ordering::Relaxed),
            input_peak: f32::from_bits(s.input_peak.swap(0, Ordering::Relaxed)),
            output_peak: f32::from_bits(s.output_peak.swap(0, Ordering::Relaxed)),
            latency_ms: SharedStats::f64(&s.latency_avg),
            latency_peak_ms: SharedStats::f64(&s.latency_peak),
            load: SharedStats::f32(&s.load),
            dropouts: s.dropouts.load(Ordering::Relaxed),
            trims: s.trims.load(Ordering::Relaxed),
            capture_period_ms: s.capture_period_us.load(Ordering::Relaxed) as f32 / 1000.0,
            render_period_ms: s.render_period_us.load(Ordering::Relaxed) as f32 / 1000.0,
            capture_age_ms: SharedStats::f64(&s.capture_age),
            queue_ms: SharedStats::f64(&s.queue),
            fill_ms: SharedStats::f64(&s.fill),
            info: s.info.lock().unwrap().clone(),
            error: s.error.lock().unwrap().clone(),
        }
    }

    pub fn stop(mut self) {
        self.shut();
    }

    fn shut(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shut();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: &str, name: &str) -> DeviceInfo {
        DeviceInfo { id: id.into(), name: name.into(), is_default: false }
    }

    #[test]
    fn finds_the_cable_by_name_and_devices_by_id() {
        let d = Devices {
            inputs: vec![dev("{1}", "Microphone (USB)")],
            outputs: vec![dev("{2}", "Speakers (Realtek)"), dev("{3}", "CABLE Input (VB-Audio Virtual Cable)")],
        };
        assert_eq!(d.cable().unwrap().id, "{3}");
        assert_eq!(find(&d.outputs, "{2}").unwrap().name, "Speakers (Realtek)");
        assert_eq!(find(&d.inputs, "usb").unwrap().id, "{1}");
        assert!(find(&d.inputs, "nothing").is_none());
    }

    #[test]
    fn controls_clamp_gain_and_round_trip_voice() {
        let c = Controls::default();
        assert_eq!(c.gain(), 1.0);
        c.set_gain_db(100.0);
        assert!((dsp::gain_to_db(c.gain()) - 24.0).abs() < 1e-3);
        c.set_gain_db(f32::NAN);
        assert_eq!(c.gain(), 1.0);
        c.set_voice(dsp::Voice::Robot);
        assert_eq!(c.voice(), dsp::Voice::Robot);
    }

    #[test]
    fn peaks_only_rise_until_read() {
        let s = SharedStats::default();
        SharedStats::raise_peak(&s.input_peak, 0.5);
        SharedStats::raise_peak(&s.input_peak, 0.2);
        assert_eq!(SharedStats::f32(&s.input_peak), 0.5);
    }
}
