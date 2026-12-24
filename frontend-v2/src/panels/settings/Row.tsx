import { ArrowCounterClockwise } from "@phosphor-icons/react";
import { createContext, type ReactNode, use, useLayoutEffect } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/ui/cn";
import { find } from "@/ui/find";
import { notify } from "@/ui/notice";
import { Note } from "@/ui/parts";
import { Control } from "./controls";
import { fieldOf, isKey, type Key, type SectionId } from "./fields";
import { useNames } from "./names";
import { resetSettings, useChanged, useKnown, useValue } from "./values";

/** What is searched for in Settings, and who answers. */
export interface Search {
  text: string;
  /** Every setting that differs from what it came with, instead of a text. */
  changed: boolean;
}
export const Searching = createContext<{ search: Search | null; count: (section: SectionId) => () => void }>({ search: null, count: () => () => undefined });
/** The section a row stands in; `whole`: its own name was searched for, so all of it shows. */
export const InSection = createContext<{ id: SectionId; whole: boolean }>({ id: "general", whole: false });

const lower = (text: string) => text.toLowerCase();

/** The way back to what a setting came with. It shows while the row is pointed at, and only where there is one. */
function Reset({ keys, label, standard }: { keys: readonly Key[]; label: string; standard: string }) {
  const { t } = useTranslation("settings");
  const back = async () => {
    const { done, restart } = await resetSettings(keys);
    if (done) notify(t(restart ? "reset.oneRestart" : "reset.one"));
  };
  return (
    <button type="button" aria-label={t("reset.this", { name: label })} title={t("reset.thisTip", { value: standard })} onClick={() => void back()}
      className="tap invisible ml-1.5 inline-grid size-5 place-items-center rounded-md align-middle text-muted group-hover/row:visible group-focus-within/row:visible hover:bg-hover hover:text-fg touch:visible">
      <ArrowCounterClockwise size={13} />
    </button>
  );
}

/**
 * One setting: its name, its control, and a line about it. The texts and the control come from its
 * name; `children` is a control of its own. While something is searched for, it shows when it matches.
 */
export function Row({ name, also = [], children, note, below, stacked, hint }: {
  name: Key | (string & {});
  /** Other settings this row holds. */
  also?: readonly Key[];
  children?: ReactNode;
  /** Instead of its own line; null for none. */
  note?: ReactNode;
  /** Under the line. */
  below?: ReactNode;
  /** The control has a line to itself. */
  stacked?: boolean;
  /** Beside the name. */
  hint?: ReactNode;
}) {
  const { t } = useTranslation("settings");
  const { labelOf, noteOf, choicesOf, standardOf } = useNames();
  const { search, count } = use(Searching);
  const { id, whole } = use(InSection);
  const keys = [...(isKey(name) ? [name] : []), ...also];
  const changed = useChanged(keys);
  const known = useKnown(keys);
  const label = labelOf(name);
  const line = note === undefined ? noteOf(name) : note;
  const words = lower([label, noteOf(name), ...keys.flatMap((key) => [labelOf(key), ...choicesOf(key)])].join(" "));
  const shows = known && (!search || (search.changed ? changed.length > 0 : whole || find(words, search.text).tier > 0));
  useLayoutEffect(() => (search && shows ? count(id) : undefined), [search, shows, count, id]);
  if (!shows) return null;
  const restart = keys.some((key) => fieldOf(key).restart);
  return (
    <div data-setting={name} className="group/row">
      <div className={cn("flex gap-x-3 gap-y-2", stacked ? "flex-col" : "flex-wrap items-center justify-between")}>
        <span className="min-h-5 max-w-full">
          <span className="font-medium">{label}</span>{hint}{restart && <span className="ml-1.5 text-(length:--fs-xs) text-warn">{t("restart")}</span>}
          {changed.length > 0 && <Reset keys={changed} label={label} standard={changed.map(standardOf).join(", ")} />}
        </span>
        {children ?? (isKey(name) && <Setting name={name} />)}
      </div>
      {line && <Note className="mt-1">{line}</Note>}
      {below}
    </div>
  );
}

/** The control of one setting, without its name. */
export function Setting({ name, shown, ...rest }: Omit<React.ComponentProps<typeof Control>, "value"> & { /** What it says instead of what is saved. */ shown?: unknown }) {
  const { value } = useValue(name);
  return <Control {...rest} name={name} value={shown ?? value} />;
}

/** What only makes sense between the rows; a search shows rows alone. */
export const Between = ({ children }: { children: ReactNode }) => (use(Searching).search ? null : children);

/** The name of a group of rows. */
export const Group = ({ children, first }: { children: ReactNode; first?: boolean }) => (
  <Between><h3 className={cn("text-xs font-semibold", !first && "border-t border-bd-soft pt-4")}>{children}</h3></Between>
);
