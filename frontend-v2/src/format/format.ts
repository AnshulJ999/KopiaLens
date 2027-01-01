import { i18next, writeCounts } from "@/text/i18n";
import { useStyles } from "./styles";

/** Building a formatter is far slower than using one, so each is built once per style. */
function kept<T>(build: (key: string) => T): (key: string) => T {
  const made = new Map<string, T>();
  return (key) => {
    let formatter = made.get(key);
    if (!formatter) made.set(key, (formatter = build(key)));
    return formatter;
  };
}
const styles = () => useStyles.getState();
const locale = (tag: string) => tag || undefined;

const decimals = kept((key) => {
  const [tag = "", digits] = key.split("|");
  return new Intl.NumberFormat(locale(tag), { minimumFractionDigits: Number(digits), maximumFractionDigits: Number(digits) });
});

/** A number with a fixed count of decimals: 1.5 or 1,5. */
export const fixed = (value: number, digits: number): string => decimals(`${styles().numbers ?? ""}|${digits}`).format(value);
export const count = (value: number): string => fixed(value, 0);
writeCounts(count);

export function size(bytes: number): string {
  if (bytes < 0) return `-${size(-bytes)}`;
  const { binarySizes } = styles();
  const step = binarySizes ? 1024 : 1000;
  const units = binarySizes ? ["KiB", "MiB", "GiB", "TiB"] : ["KB", "MB", "GB", "TB"];
  for (let i = 4; i >= 1; i--) {
    if (bytes >= step ** i) return `${fixed(bytes / step ** i, i >= 3 ? 2 : 1)} ${units[i - 1]}`;
  }
  return `${bytes} B`;
}

/** Accepts ISO text, or a number of seconds or milliseconds since 1970, told apart by their size. */
export const toDate = (time: string | number): Date =>
  new Date(typeof time === "number" && time < 1e12 ? time * 1000 : time);

const two = (n: number) => String(n).padStart(2, "0");
const isoDay = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
const DAY = { year: "numeric", month: "short", day: "numeric" } as const;

const dateFormats = kept((key) => {
  const [tag = "", what, h12] = key.split("|");
  const hour12 = h12 === "true" ? true : h12 === "false" ? false : undefined;
  const clock = { minute: "2-digit", ...(hour12 !== undefined && { hour12 }) } as const;
  if (what === "clock") return new Intl.DateTimeFormat(undefined, { hour: "2-digit", ...clock });
  if (what === "short") return new Intl.DateTimeFormat(locale(tag), { month: "short", day: "numeric" });
  if (what === "hour") return new Intl.DateTimeFormat(locale(tag), { hour: "numeric", ...clock });
  if (what === "weekday") return new Intl.DateTimeFormat(locale(tag), { weekday: "short", month: "short", day: "numeric", hour: "numeric", ...clock });
  return new Intl.DateTimeFormat(locale(tag), what === "day" ? DAY : { ...DAY, hour: "numeric", ...clock });
});

/** A date with its time. */
export function moment(time: string | number): string {
  const d = toDate(time);
  if (Number.isNaN(d.getTime())) return String(time).slice(0, 19);
  const { dates, isoDates, hour12 } = styles();
  if (isoDates) return `${isoDay(d)} ${dateFormats(`|clock|${hour12}`).format(d)}`;
  return dateFormats(`${dates ?? ""}|moment|${hour12}`).format(d);
}

/** A date with its time to choose it by: with the weekday, and the year only if it is another one. */
export function dayTime(time: string | number): string {
  const d = toDate(time);
  const { dates, isoDates, hour12 } = styles();
  return isoDates || d.getFullYear() !== new Date().getFullYear() ? moment(time) : dateFormats(`${dates ?? ""}|weekday|${hour12}`).format(d);
}

/** The time of day as it stands in such a date. */
export const hourOf = (time: string | number): string => hourIn(toDate(time));
const hourIn = (d: Date): string => dateFormats(`${styles().dates ?? ""}|hour|${styles().hour12}`).format(d);

const stamps = kept((key) => {
  const [tag = "", iso, h12] = key.split("|");
  const time = { hour: "numeric", minute: "2-digit", second: "2-digit", ...(h12 !== "undefined" && { hour12: h12 === "true" }) } as const;
  return new Intl.DateTimeFormat(iso === "true" ? undefined : locale(tag), iso === "true" ? time : { month: "short", day: "numeric", ...time });
});

/** A time to the second, as a log needs it. */
export function stamp(time: string | number): string {
  const d = toDate(time);
  if (Number.isNaN(d.getTime())) return String(time).slice(0, 19);
  const { dates, isoDates, hour12 } = styles();
  const text = stamps(`${dates ?? ""}|${!!isoDates}|${hour12}`).format(d);
  return isoDates ? `${isoDay(d)} ${text}` : text;
}

/** A time of day alone, written as it is in a date with its time. */
export const clock = (d: Date): string => (styles().isoDates ? dateFormats(`|clock|${styles().hour12}`).format(d) : hourIn(d));

/** A time of day that is kept as "22:00". */
export function timeOfDay(time: string): string {
  const [hours = 0, minutes = 0] = time.split(":").map(Number);
  return clock(new Date(2000, 0, 1, hours, minutes));
}

/** When something began that still goes on: the time alone if that was today. */
export function began(seconds: number): string {
  const at = toDate(seconds);
  return at.toDateString() === new Date().toDateString() ? clock(at) : moment(seconds);
}

/** A date alone. */
export function day(time: string | number): string {
  const d = /^\d{4}-\d{2}-\d{2}$/.test(String(time)) ? new Date(`${time}T00:00:00`) : toDate(time);
  if (Number.isNaN(d.getTime())) return String(time).slice(0, 10);
  const { dates, isoDates } = styles();
  return isoDates ? isoDay(d) : dateFormats(`${dates ?? ""}|day|`).format(d);
}

/** A day of this year: "Dec 21". */
export const shortDay = (d: Date): string => dateFormats(`${styles().dates ?? ""}|short|`).format(d);

const SPANS = [["year", 31_536_000], ["month", 2_592_000], ["day", 86_400], ["hour", 3600], ["minute", 60]] as const;
const relative = kept((language) => new Intl.RelativeTimeFormat(language, { numeric: "always" }));

/** How long ago, or how soon. */
export function ago(time: string | number, now: number = Date.now()): string {
  const d = toDate(time);
  if (Number.isNaN(d.getTime())) return String(time).slice(0, 19);
  const seconds = (d.getTime() - now) / 1000;
  for (const [unit, span] of SPANS) {
    if (Math.abs(seconds) >= span) return relative(i18next.language).format(Math.trunc(seconds / span), unit);
  }
  return i18next.t(seconds > 0 ? "format:soon" : "format:justNow");
}

/** What a time cell shows, and the other way of writing it for its tooltip. */
export function time(value: string | number, fresh = false, as?: "relative" | "absolute" | "both"): { shown: string; other: string } {
  if (as === "both") return { shown: `${moment(value)} · ${ago(value)}`, other: "" };
  const { times } = styles();
  const counted = as ? as === "relative" : times === "relative" || (times === "auto" && fresh);
  return counted ? { shown: ago(value), other: moment(value) } : { shown: moment(value), other: ago(value) };
}

/** How long something has been going on, for a figure that keeps counting: 42s, 6m 12s, 1h 5m. */
export function elapsed(seconds: number): string {
  const s = Math.max(0, Math.round(seconds || 0));
  const m = Math.floor(s / 60);
  if (s < 60) return i18next.t("format:elapsed.seconds", { s });
  if (m < 60) return i18next.t("format:elapsed.minutes", { m, s: s % 60 });
  return i18next.t("format:elapsed.hours", { h: Math.floor(m / 60), m: m % 60 });
}

/** How long something took: 0.4 s, 42 s, 6 m 12 s, 1 h 05 m. */
export function duration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "";
  if (seconds < 60) return i18next.t("format:seconds", { s: seconds < 10 ? fixed(seconds, 1) : count(seconds) });
  if (seconds < 3600) return i18next.t("format:minutes", { m: Math.floor(seconds / 60), s: two(Math.floor(seconds % 60)) });
  return i18next.t("format:hours", { h: Math.floor(seconds / 3600), m: two(Math.floor((seconds % 3600) / 60)) });
}
