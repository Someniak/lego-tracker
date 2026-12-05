/** @type {import('tailwindcss').Config} */
// Palette: the classic ABS brick colours, muted for a page rather than a toy
// box. Keep these hexes in sync with the :root tokens in src/app.css — they are
// two copies of one decision and must be swapped together.
export default {
  content: ["./index.html", "./src/**/*.{svelte,ts,js}"],
  theme: {
    extend: {
      colors: {
        brick: "#C4281C",     // primary   — LEGO red, buttons, headings
        brickDark: "#9B1F16", // primary pressed/hover
        yellow: "#F5C518",    // accent    — classic yellow, highlights, active pill
        stud: "#F4F4F2",      // bg        — page background (cool off-white)
        plate: "#DCDCDC",     // muted     — borders, dividers, disabled (light grey)
        steel: "#5A6B7C",     // secondary — blue-grey, labels and meta
        night: "#1E252B",     // text      — body copy
        // Condition tones: muted, so a full list of chips stays readable.
        condSealed: "#2E7D5B",
        condComplete: "#2F6DA8",
        condBuilt: "#A8761C",
        condIncomplete: "#8A5A3B",
      },
      fontFamily: {
        display: ['"Archivo Black"', "system-ui", "sans-serif"],
        body: ['"Inter"', "system-ui", "sans-serif"],
        mono: ["ui-monospace", "SFMono-Regular", "monospace"],
      },
      borderRadius: {
        // Deliberately tiny: LEGO is rectilinear, and squared corners + a stud
        // motif read as "brick" far more than soft cards do.
        stud: "0.125rem",
      },
      boxShadow: {
        plate: "0 1px 0 rgba(30,37,43,0.10), 0 8px 20px -14px rgba(30,37,43,0.45)",
        crisp: "4px 4px 0 0 #dcdcdc",
        "crisp-sm": "2px 2px 0 0 #dcdcdc",
        // The studded top edge of a real brick, drawn as a shadow so it needs no
        // extra markup on every card.
        studs:
          "0 -3px 0 0 #b9b9b9, 0 -6px 0 -2px #dcdcdc",
      },
    },
  },
  plugins: [],
};
