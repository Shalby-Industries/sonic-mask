//! The voice catalog. Each voice is a rack of effect blocks plus up to [`MAX_CONTROLS`]
//! controls; a control moves one or more block settings (or the background bed's level).
//! All voices are original Sonic Mask designs.

use crate::bed::BedKind;
use crate::fx::{Biquad, Block, Chorus, Crush, Drive, Echo, FilterKind, Param, PitchShift, Reverb, RingMod, Tremolo};

pub const MAX_CONTROLS: usize = 4;

/// What a control moves.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// A setting of the block at this index in the rack.
    Block(usize, Param),
    /// The background bed's level, in dB (-60 = off).
    Bed,
}

pub struct Control {
    pub id: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub step: f32,
    pub targets: &'static [Target],
}

impl Control {
    pub fn clamp(&self, v: f32) -> f32 {
        if v.is_finite() {
            v.clamp(self.min, self.max)
        } else {
            self.default
        }
    }
}

pub struct VoiceDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub controls: &'static [Control],
    pub bed: Option<BedKind>,
    pub build: fn(u32) -> Vec<Block>,
}

pub fn find(id: &str) -> Option<usize> {
    VOICES.iter().position(|v| v.id == id)
}

// ---------------------------------------------------------------- building helpers

fn filt(rate: u32, kind: FilterKind, freq: f32, q: f32, db: f32) -> Block {
    Block::Filter(Biquad::new(rate, kind, freq, q, db))
}
fn hp(rate: u32, freq: f32) -> Block {
    filt(rate, FilterKind::HighPass, freq, 0.707, 0.0)
}
fn lp(rate: u32, freq: f32) -> Block {
    filt(rate, FilterKind::LowPass, freq, 0.707, 0.0)
}
fn pitch(rate: u32, semis: f32, grain_ms: f32) -> Block {
    Block::Pitch(PitchShift::new(rate, semis, grain_ms))
}

use Param::*;
use Target::Bed as BedLevel;

const fn ctl(
    id: &'static str,
    label: &'static str,
    unit: &'static str,
    min: f32,
    max: f32,
    default: f32,
    step: f32,
    targets: &'static [Target],
) -> Control {
    Control { id, label, unit, min, max, default, step, targets }
}

const fn bed_ctl(label: &'static str, default: f32) -> Control {
    ctl("background", label, "dB", -60.0, -6.0, default, 1.0, &[BedLevel])
}

// ---------------------------------------------------------------- the catalog

pub static VOICES: &[VoiceDef] = &[
    VoiceDef {
        id: "clean",
        name: "Clean",
        category: "Basics",
        description: "Your own voice, untouched. Mic gain and the safety limiter still apply.",
        controls: &[],
        bed: None,
        build: |_| vec![],
    },
    // ---------------------------------------------------- pitch
    VoiceDef {
        id: "deep",
        name: "Deep",
        category: "Pitch",
        description: "A few steps lower and a little warmer. Late-night radio host energy.",
        controls: &[
            ctl("pitch", "Pitch", "st", -12.0, 0.0, -4.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("warmth", "Warmth", "dB", 0.0, 9.0, 4.0, 0.5, &[Target::Block(1, Db)]),
        ],
        bed: None,
        build: |r| vec![pitch(r, -4.0, 28.0), filt(r, FilterKind::LowShelf, 200.0, 0.7, 4.0)],
    },
    VoiceDef {
        id: "giant",
        name: "Giant",
        category: "Pitch",
        description: "Nine steps down with a chest like a cathedral door. Every word lands like a footstep.",
        controls: &[
            ctl("pitch", "Pitch", "st", -12.0, -3.0, -9.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("room", "Room", "%", 0.0, 60.0, 18.0, 1.0, &[Target::Block(2, Mix)]),
        ],
        bed: None,
        build: |r| {
            vec![pitch(r, -9.0, 32.0), filt(r, FilterKind::LowShelf, 150.0, 0.7, 5.0), Block::Reverb(Reverb::new(r, 70.0, 40.0, 18.0))]
        },
    },
    VoiceDef {
        id: "chipmunk",
        name: "Chipmunk",
        category: "Pitch",
        description: "Way up high and fast-sounding. Cheeks full of acorns, opinions about everything.",
        controls: &[
            ctl("pitch", "Pitch", "st", 3.0, 12.0, 9.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("bright", "Brightness", "dB", 0.0, 9.0, 3.0, 0.5, &[Target::Block(1, Db)]),
        ],
        bed: None,
        build: |r| vec![pitch(r, 9.0, 22.0), filt(r, FilterKind::HighShelf, 3000.0, 0.7, 3.0), hp(r, 150.0)],
    },
    // ---------------------------------------------------- machines
    VoiceDef {
        id: "robot",
        name: "Robot",
        category: "Machines",
        description: "A buzzing carrier and a metal can around your words. Beep boop, but you mean it.",
        controls: &[
            ctl("buzz", "Buzz", "Hz", 25.0, 160.0, 60.0, 1.0, &[Target::Block(1, Freq)]),
            ctl("metal", "Metal", "%", 0.0, 100.0, 45.0, 1.0, &[Target::Block(2, Mix)]),
        ],
        bed: None,
        build: |r| vec![hp(r, 120.0), Block::Ring(RingMod::new(r, 60.0, 100.0)), Block::Chorus(Chorus::new(r, 6.0, 0.0, 0.0, 55.0, 45.0))],
    },
    VoiceDef {
        id: "cyborg",
        name: "Cyborg",
        category: "Machines",
        description: "Half person, half hardware. Your voice, lower, with circuits humming underneath.",
        controls: &[
            ctl("pitch", "Pitch", "st", -8.0, 4.0, -3.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("circuits", "Circuits", "%", 0.0, 100.0, 45.0, 1.0, &[Target::Block(1, Mix)]),
            ctl("metal", "Metal", "%", 0.0, 100.0, 50.0, 1.0, &[Target::Block(2, Mix)]),
        ],
        bed: None,
        build: |r| {
            vec![
                pitch(r, -3.0, 26.0),
                Block::Ring(RingMod::new(r, 32.0, 45.0)),
                Block::Chorus(Chorus::new(r, 3.5, 0.0, 0.0, 65.0, 50.0)),
                Block::Drive(Drive::new(20.0, 100.0)),
            ]
        },
    },
    VoiceDef {
        id: "alien",
        name: "Alien",
        category: "Machines",
        description: "A signal from very far away: high ring tones and a slow cosmic wobble.",
        controls: &[
            ctl("pitch", "Pitch", "st", -6.0, 8.0, 3.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("signal", "Signal", "Hz", 150.0, 1200.0, 420.0, 5.0, &[Target::Block(1, Freq)]),
            ctl("wobble", "Wobble", "Hz", 0.1, 4.0, 0.5, 0.05, &[Target::Block(2, Rate)]),
        ],
        bed: None,
        build: |r| {
            vec![pitch(r, 3.0, 24.0), Block::Ring(RingMod::new(r, 420.0, 60.0)), Block::Chorus(Chorus::new(r, 2.0, 70.0, 0.5, 50.0, 55.0))]
        },
    },
    VoiceDef {
        id: "eightbit",
        name: "8-Bit",
        category: "Machines",
        description: "Crunched down to a handful of bits, like a cartridge console reading your lines.",
        controls: &[
            ctl("bits", "Bits", "bit", 2.0, 10.0, 5.0, 1.0, &[Target::Block(0, Bits)]),
            ctl("crunch", "Crunch", "x", 1.0, 24.0, 8.0, 1.0, &[Target::Block(0, Downsample)]),
        ],
        bed: None,
        build: |r| vec![Block::Crush(Crush::new(5.0, 8.0)), hp(r, 120.0)],
    },
    // ---------------------------------------------------- radio
    VoiceDef {
        id: "radio",
        name: "Radio",
        category: "Radio",
        description: "AM radio: thin, a little overdriven, with static hissing behind you.",
        controls: &[
            ctl("tone", "Tone", "Hz", 1500.0, 5000.0, 3000.0, 50.0, &[Target::Block(1, Freq)]),
            ctl("grit", "Grit", "%", 0.0, 100.0, 30.0, 1.0, &[Target::Block(2, Drive)]),
            bed_ctl("Static", -28.0),
        ],
        bed: Some(BedKind::Static),
        build: |r| {
            vec![hp(r, 400.0), lp(r, 3000.0), Block::Drive(Drive::new(30.0, 100.0)), filt(r, FilterKind::Peak, 1800.0, 1.0, 4.0)]
        },
    },
    VoiceDef {
        id: "telephone",
        name: "Telephone",
        category: "Radio",
        description: "A landline from another decade: narrow, boxy and slightly crunchy.",
        controls: &[
            ctl("clarity", "Clarity", "Hz", 2000.0, 4500.0, 3400.0, 50.0, &[Target::Block(1, Freq)]),
            ctl("crunch", "Crunch", "bit", 4.0, 14.0, 9.0, 1.0, &[Target::Block(3, Bits)]),
        ],
        bed: None,
        build: |r| {
            vec![hp(r, 300.0), lp(r, 3400.0), filt(r, FilterKind::Peak, 1500.0, 1.0, 5.0), Block::Crush(Crush::new(9.0, 6.0))]
        },
    },
    VoiceDef {
        id: "walkie",
        name: "Walkie-Talkie",
        category: "Radio",
        description: "Push to talk, over. Squashed, distorted and fizzing with static.",
        controls: &[
            ctl("grit", "Grit", "%", 0.0, 100.0, 60.0, 1.0, &[Target::Block(2, Drive)]),
            bed_ctl("Static", -26.0),
        ],
        bed: Some(BedKind::Static),
        build: |r| vec![hp(r, 500.0), lp(r, 2600.0), Block::Drive(Drive::new(60.0, 100.0)), Block::Crush(Crush::new(10.0, 3.0))],
    },
    VoiceDef {
        id: "megaphone",
        name: "Megaphone",
        category: "Radio",
        description: "A horn's honk and a slap off the buildings. For protests and parking lots.",
        controls: &[
            ctl("grit", "Grit", "%", 0.0, 100.0, 50.0, 1.0, &[Target::Block(3, Drive)]),
            ctl("slap", "Slap", "%", 0.0, 60.0, 18.0, 1.0, &[Target::Block(4, Mix)]),
        ],
        bed: None,
        build: |r| {
            vec![
                hp(r, 650.0),
                lp(r, 4200.0),
                filt(r, FilterKind::Peak, 1900.0, 1.2, 8.0),
                Block::Drive(Drive::new(50.0, 100.0)),
                Block::Echo(Echo::new(r, 70.0, 15.0, 18.0)),
            ]
        },
    },
    VoiceDef {
        id: "pilot",
        name: "Pilot",
        category: "Radio",
        description: "This is your captain speaking: headset mic, cabin drone underneath.",
        controls: &[
            ctl("tone", "Tone", "Hz", 2000.0, 5000.0, 3600.0, 50.0, &[Target::Block(1, Freq)]),
            bed_ctl("Engine", -22.0),
        ],
        bed: Some(BedKind::Engine),
        build: |r| {
            vec![hp(r, 320.0), lp(r, 3600.0), Block::Drive(Drive::new(25.0, 100.0)), filt(r, FilterKind::Peak, 2000.0, 1.0, 3.0)]
        },
    },
    VoiceDef {
        id: "broadcast",
        name: "Old Broadcast",
        category: "Radio",
        description: "A newsreel from a dusty record: warm, narrow and crackling.",
        controls: &[
            ctl("tone", "Tone", "Hz", 1800.0, 4500.0, 3000.0, 50.0, &[Target::Block(1, Freq)]),
            bed_ctl("Crackle", -24.0),
        ],
        bed: Some(BedKind::Crackle),
        build: |r| {
            vec![hp(r, 280.0), lp(r, 3000.0), Block::Drive(Drive::new(22.0, 100.0)), filt(r, FilterKind::Peak, 1200.0, 0.9, 4.0)]
        },
    },
    // ---------------------------------------------------- places
    VoiceDef {
        id: "cave",
        name: "Cave",
        category: "Places",
        description: "Deep underground. Your words bounce off wet stone while water drips somewhere far off.",
        controls: &[
            ctl("echo", "Echo", "ms", 60.0, 400.0, 170.0, 5.0, &[Target::Block(0, TimeMs)]),
            ctl("size", "Size", "%", 40.0, 100.0, 85.0, 1.0, &[Target::Block(1, Size)]),
            bed_ctl("Drips", -26.0),
        ],
        bed: Some(BedKind::Drips),
        build: |r| vec![Block::Echo(Echo::new(r, 170.0, 35.0, 28.0)), Block::Reverb(Reverb::new(r, 85.0, 50.0, 32.0))],
    },
    VoiceDef {
        id: "cathedral",
        name: "Cathedral",
        category: "Places",
        description: "Stone, height and a tail that hangs in the air. Speak slowly.",
        controls: &[
            ctl("size", "Size", "%", 60.0, 100.0, 98.0, 1.0, &[Target::Block(1, Size)]),
            ctl("mix", "Mix", "%", 10.0, 80.0, 48.0, 1.0, &[Target::Block(1, Mix)]),
        ],
        bed: None,
        build: |r| vec![hp(r, 90.0), Block::Reverb(Reverb::new(r, 98.0, 15.0, 48.0))],
    },
    VoiceDef {
        id: "bathroom",
        name: "Bathroom",
        category: "Places",
        description: "Small, tiled and flattering. Every shower singer's favorite room.",
        controls: &[
            ctl("size", "Size", "%", 0.0, 70.0, 30.0, 1.0, &[Target::Block(0, Size)]),
            ctl("mix", "Mix", "%", 10.0, 70.0, 32.0, 1.0, &[Target::Block(0, Mix)]),
        ],
        bed: None,
        build: |r| vec![Block::Reverb(Reverb::new(r, 30.0, 5.0, 32.0)), filt(r, FilterKind::Peak, 1600.0, 1.2, 3.0)],
    },
    VoiceDef {
        id: "arena",
        name: "Arena",
        category: "Places",
        description: "Ladies and gentlemen: a big voice in a bigger stadium, slapping back off the stands.",
        controls: &[
            ctl("slap", "Slap", "ms", 120.0, 500.0, 280.0, 5.0, &[Target::Block(2, TimeMs)]),
            ctl("hall", "Hall", "%", 0.0, 60.0, 26.0, 1.0, &[Target::Block(3, Mix)]),
        ],
        bed: None,
        build: |r| {
            vec![
                filt(r, FilterKind::LowShelf, 180.0, 0.7, 3.0),
                Block::Drive(Drive::new(15.0, 100.0)),
                Block::Echo(Echo::new(r, 280.0, 28.0, 24.0)),
                Block::Reverb(Reverb::new(r, 92.0, 35.0, 26.0)),
            ]
        },
    },
    VoiceDef {
        id: "underwater",
        name: "Underwater",
        category: "Places",
        description: "Talking from the bottom of the pool: muffled, wavering, bubbles rising past.",
        controls: &[
            ctl("clarity", "Clarity", "Hz", 300.0, 1500.0, 650.0, 10.0, &[Target::Block(0, Freq)]),
            ctl("waves", "Waves", "Hz", 0.2, 4.0, 1.4, 0.05, &[Target::Block(1, Rate)]),
            bed_ctl("Bubbles", -20.0),
        ],
        bed: Some(BedKind::Bubbles),
        build: |r| {
            vec![
                filt(r, FilterKind::LowPass, 650.0, 1.8, 0.0),
                Block::Chorus(Chorus::new(r, 14.0, 70.0, 1.4, 20.0, 70.0)),
                Block::Tremolo(Tremolo::new(r, 5.0, 25.0)),
            ]
        },
    },
    // ---------------------------------------------------- creatures
    VoiceDef {
        id: "demon",
        name: "Demon",
        category: "Creatures",
        description: "Low, distorted and doubled by something underneath. The floor rumbles when it talks.",
        controls: &[
            ctl("pitch", "Pitch", "st", -12.0, -4.0, -8.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("growl", "Growl", "%", 0.0, 100.0, 40.0, 1.0, &[Target::Block(1, Drive)]),
            bed_ctl("Rumble", -22.0),
        ],
        bed: Some(BedKind::Rumble),
        build: |r| {
            vec![
                pitch(r, -8.0, 30.0),
                Block::Drive(Drive::new(40.0, 100.0)),
                Block::Ring(RingMod::new(r, 28.0, 22.0)),
                filt(r, FilterKind::LowShelf, 140.0, 0.7, 5.0),
                Block::Reverb(Reverb::new(r, 80.0, 60.0, 18.0)),
            ]
        },
    },
    VoiceDef {
        id: "ghost",
        name: "Ghost",
        category: "Creatures",
        description: "Thin, wavering and far away, carried in on a cold draft.",
        controls: &[
            ctl("haunt", "Haunt", "%", 20.0, 90.0, 55.0, 1.0, &[Target::Block(4, Mix)]),
            ctl("waver", "Waver", "Hz", 0.5, 8.0, 3.5, 0.1, &[Target::Block(3, Rate)]),
            bed_ctl("Wind", -26.0),
        ],
        bed: Some(BedKind::Wind),
        build: |r| {
            vec![
                hp(r, 280.0),
                pitch(r, 2.0, 28.0),
                Block::Chorus(Chorus::new(r, 18.0, 50.0, 0.35, 30.0, 60.0)),
                Block::Tremolo(Tremolo::new(r, 3.5, 35.0)),
                Block::Reverb(Reverb::new(r, 95.0, 30.0, 55.0)),
            ]
        },
    },
    VoiceDef {
        id: "monster",
        name: "Monster",
        category: "Creatures",
        description: "Big, hairy and gravelly. Lives under the bed, has strong opinions about snacks.",
        controls: &[
            ctl("pitch", "Pitch", "st", -12.0, -2.0, -6.0, 0.5, &[Target::Block(0, Semitones)]),
            ctl("growl", "Growl", "%", 0.0, 100.0, 60.0, 1.0, &[Target::Block(1, Drive)]),
        ],
        bed: None,
        build: |r| {
            vec![pitch(r, -6.0, 30.0), Block::Drive(Drive::new(60.0, 100.0)), lp(r, 3200.0), filt(r, FilterKind::LowShelf, 160.0, 0.7, 6.0)]
        },
    },
    // ---------------------------------------------------- fun
    VoiceDef {
        id: "echo",
        name: "Echo",
        category: "Fun",
        description: "Hello, hello, hello. A clean echo that repeats as long as you like.",
        controls: &[
            ctl("time", "Time", "ms", 80.0, 800.0, 320.0, 10.0, &[Target::Block(0, TimeMs)]),
            ctl("repeats", "Repeats", "%", 0.0, 85.0, 45.0, 1.0, &[Target::Block(0, Feedback)]),
            ctl("mix", "Mix", "%", 0.0, 100.0, 50.0, 1.0, &[Target::Block(0, Mix)]),
        ],
        bed: None,
        build: |r| vec![Block::Echo(Echo::new(r, 320.0, 45.0, 50.0))],
    },
    VoiceDef {
        id: "twins",
        name: "Twins",
        category: "Fun",
        description: "Two of you, slightly out of sync, saying everything together.",
        controls: &[
            ctl("spread", "Spread", "%", 0.0, 100.0, 30.0, 1.0, &[Target::Block(0, Depth), Target::Block(1, Depth)]),
            ctl("mix", "Mix", "%", 0.0, 100.0, 75.0, 1.0, &[Target::Block(0, Mix), Target::Block(1, Mix)]),
        ],
        bed: None,
        build: |r| vec![Block::Chorus(Chorus::new(r, 22.0, 30.0, 0.5, 0.0, 75.0)), Block::Chorus(Chorus::new(r, 11.0, 30.0, 0.83, 0.0, 75.0))],
    },
    VoiceDef {
        id: "helium",
        name: "Helium",
        category: "Fun",
        description: "One breath from a party balloon: higher, brighter and a little ridiculous.",
        controls: &[ctl("pitch", "Pitch", "st", 2.0, 9.0, 5.0, 0.5, &[Target::Block(0, Semitones)])],
        bed: None,
        build: |r| vec![pitch(r, 5.0, 22.0), filt(r, FilterKind::Peak, 2600.0, 0.8, 5.0), hp(r, 220.0)],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_well_formed() {
        assert_eq!(VOICES.len(), 25);
        assert_eq!(VOICES[0].id, "clean", "clean must be first: the changer falls back to it");
        let mut ids: Vec<&str> = VOICES.iter().map(|v| v.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), VOICES.len(), "duplicate ids");
        for v in VOICES {
            assert!(v.controls.len() <= MAX_CONTROLS, "{}", v.id);
            assert!(v.description.len() > 30 && v.description.ends_with('.'), "{}", v.id);
            let blocks = (v.build)(48_000);
            let has_bed_ctl = v.controls.iter().any(|c| c.targets.iter().any(|t| matches!(t, Target::Bed)));
            assert_eq!(has_bed_ctl, v.bed.is_some(), "{}: bed control without a bed or the reverse", v.id);
            for c in v.controls {
                assert!(c.min < c.max && (c.min..=c.max).contains(&c.default), "{}.{}", v.id, c.id);
                for t in c.targets {
                    if let Target::Block(i, _) = t {
                        assert!(*i < blocks.len(), "{}.{} points past the rack", v.id, c.id);
                    }
                }
            }
        }
    }

    #[test]
    fn find_by_id() {
        assert_eq!(find("clean"), Some(0));
        assert!(find("robot").is_some());
        assert_eq!(find("nope"), None);
    }
}
