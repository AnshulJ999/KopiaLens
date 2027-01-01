import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { ServedSettings, Settings } from "@/api/shapes";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { helpQuery } from "@/data/help";
import { stylesFrom, useStyles } from "@/format/styles";
import { setDensity, setFont, setSizes, setTheme, type Density, type Font, type Theme } from "@/look/appearance";
import { i18next } from "@/text/i18n";
import { notify, notifyFailure } from "@/ui/notice";
import { type Field, fieldOf, type Key } from "./fields";

export const defaultsQuery = queryOptions({
  queryKey: appKey("setting-defaults"),
  queryFn: ({ signal }) => api.get("/api/settings/defaults", { signal }),
  staleTime: Infinity,
});

/** The settings as they are saved. */
export const useSaved = (): ServedSettings | undefined => useQuery({ ...appQuery, select: (s) => s.settings as unknown as ServedSettings }).data;

type All = ServedSettings | Settings;
export function valueIn(settings: All | undefined, key: Key): unknown {
  if (!settings) return undefined;
  const { at } = fieldOf(key);
  return (at === "top" ? settings as Record<string, unknown> : at === "backblaze" ? settings.backblaze as Record<string, unknown> : settings.kopialens as Record<string, unknown>)[key];
}

/** Whether this server knows a setting: older and newer ones have some of their own. Until its answer is there, it does. */
export function useKnown(keys: readonly Key[]): boolean {
  const { data: defaults } = useQuery(defaultsQuery);
  return !defaults || !keys.length || keys.some((key) => valueIn(defaults, key) !== undefined || fieldOf(key).otherwise !== undefined);
}

/** "12" and 12 are the same choice, and an empty list the same as none. */
const plain = (value: unknown): string => (Array.isArray(value) ? JSON.stringify(value) : value === undefined || value === null ? "" : String(value));
export const isSame = (a: unknown, b: unknown): boolean => plain(a) === plain(b);

/** Its value, and whether that is another one than it came with. */
export function useValue(key: Key): { value: unknown; standard: unknown; isChanged: boolean } {
  const saved = valueIn(useSaved(), key);
  const { data: defaults } = useQuery(defaultsQuery);
  const standard = valueIn(defaults, key);
  return { value: saved ?? standard ?? fieldOf(key).otherwise, standard, isChanged: defaults !== undefined && standard !== undefined && saved !== undefined && !isSame(saved, standard) };
}

/** Which of `keys` differ from what they came with. */
export function useChanged(keys: readonly Key[]): Key[] {
  const saved = useSaved();
  const { data: defaults } = useQuery(defaultsQuery);
  if (!saved || !defaults) return [];
  // The two sizes of a custom density do nothing in another one.
  const custom = saved.kopialens.density === "custom";
  return keys.filter((key) => {
    if (!custom && (key === "density_pct" || key === "density_space")) return false;
    const [now, standard] = [valueIn(saved, key), valueIn(defaults, key)];
    return now !== undefined && standard !== undefined && !isSame(now, standard);
  });
}

function tidy(field: Field, value: unknown): unknown {
  switch (field.kind) {
    case "switch": return !!value;
    case "time": return Math.max(field.min ?? 0, Math.round(Number(value) || 0));
    case "number": return Math.min(field.max ?? Infinity, Math.max(field.min ?? 0, Math.round(Number(value) || 0)));
    case "list": return Array.isArray(value) ? value : String(value ?? "").split(",").map((part) => part.trim()).filter(Boolean);
    case "text": return String(value ?? "").trim();
    case "pick": return field.of.find((choice) => String(choice) === String(value)) ?? field.of[0];
  }
}

/** What some settings change on the page itself. */
const paint = (key: Key, value: unknown): void => {
  const page = document.documentElement;
  if (key === "file_icons") page.dataset.fileicons = String(value);
  if (key === "sort_arrows") page.dataset.sortarrows = String(value);
  if (key === "density_pct" || key === "density_space") setSizes({ [key === "density_pct" ? "densityPct" : "densitySpace"]: Number(value) });
};
const FORMATS: ReadonlySet<Key> = new Set(["number_style", "byte_units", "date_style", "clock", "time_format"]);
/** These have a setter that keeps something beside them, and saves by itself. */
const OWN: Partial<Record<Key, (value: string) => Promise<void>>> = {
  theme: (value) => setTheme(value as Theme),
  density: (value) => setDensity(value as Density),
  font: (value) => setFont(value as Font),
};

/** Another channel can have a newer version waiting. The header says so; without one there is nothing to say. */
async function lookForUpdate(): Promise<void> {
  if (!queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens?.update_check) return;
  const { update } = await api.post("/api/help/check-updates");
  queryClient.setQueryData(helpQuery.queryKey, (help) => help && { ...help, update });
}

function reloadWhatFollows(key: Key): void {
  const again = (...queryKey: string[]) => void queryClient.invalidateQueries({ queryKey });
  if (key.startsWith("disk_") || key === "es_path") { again("app", "disk-lookup"); again("excluded"); }
  if (key === "excluded_tolerance") again("excluded");
  if (key === "update_check" || key === "usage_stats" || key === "update_channel") again("app", "usage-preview");
  if (key === "update_channel") void lookForUpdate().catch(() => { /* the next daily check finds it */ });
  if (key === "bzdata_path" || key === "computer") { again("backblaze"); again("app", "repo-admin"); again("excluded"); }
}

const withValue = (settings: ServedSettings, key: Key, value: unknown): ServedSettings => {
  const { at } = fieldOf(key);
  if (at === "top") return { ...settings, [key]: value };
  const block = at ?? "kopialens";
  return { ...settings, [block]: { ...settings[block], [key]: value } };
};

/** Saves one setting, and nothing but that one. When the server refuses it, all is as before and the reason is thrown. Whether there was anything to save. */
export async function storeSetting(key: Key, typed: unknown): Promise<boolean> {
  const field = fieldOf(key);
  const value = tidy(field, typed);
  const before = await queryClient.ensureQueryData(appQuery);
  const settings = before.settings as unknown as ServedSettings;
  if (isSame(valueIn(settings, key), value)) return false;
  try {
    const own = OWN[key];
    if (own) await own(String(value));
    else {
      const next = withValue(settings, key, value);
      paint(key, value);
      queryClient.setQueryData(appQuery.queryKey, { ...before, settings: next as unknown as typeof before.settings });
      if (FORMATS.has(key)) useStyles.setState(stylesFrom(next.kopialens));
      await api.post("/api/settings", field.at === "top" ? { [key]: value } : { [field.at ?? "kopialens"]: { [key]: value } });
    }
  } catch (error) {
    paint(key, valueIn(settings, key));
    queryClient.setQueryData(appQuery.queryKey, before);
    if (FORMATS.has(key)) useStyles.setState(stylesFrom(settings.kopialens));
    throw error;
  }
  reloadWhatFollows(key);
  return true;
}

/** The same, and says how it went. `quiet`: whoever asked says that it is saved. */
export async function saveSetting(key: Key, typed: unknown, quiet = false): Promise<boolean> {
  const field = fieldOf(key);
  try {
    if (!await storeSetting(key, typed)) return true;
  } catch (error) {
    notifyFailure(error);
    return false;
  }
  if (!quiet && !field.seen) notify(i18next.t(field.restart ? "settings:saved.restart" : field.reload ? "settings:saved.reload" : "settings:saved.plain"));
  return true;
}

/** Puts settings back to what they came with. */
export async function resetSettings(keys: readonly Key[]): Promise<{ done: number; restart: boolean }> {
  const defaults = await queryClient.ensureQueryData(defaultsQuery);
  let [done, restart] = [0, false];
  for (const key of keys) {
    if (await saveSetting(key, valueIn(defaults, key), true)) {
      done += 1;
      restart ||= !!fieldOf(key).restart;
    }
  }
  return { done, restart };
}
