//! Buffering between the mic and each output, and the latency math. No Windows calls here,
//! so all of it is tested.
//!
//! The mic delivers big packets (10 ms on most drivers) while a low-latency output wants
//! small slices (2.67 ms on VB-CABLE). Each output gets a [`Feeder`]: mic packets go into
//! a ring, and the output pulls slices from it on its own clock. A small cushion of silence
//! sits in front so a slightly late mic packet doesn't cause a gap.
//!
//! The two clocks drift apart slowly. If the ring keeps more than it needs, the extra is
//! trimmed (less delay); if it runs dry, that is a dropout and the cushion is rebuilt.

/// Fixed-size ring of mono samples. Allocated once; never grows.
pub struct Ring {
    buf: Vec<f32>,
    read: usize,
    len: usize,
}

impl Ring {
    pub fn new(capacity: usize) -> Ring {
        Ring { buf: vec![0.0; capacity.max(1)], read: 0, len: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Append samples. When full, the oldest samples are dropped; returns how many.
    pub fn push(&mut self, data: &[f32]) -> usize {
        let cap = self.buf.len();
        let mut dropped = 0;
        for &s in data {
            if self.len == cap {
                self.read = (self.read + 1) % cap;
                self.len -= 1;
                dropped += 1;
            }
            let w = (self.read + self.len) % cap;
            self.buf[w] = s;
            self.len += 1;
        }
        dropped
    }

    pub fn push_silence(&mut self, n: usize) -> usize {
        let cap = self.buf.len();
        let mut dropped = 0;
        for _ in 0..n {
            if self.len == cap {
                self.read = (self.read + 1) % cap;
                self.len -= 1;
                dropped += 1;
            }
            let w = (self.read + self.len) % cap;
            self.buf[w] = 0.0;
            self.len += 1;
        }
        dropped
    }

    /// Move up to `out.len()` oldest samples into `out`; returns how many.
    pub fn pop_into(&mut self, out: &mut [f32]) -> usize {
        let n = out.len().min(self.len);
        let cap = self.buf.len();
        for o in out.iter_mut().take(n) {
            *o = self.buf[self.read];
            self.read = (self.read + 1) % cap;
        }
        self.len -= n;
        n
    }

    pub fn discard(&mut self, n: usize) {
        let n = n.min(self.len);
        self.read = (self.read + n) % self.buf.len();
        self.len -= n;
    }
}

/// What one pull from a [`Feeder`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pull {
    /// Samples of real audio written to the front of `out`.
    pub audio: usize,
    /// The ring ran dry while audio was flowing: an audible gap.
    pub underrun: bool,
    /// Extra delay was trimmed during this pull.
    pub trimmed: bool,
}

pub struct Feeder {
    ring: Ring,
    cushion: usize,
    slack: usize,
    primed: bool,
    window_min: usize,
    pulls: u32,
    pulls_per_window: u32,
}

impl Feeder {
    /// * `cushion`: silence kept ahead of the audio to absorb mic timing jitter (frames).
    /// * `pulls_per_window`: output pulls between drift checks (about one second's worth).
    pub fn new(capacity: usize, cushion: usize, pulls_per_window: u32) -> Feeder {
        Feeder {
            ring: Ring::new(capacity),
            cushion,
            slack: (cushion / 2).max(48),
            primed: false,
            window_min: usize::MAX,
            pulls: 0,
            pulls_per_window: pulls_per_window.max(1),
        }
    }

    /// Samples waiting to be played.
    pub fn queued(&self) -> usize {
        self.ring.len()
    }

    /// A processed mic packet arrives.
    pub fn push(&mut self, data: &[f32]) {
        if !self.primed {
            self.ring.push_silence(self.cushion);
            self.primed = true;
        }
        self.ring.push(data);
    }

    /// A packet's worth of silence arrives (muted, or "Hear myself" off): keeps the timing.
    pub fn push_silence(&mut self, n: usize) {
        if !self.primed {
            self.ring.push_silence(self.cushion);
            self.primed = true;
        }
        self.ring.push_silence(n);
    }

    /// The output wants `out.len()` samples. Always fills all of `out` (silence where there
    /// is no audio).
    pub fn pull(&mut self, out: &mut [f32]) -> Pull {
        let audio = self.ring.pop_into(out);
        out[audio..].fill(0.0);
        let mut p = Pull { audio, ..Pull::default() };
        if !self.primed {
            return p; // nothing has arrived yet (start-up): silence is expected
        }
        if audio < out.len() {
            p.underrun = true;
            self.primed = false; // the next packet rebuilds the cushion
            self.reset_window();
            return p;
        }
        self.window_min = self.window_min.min(self.ring.len());
        self.pulls += 1;
        if self.pulls >= self.pulls_per_window {
            // Over a whole window the ring never dipped below `window_min`: that much is
            // delay we don't need beyond the cushion.
            if self.window_min > self.cushion + self.slack {
                self.ring.discard(self.window_min - self.cushion);
                p.trimmed = true;
            }
            self.reset_window();
        }
        p
    }

    fn reset_window(&mut self) {
        self.window_min = usize::MAX;
        self.pulls = 0;
    }
}

/// Added latency in milliseconds for the newest frame just queued.
///
/// * `captured_100ns`: when the newest frame of the mic packet was captured (QPC, 100 ns units).
/// * `clock_100ns`: QPC time of the output clock reading.
/// * `played_s`: output position at that reading, in seconds of audio.
/// * `written_s`: everything handed to the output device so far, in seconds of audio.
/// * `waiting_s`: audio still in our ring, ahead of the newest frame, in seconds.
///
/// The newest frame plays once everything queued ahead of it has played.
pub fn latency_ms(captured_100ns: u64, clock_100ns: u64, played_s: f64, written_s: f64, waiting_s: f64) -> f64 {
    let queued_s = (written_s - played_s).max(0.0) + waiting_s;
    let plays_at_s = clock_100ns as f64 / 1e7 + queued_s;
    (plays_at_s - captured_100ns as f64 / 1e7) * 1000.0
}

/// Smoothed and peak latency, published every window.
pub struct LatencyTrack {
    avg: f64,
    started: bool,
    window_max: f64,
    published_max: f64,
    samples: u32,
    per_window: u32,
}

impl LatencyTrack {
    /// `per_window` packets between peak resets (100 packets of 10 ms = 1 s).
    pub fn new(per_window: u32) -> Self {
        LatencyTrack { avg: 0.0, started: false, window_max: 0.0, published_max: 0.0, samples: 0, per_window: per_window.max(1) }
    }

    pub fn push(&mut self, ms: f64) {
        if !ms.is_finite() || !(0.0..2000.0).contains(&ms) {
            return; // a clock reading taken across a device reset
        }
        self.avg = if self.started { self.avg + (ms - self.avg) * 0.05 } else { ms };
        self.started = true;
        self.window_max = self.window_max.max(ms);
        self.samples += 1;
        if self.samples >= self.per_window {
            self.published_max = self.window_max;
            self.window_max = 0.0;
            self.samples = 0;
        }
    }

    pub fn avg(&self) -> f64 {
        self.avg
    }

    /// Worst value in the last full window (or the current one before the first is done).
    pub fn peak(&self) -> f64 {
        if self.published_max > 0.0 {
            self.published_max
        } else {
            self.window_max
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(from: usize, n: usize) -> Vec<f32> {
        (from..from + n).map(|i| i as f32).collect()
    }

    #[test]
    fn ring_is_fifo_across_the_wrap() {
        let mut r = Ring::new(4);
        r.push(&[1.0, 2.0, 3.0]);
        let mut out = [0.0; 2];
        assert_eq!(r.pop_into(&mut out), 2);
        assert_eq!(out, [1.0, 2.0]);
        r.push(&[4.0, 5.0, 6.0]); // wraps
        let mut out = [0.0; 5];
        assert_eq!(r.pop_into(&mut out), 4);
        assert_eq!(&out[..4], &[3.0, 4.0, 5.0, 6.0]);
        assert!(r.is_empty());
    }

    #[test]
    fn ring_drops_oldest_when_full_and_never_grows() {
        let mut r = Ring::new(3);
        let cap = r.buf.capacity();
        assert_eq!(r.push(&[1.0, 2.0, 3.0, 4.0, 5.0]), 2);
        let mut out = [0.0; 3];
        r.pop_into(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0]);
        r.push_silence(100);
        assert_eq!(r.buf.capacity(), cap);
        r.discard(2);
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn silence_before_the_first_packet_is_not_a_dropout() {
        let mut f = Feeder::new(4800, 96, 100);
        let mut out = [1.0f32; 128];
        let p = f.pull(&mut out);
        assert_eq!(p, Pull { audio: 0, underrun: false, trimmed: false });
        assert!(out.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn steady_10ms_packets_into_128_frame_pulls_never_gap() {
        // 480-frame packets every 10 ms; 128-frame pulls every 2.67 ms. Simulate on a
        // 1-frame timeline for 2 seconds: the cushion must cover the packet spacing.
        let mut f = Feeder::new(4800, 96, 375);
        let mut out = vec![0.0f32; 128];
        let (mut gaps, mut next) = (0, 1usize);
        for t in 0..96_000usize {
            if t % 480 == 0 {
                f.push(&ramp(t + 1, 480)); // sample values 1.. so 0.0 means silence
            }
            if t % 128 == 0 && t > 0 {
                let p = f.pull(&mut out);
                gaps += p.underrun as u32;
                // Audio comes out in order, after the cushion.
                for &s in &out[..p.audio] {
                    if s != 0.0 {
                        assert_eq!(s as usize, next);
                        next = s as usize + 1;
                    }
                }
            }
        }
        assert_eq!(gaps, 0);
        // Queue stays bounded: at most one packet plus the cushion.
        assert!(f.queued() <= 480 + 96);
    }

    #[test]
    fn a_late_packet_is_a_gap_and_the_cushion_comes_back() {
        let mut f = Feeder::new(4800, 96, 1000);
        f.push(&[0.5; 128]);
        let mut out = [0.0f32; 128];
        assert!(!f.pull(&mut out).underrun); // 96 silence + 32 audio
        let p = f.pull(&mut out); // 96 left, wants 128
        assert!(p.underrun);
        assert_eq!(p.audio, 96);
        f.push(&[0.5; 10]);
        assert_eq!(f.queued(), 96 + 10);
    }

    #[test]
    fn mic_running_fast_gets_trimmed_back_to_the_cushion() {
        // The mic delivers 1% more than the output pulls; without trimming the queue grows.
        let mut f = Feeder::new(48_000, 96, 100);
        let mut out = vec![0.0f32; 100];
        let mut trims = 0;
        for _ in 0..2000 {
            f.push(&[0.1; 101]);
            let p = f.pull(&mut out);
            assert!(!p.underrun);
            trims += p.trimmed as u32;
        }
        assert!(trims > 0);
        assert!(f.queued() <= 96 + 101 + 48 + 100, "{}", f.queued());
    }

    #[test]
    fn latency_counts_device_queue_ring_and_capture_age() {
        // Captured at 1.000 s; clock read at 1.008 s with 3 ms in the device and 9 ms in our ring.
        let ms = latency_ms(10_000_000, 10_080_000, 5.000, 5.003, 0.009);
        assert!((ms - 20.0).abs() < 1e-6, "{ms}");
        // A clock that has run past what was written counts nothing queued in the device.
        let ms = latency_ms(10_000_000, 10_080_000, 5.1, 5.0, 0.0);
        assert!((ms - 8.0).abs() < 1e-6);
    }

    #[test]
    fn tracker_smooths_and_resets_its_peak_each_window() {
        let mut t = LatencyTrack::new(4);
        t.push(20.0);
        assert_eq!(t.avg(), 20.0);
        t.push(40.0);
        assert!(t.avg() > 20.0 && t.avg() < 22.0);
        assert_eq!(t.peak(), 40.0);
        t.push(20.0);
        t.push(20.0); // window of 4 done: peak 40 published
        assert_eq!(t.peak(), 40.0);
        for _ in 0..4 {
            t.push(21.0);
        }
        assert_eq!(t.peak(), 21.0);
        t.push(f64::NAN);
        t.push(-5.0);
        assert_eq!(t.peak(), 21.0);
    }
}
