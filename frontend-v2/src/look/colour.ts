/** Sums with colours, all written as "#rrggbb". */

export const isHex = (value: unknown): value is string => typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value);

const channels = (hex: string): number[] => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const written = (rgb: readonly number[]): string => `#${rgb.map((c) => Math.round(Math.min(255, Math.max(0, c))).toString(16).padStart(2, "0")).join("")}`;

/** `percent` of one colour in another. */
export function mix(a: string, percent: number, b: string): string {
  const other = channels(b);
  return written(channels(a).map((c, i) => c * percent / 100 + (other[i] ?? 0) * (1 - percent / 100)));
}

/** White, black, and the greys between them, a hint of a hue included. */
export function isGrey(hex: string): boolean {
  const rgb = channels(hex);
  return Math.max(...rgb) - Math.min(...rgb) < 20;
}

/** The same hue, strong and light: a mint for a deep teal. */
export function bright(hex: string): string {
  const [r = 0, g = 0, b = 0] = channels(hex).map((c) => c / 255);
  const [most, least] = [Math.max(r, g, b), Math.min(r, g, b)];
  const range = most - least;
  if (range < 0.04) return "#e7e5e4";
  const hue = (most === r ? (g - b) / range + 6 : most === g ? (b - r) / range + 2 : (r - g) / range + 4) % 6;
  const [saturation, lightness] = [0.85, 0.78];
  const chroma = (1 - Math.abs(2 * lightness - 1)) * saturation;
  const at = (n: number) => { const k = (n + hue * 2) % 12; return (lightness - chroma / 2 * Math.max(-1, Math.min(k - 3, 9 - k, 1))) * 255; };
  return written([at(0), at(8), at(4)]);
}

/** Lightness as WCAG 2 has it. */
function luminance(hex: string): number {
  const [r = 0, g = 0, b = 0] = channels(hex).map((c) => { const v = c / 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
/** From 1 (the same) to 21 (black on white). */
export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** Lightness as the draft of WCAG 3 (APCA) sees it. WCAG 2 picks dark text on middle blues, where white reads better. */
function perceived(hex: string): number {
  const [r = 0, g = 0, b = 0] = channels(hex).map((c) => (c / 255) ** 2.4);
  const y = 0.2126729 * r + 0.7151522 * g + 0.072175 * b;
  return y < 0.022 ? y + (0.022 - y) ** 1.414 : y;
}
function strength(text: string, ground: string): number {
  const [t, g] = [perceived(text), perceived(ground)];
  return Math.abs(g > t ? g ** 0.56 - t ** 0.57 : g ** 0.65 - t ** 0.62);
}
/** Whether white reads better on this colour than a dark text. */
export const wantsWhite = (ground: string): boolean => contrast("#ffffff", ground) >= 3 && strength("#ffffff", ground) >= strength("#1f2328", ground);
/** Text on a colour: white, or a dark shade of `hue`. */
export const textOn = (ground: string, hue: string): string => (wantsWhite(ground) ? "#ffffff" : readable(mix(hue, isGrey(hue) ? 6 : 45, "#080c0c"), ground, 7));

/** The colour itself where it can be read on this ground, else as much darker or lighter as it takes. */
export function readable(colour: string, ground: string, least = 4.5): string {
  const toward = wantsWhite(ground) ? "#ffffff" : "#000000";
  for (let percent = 100; percent > 0; percent -= 5) {
    const next = mix(colour, percent, toward);
    if (contrast(next, ground) >= least) return next;
  }
  return toward;
}
