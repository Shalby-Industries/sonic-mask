//! Effect blocks. Each one is allocated once (when the engine starts) and then runs on the
//! audio thread without allocating. Voices are racks of these blocks (see `voices`).
//!
//! Every block takes its settings in musical units through [`Block::set`]: semitones, Hz,
//! milliseconds, percent (0..100) and dB, so voice definitions read like a mixing desk.

use std::f32::consts::{PI, TAU};

/// A setting a block can take. Blocks ignore settings they don't have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    /// Pitch shift in semitones.
    Semitones,
    /// Filter cutoff/centre, carrier or delay frequency in Hz.
    Freq,
    /// Filter resonance (Q).
    Q,
    /// Gain in dB (filters with gain, output trims).
    Db,
    /// Wet share, 0..100 %.
    Mix,
    /// Feedback, 0..100 %.
    Feedback,
    /// Delay time in ms.
    TimeMs,
    /// Reverb size, 0..100 %.
    Size,
    /// High-frequency damping, 0..100 %.
    Damp,
    /// LFO rate in Hz.
    Rate,
    /// LFO depth, 0..100 %.
    Depth,
    /// Distortion drive, 0..100 %.
    Drive,
    /// Bit depth, 1..16.
    Bits,
    /// Sample-rate reduction factor, 1..32.
    Downsample,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterKind {
    LowPass,
    HighPass,
    BandPass,
    Peak,
    LowShelf,
    HighShelf,
}

// ---------------------------------------------------------------- filter

/// RBJ cookbook biquad, transposed direct form II.
pub struct Biquad {
    kind: FilterKind,
    rate: f32,
    freq: f32,
    q: f32,
    db: f32,
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    pub fn new(rate: u32, kind: FilterKind, freq: f32, q: f32, db: f32) -> Biquad {
        let mut f = Biquad { kind, rate: rate as f32, freq, q, db, b: [1.0, 0.0, 0.0], a: [0.0, 0.0], z: [0.0; 2] };
        f.update();
        f
    }

    fn update(&mut self) {
        let freq = self.freq.clamp(10.0, self.rate * 0.45);
        let w = TAU * freq / self.rate;
        let (sw, cw) = w.sin_cos();
        let q = self.q.max(0.05);
        let alpha = sw / (2.0 * q);
        let amp = 10f32.powf(self.db / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match self.kind {
            FilterKind::LowPass => ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            FilterKind::HighPass => ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            FilterKind::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cw, 1.0 - alpha),
            FilterKind::Peak => (1.0 + alpha * amp, -2.0 * cw, 1.0 - alpha * amp, 1.0 + alpha / amp, -2.0 * cw, 1.0 - alpha / amp),
            FilterKind::LowShelf => {
                let s = 2.0 * amp.sqrt() * alpha;
                (
                    amp * ((amp + 1.0) - (amp - 1.0) * cw + s),
                    2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cw),
                    amp * ((amp + 1.0) - (amp - 1.0) * cw - s),
                    (amp + 1.0) + (amp - 1.0) * cw + s,
                    -2.0 * ((amp - 1.0) + (amp + 1.0) * cw),
                    (amp + 1.0) + (amp - 1.0) * cw - s,
                )
            }
            FilterKind::HighShelf => {
                let s = 2.0 * amp.sqrt() * alpha;
                (
                    amp * ((amp + 1.0) + (amp - 1.0) * cw + s),
                    -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cw),
                    amp * ((amp + 1.0) + (amp - 1.0) * cw - s),
                    (amp + 1.0) - (amp - 1.0) * cw + s,
                    2.0 * ((amp - 1.0) - (amp + 1.0) * cw),
                    (amp + 1.0) - (amp - 1.0) * cw - s,
                )
            }
        };
        self.b = [b0 / a0, b1 / a0, b2 / a0];
        self.a = [a1 / a0, a2 / a0];
    }

    /// Move the cutoff/centre and keep the filter's state, so sweeps don't click.
    pub fn set_freq(&mut self, freq: f32) {
        self.freq = freq;
        self.update();
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Freq => self.freq = v,
            Param::Q => self.q = v,
            Param::Db => self.db = v,
            _ => return,
        }
        self.update();
    }
}

// ---------------------------------------------------------------- delay line

/// Power-of-two circular buffer with fractional reads.
struct DelayLine {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl DelayLine {
    fn new(max_samples: usize) -> DelayLine {
        let size = (max_samples + 2).next_power_of_two();
        DelayLine { buf: vec![0.0; size], mask: size - 1, w: 0 }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.w = (self.w + 1) & self.mask;
        self.buf[self.w] = x;
    }
    /// Sample written `d` samples ago (0 = the newest), linearly interpolated.
    #[inline]
    fn read(&self, d: f32) -> f32 {
        let d = d.max(0.0);
        let i = d as usize;
        let frac = d - i as f32;
        let a = self.buf[(self.w.wrapping_sub(i)) & self.mask];
        let b = self.buf[(self.w.wrapping_sub(i + 1)) & self.mask];
        a + (b - a) * frac
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

// ---------------------------------------------------------------- pitch

/// One read head of the pitch shifter.
#[derive(Clone, Copy)]
struct Tap {
    delay: f32,
    age: f32,
}

/// Low-latency pitch shifter. Two read heads sweep through a short delay line at the
/// shifted speed, each living for one grain and faded in and out with a sine-squared
/// window so their sum stays level. When a head starts a new grain it picks, within one
/// voice period, the start point whose recent audio best matches the head it fades into,
/// so the two never cancel each other (the warble of a plain two-tap shifter).
pub struct PitchShift {
    line: DelayLine,
    grain: f32,
    search: usize,
    span: usize,
    ratio: f32,
    taps: [Tap; 2],
}

/// Pitch range the shifter accepts, in semitones either way.
pub const MAX_SEMITONES: f32 = 12.0;

impl PitchShift {
    pub fn new(rate: u32, semitones: f32, grain_ms: f32) -> PitchShift {
        let grain = (grain_ms / 1000.0 * rate as f32).max(256.0);
        let search = rate as usize * 12 / 1000; // one period of a 83 Hz voice
        let span = rate as usize * 8 / 1000; // audio compared when splicing
        let max = grain as usize * 2 + search + span + 8;
        let mut p = PitchShift {
            line: DelayLine::new(max),
            grain,
            search,
            span,
            ratio: 1.0,
            taps: [Tap { delay: 0.0, age: 0.0 }; 2],
        };
        p.set(Param::Semitones, semitones);
        p.reset();
        p
    }

    /// Shortest delay a head may start a grain at without running past the newest sample.
    fn start_delay(&self) -> f32 {
        (self.ratio - 1.0).max(0.0) * self.grain + 2.0
    }

    /// Average delay the shifter adds at its current pitch.
    pub fn latency_ms(&self, rate: u32) -> f32 {
        let avg = self.start_delay() + self.search as f32 * 0.5 + (1.0 - self.ratio) * self.grain * 0.5;
        avg * 1000.0 / rate as f32
    }

    /// Pick the start delay (within one search range of the shortest) whose recent audio
    /// best matches what the other head is reading now.
    fn splice(&self, other: f32) -> f32 {
        let base = self.start_delay() as usize;
        let other = other.round() as usize;
        let mut best = (base, f32::MIN);
        let mut lag = 0;
        while lag <= self.search {
            let d = base + lag;
            let (mut xy, mut xx, mut yy) = (0.0f32, 1e-9f32, 1e-9f32);
            let mut j = 0;
            while j < self.span {
                let a = self.line.read((d + j) as f32);
                let b = self.line.read((other + j) as f32);
                xy += a * b;
                xx += a * a;
                yy += b * b;
                j += 2;
            }
            let score = xy / (xx * yy).sqrt();
            if score > best.1 {
                best = (d, score);
            }
            lag += 2;
        }
        best.0 as f32
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.line.push(x);
        let step = 1.0 - self.ratio;
        let limit = (self.line.mask - self.span - 2) as f32;
        let mut out = 0.0;
        for i in 0..2 {
            if self.taps[i].age >= self.grain {
                let other = self.taps[1 - i].delay;
                self.taps[i] = Tap { delay: self.splice(other), age: 0.0 };
            }
            let t = &mut self.taps[i];
            let gain = (PI * t.age / self.grain).sin().powi(2);
            out += gain * self.line.read(t.delay);
            t.delay = (t.delay + step).clamp(0.0, limit);
            t.age += 1.0;
        }
        out
    }

    fn set(&mut self, p: Param, v: f32) {
        if p == Param::Semitones {
            self.ratio = semis_to_ratio(v.clamp(-MAX_SEMITONES, MAX_SEMITONES));
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        let d = self.start_delay();
        self.taps = [Tap { delay: d, age: 0.0 }, Tap { delay: d + (1.0 - self.ratio) * self.grain * 0.5, age: self.grain * 0.5 }];
    }
}

pub fn semis_to_ratio(s: f32) -> f32 {
    2f32.powf(s / 12.0)
}

// ---------------------------------------------------------------- reverb

struct Comb {
    buf: Vec<f32>,
    i: usize,
    store: f32,
}

impl Comb {
    #[inline]
    fn tick(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let y = self.buf[self.i];
        self.store = y * (1.0 - damp) + self.store * damp;
        self.buf[self.i] = x + self.store * feedback;
        self.i = (self.i + 1) % self.buf.len();
        y
    }
}

struct Allpass {
    buf: Vec<f32>,
    i: usize,
}

impl Allpass {
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let b = self.buf[self.i];
        self.buf[self.i] = x + b * 0.5;
        self.i = (self.i + 1) % self.buf.len();
        b - x
    }
}

/// Mono Freeverb: eight damped combs into four allpasses.
pub struct Reverb {
    combs: Vec<Comb>,
    allpasses: Vec<Allpass>,
    feedback: f32,
    damp: f32,
    mix: f32,
}

impl Reverb {
    pub fn new(rate: u32, size: f32, damp: f32, mix: f32) -> Reverb {
        let scale = rate as f32 / 44_100.0;
        let combs = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
            .iter()
            .map(|&n| Comb { buf: vec![0.0; (n as f32 * scale) as usize], i: 0, store: 0.0 })
            .collect();
        let allpasses = [556, 441, 341, 225].iter().map(|&n| Allpass { buf: vec![0.0; (n as f32 * scale) as usize], i: 0 }).collect();
        let mut r = Reverb { combs, allpasses, feedback: 0.0, damp: 0.0, mix: 0.0 };
        r.set(Param::Size, size);
        r.set(Param::Damp, damp);
        r.set(Param::Mix, mix);
        r
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let input = x * 0.015;
        let mut acc = 0.0;
        for c in &mut self.combs {
            acc += c.tick(input, self.feedback, self.damp);
        }
        for a in &mut self.allpasses {
            acc = a.tick(acc);
        }
        x * (1.0 - self.mix) + acc * self.mix * 3.0
    }

    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Size => self.feedback = 0.7 + 0.28 * pct(v),
            Param::Damp => self.damp = 0.4 * pct(v),
            Param::Mix => self.mix = pct(v),
            _ => {}
        }
    }

    fn reset(&mut self) {
        for c in &mut self.combs {
            c.buf.fill(0.0);
            c.store = 0.0;
        }
        for a in &mut self.allpasses {
            a.buf.fill(0.0);
        }
    }
}

// ---------------------------------------------------------------- echo

/// Feedback delay with a low-pass in the loop so repeats get darker.
pub struct Echo {
    line: DelayLine,
    rate: f32,
    time: f32,
    feedback: f32,
    mix: f32,
    lp: f32,
    lp_state: f32,
}

impl Echo {
    pub fn new(rate: u32, time_ms: f32, feedback: f32, mix: f32) -> Echo {
        let mut e = Echo { line: DelayLine::new(rate as usize), rate: rate as f32, time: 0.0, feedback: 0.0, mix: 0.0, lp: 0.35, lp_state: 0.0 };
        e.set(Param::TimeMs, time_ms);
        e.set(Param::Feedback, feedback);
        e.set(Param::Mix, mix);
        e
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let d = self.line.read(self.time);
        self.lp_state += (d - self.lp_state) * (1.0 - self.lp);
        self.line.push(x + self.lp_state * self.feedback);
        x + d * self.mix
    }

    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::TimeMs => self.time = (v.clamp(1.0, 990.0) / 1000.0 * self.rate).max(1.0),
            Param::Feedback => self.feedback = pct(v).min(0.92),
            Param::Mix => self.mix = pct(v),
            Param::Damp => self.lp = pct(v) * 0.9,
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.lp_state = 0.0;
    }
}

// ---------------------------------------------------------------- chorus / flanger / comb

/// Modulated short delay: chorus (10-30 ms), flanger (1-5 ms with feedback), or a fixed
/// metallic comb (depth 0).
pub struct Chorus {
    line: DelayLine,
    rate: f32,
    base: f32,
    depth: f32,
    lfo: f32,
    lfo_inc: f32,
    feedback: f32,
    mix: f32,
    last: f32,
}

impl Chorus {
    pub fn new(rate: u32, base_ms: f32, depth: f32, lfo_hz: f32, feedback: f32, mix: f32) -> Chorus {
        let mut c = Chorus {
            line: DelayLine::new(rate as usize / 10),
            rate: rate as f32,
            base: 0.0,
            depth: 0.0,
            lfo: 0.0,
            lfo_inc: 0.0,
            feedback: 0.0,
            mix: 0.0,
            last: 0.0,
        };
        c.set(Param::TimeMs, base_ms);
        c.set(Param::Depth, depth);
        c.set(Param::Rate, lfo_hz);
        c.set(Param::Feedback, feedback);
        c.set(Param::Mix, mix);
        c
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.lfo += self.lfo_inc;
        if self.lfo >= TAU {
            self.lfo -= TAU;
        }
        let d = self.base * (1.0 + self.depth * self.lfo.sin());
        self.line.push(x + self.last * self.feedback);
        self.last = self.line.read(d);
        x * (1.0 - self.mix * 0.5) + self.last * self.mix
    }

    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::TimeMs => self.base = (v.clamp(0.2, 45.0) / 1000.0 * self.rate).max(2.0),
            Param::Depth => self.depth = pct(v) * 0.9,
            Param::Rate => self.lfo_inc = TAU * v.max(0.0) / self.rate,
            Param::Feedback => self.feedback = (v / 100.0).clamp(-0.95, 0.95),
            Param::Mix => self.mix = pct(v),
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.line.clear();
        self.last = 0.0;
    }
}

// ---------------------------------------------------------------- simple per-sample effects

/// tanh saturation with drive and a matching output trim.
pub struct Drive {
    pre: f32,
    post: f32,
    mix: f32,
}

impl Drive {
    pub fn new(drive: f32, mix: f32) -> Drive {
        let mut d = Drive { pre: 1.0, post: 1.0, mix: 1.0 };
        d.set(Param::Drive, drive);
        d.set(Param::Mix, mix);
        d
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = (x * self.pre).tanh() * self.post;
        x + (y - x) * self.mix
    }
    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Drive => {
                self.pre = 1.0 + 29.0 * pct(v).powi(2);
                self.post = 1.0 / self.pre.tanh().max(0.3) * 0.7;
            }
            Param::Mix => self.mix = pct(v),
            _ => {}
        }
    }
}

/// Bit-depth and sample-rate reduction.
pub struct Crush {
    steps: f32,
    factor: u32,
    count: u32,
    held: f32,
}

impl Crush {
    pub fn new(bits: f32, downsample: f32) -> Crush {
        let mut c = Crush { steps: 0.0, factor: 1, count: 0, held: 0.0 };
        c.set(Param::Bits, bits);
        c.set(Param::Downsample, downsample);
        c
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        if self.count == 0 {
            self.held = (x * self.steps).round() / self.steps;
        }
        self.count = (self.count + 1) % self.factor;
        self.held
    }
    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Bits => self.steps = 2f32.powf(v.clamp(1.0, 16.0) - 1.0),
            Param::Downsample => self.factor = v.clamp(1.0, 32.0) as u32,
            _ => {}
        }
    }
}

/// Multiplies the voice by a sine carrier. At 30-80 Hz: robot; at 300+ Hz: alien.
pub struct RingMod {
    phase: f32,
    inc: f32,
    rate: f32,
    mix: f32,
}

impl RingMod {
    pub fn new(rate: u32, freq: f32, mix: f32) -> RingMod {
        let mut r = RingMod { phase: 0.0, inc: 0.0, rate: rate as f32, mix: 1.0 };
        r.set(Param::Freq, freq);
        r.set(Param::Mix, mix);
        r
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = x * self.phase.sin();
        self.phase += self.inc;
        if self.phase >= TAU {
            self.phase -= TAU;
        }
        x + (y - x) * self.mix
    }
    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Freq => self.inc = TAU * v.max(0.0) / self.rate,
            Param::Mix => self.mix = pct(v),
            _ => {}
        }
    }
}

/// Amplitude wobble.
pub struct Tremolo {
    phase: f32,
    inc: f32,
    rate: f32,
    depth: f32,
}

impl Tremolo {
    pub fn new(rate: u32, hz: f32, depth: f32) -> Tremolo {
        let mut t = Tremolo { phase: 0.0, inc: 0.0, rate: rate as f32, depth: 0.0 };
        t.set(Param::Rate, hz);
        t.set(Param::Depth, depth);
        t
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.phase += self.inc;
        if self.phase >= TAU {
            self.phase -= TAU;
        }
        x * (1.0 - self.depth * 0.5 * (1.0 + self.phase.sin()))
    }
    fn set(&mut self, p: Param, v: f32) {
        match p {
            Param::Rate => self.inc = TAU * v.max(0.0) / self.rate,
            Param::Depth => self.depth = pct(v),
            _ => {}
        }
    }
}

/// Output trim in dB.
pub struct Trim {
    gain: f32,
}

impl Trim {
    pub fn new(db: f32) -> Trim {
        Trim { gain: 10f32.powf(db / 20.0) }
    }
}

fn pct(v: f32) -> f32 {
    (v / 100.0).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------- the block enum

pub enum Block {
    Filter(Biquad),
    Pitch(PitchShift),
    Reverb(Reverb),
    Echo(Echo),
    Chorus(Chorus),
    Drive(Drive),
    Crush(Crush),
    Ring(RingMod),
    Tremolo(Tremolo),
    Trim(Trim),
}

impl Block {
    pub fn process(&mut self, buf: &mut [f32]) {
        macro_rules! run {
            ($b:expr) => {
                for s in buf.iter_mut() {
                    *s = $b.tick(*s);
                }
            };
        }
        match self {
            Block::Filter(b) => run!(b),
            Block::Pitch(b) => run!(b),
            Block::Reverb(b) => run!(b),
            Block::Echo(b) => run!(b),
            Block::Chorus(b) => run!(b),
            Block::Drive(b) => run!(b),
            Block::Crush(b) => run!(b),
            Block::Ring(b) => run!(b),
            Block::Tremolo(b) => run!(b),
            Block::Trim(t) => {
                for s in buf.iter_mut() {
                    *s *= t.gain;
                }
            }
        }
    }

    pub fn set(&mut self, p: Param, v: f32) {
        match self {
            Block::Filter(b) => b.set(p, v),
            Block::Pitch(b) => b.set(p, v),
            Block::Reverb(b) => b.set(p, v),
            Block::Echo(b) => b.set(p, v),
            Block::Chorus(b) => b.set(p, v),
            Block::Drive(b) => b.set(p, v),
            Block::Crush(b) => b.set(p, v),
            Block::Ring(b) => b.set(p, v),
            Block::Tremolo(b) => b.set(p, v),
            Block::Trim(t) => {
                if p == Param::Db {
                    t.gain = 10f32.powf(v / 20.0);
                }
            }
        }
    }

    /// Clear any audio the block is holding (delay lines, reverb tails, filter state).
    pub fn reset(&mut self) {
        match self {
            Block::Filter(b) => b.z = [0.0; 2],
            Block::Pitch(b) => b.reset(),
            Block::Reverb(b) => b.reset(),
            Block::Echo(b) => b.reset(),
            Block::Chorus(b) => b.reset(),
            _ => {}
        }
    }

    /// Delay this block adds to the voice, in ms.
    pub fn latency_ms(&self, rate: u32) -> f32 {
        match self {
            Block::Pitch(p) => p.latency_ms(rate),
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(hz: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (TAU * hz * i as f32 / RATE as f32).sin() * 0.5).collect()
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|s| s * s).sum::<f32>() / buf.len().max(1) as f32).sqrt()
    }

    /// Signal power at one frequency (Goertzel).
    fn power_at(buf: &[f32], hz: f32) -> f32 {
        let k = 2.0 * (TAU * hz / RATE as f32).cos();
        let (mut s1, mut s2) = (0.0f64, 0.0f64);
        for &x in buf {
            let s = x as f64 + k as f64 * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        (s1 * s1 + s2 * s2 - k as f64 * s1 * s2) as f32
    }

    /// Strongest frequency between `lo` and `hi`, in 1 Hz steps.
    fn peak_hz(buf: &[f32], lo: f32, hi: f32) -> f32 {
        let mut best = (lo, 0.0);
        let mut hz = lo;
        while hz <= hi {
            let p = power_at(buf, hz);
            if p > best.1 {
                best = (hz, p);
            }
            hz += 1.0;
        }
        best.0
    }

    fn run(block: &mut Block, input: &[f32]) -> Vec<f32> {
        let mut out = input.to_vec();
        for chunk in out.chunks_mut(480) {
            block.process(chunk);
        }
        out
    }

    #[test]
    fn lowpass_cuts_highs_and_keeps_lows() {
        let mut lp = Block::Filter(Biquad::new(RATE, FilterKind::LowPass, 500.0, 0.707, 0.0));
        let low = run(&mut lp, &sine(100.0, 48_000));
        let mut lp = Block::Filter(Biquad::new(RATE, FilterKind::LowPass, 500.0, 0.707, 0.0));
        let high = run(&mut lp, &sine(5000.0, 48_000));
        assert!(rms(&low[4800..]) > 0.33, "{}", rms(&low[4800..]));
        assert!(rms(&high[4800..]) < 0.01, "{}", rms(&high[4800..]));
    }

    #[test]
    fn bandpass_keeps_the_centre() {
        let mut bp = Block::Filter(Biquad::new(RATE, FilterKind::BandPass, 1000.0, 1.0, 0.0));
        let mid = run(&mut bp, &sine(1000.0, 24_000));
        let mut bp = Block::Filter(Biquad::new(RATE, FilterKind::BandPass, 1000.0, 1.0, 0.0));
        let low = run(&mut bp, &sine(60.0, 24_000));
        assert!(rms(&mid[4800..]) > 5.0 * rms(&low[4800..]));
    }

    #[test]
    fn pitch_shift_moves_the_frequency_by_the_ratio() {
        for (semis, expect) in [(12.0f32, 880.0f32), (-12.0, 220.0), (7.0, 659.3)] {
            let mut p = Block::Pitch(PitchShift::new(RATE, semis, 30.0));
            let out = run(&mut p, &sine(440.0, 96_000));
            let tail = &out[9600..57_600];
            let hz = peak_hz(tail, expect * 0.8, expect * 1.2);
            assert!((hz - expect).abs() / expect < 0.02, "{semis} st: {hz} Hz, expected {expect}");
            assert!(power_at(tail, expect) > 20.0 * power_at(tail, 440.0), "{semis} st: the original pitch is still there");
            assert!(rms(&out[9600..]) > 0.25, "level held: {}", rms(&out[9600..]));
        }
    }

    #[test]
    fn pitch_reports_its_average_delay() {
        let down = Block::Pitch(PitchShift::new(RATE, -5.0, 30.0)).latency_ms(RATE);
        let up = Block::Pitch(PitchShift::new(RATE, 12.0, 30.0)).latency_ms(RATE);
        assert!(down > 5.0 && down < 15.0, "{down}");
        assert!(up > down && up < 30.0, "{up}");
        assert_eq!(Block::Drive(Drive::new(50.0, 100.0)).latency_ms(RATE), 0.0);
    }

    #[test]
    fn reverb_leaves_a_tail_after_the_input_stops() {
        let mut r = Block::Reverb(Reverb::new(RATE, 80.0, 30.0, 50.0));
        let mut input = sine(440.0, 4800);
        input.extend(std::iter::repeat(0.0).take(24_000));
        let out = run(&mut r, &input);
        assert!(rms(&out[9600..19_200]) > 0.005, "tail {}", rms(&out[9600..19_200]));
        r.reset();
        let silent = run(&mut r, &vec![0.0; 4800]);
        assert_eq!(rms(&silent), 0.0);
    }

    #[test]
    fn echo_repeats_after_its_delay_time() {
        let mut e = Block::Echo(Echo::new(RATE, 100.0, 0.0, 100.0));
        let mut input = vec![0.0; 9600];
        input[0] = 1.0;
        let out = run(&mut e, &input);
        let peak = out[1..].iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0 + 1;
        assert!((peak as i32 - 4800).abs() <= 2, "echo at {peak}");
    }

    #[test]
    fn drive_and_crush_stay_in_range() {
        let loud: Vec<f32> = sine(200.0, 4800).iter().map(|s| s * 1.9).collect();
        let out = run(&mut Block::Drive(Drive::new(100.0, 100.0)), &loud);
        assert!(out.iter().all(|s| s.abs() <= 1.0));
        let out = run(&mut Block::Crush(Crush::new(2.0, 4.0)), &sine(200.0, 4800));
        // 2 bits = 3 levels; held for 4 samples.
        let mut levels: Vec<i32> = out.iter().map(|s| (s * 100.0).round() as i32).collect();
        levels.sort();
        levels.dedup();
        assert!(levels.len() <= 3, "{levels:?}");
        assert!(out.chunks(4).all(|c| c.iter().all(|&s| s == c[0])));
    }

    #[test]
    fn modulation_effects_change_the_signal_but_keep_it_bounded() {
        let input = sine(300.0, 9600);
        for mut b in [
            Block::Ring(RingMod::new(RATE, 50.0, 100.0)),
            Block::Chorus(Chorus::new(RATE, 20.0, 30.0, 0.8, 0.0, 70.0)),
            Block::Chorus(Chorus::new(RATE, 3.0, 60.0, 0.3, 70.0, 60.0)),
            Block::Tremolo(Tremolo::new(RATE, 6.0, 80.0)),
        ] {
            let out = run(&mut b, &input);
            let diff: f32 = out.iter().zip(&input).map(|(a, b)| (a - b).abs()).sum();
            assert!(diff > 10.0);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() < 2.0));
        }
    }

    #[test]
    fn filter_settings_update_the_coefficients() {
        let mut f = Block::Filter(Biquad::new(RATE, FilterKind::LowPass, 8000.0, 0.707, 0.0));
        f.set(Param::Freq, 200.0);
        let out = run(&mut f, &sine(3000.0, 24_000));
        assert!(rms(&out[4800..]) < 0.02);
    }
}
