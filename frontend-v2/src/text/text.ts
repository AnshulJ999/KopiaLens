import type { ParseKeys } from "i18next";
import { i18next } from "./i18n";
import type Resources from "./resources.gen";

/** The name of a text, with its file: "actions:snapshotNow". */
export type TextKey = ParseKeys<(keyof Resources)[]>;

/** A text to show later: definitions of columns and actions carry these, never finished sentences. */
export interface Text {
  key: TextKey;
  values?: Record<string, string | number>;
}

/** The finished sentence. Inside a component, `useTranslation` follows a language change by itself. */
export const say = ({ key, values }: Text): string =>
  (i18next.t as unknown as (key: string, values?: Record<string, string | number>) => string)(key, values);
