// Voice pictures. Every voice is drawn the way the Sonic Mask logo is: a record whose
// white label is worn as a mask, here tinted by the voice's family and given that
// voice's character (horns, goggles, antennae...). All original, authored as SVG.
//
// Coordinates: 120 x 120, record centred at (60, 60), label radius 38.
// Classes (styled in app.css): ink = dark fill, line = dark stroke, tint = voice-colour
// fill, tline = voice-colour stroke. `back` draws behind the label, `front` on top.

const ART = {
  clean: {
    front: `<path class="ink" d="M38 54q8-8 16 0q-8 6-16 0zM66 54q8-8 16 0q-8 6-16 0z"/>
      <path class="line" d="M48 71q12 9 24 0"/>`,
  },
  deep: {
    front: `<path class="ink" d="M38 53h16q-8 9-16 0zM66 53h16q-8 9-16 0z"/>
      <path class="line" d="M44 74h32"/>
      <path class="ink" d="M55 80l5 9 5-9z"/>`,
  },
  giant: {
    front: `<path class="line heavy" d="M36 46h48"/>
      <circle class="ink" cx="46" cy="55" r="3.5"/><circle class="ink" cx="74" cy="55" r="3.5"/>
      <rect class="ink" x="41" y="66" width="38" height="16" rx="2"/>
      <path class="tline thin" d="M50.5 66v16M60 66v16M69.5 66v16"/>`,
  },
  chipmunk: {
    front: `<circle class="ink" cx="46" cy="52" r="7"/><circle class="ink" cx="74" cy="52" r="7"/>
      <circle class="tint" cx="48.5" cy="49.5" r="2.2"/><circle class="tint" cx="76.5" cy="49.5" r="2.2"/>
      <ellipse class="line thin" cx="35" cy="68" rx="6" ry="5"/><ellipse class="line thin" cx="85" cy="68" rx="6" ry="5"/>
      <path class="ink" d="M56.5 63h7l-3.5 4z"/>
      <rect class="ink" x="54" y="70" width="12" height="11" rx="1.5"/>
      <path class="tline thin" d="M60 70v11"/>`,
  },
  robot: {
    back: `<path class="tline" d="M60 24V13"/><circle class="tint" cx="60" cy="10" r="5"/>`,
    front: `<rect class="ink" x="39" y="47" width="14" height="11" rx="1.5"/>
      <rect class="ink" x="67" y="47" width="14" height="11" rx="1.5"/>
      <rect class="line" x="41" y="67" width="38" height="13" rx="2"/>
      <path class="line thin" d="M50.5 67v13M60 67v13M69.5 67v13"/>`,
  },
  cyborg: {
    front: `<path class="line thin dash" d="M60 23v74"/>
      <circle class="ink" cx="46" cy="54" r="6"/>
      <circle class="line" cx="74" cy="54" r="8"/>
      <path class="line thin" d="M74 43v22M63 54h22"/>
      <path class="line" d="M45 73q7 5 15 0h14"/>`,
  },
  alien: {
    back: `<path class="tline" d="M47 25l-7-12M73 25l7-12"/>
      <circle class="tint" cx="39" cy="10" r="4"/><circle class="tint" cx="81" cy="10" r="4"/>`,
    front: `<path class="ink" d="M33 54q10-15 23-2q-12 14-23 2zM87 54q-10-15-23-2q12 14 23 2z"/>
      <path class="line thin" d="M55 76q5 3 10 0"/>`,
  },
  eightbit: {
    front: `<path class="ink" d="M40 46h8v8h-8zM72 46h8v8h-8zM40 66h8v8h-8zM48 74h8v8h-8zM56 74h8v8h-8zM64 74h8v8h-8zM72 66h8v8h-8z"/>`,
  },
  radio: {
    back: `<path class="tline" d="M101 47q7 13 0 26M109 40q12 20 0 40"/>`,
    front: `<circle class="ink" cx="47" cy="52" r="4"/><circle class="ink" cx="73" cy="52" r="4"/>
      <rect class="line" x="45" y="65" width="30" height="17" rx="3"/>
      <path class="line thin" d="M50 70.5h20M50 76.5h20"/>`,
  },
  telephone: {
    back: `<path class="tline thin" d="M84 88q7 4 0 8q-7 4 0 8q7 4 0 8"/>`,
    front: `<path class="line" d="M40 52q6 5 12 0M68 52q6 5 12 0"/>
      <path class="line heavy" d="M43 77q17-8 34 0"/>
      <rect class="ink" x="33" y="71" width="13" height="12" rx="4"/>
      <rect class="ink" x="74" y="71" width="13" height="12" rx="4"/>`,
  },
  walkie: {
    back: `<rect class="tint" x="40" y="5" width="7" height="22" rx="3.5"/>`,
    front: `<path class="line heavy" d="M40 52h12M68 52h12"/>
      <path class="line" d="M40 75l6.7-6 6.6 6 6.7-6 6.7 6 6.6-6 6.7 6"/>`,
  },
  megaphone: {
    back: `<path class="tint" d="M96 62l20-12v40l-20-12z"/>`,
    front: `<path class="line" d="M40 54q6-6 12 0M68 54q6-6 12 0"/>
      <ellipse class="ink" cx="56" cy="73" rx="7" ry="6"/>
      <path class="line thin" d="M63 73L97 61v24L63 73"/>`,
  },
  pilot: {
    back: `<path class="tline" d="M23 60q0-47 37-47t37 47"/>
      <rect class="tint" x="14" y="52" width="11" height="20" rx="3.5"/>
      <rect class="tint" x="95" y="52" width="11" height="20" rx="3.5"/>
      <path class="tline thin" d="M20 72q2 15 20 15"/>`,
    front: `<path class="ink" d="M33 49h22v6q-11 9-22 0zM65 49h22v6q-11 9-22 0z"/>
      <path class="line thin" d="M55 51h10"/>
      <path class="line thin" d="M36 87q8 1 16-3"/><circle class="ink" cx="53" cy="83" r="4"/>
      <path class="line thin" d="M62 74q5 3 10 0"/>`,
  },
  broadcast: {
    back: `<path class="tline" d="M60 92v13"/><path class="tline heavy" d="M47 108h26"/>`,
    front: `<path class="line" d="M39 50q6-6 12 0M69 50q6-6 12 0"/>
      <rect class="ink" x="49" y="60" width="22" height="32" rx="11"/>
      <path class="tline thin" d="M53 68h14M52 74h16M52 80h16M53 86h14"/>`,
  },
  cave: {
    back: `<path class="tint" d="M60 97q5 7 0 11q-5-4 0-11z"/>`,
    front: `<path class="ink" d="M36 33l6 12 6-12 6 16 6-16 6 10 6-10 6 14 6-14q-24-18-48 0z"/>
      <circle class="ink" cx="49" cy="62" r="3.5"/><circle class="ink" cx="71" cy="62" r="3.5"/>
      <ellipse class="line thin" cx="60" cy="78" rx="3.5" ry="4.5"/>`,
  },
  cathedral: {
    front: `<circle class="line thin" cx="60" cy="35" r="5"/>
      <path class="ink" d="M40 62v-7q6-14 12 0v7zM68 62v-7q6-14 12 0v7z"/>
      <ellipse class="line" cx="60" cy="77" rx="5" ry="6.5"/>`,
  },
  bathroom: {
    back: `<path class="tline" d="M106 4v12q0 7-7 7h-6"/><path class="tint" d="M80 20h17l-3 7H83z"/>`,
    front: `<path class="line thin" d="M76 33v4M83 36v4M70 37v4"/>
      <path class="line" d="M38 56q6-6 12 0M64 56q6-6 12 0"/>
      <ellipse class="ink" cx="57" cy="74" rx="6" ry="7.5"/>`,
  },
  arena: {
    back: `<circle class="tint" cx="30" cy="106" r="5"/><circle class="tint" cx="45" cy="109" r="5"/>
      <circle class="tint" cx="60" cy="110" r="5"/><circle class="tint" cx="75" cy="109" r="5"/><circle class="tint" cx="90" cy="106" r="5"/>
      <path class="tline thin" d="M22 98l-4-10M98 98l4-10"/>`,
    front: `<circle class="line" cx="46" cy="53" r="5.5"/><circle class="line" cx="74" cy="53" r="5.5"/>
      <circle class="ink" cx="46" cy="54" r="2"/><circle class="ink" cx="74" cy="54" r="2"/>
      <path class="ink" d="M44 67h32q0 17-16 17t-16-17z"/>`,
  },
  underwater: {
    back: `<path class="tline" d="M95 70V28q0-9 9-9"/>
      <circle class="tline thin" cx="22" cy="30" r="3.5"/><circle class="tline thin" cx="14" cy="15" r="5"/><circle class="tline thin" cx="27" cy="7" r="2.5"/>`,
    front: `<rect class="line" x="34" y="44" width="52" height="21" rx="9"/>
      <path class="line thin" d="M60 45v19"/>
      <circle class="ink" cx="47" cy="54.5" r="3"/><circle class="ink" cx="73" cy="54.5" r="3"/>
      <path class="line heavy" d="M96 70q0 10-10 10h-10"/>`,
  },
  demon: {
    back: `<path class="tint" d="M36 33q-12-13-7-29q9 14 18 19zM84 33q12-13 7-29q-9 14-18 19z"/>`,
    front: `<path class="line" d="M38 45l14 6M82 45l-14 6"/>
      <path class="ink" d="M40 56l13 2-11 5zM80 56l-13 2 11 5z"/>
      <path class="line" d="M40 70q20 14 40 0"/>
      <path class="ink" d="M46.5 73.5l4.5 9 3-7zM73.5 73.5l-4.5 9-3-7z"/>`,
  },
  ghost: {
    back: `<path class="tint" d="M22 62v30q6 12 12.7 4q6.3 12 12.6 4q6.4 12 12.7 4q6.3 12 12.7 4q6.3 12 12.6 4q6.4 12 12.7-4V62z"/>`,
    front: `<ellipse class="ink" cx="47" cy="54" rx="5" ry="8"/><ellipse class="ink" cx="73" cy="54" rx="5" ry="8"/>
      <ellipse class="ink" cx="60" cy="77" rx="5" ry="7"/>`,
  },
  monster: {
    back: `<path class="tline" d="M34 31l4-11 4 9 4-13 4 11 4-13 4 11 4-13 4 11 4-13 4 11 4-11 4 9"/>`,
    front: `<circle class="ink" cx="60" cy="51" r="12"/><circle class="tint" cx="60" cy="51" r="5.5"/><circle class="ink" cx="61" cy="51" r="2.5"/>
      <path class="ink" d="M39 70h42l-4 10-4-6-4 9-4-9-4 10-4-10-4 9-4-9-4 6z"/>`,
  },
  echo: {
    front: `<g opacity="0.22"><circle class="ink" cx="58" cy="54" r="4"/><circle class="ink" cx="82" cy="54" r="4"/><ellipse class="ink" cx="70" cy="74" rx="4" ry="5"/></g>
      <g opacity="0.45"><circle class="ink" cx="52" cy="54" r="4"/><circle class="ink" cx="76" cy="54" r="4"/><ellipse class="ink" cx="64" cy="74" rx="4" ry="5"/></g>
      <circle class="ink" cx="46" cy="54" r="4"/><circle class="ink" cx="70" cy="54" r="4"/><ellipse class="ink" cx="58" cy="74" rx="4" ry="5"/>`,
  },
  twins: {
    front: `<path class="line thin dash" d="M60 24v72"/>
      <circle class="ink" cx="41" cy="55" r="3.2"/><circle class="ink" cx="52" cy="55" r="3.2"/>
      <circle class="ink" cx="68" cy="55" r="3.2"/><circle class="ink" cx="79" cy="55" r="3.2"/>
      <path class="line thin" d="M40 68q6.5 6 13 0M67 68q6.5 6 13 0"/>`,
  },
  helium: {
    back: `<path class="tline thin" d="M60 99q-6 5 0 9.5t0 9.5"/><path class="tint" d="M55 96h10l-5 6z"/>`,
    front: `<path class="hi" d="M35 49q3-13 15-18"/>
      <circle class="ink" cx="48" cy="55" r="3.2"/><circle class="ink" cx="72" cy="55" r="3.2"/>
      <circle class="line thin" cx="60" cy="71" r="3.5"/>`,
  },
};

/** Family colour of each category, from the White Label cue-sticker palette. */
export const FAMILY = {
  Basics: "var(--color-label)",
  Pitch: "var(--led-amber)",
  Machines: "var(--led-azure)",
  Radio: "var(--led-ember)",
  Places: "var(--led-teal)",
  Creatures: "var(--led-rose)",
  Fun: "var(--led-violet)",
};

/** The picture of a voice as an SVG string (decorative: the name sits next to it). */
export function voiceArt(voice) {
  const art = ART[voice.id] ?? ART.clean;
  const tint = FAMILY[voice.category] ?? FAMILY.Basics;
  return `<svg class="art" viewBox="0 0 120 120" style="--tint:${tint}" aria-hidden="true" focusable="false">
    <circle class="disc" cx="60" cy="60" r="56"/>
    <circle class="groove" cx="60" cy="60" r="50"/><circle class="groove" cx="60" cy="60" r="44"/>
    ${art.back ?? ""}
    <circle class="tint" cx="60" cy="60" r="38"/>
    ${art.front}
  </svg>`;
}
