// Sonic Mask M0 window: pick devices, start the engine, watch the latency.
// All audio runs in Rust; this page only sends settings and reads stats.

const TARGET_MS = 30;
const SCALE_MS = 60;
const STORE = "sonic-mask:m0";

const invoke =
  window.__TAURI__?.core?.invoke ??
  (async (cmd) => {
    // Plain-browser preview (node tools/serve.mjs): fake devices and stats.
    if (cmd === "devices")
      return {
        inputs: [{ id: "mic", name: "Microphone (demo)", is_default: true }],
        outputs: [
          { id: "spk", name: "Headphones (demo)", is_default: true },
          { id: "cable", name: "CABLE Input (VB-Audio Virtual Cable)", is_default: false },
        ],
        cable: "cable",
      };
    if (cmd === "engine_stats")
      return {
        running: true, inputPeak: Math.random() * 0.4, outputPeak: Math.random() * 0.4,
        latencyMs: 24 + Math.random(), latencyPeakMs: 27, load: 0.001, dropouts: 0, trims: 0,
        micMs: 6.1, ringMs: 12.8, cableMs: 5.6, info: "demo", error: null,
      };
    return null;
  });

const $ = (id) => document.getElementById(id);
const saved = JSON.parse(localStorage.getItem(STORE) || "{}");
const save = (patch) => localStorage.setItem(STORE, JSON.stringify(Object.assign(saved, patch)));

let running = false;
let poll = 0;

function option(value, label) {
  const o = document.createElement("option");
  o.value = value;
  o.textContent = label;
  return o;
}

function fill(select, list, { first, pick }) {
  select.replaceChildren();
  if (first) select.append(option(first[0], first[1]));
  for (const d of list) select.append(option(d.id, d.is_default ? `${d.name} (default)` : d.name));
  if (pick && [...select.options].some((o) => o.value === pick)) select.value = pick;
}

async function loadDevices() {
  try {
    const d = await invoke("devices");
    fill($("input"), d.inputs, { first: ["", "Windows default mic"], pick: saved.input });
    // Don't offer the cable's own recording side as a mic: that would loop.
    for (const o of $("input").options) if (/CABLE Output/i.test(o.textContent)) o.disabled = true;
    fill($("output"), d.outputs, { pick: saved.output || d.cable });
    fill($("monitor"), d.outputs.filter((o) => o.id !== d.cable), { first: ["", "Off"], pick: saved.monitor });
    $("cable-hint").textContent = d.cable
      ? ""
      : "VB-CABLE isn't installed. Get it free from vb-audio.com/Cable, restart, then Refresh devices.";
    $("go").disabled = !d.outputs.length;
  } catch (e) {
    toast(String(e));
  }
}

function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), 6000);
}

function setRunning(on) {
  running = on;
  $("go").textContent = on ? "Stop" : "Start";
  $("go").classList.toggle("on", on);
  $("air").dataset.on = String(on);
  $("air").textContent = on ? "On air" : "Off";
  for (const id of ["input", "output", "monitor", "safety", "refresh"]) $(id).disabled = on;
  clearInterval(poll);
  if (on) poll = setInterval(tick, 100);
  else resetReadout();
}

async function start() {
  const monitor = $("monitor").value || null;
  try {
    await invoke("engine_start", {
      input: $("input").value || null,
      output: $("output").value || null,
      monitor,
      safetyMs: Number($("safety").value),
    });
    await invoke("set_hear_myself", { on: $("hear").checked && !!monitor });
    setRunning(true);
  } catch (e) {
    toast(String(e));
  }
}

async function stop() {
  await invoke("engine_stop");
  setRunning(false);
}

const ms = (v) => (v > 0 ? `${v.toFixed(1)} ms` : "--");

function resetReadout() {
  $("lat").textContent = "--";
  $("verdict").textContent = "";
  $("verdict").className = "verdict";
  $("lat-bar").style.width = "0";
  for (const id of ["b-mic", "b-ring", "b-cable", "b-peak", "b-drop", "b-cpu"]) $(id).textContent = "--";
  $("m-in").style.width = "0";
  $("m-out").style.width = "0";
}

// Meters fall back slowly so short peaks stay visible.
const meters = { in: 0, out: 0 };
function meter(el, key, peak) {
  const db = peak > 0 ? 20 * Math.log10(peak) : -60;
  const level = Math.max(0, Math.min(1, (db + 60) / 60));
  meters[key] = Math.max(level, meters[key] - 0.04);
  el.style.width = `${(meters[key] * 100).toFixed(1)}%`;
  el.classList.toggle("hot", peak > 0.89);
}

async function tick() {
  const s = await invoke("engine_stats");
  if (!s) return;
  if (s.error || !s.running) {
    setRunning(false);
    if (s.error) toast(s.error);
    return;
  }
  meter($("m-in"), "in", s.inputPeak);
  meter($("m-out"), "out", s.outputPeak);
  const lat = s.latencyMs;
  $("lat").textContent = lat > 0 ? lat.toFixed(1) : "--";
  $("lat-bar").style.width = `${Math.min(100, (lat / SCALE_MS) * 100)}%`;
  const ok = lat > 0 && lat <= TARGET_MS;
  $("verdict").textContent = lat > 0 ? (ok ? "Under target" : "Over target") : "";
  $("verdict").className = `verdict ${lat > 0 ? (ok ? "ok" : "over") : ""}`;
  $("b-mic").textContent = ms(s.micMs);
  $("b-ring").textContent = ms(s.ringMs);
  $("b-cable").textContent = ms(s.cableMs);
  $("b-peak").textContent = ms(s.latencyPeakMs);
  $("b-drop").textContent = String(s.dropouts);
  $("b-cpu").textContent = `${(s.load * 100).toFixed(1)}%`;
  if ($("info").textContent !== s.info) $("info").textContent = s.info;
}

// ---------- wiring ----------

$("go").addEventListener("click", () => (running ? stop() : start()));
$("refresh").addEventListener("click", loadDevices);
for (const id of ["input", "output", "monitor", "safety"]) {
  $(id).addEventListener("change", () => save({ [id]: $(id).value }));
}

for (const pad of document.querySelectorAll(".pad")) {
  pad.addEventListener("click", async () => {
    for (const p of document.querySelectorAll(".pad")) p.setAttribute("aria-checked", String(p === pad));
    save({ voice: pad.dataset.voice });
    await invoke("set_voice", { voice: pad.dataset.voice });
  });
}

$("gain").addEventListener("input", async () => {
  const db = Number($("gain").value);
  $("gain-out").textContent = `${db > 0 ? "+" : ""}${db} dB`;
  save({ gain: db });
  await invoke("set_gain", { db });
});

$("mute").addEventListener("change", () => invoke("set_muted", { on: $("mute").checked }));
$("hear").addEventListener("change", () => {
  save({ hear: $("hear").checked });
  if (!$("monitor").value && $("hear").checked) toast("Pick headphones under Hear myself on, then start again.");
  invoke("set_hear_myself", { on: $("hear").checked });
});

// Restore the last session's choices.
if (saved.safety) $("safety").value = saved.safety;
if (typeof saved.gain === "number") {
  $("gain").value = saved.gain;
  $("gain").dispatchEvent(new Event("input"));
}
if (saved.hear) $("hear").checked = true;
if (saved.voice) document.querySelector(`.pad[data-voice="${saved.voice}"]`)?.click();

resetReadout();
loadDevices();
