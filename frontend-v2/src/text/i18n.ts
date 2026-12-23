import i18next from "i18next";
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

void i18next.use(initReactI18next).init({
  lng: wanted === "stretched" ? "qps" : "en",
  fallbackLng: "en",
  defaultNS: "common",
  ns: Object.keys(english),
  resources: { en: english, ...(wanted === "stretched" && { qps: stretched(english) as typeof english }) },
  interpolation: { escapeValue: false }, // React escapes
});

export { i18next };
