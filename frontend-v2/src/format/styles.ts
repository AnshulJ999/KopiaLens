import { create } from "zustand";
import { boot } from "@/boot";

/** How numbers, sizes, dates and times are written: Settings > Appearance, else this computer's own way. */
export interface Styles {
  numbers: string | undefined;
  dates: string | undefined;
  isoDates: boolean;
  hour12: boolean | undefined;
  binarySizes: boolean;
  /** "auto" counts back from now where a time says how fresh something is, and shows a date elsewhere. */
  times: "auto" | "relative" | "absolute";
}

interface ComputerFormats {
  /** The browser runs on the computer KopiaLens runs on, so that computer's formats are the user's. */
  local?: boolean;
  locale?: string;
  number?: string;
  date?: string;
  clock?: string;
}

const known = (tag: string | undefined): string | undefined => {
  try {
    return tag && Intl.getCanonicalLocales(tag).length ? tag : undefined;
  } catch {
    return undefined;
  }
};
const computer: ComputerFormats = (boot.formats as ComputerFormats).local ? (boot.formats as ComputerFormats) : {};
const computerLocale = known(computer.locale);

export function stylesFrom(saved: Record<string, unknown>): Styles {
  const numbers = ["en-US", "de-DE", "fr-FR", "en-IN"].includes(String(saved.number_style))
    ? String(saved.number_style) : known(computer.number) ?? computerLocale;
  const dates = ["dmy", "mdy", "iso"].includes(String(saved.date_style)) ? String(saved.date_style) : computer.date ?? "system";
  const clock = ["12", "24"].includes(String(saved.clock)) ? String(saved.clock) : computer.clock;
  return {
    numbers,
    dates: { dmy: "en-GB", mdy: "en-US" }[dates] ?? (dates === "system" ? computerLocale : undefined),
    isoDates: dates === "iso",
    hour12: clock === "12" ? true : clock === "24" ? false : undefined,
    binarySizes: saved.byte_units === "binary",
    times: saved.time_format === "relative" || saved.time_format === "absolute" ? saved.time_format : "auto",
  };
}

/**
 * The formatters read this store directly, so what they return is not tracked by React: the shell
 * uses it as the key of everything it shows, and a change draws the app anew.
 */
export const useStyles = create<Styles>()(() => stylesFrom({}));
