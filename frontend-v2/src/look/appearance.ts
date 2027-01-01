import { create } from "zustand";
import { stylesFrom, useStyles } from "@/format/styles";
import { savePrefs } from "@/state/prefs";
import { isSamePaint, type Paint, painted, paintFrom, type Picture, PLAIN, TOKENS, type Tokens } from "./paint";

/**
 * The themes that come with KopiaLens. Their colours are the blocks of css/tokens.css, and `paint` says where the main
 * colour goes. `swatch` pictures the choice in a picker. Pickers show them in this order: each side begins with its default.
 */
export const THEMES = [
  { id: "teal", dark: false, swatch: "linear-gradient(135deg, #f5f9f8 60%, #0f766e 60%)", main: "#0f766e", paint: { ...PLAIN, page: "faint", button: "full", tab: "line", cols: "full" } },
  { id: "daylight", dark: false, swatch: "#ffffff", main: "#1c1917", paint: PLAIN },
  { id: "parchment", dark: false, swatch: "linear-gradient(135deg, #f4efe5 60%, #7c4a1e 60%)", main: "#7c4a1e", paint: { ...PLAIN, button: "full", tab: "line", cols: "full" } },
  { id: "kopia", dark: false, swatch: "linear-gradient(135deg, #ffffff 60%, #2a7fff 60%)", main: "#2a7fff", paint: { ...PLAIN, page: "white", button: "full", tab: "line", cols: "full" } },
  { id: "lilac", dark: false, swatch: "linear-gradient(135deg, #ffffff 60%, #6d28d9 60%)", main: "#6d28d9", paint: { ...PLAIN, page: "white", button: "full", tab: "line", cols: "full" } },
  { id: "lens", dark: true, swatch: "linear-gradient(135deg, #101918 60%, #2dd4bf 60%)", main: "#2dd4bf", paint: { ...PLAIN, button: "quiet" } },
  { id: "midnight", dark: true, swatch: "#111827", main: "#93c5fd", paint: PLAIN },
  { id: "graphite", dark: true, swatch: "#18191c", main: "#8ab4f8", paint: PLAIN },
  { id: "ink", dark: true, swatch: "#11141b", main: "#7c9cff", paint: PLAIN },
  { id: "ember", dark: true, swatch: "#1c1917", main: "#a5b4fc", paint: PLAIN },
  { id: "obsidian", dark: true, swatch: "#000000", main: "#a5b4fc", paint: PLAIN },
] as const satisfies readonly { id: string; dark: boolean; swatch: string; main: string; paint: Paint }[];

export type ThemeId = (typeof THEMES)[number]["id"];
/** A theme that comes along, one of the user's own ("own-…"), or "system". */
export type Theme = string;
export const DENSITIES = ["comfortable", "normal", "compact", "dense", "custom"] as const;
export type Density = (typeof DENSITIES)[number];
export const FONTS = ["inter", "geist", "plex", "system", "own"] as const;
export type Font = (typeof FONTS)[number];

/** A theme somebody made: colours of one that comes along, painted another way. */
export interface OwnTheme {
  id: string;
  name: string;
  base: ThemeId;
  paint: Paint;
  swatch: string;
}
/** What was changed in a theme and isn't saved in it. */
interface Changed { theme: string; paint: Paint }

interface Appearance {
  theme: Theme;
  /** What "system" and the quick switch turn to. */
  lightTheme: Theme;
  darkTheme: Theme;
  own: readonly OwnTheme[];
  changed: readonly Changed[];
  /** What is only tried out. It is on the page, and never saved. */
  trying: Changed | null;
  density: Density;
  /** A custom density: the size of text, and of the space around things, in percent. */
  densityPct: number;
  densitySpace: number;
  font: Font;
  /** An installed font by its name, where `font` is "own". */
  fontName: string;
}

const page = document.documentElement;
const osDark = window.matchMedia("(prefers-color-scheme: dark)");
const statusBar = document.querySelector("meta[name=theme-color]");
const DAYLIGHT = THEMES.find((t) => t.id === "daylight") ?? THEMES[0];

const oneOf = <T extends string>(values: readonly T[], value: unknown, fallback: T): T =>
  values.includes(value as T) ? (value as T) : fallback;
const builtIn = (id: string) => THEMES.find((t) => t.id === id);

/** What a theme is before anything is changed in it. */
export function themeOf(id: string, own: readonly OwnTheme[] = useAppearance.getState().own) {
  const mine = own.find((t) => t.id === id);
  const base = builtIn(mine?.base ?? id) ?? DAYLIGHT;
  return { id, base, dark: base.dark, paint: mine?.paint ?? base.paint, name: mine?.name ?? null, swatch: mine?.swatch ?? base.swatch };
}
const exists = (id: unknown, own: readonly OwnTheme[]): id is string => THEMES.some((t) => t.id === id) || own.some((t) => t.id === id);

/** Themes from the settings or a file: only what can be painted. */
export function ownFrom(value: unknown): OwnTheme[] {
  return (Array.isArray(value) ? value as Record<string, unknown>[] : []).flatMap((t) => {
    const base = builtIn(String(t?.base));
    if (!base || !t || !/^own-[a-z0-9]{4,12}$/.test(String(t.id))) return [];
    return [{ id: String(t.id), name: String(t.name ?? "").slice(0, 60) || String(t.id), base: base.id, paint: paintFrom(t.paint), swatch: /^linear-gradient\(135deg, #[0-9a-f]{6} 60%, #[0-9a-f]{6} 60%\)$/i.test(String(t.swatch)) ? String(t.swatch) : base.swatch }];
  });
}

// The server stamped the saved look onto <html>, so the first paint is already right.
export const useAppearance = create<Appearance>()(() => ({
  theme: "system",
  lightTheme: "teal",
  darkTheme: "lens",
  own: [],
  changed: [],
  trying: null,
  density: oneOf(DENSITIES, page.dataset.density, "normal"),
  densityPct: Number(page.style.getPropertyValue("--kl-density-pct")) || 100,
  densitySpace: Number(page.style.getPropertyValue("--kl-density-space")) || 100,
  font: oneOf(FONTS, page.dataset.font, "inter"),
  fontName: "",
}));

/** The theme that is on the page now, whichever choice led to it. */
export const shownTheme = ({ theme, lightTheme, darkTheme, own }: Appearance): string => {
  const wanted = theme === "system" ? (osDark.matches ? darkTheme : lightTheme) : theme;
  return exists(wanted, own) ? wanted : osDark.matches ? "lens" : "teal";
};
type Painting = Pick<Appearance, "own" | "changed" | "trying">;
/** How it is saved, with what was changed. */
const savedPaint = (id: string, { own, changed }: Painting): Paint => changed.find((c) => c.theme === id)?.paint ?? themeOf(id, own).paint;
/** How it is painted now, with what is only tried out. */
export const paintOf = (id: string, state: Painting): Paint => (state.trying?.theme === id ? state.trying.paint : savedPaint(id, state));

const sheet = document.getElementById("kl-paint") ?? Object.assign(document.createElement("style"), { id: "kl-paint" });
// index.html puts it above the page's own style sheet, which has as strong rules: the last one wins
document.head.append(sheet);
const blocks = new Map<string, Tokens>();
const pen = document.createElement("canvas").getContext("2d");
/** A colour of the style sheet as "#rrggbb": the build writes some of them shorter. */
function inFull(colour: string): string {
  if (!pen || !colour) return colour;
  pen.fillStyle = colour;
  return pen.fillStyle;
}
/** One of the page's colours as it is now. */
export const colourNow = (name: string): string => inFull(getComputedStyle(page).getPropertyValue(`--${name}`).trim());
/** A theme's colours as css/tokens.css has them. */
function blockOf(id: ThemeId): Tokens {
  const known = blocks.get(id);
  if (known) return known;
  sheet.textContent = "";
  const styles = getComputedStyle(page);
  const block = Object.fromEntries(TOKENS.map((name) => [name, inFull(styles.getPropertyValue(`--${name}`).trim())]));
  blocks.set(id, block);
  return block;
}

/** The same for any theme, read from the style sheet's rules, for a picture of one that isn't on the page. */
function blockFromRules(id: ThemeId): Tokens {
  const found: Tokens = {};
  const read = (rules: CSSRuleList) => {
    for (const rule of rules) {
      if (rule instanceof CSSLayerBlockRule) read(rule.cssRules);
      if (!(rule instanceof CSSStyleRule) || !(rule.selectorText === ":root" || rule.selectorText.replaceAll(/["']/g, "") === `:root[data-theme=${id}]`)) continue;
      for (const name of TOKENS) { const value = rule.style.getPropertyValue(`--${name}`).trim(); if (value) found[name] = inFull(value); }
    }
  };
  for (const one of document.styleSheets) { try { read(one.cssRules); } catch { /* one of another site, such as an add-on's */ } }
  return found;
}
/** What a page in this theme looks like in small. */
export function pictureOf(id: string, state: Painting): Picture {
  const { base, dark } = themeOf(id, state.own);
  return painted(blockFromRules(base.id), savedPaint(id, state), base.main, dark).picture;
}

export const plainFont = (name: string): string => name.replace(/["'\\;{}<>]/g, "").trim().slice(0, 80);

/** Where this browser keeps the finished rules, for index.html to put on the page before anything is drawn. */
const KEPT = "kl-look";

let last = "";
/** What the page as it is looks like in small. */
export let swatchNow = "";
function show(state: Appearance): void {
  const { theme, density, densityPct, densitySpace, font, fontName } = state;
  const id = shownTheme(state);
  const { base, dark } = themeOf(id, state.own);
  page.dataset.theme = base.id;
  page.classList.toggle("dark", dark);
  page.dataset.density = density;
  for (const [name, percent] of [["--kl-density-pct", densityPct], ["--kl-density-space", densitySpace]] as const) {
    if (density === "custom") page.style.setProperty(name, String(percent));
    else page.style.removeProperty(name);
  }
  page.dataset.font = font;
  const now = painted(blockOf(base.id), paintOf(id, state), base.main, dark);
  const ownFont = font === "own" && fontName ? `\n:root[data-font="own"]{--kl-font:"${plainFont(fontName)}","Inter",ui-sans-serif,system-ui,sans-serif}` : "";
  const css = now.css + ownFont;
  sheet.textContent = css;
  swatchNow = now.swatch;
  // A phone's status bar goes on in the colour of the header below it.
  statusBar?.setAttribute("content", now.header ?? getComputedStyle(page).getPropertyValue("--chrome").trim());
  if (state.trying) return;
  const keep = JSON.stringify({ theme, os: osDark.matches, base: base.id, dark, css });
  if (keep === last) return;
  last = keep;
  // oxlint-disable-next-line no-restricted-globals -- what is kept here only spares the next start a flash
  try { localStorage.setItem(KEPT, keep); } catch { /* then the first moment is in the theme's own colours */ }
}

let started = false;

/** Takes over from the server's stamp once the saved settings are here. Later calls do nothing. */
export function startAppearance(saved: Record<string, unknown>): void {
  if (started) return;
  started = true;
  const own = ownFrom(saved.own_themes);
  const known = (id: unknown, otherwise: string) => (exists(id, own) ? id : otherwise);
  useAppearance.setState({
    own,
    changed: (Array.isArray(saved.theme_changes) ? saved.theme_changes as Record<string, unknown>[] : []).flatMap((c) => (exists(c?.theme, own) ? [{ theme: String(c?.theme), paint: paintFrom(c?.paint) }] : [])),
    // A theme that was taken out lives on as its nearest relative
    theme: saved.theme === "pine" ? "lens" : known(saved.theme, "system"),
    lightTheme: known(saved.light_theme, "teal"),
    darkTheme: known(saved.dark_theme, "lens"),
    densityPct: Number(saved.density_pct) || 100,
    densitySpace: Number(saved.density_space) || 100,
    fontName: String(saved.font_name ?? ""),
  });
  useStyles.setState(stylesFrom(saved));
  show(useAppearance.getState());
}
useAppearance.subscribe(show);
osDark.addEventListener("change", () => show(useAppearance.getState()));

export function setTheme(theme: Theme): Promise<void> {
  if (theme === "system") {
    useAppearance.setState({ theme, trying: null });
    return savePrefs({ theme });
  }
  const side = themeOf(theme).dark ? "darkTheme" : "lightTheme";
  useAppearance.setState({ theme, [side]: theme, trying: null });
  return savePrefs({ theme, [side === "darkTheme" ? "dark_theme" : "light_theme"]: theme });
}

/** The header's button: between the light and the dark theme used last. */
export function switchSide(): Promise<void> {
  const { lightTheme, darkTheme } = useAppearance.getState();
  return setTheme(page.classList.contains("dark") ? lightTheme : darkTheme);
}

let later: ReturnType<typeof setTimeout> | undefined;
type Failed = (error: unknown) => void;
/** Keeps how a theme is painted. It is saved when the hand rests. */
function keepPaint(theme: string, paint: Paint, trying: Changed | null, failed: Failed): void {
  const { changed, own } = useAppearance.getState();
  const others = changed.filter((c) => c.theme !== theme);
  useAppearance.setState({ trying, changed: isSamePaint(paint, themeOf(theme, own).paint) ? others : [...others, { theme, paint }] });
  clearTimeout(later);
  later = setTimeout(() => void savePrefs({ theme_changes: useAppearance.getState().changed }).catch(failed), 500);
}

/** Paints a theme another way, at once. `isKept`: false for what may only be tried out. */
export function changePaint(theme: string, edit: (now: Paint) => Paint, isKept: boolean, failed: Failed): void {
  const state = useAppearance.getState();
  const tried = state.trying?.theme === theme ? { theme, paint: edit(state.trying.paint) } : null;
  const saved = savedPaint(theme, state);
  if (isKept) return keepPaint(theme, edit(saved), tried, failed);
  const trying = tried ?? { theme, paint: edit(saved) };
  useAppearance.setState({ trying: isSamePaint(trying.paint, saved) ? null : trying });
}
/** Back to how the theme comes. */
export const resetPaint = (theme: string, failed: Failed): void => keepPaint(theme, themeOf(theme).paint, null, failed);
/** What was tried out stays, or goes. */
export const keepTried = (failed: Failed): void => { const { trying } = useAppearance.getState(); if (trying) keepPaint(trying.theme, trying.paint, null, failed); };
export const dropTried = (): void => useAppearance.setState({ trying: null });

/** Saves the list of own themes, with what is changed now, and goes to `theme`. */
export async function keepOwn(own: readonly OwnTheme[], theme: string, settled: readonly string[]): Promise<void> {
  clearTimeout(later);
  const changed = useAppearance.getState().changed.filter((c) => !settled.includes(c.theme));
  useAppearance.setState({ own, changed, trying: null });
  await savePrefs({ own_themes: own, theme_changes: changed });
  if (useAppearance.getState().theme !== "system") return setTheme(theme);
  // Whoever follows the system goes on doing so, with this as its light or dark side
  const isDark = themeOf(theme).dark;
  useAppearance.setState(isDark ? { darkTheme: theme } : { lightTheme: theme });
  await savePrefs(isDark ? { dark_theme: theme } : { light_theme: theme });
}

export function setDensity(density: Density): Promise<void> {
  useAppearance.setState({ density });
  return savePrefs({ density });
}

/** Shows a custom density's sizes while they are being chosen. Saving them is for later. */
export const setSizes = (sizes: Partial<Pick<Appearance, "densityPct" | "densitySpace">>): void => useAppearance.setState(sizes);

export function setFont(font: Font, fontName = useAppearance.getState().fontName): Promise<void> {
  useAppearance.setState({ font, fontName });
  return savePrefs({ font, font_name: fontName });
}
