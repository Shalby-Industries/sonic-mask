// Sonic Mask window. All audio runs in Rust; this page shows the voices, sends settings
// and reads stats. Switches can also move from the tray and global hotkeys; Rust tells
// us through the `state` event.

import { FAMILY, voiceArt } from "./art.js";

const STORE = "sonic-mask:v1";
const TAURI = window.__TAURI__;

// ---------- bridge (with a plain-browser preview for `npm run ui`) ----------

const demo = { voice: "clean", changer: true, background: false, muted: false, hearMyself: false };
const invoke =
  TAURI?.core?.invoke ??
  (async (cmd, args) => {
    if (cmd === "voices") return (await fetch("js/demo-voices.json")).json();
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
        running: true, inputPeak: Math.random() * 0.5, outputPeak: Math.random() * 0.4, latencyMs: 25 + Math.random(),
        latencyPeakMs: 28, voiceMs: 0, load: 0.004, dropouts: 0, trims: 0, micMs: 6.1, ringMs: 12.8, cableMs: 5.6,
        info: "Browser preview: no audio.", error: null,
      };
    if (cmd === "get_state") return { ...demo };
    if (cmd === "set_voice") demo.voice = args.voice;
    if (cmd === "set_switch") demo[args.name] = args.on;
    if (cmd === "set_hotkeys") return { failed: [] };
    return null;
  });
const listen = TAURI?.event?.listen ?? (async () => {});

// ---------- saved settings ----------

const saved = Object.assign(
  { favorites: [], hotkeys: {}, params: {}, gain: 0, safety: "2", closeToTray: true },
  JSON.parse(localStorage.getItem(STORE) || "{}"),
);
const persist = () => localStorage.setItem(STORE, JSON.stringify(saved));

// ---------- state ----------

const $ = (id) => document.getElementById(id);
let catalog = [];
const byId = new Map();
let sw = { voice: "clean", changer: true, background: false, muted: false, hearMyself: false };
let selected = "clean";
let filter = "All";
let query = "";
let running = false;

const GLOBAL_KEYS = [
  ["changer", "Voice changer on/off"],
  ["background", "Background on/off"],
  ["mute", "Mute mic"],
  ["hear", "Hear myself on/off"],
];

// ---------- formatting ----------

function fmt(c, v) {
  if (c.background && v <= c.min) return "Off";
  switch (c.unit) {
    case "st": return `${v > 0 ? "+" : ""}${v} st`;
    case "%": return `${Math.round(v)}%`;
    case "Hz": return v >= 1000 ? `${(v / 1000).toFixed(1)} kHz` : `${v < 10 ? v.toFixed(2) : Math.round(v)} Hz`;
    case "x": return `${v}×`;
    case "bit": return `${v}-bit`;
    default: return `${v} ${c.unit}`;
  }
}

/** "Ctrl+Shift+BracketLeft" -> "Ctrl + Shift + [" */
function prettyKey(acc) {
  const names = { BracketLeft: "[", BracketRight: "]", Minus: "-", Equal: "=", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/", Backslash: "\\", Backquote: "`" };
  return acc
    .split("+")
    .map((k) => names[k] ?? k.replace(/^Numpad/, "Num "))
    .join(" + ");
}

const param = (voiceId, c) => saved.params[voiceId]?.[c.id] ?? c.default;

// ---------- crate ----------

function categories() {
  const seen = [];
  for (const v of catalog) if (!seen.includes(v.category)) seen.push(v.category);
  return seen;
}

function renderFilters() {
  const make = (name, count, tint) => {
    const b = document.createElement("button");
    b.className = "chip";
    b.type = "button";
    b.setAttribute("role", "tab");
    b.dataset.filter = name;
    b.setAttribute("aria-selected", String(filter === name));
    if (tint) {
      const dot = document.createElement("i");
      dot.style.setProperty("--tint", tint);
      b.append(dot);
    }
    b.append(name);
    const n = document.createElement("span");
    n.className = "count";
    n.textContent = count;
    b.append(n);
    b.addEventListener("click", () => {
      filter = name;
      renderFilters();
      renderGrid();
    });
    return b;
  };
  const chips = [make("All", catalog.length), make("Favorites", saved.favorites.length)];
  for (const c of categories()) chips.push(make(c, catalog.filter((v) => v.category === c).length, FAMILY[c]));
  $("filters").replaceChildren(...chips);
}

function visible() {
  const q = query.trim().toLowerCase();
  return catalog.filter((v) => {
    if (filter === "Favorites" && !saved.favorites.includes(v.id)) return false;
    if (filter !== "All" && filter !== "Favorites" && v.category !== filter) return false;
    if (!q) return true;
    return `${v.name} ${v.category} ${v.description} ${v.background ?? ""}`.toLowerCase().includes(q);
  });
}

function card(v) {
  const el = document.createElement("div");
  el.className = "card";
  el.setAttribute("role", "listitem");
  el.dataset.id = v.id;

  const pick = document.createElement("button");
  pick.className = "card-pick";
  pick.type = "button";
  pick.innerHTML = `<span class="card-art">${voiceArt(v)}</span>
    <span class="card-name"></span><span class="card-desc"></span>`;
  pick.querySelector(".card-name").append(v.name, Object.assign(document.createElement("span"), { className: "on-air", textContent: "On" }));
  pick.querySelector(".card-desc").textContent = v.description;
  pick.addEventListener("click", () => useVoice(v.id));

  const tags = document.createElement("span");
  tags.className = "card-tags";
  const key = saved.hotkeys[`voice:${v.id}`];
  if (key) tags.append(Object.assign(document.createElement("span"), { className: "tag", textContent: prettyKey(key) }));

  const fav = document.createElement("button");
  fav.className = "icon-btn fav card-fav";
  fav.type = "button";
  fav.innerHTML = `<svg><use href="#i-star" /></svg>`;
  fav.addEventListener("click", () => toggleFavorite(v.id));

  el.append(pick, tags, fav);
  return el;
}

function renderGrid() {
  const list = visible();
  $("grid").replaceChildren(...list.map(card));
  const empty = $("empty");
  empty.hidden = list.length > 0;
  if (!list.length)
    empty.textContent =
      filter === "Favorites" && !query ? "No favorites yet. Star a voice to keep it here." : `No voice matches “${query.trim()}”.`;
  markCards();
}

function markCards() {
  for (const el of $("grid").children) {
    const id = el.dataset.id;
    const v = byId.get(id);
    el.dataset.active = String(id === sw.voice);
    el.dataset.selected = String(id === selected);
    const fav = el.querySelector(".card-fav");
    const on = saved.favorites.includes(id);
    fav.setAttribute("aria-pressed", String(on));
    fav.setAttribute("aria-label", `${on ? "Remove" : "Add"} ${v.name} ${on ? "from" : "to"} favorites`);
    el.querySelector(".card-pick").setAttribute("aria-pressed", String(id === sw.voice));
  }
}

function revealActive() {
  $("grid").querySelector(`[data-id="${sw.voice}"]`)?.scrollIntoView({ block: "nearest" });
}

function toggleFavorite(id) {
  const i = saved.favorites.indexOf(id);
  if (i >= 0) saved.favorites.splice(i, 1);
  else saved.favorites.push(id);
  persist();
  renderFilters();
  if (filter === "Favorites") renderGrid();
  else markCards();
  if (id === selected) renderInspectorHead();
}

// ---------- inspector ----------

function renderInspectorHead() {
  const v = byId.get(selected);
  const on = saved.favorites.includes(v.id);
  $("ins-fav").setAttribute("aria-pressed", String(on));
  $("ins-fav").setAttribute("aria-label", on ? "Remove from favorites" : "Add to favorites");
  const key = saved.hotkeys[`voice:${v.id}`];
  $("ins-key").dataset.set = String(!!key);
  $("ins-key").querySelector("span").textContent = key ? prettyKey(key) : "Set hotkey";
}

function renderInspector() {
  const v = byId.get(selected);
  if (!v) return;
  $("ins-art").innerHTML = voiceArt(v);
  const fam = $("ins-family");
  const dot = document.createElement("i");
  dot.style.setProperty("--tint", FAMILY[v.category]);
  fam.replaceChildren(dot, v.category);
  $("ins-name").textContent = v.name;
  $("ins-desc").textContent = v.description;
  $("ins-delay").textContent =
    v.latencyMs >= 1 ? `Pitch shifting adds about ${Math.round(v.latencyMs)} ms on top of the stream.` : "Adds no delay.";
  renderInspectorHead();

  const rows = v.controls.map((c) => {
    const row = document.createElement("label");
    row.className = "ctl";
    const head = document.createElement("span");
    head.className = "ctl-head";
    const name = document.createElement("span");
    name.textContent = c.label;
    const out = document.createElement("output");
    head.append(name, out);
    const input = document.createElement("input");
    input.type = "range";
    Object.assign(input, { min: c.min, max: c.max, step: c.step, value: param(v.id, c) });
    const note = document.createElement("p");
    note.className = "ctl-note";
    note.textContent = `${v.background} plays when Background is on.`;
    note.hidden = !c.background || sw.background;
    const show = () => {
      out.textContent = fmt(c, Number(input.value));
      out.classList.toggle("ctl-off", c.background && !sw.background);
    };
    input.addEventListener("input", () => {
      const value = Number(input.value);
      (saved.params[v.id] ??= {})[c.id] = value;
      persist();
      show();
      invoke("set_param", { voice: v.id, control: c.id, value });
    });
    show();
    row.append(head, input, note);
    return row;
  });
  $("ins-controls").replaceChildren(...rows);
  $("ins-reset").hidden = !v.controls.length;
}

function resetVoice() {
  const v = byId.get(selected);
  delete saved.params[v.id];
  persist();
  for (const c of v.controls) invoke("set_param", { voice: v.id, control: c.id, value: c.default });
  renderInspector();
}

// ---------- switches ----------

async function useVoice(id) {
  selected = id;
  sw.voice = id;
  saved.voice = id;
  persist();
  renderInspector();
  markCards();
  renderTransport();
  await invoke("set_voice", { voice: id });
}

function setSwitch(name, on) {
  sw[name] = on;
  saved[name] = on;
  persist();
  renderTransport();
  if (name === "background") renderInspector();
  return invoke("set_switch", { name, on });
}

function renderTransport() {
  const app = document.querySelector(".app");
  app.dataset.changer = String(sw.changer);
  app.dataset.muted = String(sw.muted);
  $("changer").setAttribute("aria-checked", String(sw.changer));
  $("background").setAttribute("aria-checked", String(sw.background));
  $("hear").setAttribute("aria-checked", String(sw.hearMyself));
  $("mute").setAttribute("aria-pressed", String(sw.muted));
  $("mute").setAttribute("aria-label", sw.muted ? "Unmute mic" : "Mute mic");
  $("mute").querySelector("use").setAttribute("href", sw.muted ? "#i-mic-off" : "#i-mic");
  const v = byId.get(sw.voice);
  $("now-voice").textContent = sw.muted ? "Mic muted" : sw.changer ? (v?.name ?? "") : "Your own voice";
}

// Rust moved a switch (tray, hotkey).
function onState(s) {
  const voiceChanged = s.voice !== sw.voice;
  sw = s;
  Object.assign(saved, { voice: s.voice, changer: s.changer, background: s.background, muted: s.muted, hearMyself: s.hearMyself });
  persist();
  if (voiceChanged) {
    selected = s.voice;
    renderInspector();
  }
  markCards();
  if (voiceChanged) revealActive();
  renderTransport();
}

// ---------- engine ----------

let poll = 0;

function setEngine(state, text) {
  $("engine-state").dataset.state = state;
  $("engine-text").textContent = text;
  $("engine-state").title = text;
}

function banner(text, action, run) {
  $("banner").hidden = !text;
  $("banner-text").textContent = text ?? "";
  $("banner-action").textContent = action ?? "";
  $("banner-action").onclick = run ?? null;
}

async function startEngine() {
  clearInterval(poll);
  setEngine("off", "Starting");
  try {
    await invoke("engine_start", {
      input: saved.input || null,
      output: saved.output || null,
      monitor: saved.monitor || null,
      safetyMs: Number(saved.safety || 2),
    });
    running = true;
    setEngine("on", "On air");
    banner(null);
    poll = setInterval(tick, 100);
  } catch (e) {
    running = false;
    setEngine("error", "Audio stopped");
    banner(String(e), "Open settings", () => showView("settings"));
  }
}

const ms = (v) => (v > 0 ? `${v.toFixed(1)} ms` : "--");
let level = 0;

async function tick() {
  const s = await invoke("engine_stats");
  if (!s) return;
  if (s.error || !s.running) {
    clearInterval(poll);
    running = false;
    setEngine("error", "Audio stopped");
    banner(s.error ?? "Audio stopped.", "Restart audio", startEngine);
    $("now-ms").textContent = "-- ms";
    return;
  }
  const db = s.inputPeak > 0 ? 20 * Math.log10(s.inputPeak) : -60;
  level = Math.max(Math.max(0, Math.min(1, (db + 60) / 60)), level - 0.04);
  $("m-in").style.width = `${(level * 100).toFixed(1)}%`;
  $("m-in").classList.toggle("hot", s.inputPeak > 0.89);

  const total = s.latencyMs + (sw.changer ? s.voiceMs : 0);
  $("now-ms").textContent = s.latencyMs > 0 ? `${Math.round(total)} ms` : "-- ms";
  $("now-ms").title = `Stream ${s.latencyMs.toFixed(1)} ms + voice ${s.voiceMs.toFixed(1)} ms`;

  if (!$("view-settings").hidden) {
    $("b-total").textContent = ms(s.latencyMs);
    $("b-peak").textContent = ms(s.latencyPeakMs);
    $("b-voice").textContent = s.voiceMs > 0.05 ? ms(s.voiceMs) : "0 ms";
    $("b-mic").textContent = ms(s.micMs);
    $("b-ring").textContent = ms(s.ringMs);
    $("b-cable").textContent = ms(s.cableMs);
    $("b-drop").textContent = String(s.dropouts);
    $("b-cpu").textContent = `${(s.load * 100).toFixed(1)}%`;
    if ($("info").textContent !== s.info) $("info").textContent = s.info;
  }
}

// ---------- devices ----------

function fill(select, list, first, pick) {
  select.replaceChildren();
  if (first) select.append(new Option(first[1], first[0]));
  for (const d of list) select.append(new Option(d.is_default ? `${d.name} (default)` : d.name, d.id));
  if (pick && [...select.options].some((o) => o.value === pick)) select.value = pick;
}

async function loadDevices() {
  try {
    const d = await invoke("devices");
    fill($("input"), d.inputs, ["", "Windows default mic"], saved.input);
    // The cable's own recording side as a mic would loop.
    for (const o of $("input").options) if (/CABLE Output/i.test(o.textContent)) o.disabled = true;
    fill($("output"), d.outputs, null, saved.output || d.cable);
    fill($("monitor"), d.outputs.filter((o) => o.id !== d.cable), ["", "Off"], saved.monitor);
    $("cable-hint").hidden = !!d.cable;
    if (!d.cable) banner("VB-CABLE isn't installed, so other apps can't hear your voice yet.", "Get VB-CABLE", getCable);
    return d;
  } catch (e) {
    toast(String(e));
    return null;
  }
}

const getCable = () => invoke("open_url", { url: "https://vb-audio.com/Cable/" });

// ---------- hotkeys ----------

async function pushHotkeys() {
  const r = await invoke("set_hotkeys", { map: saved.hotkeys });
  const failed = r?.failed ?? [];
  if (failed.length) {
    const keys = failed.map((a) => prettyKey(saved.hotkeys[a])).join(", ");
    toast(`${keys} ${failed.length > 1 ? "are" : "is"} taken by another app. Pick a different hotkey.`);
  }
  return failed;
}

const CODE_KEYS = {
  ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right", Space: "Space", Enter: "Enter",
  Home: "Home", End: "End", PageUp: "PageUp", PageDown: "PageDown", Insert: "Insert", Pause: "Pause",
  Minus: "Minus", Equal: "Equal", BracketLeft: "BracketLeft", BracketRight: "BracketRight", Backslash: "Backslash",
  Semicolon: "Semicolon", Quote: "Quote", Comma: "Comma", Period: "Period", Slash: "Slash", Backquote: "Backquote",
};

/** A KeyboardEvent as an accelerator, or null while only modifiers are down. */
function accelerator(e) {
  const c = e.code;
  let key = null;
  if (/^Key[A-Z]$/.test(c)) key = c.slice(3);
  else if (/^Digit\d$/.test(c)) key = c.slice(5);
  else if (/^F\d{1,2}$/.test(c)) key = c;
  else if (/^Numpad/.test(c)) key = c;
  else key = CODE_KEYS[c] ?? null;
  if (!key) return null;
  const mods = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Super");
  return { acc: [...mods, key].join("+"), bare: !mods.length && !/^(F\d+|Numpad)/.test(key) };
}

function captureHotkey(action, label) {
  const box = $("capture");
  const before = document.activeElement;
  $("capture-for").textContent = label;
  $("capture-keys").textContent = saved.hotkeys[action] ? prettyKey(saved.hotkeys[action]) : "Waiting";
  box.hidden = false;
  box.querySelector(".capture-card").tabIndex = -1;
  box.querySelector(".capture-card").focus();

  const done = async (acc) => {
    window.removeEventListener("keydown", onKey, true);
    box.hidden = true;
    before?.focus();
    if (acc === undefined) return;
    if (acc) {
      // One action per combo: taking it from another action moves it here.
      for (const [a, k] of Object.entries(saved.hotkeys)) if (k === acc && a !== action) delete saved.hotkeys[a];
      saved.hotkeys[action] = acc;
    } else delete saved.hotkeys[action];
    persist();
    const failed = await pushHotkeys();
    if (failed.includes(action)) {
      delete saved.hotkeys[action];
      persist();
    }
    renderGrid();
    renderInspectorHead();
    renderGlobalKeys();
  };
  const onKey = (e) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.code === "Escape") return done(undefined);
    if (e.code === "Backspace" || e.code === "Delete") return done(null);
    const a = accelerator(e);
    if (!a) return;
    if (a.bare) {
      $("capture-keys").textContent = "Add Ctrl, Alt or Shift so it doesn't fire while you type";
      return;
    }
    $("capture-keys").textContent = prettyKey(a.acc);
    done(a.acc);
  };
  window.addEventListener("keydown", onKey, true);
}

function renderGlobalKeys() {
  const rows = [];
  for (const [action, label] of GLOBAL_KEYS) {
    const name = document.createElement("span");
    name.textContent = label;
    const b = document.createElement("button");
    b.className = "hotkey";
    b.type = "button";
    const key = saved.hotkeys[action];
    b.dataset.set = String(!!key);
    b.innerHTML = `<svg aria-hidden="true"><use href="#i-key" /></svg><span></span>`;
    b.querySelector("span").textContent = key ? prettyKey(key) : "Set hotkey";
    b.setAttribute("aria-label", `${label} hotkey: ${key ? prettyKey(key) : "none"}`);
    b.addEventListener("click", () => captureHotkey(action, label));
    rows.push(name, b);
  }
  $("global-keys").replaceChildren(...rows);
}

// ---------- views ----------

function showView(name) {
  for (const b of document.querySelectorAll(".nav-item")) {
    if (b.dataset.view === name) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  }
  for (const v of document.querySelectorAll(".view")) v.hidden = v.id !== `view-${name}`;
  $("inspector").hidden = name !== "voicebox";
  document.querySelector(".app").dataset.view = name;
  if (name === "settings") loadDevices();
}

function toast(msg) {
  const t = $("toast");
  t.textContent = msg;
  t.hidden = false;
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => (t.hidden = true), 6000);
}

// ---------- wiring ----------

for (const b of document.querySelectorAll(".nav-item")) b.addEventListener("click", () => showView(b.dataset.view));
$("search").addEventListener("input", () => {
  query = $("search").value;
  renderGrid();
});
$("ins-fav").addEventListener("click", () => toggleFavorite(selected));
$("ins-key").addEventListener("click", () => captureHotkey(`voice:${selected}`, `Switch to ${byId.get(selected).name}`));
$("ins-reset").addEventListener("click", resetVoice);

$("changer").addEventListener("click", () => setSwitch("changer", !sw.changer));
$("background").addEventListener("click", () => setSwitch("background", !sw.background));
$("mute").addEventListener("click", () => setSwitch("muted", !sw.muted));
$("hear").addEventListener("click", () => {
  if (!saved.monitor && !sw.hearMyself) {
    toast("Pick your headphones under Settings, Hear myself on.");
    showView("settings");
    return;
  }
  setSwitch("hearMyself", !sw.hearMyself);
});

for (const id of ["input", "output", "monitor", "safety"]) {
  $(id).addEventListener("change", () => {
    saved[id] = $(id).value;
    persist();
  });
}
$("restart").addEventListener("click", async () => {
  await startEngine();
  if (running) toast("Audio restarted.");
});
$("refresh").addEventListener("click", loadDevices);
$("get-cable").addEventListener("click", getCable);
$("repo").addEventListener("click", () => invoke("open_url", { url: "https://github.com/Shalby-Industries/sonic-mask" }));
$("gain").addEventListener("input", () => {
  const db = Number($("gain").value);
  $("gain-out").textContent = `${db > 0 ? "+" : ""}${db} dB`;
  saved.gain = db;
  persist();
  invoke("set_gain", { db });
});
$("tray").addEventListener("change", () => {
  saved.closeToTray = $("tray").checked;
  persist();
  invoke("set_close_to_tray", { on: saved.closeToTray });
});
$("autostart").addEventListener("change", async () => {
  try {
    $("autostart").checked = await invoke("autostart_set", { on: $("autostart").checked });
  } catch (e) {
    toast(String(e));
    $("autostart").checked = !$("autostart").checked;
  }
});

// ---------- start ----------

async function boot() {
  catalog = (await invoke("voices")) ?? [];
  for (const v of catalog) byId.set(v.id, v);

  // Push the last session into the engine's controls before audio starts.
  for (const v of catalog)
    for (const c of v.controls) if (saved.params[v.id]?.[c.id] !== undefined) invoke("set_param", { voice: v.id, control: c.id, value: param(v.id, c) });
  $("gain").value = saved.gain;
  $("gain").dispatchEvent(new Event("input"));
  $("safety").value = saved.safety;
  $("tray").checked = saved.closeToTray !== false;
  invoke("set_close_to_tray", { on: $("tray").checked });
  invoke("autostart_get").then((on) => ($("autostart").checked = !!on));

  const voice = byId.has(saved.voice) ? saved.voice : "clean";
  sw = {
    voice,
    changer: saved.changer !== false,
    background: !!saved.background,
    muted: false,
    hearMyself: !!saved.hearMyself && !!saved.monitor,
  };
  selected = voice;
  await invoke("set_voice", { voice });
  for (const name of ["changer", "background", "muted", "hearMyself"]) await invoke("set_switch", { name, on: sw[name] });

  renderFilters();
  renderGrid();
  renderInspector();
  renderTransport();
  renderGlobalKeys();
  pushHotkeys();
  listen("state", (e) => onState(e.payload));

  const d = await loadDevices();
  if (d?.cable || saved.output) startEngine();
  else setEngine("off", "Needs VB-CABLE");

  // Browser preview only: #<voice id> selects a voice, #settings opens Settings.
  if (!TAURI && location.hash) {
    const h = location.hash.slice(1);
    if (byId.has(h)) useVoice(h).then(revealActive);
    else if (["settings", "voicelab", "soundboard"].includes(h)) showView(h);
  }
}

boot();
