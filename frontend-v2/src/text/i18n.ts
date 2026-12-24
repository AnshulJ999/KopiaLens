import i18next, { type FormatterModule } from "i18next";
import { initReactI18next } from "react-i18next";
import type Resources from "./resources.gen";

declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: "common";
    resources: Resources;
  }
}

// One file per screen in en/. Another language is a folder beside it with the same files; a text it
// lacks shows in English.
const files = import.meta.glob<Record<string, unknown>>("./en/*.json", { eager: true, import: "default" });
const english = Object.fromEntries(
  Object.entries(files).map(([file, texts]) => [file.slice("./en/".length, -".json".length), texts]),
);

/** A made-up language with every text about a third longer, to check that layouts take translations. */
function stretched(value: unknown): unknown {
  if (typeof value === "string") return `[${value}${"~".repeat(Math.ceil(value.replace(/\{\{.*?\}\}/g, "").length / 3))}]`;
  return Object.fromEntries(Object.entries(value as object).map(([key, inner]) => [key, stretched(inner)]));
}
const wanted = import.meta.env.DEV ? new URLSearchParams(location.search).get("lang") : null;

// Every `{{count}}` in a text is written like the numbers around it. How that is comes from
// format/format.ts, which itself needs the texts.
let written: (count: number) => string = String;
export const writeCounts = (how: typeof written): void => { written = how; };
const counts: FormatterModule = {
  type: "formatter",
  init: () => { /* nothing to prepare */ },
  add: () => { /* the texts name no formats of their own */ },
  addCached: () => { /* nor any that would be kept */ },
  format: (value, _format, _lng, options) => (typeof value === "number" && options?.interpolationkey === "count" ? written(value) : value),
};

void i18next.use(counts).use(initReactI18next).init({
  lng: wanted === "stretched" ? "qps" : "en",
  fallbackLng: "en",
  defaultNS: "common",
  ns: Object.keys(english),
  resources: { en: english, ...(wanted === "stretched" && { qps: stretched(english) as typeof english }) },
  interpolation: { escapeValue: false, alwaysFormat: true }, // React escapes
});

export { i18next };
