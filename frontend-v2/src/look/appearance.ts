import { create } from "zustand";
import { stylesFrom, useStyles } from "@/format/styles";
import { savePrefs } from "@/state/prefs";

/** The themes of css/tokens.css. `swatch` paints the choice in a picker. */
export const THEMES = [
  { id: "daylight", dark: false, swatch: "#ffffff" },
  { id: "parchment", dark: false, swatch: "#faf8f4" },
  { id: "slate", dark: false, swatch: "#f4f6f8" },
  { id: "lilac", dark: false, swatch: "#f6f4f8" },
  { id: "kopia", dark: false, swatch: "linear-gradient(135deg, #f4f8fe 60%, #2a7fff 60%)" },
  { id: "sky", dark: false, swatch: "linear-gradient(135deg, #f3fafe 60%, #7dd3fc 60%)" },
  { id: "teal", dark: false, swatch: "linear-gradient(135deg, #f3faf8 60%, #0f766e 60%)" },
  { id: "ember", dark: true, swatch: "#1c1917" },
  { id: "midnight", dark: true, swatch: "#111827" },
  { id: "obsidian", dark: true, swatch: "#000000" },
  { id: "lens", dark: true, swatch: "linear-gradient(135deg, #101918 60%, #2dd4bf 60%)" },
  { id: "graphite", dark: true, swatch: "#18191c" },
  { id: "ink", dark: true, swatch: "#11141b" },
] as const;

export type ThemeId = (typeof THEMES)[number]["id"];
export type Theme = ThemeId | "system";
export const DENSITIES = ["comfortable", "normal", "compact", "dense", "custom"] as const;
export type Density = (typeof DENSITIES)[number];
export const FONTS = ["inter", "geist", "plex", "system"] as const;
export type Font = (typeof FONTS)[number];

interface Appearance {
  theme: Theme;
  /** What "system" and the quick switch turn to. */
  lightTheme: ThemeId;
  darkTheme: ThemeId;
  density: Density;
  /** A custom density: the size of text, and of the space around things, in percent. */
  densityPct: number;
  densitySpace: number;
  font: Font;
}

const page = document.documentElement;
const osDark = window.matchMedia("(prefers-color-scheme: dark)");
const statusBar = document.querySelector("meta[name=theme-color]");

const oneOf = <T extends string>(values: readonly T[], value: unknown, fallback: T): T =>
  values.includes(value as T) ? (value as T) : fallback;
const themeIds = THEMES.map((t) => t.id);
const isDark = (id: ThemeId) => THEMES.some((t) => t.id === id && t.dark);

// The server stamped the saved look onto <html>, so the first paint is already right.
export const useAppearance = create<Appearance>()(() => ({
  theme: oneOf<Theme>([...themeIds, "system"], page.dataset.theme, "system"),
  lightTheme: "daylight",
  darkTheme: "lens",
  density: oneOf(DENSITIES, page.dataset.density, "normal"),
  densityPct: Number(page.style.getPropertyValue("--kl-density-pct")) || 100,
  densitySpace: Number(page.style.getPropertyValue("--kl-density-space")) || 100,
  font: oneOf(FONTS, page.dataset.font, "inter"),
}));

function paint({ theme, lightTheme, darkTheme, density, densityPct, densitySpace, font }: Appearance): void {
  const shown = theme === "system" ? (osDark.matches ? darkTheme : lightTheme) : theme;
  page.dataset.theme = shown;
  page.classList.toggle("dark", isDark(shown));
  page.dataset.density = density;
  for (const [name, percent] of [["--kl-density-pct", densityPct], ["--kl-density-space", densitySpace]] as const) {
    if (density === "custom") page.style.setProperty(name, String(percent));
    else page.style.removeProperty(name);
  }
  page.dataset.font = font;
  // A phone's status bar goes on in the colour of the header below it.
  statusBar?.setAttribute("content", getComputedStyle(page).getPropertyValue("--chrome").trim());
}

let started = false;

/** Takes over from the server's stamp once the saved settings are here. Later calls do nothing. */
export function startAppearance(saved: Record<string, unknown>): void {
  if (started) return;
  started = true;
  useAppearance.setState({
    lightTheme: oneOf(themeIds, saved.light_theme, "daylight"),
    darkTheme: oneOf(themeIds, saved.dark_theme, "lens"),
    densityPct: Number(saved.density_pct) || 100,
    densitySpace: Number(saved.density_space) || 100,
  });
  useStyles.setState(stylesFrom(saved));
  paint(useAppearance.getState());
}
useAppearance.subscribe(paint);
osDark.addEventListener("change", () => paint(useAppearance.getState()));

export function setTheme(theme: Theme): Promise<void> {
  if (theme === "system") {
    useAppearance.setState({ theme });
    return savePrefs({ theme });
  }
  const side = isDark(theme) ? "darkTheme" : "lightTheme";
  useAppearance.setState({ theme, [side]: theme });
  return savePrefs({ theme, [side === "darkTheme" ? "dark_theme" : "light_theme"]: theme });
}

/** The header's button: between the light and the dark theme used last. */
export function switchSide(): Promise<void> {
  const { lightTheme, darkTheme } = useAppearance.getState();
  return setTheme(page.classList.contains("dark") ? lightTheme : darkTheme);
}

export function setDensity(density: Density): Promise<void> {
  useAppearance.setState({ density });
  return savePrefs({ density });
}

/** Shows a custom density's sizes while they are being chosen. Saving them is for later. */
export const setSizes = (sizes: Partial<Pick<Appearance, "densityPct" | "densitySpace">>): void => useAppearance.setState(sizes);

export function setFont(font: Font): Promise<void> {
  useAppearance.setState({ font });
  return savePrefs({ font });
}
