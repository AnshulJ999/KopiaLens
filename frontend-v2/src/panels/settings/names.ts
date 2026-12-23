import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { THEMES } from "@/look/appearance";
import texts from "@/text/en/settings.json";
import { fieldOf, type Key } from "./fields";
import { defaultsQuery, valueIn } from "./values";

const has = (part: "labels" | "notes" | "empty", name: string): boolean => name in texts[part];
const CHOICES: Readonly<Record<string, Readonly<Record<string, string>>>> = texts.choices;
/** A dot in a text's name would mean one inside another. */
const asName = (id: string | number): string => String(id).replace(".", "_");

const LENGTHS = [["days", 86_400], ["hours", 3600], ["minutes", 60], ["seconds", 1]] as const;

/** The words of a setting: its name, the line about it, its choices, and what it comes with. */
export function useNames() {
  const { t } = useTranslation(["settings", "shell"]);
  const { data: defaults } = useQuery(defaultsQuery);
  // Each name is looked up in the file first, which the types can't see here.
  const text = t as unknown as (key: string) => string;

  const labelOf = (name: string): string => (has("labels", name) ? text(`labels.${name}`) : "");
  const noteOf = (name: string): string => (has("notes", name) ? text(`notes.${name}`) : "");
  const choiceOf = (key: Key, id: string | number): string => (CHOICES[key] && asName(id) in CHOICES[key] ? text(`choices.${key}.${asName(id)}`) : String(id));
  const choicesOf = (key: Key): string[] => {
    const field = fieldOf(key);
    return field.kind === "pick" ? field.of.map((id) => choiceOf(key, id)) : [];
  };
  const lengthOf = (seconds: number): string => {
    const [unit, size] = LENGTHS.find(([, s]) => seconds % s === 0) ?? LENGTHS[3];
    return seconds ? t(`lengths.${unit}`, { count: seconds / size }) : t("off");
  };
  /** What it comes with, said the way its control does. */
  const standardOf = (key: Key): string => {
    const field = fieldOf(key);
    const value = valueIn(defaults, key);
    if (key === "theme") return text(`shell:themes.${THEMES.some((x) => x.id === value) ? String(value) : "system"}`);
    if (key === "density_pct" || key === "density_space") return `${String(value)}%`;
    if (field.kind === "switch") return t(value ? "on" : "off");
    if (field.kind === "time") return lengthOf(Number(value));
    if (field.kind === "pick") return choiceOf(key, value as string);
    if (value === "" || (Array.isArray(value) && !value.length)) return has("empty", key) ? text(`empty.${key}`) : t("none");
    return typeof value === "number" ? format.count(value) : String(value);
  };
  return { labelOf, noteOf, choiceOf, choicesOf, standardOf };
}
