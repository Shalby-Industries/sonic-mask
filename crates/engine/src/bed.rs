//! Background beds: ambience a voice can play under you (radio static, engine hum, cave
//! drips...). All generated on the fly, so the app ships no sound files and every bed is
//! free to use. Like the effect blocks, a bed allocates nothing after it is built.

use crate::fx::{Biquad, FilterKind};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedKind {
    /// Radio static: band-limited hiss with random pops.
    Static,
    /// Old record surface: faint hiss with sparse clicks.
    Crackle,
    /// Cockpit drone: low engine tone over rumbling air.
    Engine,
    /// Deep rumble from below.
    Rumble,
    /// Gusting wind.
    Wind,
    /// Water drips in a large space.
    Drips,
    /// Rising bubbles.
    Bubbles,
}

impl BedKind {
    pub fn name(self) -> &'static str {
        match self {
            BedKind::Static => "Static",
            BedKind::Crackle => "Crackle",
            BedKind::Engine => "Engine",
            BedKind::Rumble => "Rumble",
            BedKind::Wind => "Wind",
            BedKind::Drips => "Drips",
            BedKind::Bubbles => "Bubbles",
        }
    }
}

/// Small fast PRNG (xorshift32); quality is plenty for noise.
struct Rng(u32);

impl Rng {
    #[inline]
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// Uniform in -1..1.
    #[inline]
    fn bi(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    }
    /// Uniform in 0..1.
    #[inline]
    fn uni(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// A short decaying sine with an optional pitch glide (drips, bubbles).
#[derive(Clone, Copy, Default)]
struct Blip {
    phase: f32,
    freq: f32,
    glide: f32,
    amp: f32,
    decay: f32,
}

impl Blip {
    #[inline]
    fn tick(&mut self, rate: f32) -> f32 {
        if self.amp < 1e-4 {
            return 0.0;
        }
        let y = self.phase.sin() * self.amp;
        self.phase += TAU * self.freq / rate;
        if self.phase >= TAU {
            self.phase -= TAU;
        }
        self.freq *= self.glide;
        self.amp *= self.decay;
        y
    }
}

pub struct Bed {
    kind: BedKind,
    rate: f32,
    rng: Rng,
    level: f32,
    f1: Biquad,
    f2: Biquad,
    lfo: f32,
    lfo_inc: f32,
    osc: f32,
    brown: f32,
    countdown: u32,
    blips: [Blip; 4],
    next_blip: usize,
    pop: f32,
}

impl Bed {
    pub fn new(rate: u32, kind: BedKind, level_db: f32) -> Bed {
        let (f1, f2) = match kind {
            BedKind::Static => (
                Biquad::new(rate, FilterKind::BandPass, 2400.0, 0.7, 0.0),
                Biquad::new(rate, FilterKind::HighPass, 600.0, 0.7, 0.0),
            ),
            BedKind::Crackle => (
                Biquad::new(rate, FilterKind::HighPass, 1500.0, 0.7, 0.0),
                Biquad::new(rate, FilterKind::LowPass, 6000.0, 0.7, 0.0),
            ),
            BedKind::Engine => (
                Biquad::new(rate, FilterKind::LowPass, 420.0, 0.9, 0.0),
                Biquad::new(rate, FilterKind::LowPass, 180.0, 0.7, 0.0),
            ),
            BedKind::Rumble => (
                Biquad::new(rate, FilterKind::LowPass, 90.0, 0.9, 0.0),
                Biquad::new(rate, FilterKind::HighPass, 25.0, 0.7, 0.0),
            ),
            BedKind::Wind => (
                Biquad::new(rate, FilterKind::BandPass, 600.0, 1.6, 0.0),
                Biquad::new(rate, FilterKind::LowPass, 2500.0, 0.7, 0.0),
            ),
            BedKind::Drips | BedKind::Bubbles => (
                Biquad::new(rate, FilterKind::LowPass, 300.0, 0.7, 0.0),
                Biquad::new(rate, FilterKind::HighPass, 40.0, 0.7, 0.0),
            ),
        };
        let lfo_hz = match kind {
            BedKind::Wind => 0.09,
            BedKind::Engine => 0.6,
            BedKind::Rumble => 0.15,
            _ => 0.3,
        };
        let mut bed = Bed {
            kind,
            rate: rate as f32,
            rng: Rng(0x9E37_79B9),
            level: 0.0,
            f1,
            f2,
            lfo: 0.0,
            lfo_inc: TAU * lfo_hz / rate as f32,
            osc: 0.0,
            brown: 0.0,
            countdown: rate / 4,
            blips: [Blip::default(); 4],
            next_blip: 0,
            pop: 0.0,
        };
        bed.set_level_db(level_db);
        bed
    }

    pub fn kind(&self) -> BedKind {
        self.kind
    }

    pub fn set_level_db(&mut self, db: f32) {
        self.level = if db <= -59.0 { 0.0 } else { 10f32.powf(db / 20.0) };
    }

    fn spawn(&mut self, b: Blip) {
        self.blips[self.next_blip] = b;
        self.next_blip = (self.next_blip + 1) % self.blips.len();
    }

    /// Add the bed into `buf` (mixes, does not replace).
    pub fn mix_into(&mut self, buf: &mut [f32]) {
        if self.level == 0.0 {
            return;
        }
        for s in buf.iter_mut() {
            *s += self.tick() * self.level;
        }
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        self.lfo += self.lfo_inc;
        if self.lfo >= TAU {
            self.lfo -= TAU;
        }
        let white = self.rng.bi();
        match self.kind {
            BedKind::Static => {
                if self.rng.uni() < 0.0006 {
                    self.pop = self.rng.bi() * 0.9;
                }
                self.pop *= 0.93;
                let hiss = self.f2.tick(self.f1.tick(white)) * 0.5;
                hiss * (0.8 + 0.2 * self.lfo.sin()) + self.pop
            }
            BedKind::Crackle => {
                let click = if self.rng.uni() < 0.0004 { self.rng.bi() } else { 0.0 };
                self.f2.tick(self.f1.tick(white * 0.03 + click))
            }
            BedKind::Engine => {
                let wob = 1.0 + 0.02 * self.lfo.sin();
                self.osc += 72.0 * wob / self.rate;
                if self.osc >= 1.0 {
                    self.osc -= 1.0;
                }
                let saw = 2.0 * self.osc - 1.0;
                self.brown = (self.brown + white * 0.02) * 0.995;
                self.f1.tick(saw * 0.25) + self.f2.tick(self.brown * 3.0)
            }
            BedKind::Rumble => {
                self.brown = (self.brown + white * 0.03) * 0.997;
                self.f2.tick(self.f1.tick(self.brown * 1.5)) * (0.7 + 0.3 * self.lfo.sin())
            }
            BedKind::Wind => {
                let sweep = self.lfo.sin();
                // Re-tune the band every 64 samples: cheap enough, smooth enough.
                if self.countdown == 0 {
                    self.f1.set_freq(650.0 + 450.0 * sweep);
                    self.countdown = 64;
                }
                self.countdown -= 1;
                let gust = 0.55 + 0.45 * (self.lfo * 2.7).sin().abs();
                self.f2.tick(self.f1.tick(white)) * gust * 1.4
            }
            BedKind::Drips => {
                if self.countdown == 0 {
                    let freq = 900.0 + 1100.0 * self.rng.uni();
                    self.spawn(Blip { phase: 0.0, freq, glide: 1.00004, amp: 0.25, decay: 0.99955 });
                    self.countdown = (self.rate * (0.5 + 1.3 * self.rng.uni())) as u32;
                }
                self.countdown -= 1;
                let mut y = self.f2.tick(self.f1.tick(white * 0.02));
                for b in &mut self.blips {
                    y += b.tick(self.rate);
                }
                y
            }
            BedKind::Bubbles => {
                if self.countdown == 0 {
                    let freq = 350.0 + 700.0 * self.rng.uni();
                    self.spawn(Blip { phase: 0.0, freq, glide: 1.00006, amp: 0.18, decay: 0.9993 });
                    self.countdown = (self.rate * (0.04 + 0.35 * self.rng.uni())) as u32;
                }
                self.countdown -= 1;
                let mut y = self.f2.tick(self.f1.tick(white * 0.05));
                for b in &mut self.blips {
                    y += b.tick(self.rate);
                }
                y
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [BedKind; 7] =
        [BedKind::Static, BedKind::Crackle, BedKind::Engine, BedKind::Rumble, BedKind::Wind, BedKind::Drips, BedKind::Bubbles];

    #[test]
    fn every_bed_makes_bounded_sound() {
        for kind in ALL {
            let mut bed = Bed::new(48_000, kind, 0.0);
            let mut buf = vec![0.0f32; 96_000];
            for c in buf.chunks_mut(480) {
                bed.mix_into(c);
            }
            let rms = (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt();
            assert!(rms > 0.003, "{kind:?} is silent: {rms}");
            assert!(buf.iter().all(|s| s.is_finite() && s.abs() < 1.5), "{kind:?} out of range");
        }
    }

    #[test]
    fn level_scales_and_minus_sixty_is_off() {
        let mut quiet = Bed::new(48_000, BedKind::Rumble, -20.0);
        let mut loud = Bed::new(48_000, BedKind::Rumble, 0.0);
        let (mut a, mut b) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        quiet.mix_into(&mut a);
        loud.mix_into(&mut b);
        let ra: f32 = a.iter().map(|s| s * s).sum();
        let rb: f32 = b.iter().map(|s| s * s).sum();
        assert!((rb / ra - 100.0).abs() < 1.0, "{}", rb / ra);
        let mut off = Bed::new(48_000, BedKind::Static, -60.0);
        let mut c = vec![0.25f32; 480];
        off.mix_into(&mut c);
        assert!(c.iter().all(|&s| s == 0.25));
    }
}
