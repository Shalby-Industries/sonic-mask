//! The voicebox: every voice's rack, built once when the engine starts, and the switch
//! between them. Switching voices crossfades for 15 ms so it never clicks; turning the
//! Voice Changer off crossfades to Clean the same way.

use crate::bed::Bed;
use crate::dsp::{soft_limit, SmoothGain};
use crate::fx::Block;
use crate::voices::{Target, VoiceDef, MAX_CONTROLS, VOICES};
use crate::Controls;

/// One voice, ready to run.
pub struct Rack {
    pub def: &'static VoiceDef,
    blocks: Vec<Block>,
    bed: Option<Bed>,
    values: [f32; MAX_CONTROLS],
}

impl Rack {
    pub fn new(def: &'static VoiceDef, rate: u32) -> Rack {
        let mut rack = Rack { def, blocks: (def.build)(rate), bed: def.bed.map(|k| Bed::new(rate, k, -60.0)), values: [f32::NAN; MAX_CONTROLS] };
        for (i, c) in def.controls.iter().enumerate() {
            rack.apply(i, c.default);
        }
        rack
    }

    /// Set control `i` to `v` (already clamped). Does nothing if it hasn't changed.
    pub fn apply(&mut self, i: usize, v: f32) {
        if self.values[i] == v {
            return;
        }
        self.values[i] = v;
        for t in self.def.controls[i].targets {
            match *t {
                Target::Block(b, p) => self.blocks[b].set(p, v),
                Target::Bed => {
                    if let Some(bed) = &mut self.bed {
                        bed.set_level_db(v);
                    }
                }
            }
        }
    }

    pub fn process(&mut self, buf: &mut [f32], background: bool) {
        for b in &mut self.blocks {
            b.process(buf);
        }
        if background {
            if let Some(bed) = &mut self.bed {
                bed.mix_into(buf);
            }
        }
    }

    pub fn reset(&mut self) {
        for b in &mut self.blocks {
            b.reset();
        }
    }

    /// Delay the voice adds on top of the stream, in ms.
    pub fn latency_ms(&self, rate: u32) -> f32 {
        self.blocks.iter().fold(0.0, |sum, b| sum + b.latency_ms(rate))
    }
}

/// Built-in default latencies, for the UI catalog.
pub fn default_latencies(rate: u32) -> Vec<f32> {
    VOICES.iter().map(|d| Rack::new(d, rate).latency_ms(rate)).collect()
}

pub struct Voicebox {
    rate: u32,
    racks: Vec<Rack>,
    current: usize,
    /// Voice being faded out and how many samples of the fade are left.
    fading: Option<(usize, usize)>,
    fade_len: usize,
    scratch: Vec<f32>,
    gain: SmoothGain,
    seen_gen: u32,
}

/// Largest block processed in one go; bigger buffers are split.
const CHUNK: usize = 1024;

impl Voicebox {
    pub fn new(rate: u32) -> Voicebox {
        Voicebox {
            rate,
            racks: VOICES.iter().map(|d| Rack::new(d, rate)).collect(),
            current: 0,
            fading: None,
            fade_len: rate as usize * 15 / 1000,
            scratch: vec![0.0; CHUNK],
            gain: SmoothGain::new(rate),
            seen_gen: u32::MAX,
        }
    }

    pub fn current(&self) -> usize {
        self.current
    }

    pub fn latency_ms(&self) -> f32 {
        self.racks[self.current].latency_ms(self.rate)
    }

    fn sync_params(&mut self, controls: &Controls) {
        let gen = controls.params_gen();
        if gen == self.seen_gen {
            return;
        }
        self.seen_gen = gen;
        for (v, rack) in self.racks.iter_mut().enumerate() {
            for i in 0..rack.def.controls.len() {
                rack.apply(i, controls.param(v, i));
            }
        }
    }

    /// Gain, the active voice (crossfading on a change), then the limiter.
    pub fn process(&mut self, buf: &mut [f32], controls: &Controls) {
        self.sync_params(controls);
        let want = if controls.changer_on() { controls.voice().min(self.racks.len() - 1) } else { 0 };
        if want != self.current {
            self.racks[want].reset();
            self.fading = Some((self.current, self.fade_len));
            self.current = want;
        }
        let background = controls.background_on();
        let gain = controls.gain();
        for chunk in buf.chunks_mut(CHUNK) {
            self.gain.process(chunk, gain);
            match self.fading {
                Some((old, left)) => {
                    let n = chunk.len();
                    let old_out = &mut self.scratch[..n];
                    old_out.copy_from_slice(chunk);
                    self.racks[old].process(old_out, background);
                    self.racks[self.current].process(chunk, background);
                    let done = self.fade_len - left;
                    for (i, (s, o)) in chunk.iter_mut().zip(old_out.iter()).enumerate() {
                        let t = ((done + i) as f32 / self.fade_len as f32).min(1.0);
                        *s = *o * (1.0 - t) + *s * t;
                    }
                    self.fading = if left > n { Some((old, left - n)) } else { None };
                }
                None => self.racks[self.current].process(chunk, background),
            }
            soft_limit(chunk);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices::find;
    use std::f32::consts::TAU;

    fn tone(n: usize) -> Vec<f32> {
        (0..n).map(|i| (TAU * 220.0 * i as f32 / 48_000.0).sin() * 0.3).collect()
    }

    #[test]
    fn clean_passes_audio_untouched() {
        let c = Controls::default();
        let mut vb = Voicebox::new(48_000);
        let input = tone(4800);
        let mut buf = input.clone();
        vb.process(&mut buf, &c);
        for (a, b) in input.iter().zip(&buf) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn every_voice_runs_stays_bounded_and_changes_the_sound() {
        let c = Controls::default();
        c.set_background(true);
        for (i, def) in VOICES.iter().enumerate().skip(1) {
            let mut vb = Voicebox::new(48_000);
            c.set_voice(i);
            let input = tone(48_000);
            let mut buf = input.clone();
            for chunk in buf.chunks_mut(480) {
                vb.process(chunk, &c);
            }
            assert_eq!(vb.current(), i);
            assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{} out of range", def.id);
            let diff: f32 = buf[9600..].iter().zip(&input[9600..]).map(|(a, b)| (a - b).abs()).sum();
            assert!(diff > 50.0, "{} sounds like clean ({diff})", def.id);
            let rms = (buf[9600..].iter().map(|s| s * s).sum::<f32>() / 38_400.0).sqrt();
            assert!(rms > 0.03, "{} is nearly silent ({rms})", def.id);
        }
    }

    #[test]
    fn switching_crossfades_without_a_jump() {
        let c = Controls::default();
        let mut vb = Voicebox::new(48_000);
        let mut buf = tone(4800);
        vb.process(&mut buf, &c);
        let last = *buf.last().unwrap();
        c.set_voice(find("robot").unwrap());
        let mut next = tone(9600)[4800..].to_vec();
        vb.process(&mut next, &c);
        // The first sample after the switch is still (almost) the clean signal.
        assert!((next[0] - last).abs() < 0.05, "jump from {last} to {}", next[0]);
    }

    #[test]
    fn voice_changer_off_falls_back_to_clean_and_params_apply() {
        let c = Controls::default();
        let robot = find("robot").unwrap();
        c.set_voice(robot);
        c.set_changer(false);
        let mut vb = Voicebox::new(48_000);
        let mut buf = tone(480);
        vb.process(&mut buf, &c);
        assert_eq!(vb.current(), 0);
        c.set_changer(true);
        assert!(c.set_param(robot, 0, 999.0));
        assert_eq!(c.param(robot, 0), VOICES[robot].controls[0].max);
        vb.process(&mut buf, &c);
        assert_eq!(vb.current(), robot);
        assert!(!c.set_param(robot, 7, 1.0), "control out of range");
    }

    #[test]
    fn pitch_voices_report_their_delay() {
        let lat = default_latencies(48_000);
        assert_eq!(lat[0], 0.0);
        assert!(lat[find("deep").unwrap()] > 1.0);
        assert!(lat.iter().all(|&l| l < 40.0), "{lat:?}");
    }
}
