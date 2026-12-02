//! M0 check from the command line: mic -> (voice) -> VB-CABLE, printing latency each second.
//!
//!   cargo run -p sonic-mask-engine --release --example passthrough -- --list
//!   cargo run -p sonic-mask-engine --release --example passthrough -- --seconds 20
//!   cargo run -p sonic-mask-engine --release --example passthrough -- --in "USB" --monitor "Headphones" --voice robot
//!
//! Device options match an exact id or part of the name. Exits non-zero if the average
//! latency is over 30 ms or there were dropouts after the first second.

use sonic_mask_engine::{find, list_devices, voices, Config, Controls, Engine};
use std::sync::Arc;
use std::time::Duration;

const TARGET_MS: f64 = 30.0;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let devices = match list_devices() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if args.iter().any(|a| a == "--list") {
        println!("Inputs:");
        for d in &devices.inputs {
            println!("  {} {}", if d.is_default { "*" } else { " " }, d.name);
        }
        println!("Outputs:");
        for d in &devices.outputs {
            println!("  {} {}", if d.is_default { "*" } else { " " }, d.name);
        }
        return;
    }

    let pick = |list, name: &str| -> Option<String> {
        arg(&args, name).map(|q| match find(list, &q) {
            Some(d) => d.id.clone(),
            None => {
                eprintln!("No device matches {q:?}. Try --list.");
                std::process::exit(2);
            }
        })
    };
    let config = Config {
        input: pick(&devices.inputs, "--in"),
        output: pick(&devices.outputs, "--out"),
        monitor: pick(&devices.outputs, "--monitor"),
        safety_ms: arg(&args, "--safety").and_then(|v| v.parse().ok()).unwrap_or(2),
    };
    let seconds: u64 = arg(&args, "--seconds").and_then(|v| v.parse().ok()).unwrap_or(10);

    let controls = Arc::new(Controls::default());
    if let Some(id) = arg(&args, "--voice") {
        match voices::find(&id) {
            Some(i) => controls.set_voice(i),
            None => {
                let ids: Vec<&str> = voices::VOICES.iter().map(|v| v.id).collect();
                eprintln!("No voice {id:?}. Voices: {}", ids.join(", "));
                std::process::exit(2);
            }
        }
    }
    controls.set_hear_myself(config.monitor.is_some());
    controls.set_background(args.iter().any(|a| a == "--background"));

    let name = |list: &[sonic_mask_engine::DeviceInfo], id: &Option<String>, fallback: &str| {
        id.as_ref().and_then(|id| list.iter().find(|d| &d.id == id)).map(|d| d.name.clone()).unwrap_or_else(|| fallback.into())
    };
    println!("Mic:     {}", name(&devices.inputs, &config.input, &format!("{} (default)", devices.inputs.iter().find(|d| d.is_default).map(|d| d.name.as_str()).unwrap_or("none"))));
    println!("Cable:   {}", name(&devices.outputs, &config.output, devices.cable().map(|d| d.name.as_str()).unwrap_or("not found")));
    println!("Monitor: {}", name(&devices.outputs, &config.monitor, "off"));

    let engine = match Engine::start(config, controls) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let first = engine.stats();
    println!("Periods: mic {:.1} ms, cable {:.1} ms", first.capture_period_ms, first.render_period_ms);
    println!("{}\n", first.info);
    println!("  sec  latency  peak   mic age  queue (ours)  load   in     out    dropouts trims");

    let mut dropouts_after_warmup = 0;
    let mut warm_dropouts = 0;
    let mut last = first;
    for sec in 1..=seconds {
        std::thread::sleep(Duration::from_secs(1));
        last = engine.stats();
        if let Some(e) = &last.error {
            eprintln!("{e}");
            std::process::exit(1);
        }
        if sec == 1 {
            warm_dropouts = last.dropouts;
        } else {
            dropouts_after_warmup = last.dropouts - warm_dropouts;
        }
        println!(
            "  {sec:>3}  {:>5.1} ms {:>5.1}    {:>5.1}   {:>5.1} ({:>4.1})  {:>4.1}%  {:>5.3}  {:>5.3}  {:>5}    {:>4}",
            last.latency_ms,
            last.latency_peak_ms,
            last.capture_age_ms,
            last.queue_ms,
            last.fill_ms,
            last.load * 100.0,
            last.input_peak,
            last.output_peak,
            last.dropouts,
            last.trims
        );
    }
    engine.stop();

    let pass = last.latency_ms > 0.0 && last.latency_ms <= TARGET_MS && dropouts_after_warmup == 0;
    println!(
        "\n{}: average {:.1} ms (target {TARGET_MS} ms) + {:.1} ms voice, {} dropouts after warm-up, {:.1}% CPU on the audio thread",
        if pass { "PASS" } else { "FAIL" },
        last.latency_ms,
        last.voice_ms,
        dropouts_after_warmup,
        last.load * 100.0
    );
    if !pass {
        std::process::exit(1);
    }
}
