<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="Sonic Mask logo"></p>

<h1 align="center">Sonic Mask</h1>

<p align="center"><b>The free, open-source voice changer for Discord, games and streaming.</b><br>A Shalby Industries project, built in Rust like <a href="https://github.com/Shalby-Industries/sonic-dominion">Sonic Dominion</a>.</p>

> **Status: M1, the Voicebox.** 25 voices, background effects, global hotkeys and a tray icon.
> Voicelab and the soundboard come later. See [the roadmap](#roadmap).

## How it works

Sonic Mask takes your mic, changes the voice, and plays the result into a virtual cable. In Discord
(or OBS, a game, Zoom) you pick the cable as your microphone.

```
mic ──► Sonic Mask engine (Rust, own thread) ──► CABLE Input ══ VB-CABLE ══► CABLE Output ──► Discord
                                    └──────────► your headphones ("Hear myself", optional)
```

All audio runs in a native Rust thread at "Pro Audio" priority. The window only sends settings
and reads stats, so the UI can never cause a glitch.

## Try it

You need Windows 10 or 11, [VB-CABLE](https://vb-audio.com/Cable/) (free), [Rust](https://rustup.rs)
and [Node.js](https://nodejs.org).

```powershell
npm install
npm run dev
```

Sonic Mask starts listening as soon as it opens. In Discord set **Input Device** to
**CABLE Output**, then pick a voice. Your mic and headphones are under **Settings**.

## The Voicebox

Every voice is an original Sonic Mask design with its own picture and a few controls.

| Family | Voices |
| --- | --- |
| Basics | Clean |
| Pitch | Deep, Giant, Chipmunk |
| Machines | Robot, Cyborg, Alien, 8-Bit |
| Radio | Radio, Telephone, Walkie-Talkie, Megaphone, Pilot, Old Broadcast |
| Places | Cave, Cathedral, Bathroom, Arena, Underwater |
| Creatures | Demon, Ghost, Monster |
| Fun | Echo, Twins, Helium |

- **Voice changer** is the master switch: off means your own voice, whatever voice is picked.
- **Background** plays the ambience of voices that have one (radio static, cockpit drone, cave
  drips, bubbles, wind, rumble, record crackle). All generated live; the app ships no sound files.
- **Hotkeys** work while you're in a game: one per voice (press it again to go back to Clean),
  plus Voice changer, Background, Mute and Hear myself. Set them in the voice panel and Settings.
- **Tray**: closing the window keeps Sonic Mask running; the tray menu has Voice changer and
  Background. Settings can start it with Windows.

Voices are racks of effect blocks in `crates/engine/src/fx.rs` (pitch shift, filters, reverb, echo,
chorus/flanger, drive, bit-crush, ring mod, tremolo) described as data in
`crates/engine/src/voices.rs`. Switching voices crossfades for 15 ms so it never clicks.

Pitch voices add 8–14 ms on top of the stream (the shifter needs a short window of audio); the
app shows that per voice. Every voice uses under 4% of one core.

## Command-line test

Prints a PASS/FAIL against the 30 ms target, for any voice:

```powershell
npm run m0 -- --list
npm run m0 -- --seconds 20
npm run m0 -- --in "USB" --monitor "Headphones" --voice robot --background --safety 1
```

## Latency

"Added latency" is measured with Windows' own audio clocks. It runs from the moment the mic
captured a sample until the cable plays it, so it includes Windows and the VB-CABLE driver. Discord's
own buffering comes on top and is the same for every voice changer.

How the engine keeps it low:

- The cable output opens in Windows' **low-latency shared mode** at the driver's smallest period
  (2.67 ms on VB-CABLE) instead of the default 10 ms. On the M0 test machine that cut the delay
  after our buffer from about 22 ms to 5–13 ms.
- Mic packets go into a small ring per output. The cable pulls 2.67 ms slices from it on its own
  clock, with a 1–8 ms **reserve** (default 2 ms) against late mic packets.
- When the mic and cable clocks drift apart, extra delay is trimmed and a dry ring is refilled,
  so delay never builds up over a long session.

M0 result on the first test machine (Realtek mic, which only allows 10 ms periods):
**24–33 ms**, 0 dropouts after the first second, under 0.5% CPU. The breakdown is about 6 ms mic
packet age, 13 ms in our buffer and 5–13 ms on the cable side.

## Project layout

| Path | What |
| --- | --- |
| `crates/engine` | The voice engine: WASAPI streams, ring buffers, effects, voices, latency stats. No UI. |
| `crates/engine/examples/passthrough.rs` | The command-line test |
| `src-tauri` | The Tauri 2 app shell |
| `src` | The window (vanilla JS, no build step); voice pictures are SVG in `src/js/art.js` |

```powershell
cargo test --workspace
```

To work on the window in a plain browser, write the voice catalog once and serve `src`:

```powershell
cargo test -p sonic-mask -- --ignored dump_catalog
npm run ui
```

## Roadmap

| Milestone | Goal |
| --- | --- |
| M0 | Mic to VB-CABLE under 30 ms, measured |
| M1 | Voicebox: 25 voices with background effects, hotkeys, tray (done) |
| M2 | Voicelab chain editor, formant-preserving pitch, soundboard in the same mic |
| M3 | Control API and Stream Deck, AI voices (optional), macOS |

## Clean-room

Sonic Mask is written from scratch. We studied what other voice changers do from their websites,
docs and reviews, never from their code. No decompiled, disassembled or copied code, presets,
sounds or branding are in this repository, and contributions must follow the same rule.

## License

[MIT](LICENSE). Fonts are under the SIL Open Font License (see `src/fonts`).
