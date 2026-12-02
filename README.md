<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt="Sonic Mask logo"></p>

<h1 align="center">Sonic Mask</h1>

<p align="center"><b>The free, open-source voice changer for Discord, games and streaming.</b><br>A Shalby Industries project, built in Rust like <a href="https://github.com/Shalby-Industries/sonic-dominion">Sonic Dominion</a>.</p>

> **Status: M0, the latency test bench.** It routes your mic into VB-CABLE with one test voice
> and measures the delay it adds. Real voices come in M1. See [the plan](#roadmap).

## How it works

Sonic Mask takes your mic, changes the voice, and plays the result into a virtual cable. In Discord
(or OBS, a game, Zoom) you pick the cable as your microphone.

```
mic ──► Sonic Mask engine (Rust, own thread) ──► CABLE Input ══ VB-CABLE ══► CABLE Output ──► Discord
                                    └──────────► your headphones ("Hear myself", optional)
```

All audio runs in a native Rust thread at "Pro Audio" priority. The window only sends settings
and reads stats, so the UI can never cause a glitch.

## Try M0

You need Windows 10 or 11, [VB-CABLE](https://vb-audio.com/Cable/) (free), [Rust](https://rustup.rs)
and [Node.js](https://nodejs.org).

```powershell
npm install
npm run dev
```

Pick your mic, leave **Send to** on CABLE Input, press **Start**. In Discord set **Input Device**
to **CABLE Output**. Try **Robot** to hear that the effect path is live.

Or run the measurement from the command line, which prints a PASS/FAIL against the 30 ms target:

```powershell
npm run m0 -- --list
npm run m0 -- --seconds 20
npm run m0 -- --in "USB" --monitor "Headphones" --robot --safety 1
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
| `crates/engine` | The voice engine: WASAPI streams, ring buffers, effects, latency stats. No UI. |
| `crates/engine/examples/passthrough.rs` | The M0 command-line test |
| `src-tauri` | The Tauri 2 app shell |
| `src` | The window (vanilla JS, no build step) |

```powershell
cargo test --workspace
```

## Roadmap

| Milestone | Goal |
| --- | --- |
| M0 | Mic to VB-CABLE under 30 ms, measured |
| M1 | Voicebox: 20–30 voices (pitch, formant, robot, radio, cave), hotkeys, tray |
| M2 | Voicelab chain editor, soundboard in the same mic, background effects |
| M3 | Control API and Stream Deck, AI voices (optional), macOS |

## Clean-room

Sonic Mask is written from scratch. We studied what other voice changers do from their websites,
docs and reviews, never from their code. No decompiled, disassembled or copied code, presets,
sounds or branding are in this repository, and contributions must follow the same rule.

## License

[MIT](LICENSE). Fonts are under the SIL Open Font License (see `src/fonts`).
