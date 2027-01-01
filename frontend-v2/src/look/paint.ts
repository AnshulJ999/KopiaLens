import { bright, contrast, isHex, mix, readable, textOn, wantsWhite } from "./colour";

/** Where the main colour goes, and in which strength. The first of each is a page without it. */
export const PARTS = {
  header: ["plain", "pale", "full", "dark"],
  button: ["ink", "full", "quiet", "bright", "deep", "amber", "outline", "white"],
  strip: ["plain", "pale", "full", "dark"],
  tab: ["grey", "soft", "solid", "line"],
  cols: ["plain", "pale", "text", "full", "dark"],
  page: ["plain", "white", "faint", "tint", "strong"],
  rows: ["plain", "stripes", "names", "bold", "open", "bare"],
  mark: ["plain", "strong", "grey"],
  cards: ["plain", "title", "bar", "top"],
  edge: ["plain", "line"],
} as const;
export type Part = keyof typeof PARTS;
/** These can have a colour of their own instead ("#rrggbb"). */
export const COLOURED: ReadonlySet<Part> = new Set(["header", "button", "strip", "cols", "page"]);

/** The colours a theme consists of that can be changed one by one, by the names of css/tokens.css. */
export const COLOURS = {
  ground: ["canvas", "surface", "surface2", "head", "hover", "sel"],
  lines: ["bd", "bd-soft"],
  text: ["fg", "muted", "faint", "link"],
  status: ["ok", "warn", "danger", "accent"],
} as const;
export type Colour = (typeof COLOURS)[keyof typeof COLOURS][number];
const ALL_COLOURS: readonly Colour[] = Object.values(COLOURS).flat();

export const CORNERS = [0, 100, 200] as const;
export const CONTRASTS = ["soft", "normal", "strong"] as const;
export type Contrast = (typeof CONTRASTS)[number];

/** Everything a theme sets beyond its block of colours. */
export type Paint = Record<Part, string> & {
  /** The main colour; empty for the theme's own. */
  accent: string;
  colours: Partial<Record<Colour, string>>;
  /** In percent of the usual roundness. */
  corners: number;
  contrast: Contrast;
};

export const PLAIN: Paint = { ...Object.fromEntries(Object.entries(PARTS).map(([part, [first]]) => [part, first])) as Record<Part, string>, accent: "", colours: {}, corners: 100, contrast: "normal" };

/** Only what a paint can be: it may come from a file. */
export function paintFrom(value: unknown): Paint {
  const given = (typeof value === "object" && value !== null ? value : {}) as Record<string, unknown>;
  const own = (typeof given.colours === "object" && given.colours !== null ? given.colours : {}) as Record<string, unknown>;
  const part = (name: Part) => { const v = given[name]; return (PARTS[name] as readonly unknown[]).includes(v) || (COLOURED.has(name) && isHex(v)) ? String(v) : PLAIN[name]; };
  return {
    ...Object.fromEntries((Object.keys(PARTS) as Part[]).map((name) => [name, part(name)])) as Record<Part, string>,
    accent: isHex(given.accent) ? given.accent : "",
    colours: Object.fromEntries(ALL_COLOURS.flatMap((name) => (isHex(own[name]) ? [[name, own[name]]] : []))),
    corners: Math.min(300, Math.max(0, Number(given.corners ?? 100) || 0)),
    contrast: CONTRASTS.find((c) => c === given.contrast) ?? "normal",
  };
}
const sorted = (paint: Paint) => JSON.stringify([...Object.entries(paint).filter(([name]) => name !== "colours"), ...Object.entries(paint.colours)].toSorted(([a], [b]) => String(a).localeCompare(String(b))));
export const isSamePaint = (a: Paint, b: Paint): boolean => sorted(a) === sorted(b);

export type Tokens = Record<string, string>;
export const TOKENS = [...ALL_COLOURS, "ok-bd", "ok-bg", "warn-bd", "warn-bg", "danger-bd", "danger-bg", "accent-bd", "accent-bg", "accent-solid", "mark"] as const;

/** The page in a faint, clear, or strong tint of the main colour. */
const TINTS = {
  faint: { canvas: 4, surface2: 2, head: 5.5, hover: 7, sel: 15, bd: [10, "#e6e6e6"], soft: [6, "#f2f2f2"], muted: [14, "#6c6c6c"], faint: [10, "#a4a4a4"] },
  tint: { canvas: 10, surface2: 4, head: 11, hover: 9.5, sel: 20, bd: [30, "#f4f4f4"], soft: [18, "#f8f8f8"], muted: [28, "#666666"], faint: [22, "#a4a4a4"] },
  strong: { canvas: 20, surface2: 6, head: 16, hover: 13, sel: 26, bd: [40, "#f8f8f8"], soft: [25, "#fafafa"], muted: [34, "#5a5a5a"], faint: [28, "#989898"] },
} as const;
const DARK_TINTS = { faint: 4, tint: 8, strong: 14 } as const;

/** Everything that belongs to a page of this colour: tables, lines, and greys. It gives way where no text could be read on it. */
function aroundPage(t: Tokens, colour: string, isDark: boolean): Tokens {
  const [ink, far] = isDark ? ["#f1f3f3", "#000000"] : ["#121212", "#ffffff"];
  let canvas = colour;
  for (let percent = 95; percent >= 0 && contrast(ink, canvas) < 9; percent -= 5) canvas = mix(colour, percent, far);
  const on = (percent: number) => mix(ink, percent, canvas);
  const ground = isDark
    ? { surface: on(5), surface2: on(7), head: on(10), hover: on(13), sel: on(18), bd: on(25), "bd-soft": on(13) }
    : { surface: mix("#ffffff", 82, canvas), surface2: mix("#ffffff", 60, canvas), head: on(4), hover: on(5), sel: on(12), bd: on(21), "bd-soft": on(12) };
  return { ...t, ...ground, canvas, fg: mix(canvas, 6, ink), muted: readable(on(62), canvas), faint: on(44) };
}

function tinted(t: Tokens, page: string, main: string, isDark: boolean): Tokens {
  if (isHex(page)) return aroundPage(t, page, isDark);
  // White is a light page; a dark theme stays as it is
  if (page === "white") return isDark ? t : { ...tinted(t, "faint", main, false), canvas: "#ffffff", surface2: "#fafafa" };
  if (!(page in TINTS)) return t;
  if (isDark) {
    const by = DARK_TINTS[page as keyof typeof DARK_TINTS];
    const more = { canvas: 1, surface: 1.1, surface2: 1.1, head: 1.4, hover: 1.8, sel: 2.6, bd: 2.6, "bd-soft": 1.8 };
    return { ...t, ...Object.fromEntries(Object.entries(more).map(([name, times]) => [name, mix(main, by * times, t[name] ?? "#101010")])) };
  }
  const by = TINTS[page as keyof typeof TINTS];
  const on = (percent: number) => mix(main, percent, "#ffffff");
  const grey = ([percent, other]: readonly [number, string]) => mix(main, percent, other);
  return {
    ...t, canvas: on(by.canvas), surface: "#ffffff", surface2: on(by.surface2), head: on(by.head), hover: on(by.hover), sel: on(by.sel),
    bd: grey(by.bd), "bd-soft": grey(by.soft), fg: mix(main, 12, "#121212"), muted: grey(by.muted), faint: grey(by.faint),
  };
}

/** The colours inside a bar, so that all that stands in it goes along: buttons, chips, text. */
function inBar(ground: string, main: string): Tokens {
  const isDeep = wantsWhite(ground);
  const ink = isDeep ? "#ffffff" : mix(main, 24, "#0c1010");
  const [ok, warn, danger] = isDeep ? ["#a7f3d0", "#fcd34d", "#fecdd3"] : ["#046c4e", "#92400e", "#9f1239"].map((c) => readable(c, ground)) as [string, string, string];
  const on = (percent: number, colour = ink) => mix(colour, percent, ground);
  const raised = isDeep ? on(9) : mix("#ffffff", 74, ground);
  return {
    chrome: ground, surface: raised, surface2: raised, head: raised, hover: on(isDeep ? 18 : 9), sel: on(isDeep ? 26 : 15), bd: on(isDeep ? 30 : 22), "bd-soft": on(isDeep ? 20 : 15),
    fg: ink, muted: readable(on(76), ground), faint: on(58), link: ink, accent: ink, "accent-bd": on(40), "accent-bg": on(14),
    ok, "ok-bd": on(45, ok), "ok-bg": on(14, ok), warn, "warn-bd": on(45, warn), "warn-bg": on(14, warn), danger, "danger-bd": on(45, danger), "danger-bg": on(14, danger),
  };
}

const rule = (where: string, what: Tokens | string): string => `${where}{${typeof what === "string" ? what : Object.entries(what).map(([name, value]) => `--${name}:${value}`).join(";")}}`;

/** The colours a small picture of a page is drawn in. */
export interface Picture { page: string; card: string; line: string; text: string; header: string; strip: string; button: string; tab: string; isLined: boolean; cols: string; mark: string }

interface Painted {
  css: string;
  picture: Picture;
  /** The header's colour where it has one, for a phone's status bar. */
  header: string | null;
  /** Page and main colour, for a small picture of the theme. */
  swatch: string;
}

/** Turns a theme's block of colours and its paint into the rules that go on top of css/tokens.css. */
export function painted(block: Tokens, paint: Paint, own: string, isDark: boolean): Painted {
  const main = paint.accent || own;
  let t = tinted(block, paint.page, main, isDark);
  const surface = () => t.surface ?? "#ffffff";
  if (paint.accent) t = { ...t, link: readable(main, surface()), accent: readable(main, surface()), "accent-bd": mix(main, 45, surface()), "accent-bg": mix(main, isDark ? 18 : 10, surface()), "accent-solid": main };
  t = { ...t, ...paint.colours };
  const ground = surface();
  if (paint.contrast === "soft") {
    const less = (name: string, percent: number) => mix(t[name] ?? ground, percent, ground);
    t = { ...t, fg: less("fg", 86), muted: less("muted", 90), faint: less("faint", 85), bd: less("bd", 62), "bd-soft": less("bd-soft", 62) };
  }
  if (paint.contrast === "strong") {
    const toward = isDark ? "#ffffff" : "#000000";
    t = { ...t, fg: toward, muted: mix(t.fg ?? toward, 65, t.muted ?? toward), faint: mix(t.fg ?? toward, 45, t.faint ?? toward), bd: mix(t.fg ?? toward, 32, t.bd ?? toward), "bd-soft": mix(t.fg ?? toward, 18, t["bd-soft"] ?? toward) };
  }
  // Whatever is chosen, text and warnings can be read
  t = { ...t, fg: readable(t.fg ?? "#000000", ground, 7), ...Object.fromEntries((["muted", "link", "ok", "warn", "danger"] as const).map((name) => [name, readable(t[name] ?? "#000000", ground, name === "muted" ? 4 : 4.5)])) };
  for (const name of ["ok", "warn", "danger"] as const) if (paint.colours[name]) t = { ...t, [`${name}-bd`]: mix(t[name] ?? main, 45, ground), [`${name}-bg`]: mix(t[name] ?? main, isDark ? 16 : 8, ground) };

  const [fg, sel] = [t.fg ?? "#000000", t.sel ?? "#e7e5e4"];
  const dark = mix(main, 36, "#0a0c0c");
  const strongText = readable(main, ground);
  const barColour = (choice: string): string | null => (isHex(choice) ? choice : choice === "pale" ? mix(main, isDark ? 24 : 17, ground) : choice === "full" ? main : choice === "dark" ? dark : null);
  const [header, strip] = [barColour(paint.header), barColour(paint.strip)];

  // The main button: one for the page, and one for the header, which may have a colour of its own
  const full: [string, string] = [main, textOn(main, main)];
  const hush = mix(main, isDark ? 21 : 24, ground);
  const buttons: Record<string, [string, string]> = {
    ink: [fg, ground], full, quiet: [hush, readable(isDark ? mix("#ffffff", 40, main) : main, hush, 6)], bright: [bright(main), mix(main, 40, "#06100e")], deep: [mix(main, 64, "#000000"), "#ffffff"], amber: ["#f5b83d", "#33240a"], white: ["#ffffff", readable(main, "#ffffff")], outline: full,
  };
  const chosen: [string, string] = isHex(paint.button) ? [paint.button, textOn(paint.button, main)] : buttons[paint.button] ?? full;
  const onPage = ["ink", "deep", "quiet"].includes(paint.button) || isHex(paint.button) ? chosen : full;
  const isLost = header !== null && paint.button !== "outline" && contrast(chosen[0], header) < 1.6;
  const inHeader = isLost ? (wantsWhite(header) ? buttons.bright : buttons.full) ?? chosen : chosen;

  const soft: [string, string] = [mix(main, isDark ? 26 : 19, ground), readable(main, mix(main, isDark ? 26 : 19, ground), 5.5)];
  const [tabOn, tabFg] = paint.tab === "grey" ? [sel, fg] : paint.tab === "solid" ? full : soft;
  // The selected row: the theme's own colour for it, until there is another main colour
  const marked = paint.mark === "grey" ? t.muted ?? fg : paint.accent ? strongText : t.mark || t.link || main;
  const share = paint.mark === "strong" ? (isDark ? 38 : 32) : 16;
  const css = [rule(":root:root[data-theme]", {
    ...Object.fromEntries(TOKENS.flatMap((name) => (t[name] && t[name] !== block[name] ? [[name, t[name]]] : []))),
    "primary-bg": onPage[0], "primary-fg": onPage[1], "tab-on-bg": tabOn, "tab-on-fg": tabFg, mark: marked, "mark-share": `${share}%`,
    ...(paint.corners !== 100 && { "r-sm": `${0.25 * paint.corners / 100}rem`, "r-md": `${0.375 * paint.corners / 100}rem`, "r-lg": `${0.5 * paint.corners / 100}rem` }),
  })];

  css.push(rule(".kl-head-bar", { ...(header && inBar(header, main)), "primary-bg": inHeader[0], "primary-fg": inHeader[1] }));
  if (header) css.push(rule(".kl-head-bar", "color:var(--fg)"), ...(contrast(header, "#0f766e") < 1.6 ? [rule('.kl-head-bar svg circle[fill="#0f766e"]', "fill:#ffffff2e")] : []));
  if (paint.button === "outline") css.push(rule(".kl-head-bar .bg-primary", "background:transparent;color:var(--fg);box-shadow:inset 0 0 0 1.5px currentColor"));
  if (paint.button === "white" && !header) css.push(rule(".kl-head-bar .bg-primary", "box-shadow:inset 0 0 0 1px var(--bd)"));

  if (strip) {
    const isDeep = wantsWhite(strip);
    css.push(rule(".kl-tab-bar", inBar(strip, main)), rule(".kl-tab-bar", "color:var(--fg)"));
    if (paint.tab === "soft" || paint.tab === "grey") css.push(rule(".kl-tab-bar", { "tab-on-bg": mix(isDeep ? "#ffffff" : main, isDeep ? 20 : 26, strip), "tab-on-fg": isDeep ? "#ffffff" : textOn(strip, main) }));
    if (paint.tab === "solid" && isDeep) css.push(rule(".kl-tab-bar", { "tab-on-bg": "#ffffff", "tab-on-fg": readable(main, "#ffffff") }));
  }
  if (paint.tab === "line") {
    const [text, line] = strip && wantsWhite(strip) ? ["#ffffff", bright(main)] : [readable(main, strip ?? ground), main];
    css.push(rule(".kl-tab-bar nav", "overflow:visible"), rule('.kl-tab-bar a[data-status="active"]', `background:transparent;color:${text};font-weight:600;border-radius:0;box-shadow:0 0.5rem 0 -0.3125rem ${line}`));
  }

  const names = ".kl-table .tabulator-header .tabulator-headers";
  if (paint.cols === "text") css.push(rule(names, { head: ground, fg: strongText, muted: strongText }), rule(".kl-table .tabulator-header .tabulator-col", `box-shadow:inset 0 -2px 0 ${main}`), rule(".kl-table .tabulator-header", `background:${ground}`));
  const cols = paint.cols === "pale" ? mix(main, isDark ? 28 : 19, ground) : barColour(paint.cols);
  if (cols) {
    const c = inBar(cols, main);
    css.push(rule(names, { ...c, head: cols }), rule(".kl-table .tabulator-header", `background:${cols}`));
    if (wantsWhite(cols)) css.push(rule(".kl-table .tabulator-header .tabulator-col .tabulator-col-content .tabulator-col-sorter .tabulator-arrow", "border-top-color:#fff!important;border-bottom-color:#fff!important"));
  }

  if (paint.rows === "stripes") css.push(rule(".kl-table .tabulator-row.tabulator-row-even:not(.tabulator-selected):not(:hover)", `background:${mix(main, isDark ? 11 : 8, ground)}`));
  if (paint.rows === "names" || paint.rows === "bold") {
    const what = `color:${readable(main, ground, 6)};font-weight:${paint.rows === "bold" ? 600 : 500}`;
    css.push(rule('.kl-table .tabulator-cell:is([data-column="source"],[data-column="path"],[data-column="full_path"],[data-column="folder"],[data-column="name"]) :is(.kl-path,.kl-path *,.kl-name-text)', what), rule('[data-testid="folder-row"] > span:first-child,[data-testid="folder-row"] > span:first-child *', what));
  }
  if (paint.rows === "open" || paint.rows === "bare") css.push(rule(".kl-table .tabulator-row .tabulator-cell,.kl-table .tabulator-header .tabulator-col", "border-right-color:transparent"));
  if (paint.rows === "bare") css.push(rule(".kl-table .tabulator-row", "border-bottom-color:transparent"));

  if (paint.cards === "title") css.push(rule(".kl-card-head h2", `color:${strongText}`));
  if (paint.cards === "bar") css.push(rule(".kl-card-head", `background:${mix(main, isDark ? 24 : 15, ground)};color:${isDark ? "#ffffff" : mix(main, 50, "#0a1010")};border-radius:var(--r-lg) var(--r-lg) 0 0;padding-bottom:0.5rem;margin-bottom:0.5rem`), rule(".kl-card-head", { muted: isDark ? mix("#ffffff", 75, main) : mix(main, 45, "#303838") }));
  if (paint.cards === "top") css.push(rule(".kl-card", `border-top:3px solid ${main}`));
  if (paint.edge === "line") css.push(rule(".kl-app", `border-top:4px solid ${main}`));

  // A page as its theme has it needs nothing on top
  const isPlain = isSamePaint(paint, PLAIN);
  const picture: Picture = {
    page: t.canvas ?? ground, card: ground, line: t["bd-soft"] ?? sel, text: t.faint ?? fg, header: header ?? ground, strip: strip ?? ground,
    button: paint.button === "outline" ? ground : inHeader[0], tab: paint.tab === "line" ? main : tabOn, isLined: paint.tab === "line", cols: cols ?? t.head ?? sel, mark: mix(marked, share, ground),
  };
  return { picture, css: isPlain ? "" : css.join("\n"), header: header ?? null, swatch: `linear-gradient(135deg, ${t.canvas ?? ground} 60%, ${header ?? main} 60%)` };
}
