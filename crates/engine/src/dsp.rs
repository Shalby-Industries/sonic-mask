//! Voice processing. Everything here runs on the audio thread: no allocation, no locks.
//! M0 only needs a clean pass and one audible test voice, so the chain is gain, voice, limiter.

use std::f32::consts::TAU;

/// Which voice the chain applies. Stored in an atomic as its `u32` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// No effect: the mic as it is (after gain and the limiter).
    Clean = 0,
    /// Ring modulation at a low carrier: the classic robot. Proves the effect path is live.
    Robot = 1,
}

impl Voice {
    pub fn from_u32(v: u32) -> Voice {
        match v {
            1 => Voice::Robot,
            _ => Voice::Clean,
        }
    }

    pub fn from_name(name: &str) -> Option<Voice> {
        match name {
            "clean" => Some(Voice::Clean),
            "robot" => Some(Voice::Robot),
            _ => None,
        }
    }
}

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(g: f32) -> f32 {
    if g <= 1e-6 {
        -120.0
    } else {
        20.0 * g.log10()
    }
}

/// Largest absolute sample in the block.
pub fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()))
}

/// Gain that glides to its target over about 10 ms so slider moves never click.
pub struct SmoothGain {
    current: f32,
    step: f32,
}

impl SmoothGain {
    pub fn new(rate: u32) -> Self {
        SmoothGain { current: 1.0, step: 1.0 / (rate as f32 * 0.010) }
    }

    pub fn process(&mut self, buf: &mut [f32], target: f32) {
        for s in buf.iter_mut() {
            let d = target - self.current;
            if d.abs() <= self.step {
                self.current = target;
            } else {
                self.current += self.step * d.signum();
            }
            *s *= self.current;
        }
    }
}

/// Ring modulator: multiplies the voice by a sine carrier.
pub struct RingMod {
    phase: f32,
    inc: f32,
}

impl RingMod {
    pub fn new(rate: u32, carrier_hz: f32) -> Self {
        RingMod { phase: 0.0, inc: TAU * carrier_hz / rate as f32 }
    }

    pub fn process(&mut self, buf: &mut [f32]) {
        for s in buf.iter_mut() {
            *s *= self.phase.sin();
            self.phase += self.inc;
            if self.phase >= TAU {
                self.phase -= TAU;
            }
        }
    }
}

/// Soft clip above the knee so a loud voice never hard-clips into Discord.
/// Linear below `KNEE`, then a tanh curve that approaches 1.0 and never passes it.
pub fn soft_limit(buf: &mut [f32]) {
    const KNEE: f32 = 0.8;
    const RANGE: f32 = 1.0 - KNEE;
    for s in buf.iter_mut() {
        let a = s.abs();
        if a > KNEE {
            let over = (a - KNEE) / RANGE;
            *s = s.signum() * (KNEE + RANGE * over.tanh());
        }
    }
}

/// The whole M0 chain. Built once per stream, reused for every block.
pub struct Chain {
    gain: SmoothGain,
    robot: RingMod,
}

impl Chain {
    pub fn new(rate: u32) -> Self {
        Chain { gain: SmoothGain::new(rate), robot: RingMod::new(rate, 55.0) }
    }

    pub fn process(&mut self, buf: &mut [f32], gain: f32, voice: Voice) {
        self.gain.process(buf, gain);
        if voice == Voice::Robot {
            self.robot.process(buf);
        }
        soft_limit(buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_round_trips() {
        for db in [-24.0f32, -6.0, 0.0, 6.0, 12.0] {
            assert!((gain_to_db(db_to_gain(db)) - db).abs() < 1e-4);
        }
        assert!((db_to_gain(-6.0) - 0.501).abs() < 0.001);
    }

    #[test]
    fn clean_chain_at_unity_passes_quiet_audio_untouched() {
        let mut c = Chain::new(48_000);
        let input: Vec<f32> = (0..480).map(|i| 0.5 * (i as f32 * 0.05).sin()).collect();
        let mut buf = input.clone();
        c.process(&mut buf, 1.0, Voice::Clean);
        for (a, b) in input.iter().zip(&buf) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn gain_glides_instead_of_jumping() {
        let mut g = SmoothGain::new(48_000);
        let mut buf = vec![1.0f32; 48];
        g.process(&mut buf, 0.0);
        // One millisecond in, it has only moved a tenth of the way.
        assert!(buf[47] > 0.85 && buf[47] < 0.95, "{}", buf[47]);
        let mut rest = vec![1.0f32; 480];
        g.process(&mut rest, 0.0);
        assert_eq!(*rest.last().unwrap(), 0.0);
    }

    #[test]
    fn limiter_never_exceeds_full_scale_and_keeps_sign() {
        let mut buf = vec![0.5, 0.9, 1.5, 4.0, -4.0, -0.95];
        soft_limit(&mut buf);
        assert_eq!(buf[0], 0.5);
        for s in &buf {
            assert!(s.abs() <= 1.0);
        }
        assert!(buf[3] >= buf[2] && buf[2] > buf[1]);
        assert!(buf[4] < 0.0);
    }

    #[test]
    fn robot_changes_the_signal() {
        let mut c = Chain::new(48_000);
        let mut buf = vec![0.5f32; 960];
        c.process(&mut buf, 1.0, Voice::Robot);
        // A 55 Hz carrier over 20 ms swings the constant input through positive and negative.
        assert!(buf.iter().any(|&s| s > 0.3));
        assert!(buf.iter().any(|&s| s < -0.3));
    }

    #[test]
    fn peak_reads_both_polarities() {
        assert_eq!(peak(&[0.1, -0.7, 0.3]), 0.7);
        assert_eq!(peak(&[]), 0.0);
    }

    #[test]
    fn voice_names_and_numbers_match() {
        assert_eq!(Voice::from_name("robot"), Some(Voice::Robot));
        assert_eq!(Voice::from_u32(Voice::Robot as u32), Voice::Robot);
        assert_eq!(Voice::from_u32(99), Voice::Clean);
        assert_eq!(Voice::from_name("nope"), None);
    }
}
