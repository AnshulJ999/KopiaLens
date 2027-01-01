import { useTranslation } from "react-i18next";
import type { Answer } from "@/api/schema";
import * as format from "@/format/format";
import { useStyles } from "@/format/styles";

export type Field = Answer<"/api/policies/meta", "get">["fields"][number];
export type Resolved = Answer<"/api/policies/resolve", "post">;

/** One value inside a policy, by its path: "retention.keepLatest". */
export function valueAt(policy: unknown, path: string): unknown {
  let at = policy;
  for (const part of path.split(".")) {
    if (typeof at !== "object" || at === null || !(part in at)) return undefined;
    at = (at as Record<string, unknown>)[part];
  }
  return at;
}

export interface TimeOfDay { hour: number; min: number }
export interface Script { path?: string; script?: string; args?: string[]; timeout?: number; mode?: string }

const two = (n: number) => String(n).padStart(2, "0");
export const clock = ({ hour, min }: TimeOfDay): string => `${two(hour)}:${two(min)}`;
export function readClock(text: string): TimeOfDay | null {
  const [, hour, min] = /^(\d{1,2}):(\d{2})$/.exec(text.trim()) ?? [];
  return hour === undefined || min === undefined || Number(hour) > 23 || Number(min) > 59 ? null : { hour: Number(hour), min: Number(min) };
}

export const INTERVALS = [600, 900, 1800, 3600, 7200, 10_800, 21_600, 43_200, 86_400, 172_800];
/** Two days and more in days, everything else in hours, minutes or seconds. */
export function intervalOf(seconds: number): { unit: "day" | "hour" | "minute" | "second"; count: number } {
  if (seconds >= 172_800 && seconds % 86_400 === 0) return { unit: "day", count: seconds / 86_400 };
  if (seconds % 3600 === 0) return { unit: "hour", count: seconds / 3600 };
  return seconds % 60 === 0 ? { unit: "minute", count: seconds / 60 } : { unit: "second", count: seconds };
}

export interface SizeUnit { name: string; bytes: number }
export function useSizeUnits(): SizeUnit[] {
  const { binarySizes } = useStyles();
  return (binarySizes ? ["KiB", "MiB", "GiB", "TiB"] : ["KB", "MB", "GB", "TB"]).map((name, i) => ({ name, bytes: (binarySizes ? 1024 : 1000) ** (i + 1) }));
}
/** A size as a number and the largest unit it comes out even in. */
export function inUnits(bytes: number, units: readonly SizeUnit[]): { amount: string; unit: SizeUnit | undefined } {
  const falling = units.toReversed();
  const unit = falling.find((u) => bytes >= u.bytes && bytes % (u.bytes / 10) === 0) ?? falling.find((u) => bytes >= u.bytes) ?? units[1];
  return { amount: String(Math.round((bytes / (unit?.bytes ?? 1)) * 100) / 100), unit };
}

export const isEmpty = (value: unknown): boolean => value === undefined || value === null || (Array.isArray(value) && value.length === 0);

/** How a policy's values read. */
export function useShown() {
  const { t } = useTranslation("policy");
  const every = (seconds: number): string => { const { unit, count } = intervalOf(seconds); return t(`every.${unit}`, { count }); };
  const shown = (field: Pick<Field, "type" | "path" | "default">, given: unknown): string => {
    const value = isEmpty(given) && !Array.isArray(given) && field.default !== undefined ? field.default : given;
    if (isEmpty(value)) {
      if (field.type === "flag") return t("value.off");
      if (field.path === "splitter.algorithm") return t("value.repoDefault");
      return t(field.path === "upload.maxParallelFileReads" ? "value.automatic" : "value.notSet");
    }
    switch (field.type) {
      case "bool": return t(value ? "value.yes" : "value.no");
      case "flag": return t(value ? "value.on" : "value.off");
      case "bytes": return format.size(value as number);
      case "interval": return every(value as number);
      case "tod": return (value as TimeOfDay[]).map(clock).join(", ");
      case "cron": case "strlist": return (value as string[]).join(", ");
      case "vss": return t(value === 1 ? "value.always" : value === 2 ? "value.whenAvailable" : "value.never");
      case "action": { const script = value as Script; return script.script ? t("value.embedded") : [script.path, ...(script.args ?? [])].join(" "); }
      default: return String(value);
    }
  };
  /** A cron line in words, with its times in the chosen clock style. Empty when nobody can say. */
  const cronWords = ({ meaning }: { meaning: string }): string => (!meaning || meaning === "Custom schedule" ? "" : meaning.replace(/\b([01]?\d|2[0-3]):([0-5]\d)\b/g, (_, hour: string, min: string) => {
    const at = new Date();
    at.setHours(Number(hour), Number(min), 0, 0);
    return format.clock(at);
  }));
  return { shown, every, cronWords };
}

const KEPT = [["keepLatest", "latest"], ["keepHourly", "hourly"], ["keepDaily", "daily"], ["keepWeekly", "weekly"], ["keepMonthly", "monthly"], ["keepAnnual", "yearly"]] as const;

/** What a policy keeps and when it runs, in a line each. */
export function useSummary() {
  const { t } = useTranslation("policy");
  const { every, cronWords, shown } = useShown();
  const retention = ({ effective }: Resolved): string => {
    const parts = KEPT.flatMap(([key, word]) => { const count = valueAt(effective, `retention.${key}`); return count ? [`${String(count)} ${t(`kept.${word}`)}`] : []; });
    return parts.length ? t("kept.keeps", { what: parts.join(", ") }) : t("kept.everything");
  };
  const schedule = ({ effective, cron }: Resolved): string => {
    if (valueAt(effective, "scheduling.manual")) return t("runs.manual");
    const seconds = valueAt(effective, "scheduling.intervalSeconds") as number | undefined;
    const times = (valueAt(effective, "scheduling.timeOfDay") ?? []) as TimeOfDay[];
    // Only a policy's own lines come with their meaning; inherited ones are shown as they are written.
    const lines = cron.length ? cron : ((valueAt(effective, "scheduling.cron") ?? []) as string[]).map((line) => ({ line: line.trim(), meaning: "" }));
    const parts = [
      ...(seconds ? [every(seconds)] : []), ...(times.length ? [t("runs.at", { times: shown({ type: "tod", path: "" }, times) })] : []), ...lines.map((c) => cronWords(c) || t("runs.cron", { line: c.line })),
    ];
    return parts.join(" · ") || t("runs.never");
  };
  return { retention, schedule };
}
