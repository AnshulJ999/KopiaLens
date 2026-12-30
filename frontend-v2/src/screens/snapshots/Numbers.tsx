import { CaretDown } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { type Count, COUNTS, type Counts, type Tried, triedOf } from "@/data/retention";
import { KEEPS, keepFields } from "@/screens/newbackup/plan";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { DropMenu } from "@/ui/menu/DropMenu";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyInfo } from "@/ui/notice";
import { LateInput } from "@/ui/parts";
import { useKeptLayout } from "@/ui/table/layouts";

interface Props {
  tried: Tried;
  onTry: (tried: Tried) => void;
  /** What is in force. A count that differs between folders is null; undefined while unknown. */
  inForce: Readonly<Record<Count, number | null>> | undefined;
  /** Where the counts in force come from, at the end of their row. */
  from?: ReactNode;
}

const READY = Object.keys(KEEPS) as (keyof typeof KEEPS)[];
const same = (a: Tried, b: Tried) => COUNTS.every((c) => a[c] === b[c]);
const counts = (latest: number, hourly: number, daily: number, weekly: number, monthly: number, annual: number): Counts => ({ latest, hourly, daily, weekly, monthly, annual });
/** Ways to keep that people know from elsewhere: what a new kopia repository starts with, and the usual advice for one backup a day. */
const USUAL = { kopia: counts(10, 48, 7, 4, 24, 3), light: counts(10, 0, 7, 4, 12, 0) } as const;
const inShort = (some: Tried) => COUNTS.map((c) => some[c] ?? "–").join(" / ");

interface Presets { version: 1; list: { name: string; counts: Tried }[] }
/** The user's own numbers under a name, for every repository. */
function usePresets(now: Tried, onTry: (tried: Tried) => void): MenuEntry[] {
  const { t } = useTranslation("simulate");
  const [kept, keep] = useKeptLayout<Presets>("retentions");
  const list = kept?.list ?? [];
  const save = async () => {
    const answer = await ask({ title: t("start.save"), confirm: t("start.confirm"), facts: [[t("numbers"), inShort(now)]], input: { label: t("start.name"), value: "" } });
    const name = String(answer?.value ?? "").trim();
    if (!name) return;
    keep((before) => ({ version: 1, list: [...(before?.list ?? []).filter((p) => p.name !== name), { name, counts: now }].toSorted((a, b) => a.name.localeCompare(b.name)) }));
    notifyInfo(t("start.saved", { name }));
  };
  const remove = async ({ name, counts: numbers }: Presets["list"][number]) => {
    const yes = await ask({ title: t("start.askRemove", { name }), confirm: t("start.removeOne"), facts: [[t("numbers"), inShort(numbers)]] });
    if (yes) keep((before) => ({ version: 1, list: (before?.list ?? []).filter((x) => x.name !== name) }));
  };
  return [
    { heading: t("start.own") },
    ...list.map((p): MenuEntry => ({ id: `own-${p.name}`, label: p.name, aside: inShort(p.counts), testId: "own-preset", run: () => onTry(p.counts) })),
    { id: "save-preset", label: `${t("start.save")}…`, testId: "save-preset", run: () => void save() },
    ...(list.length ? [{
      id: "remove-preset", label: t("start.remove"), testId: "remove-preset",
      more: list.map((p): MenuEntry => ({ id: p.name, label: p.name, testId: "remove-one", run: () => void remove(p) })),
    }] : []),
  ];
}

/** The six counts, those in force above the ones to try. An empty box means "as it is now". */
export function Numbers({ tried, onTry, inForce, from }: Props) {
  const { t } = useTranslation(["simulate", "newbackup"]);
  const set = (count: Count, text: string) => {
    const { [count]: _before, ...others } = tried;
    const n = Math.max(0, Math.round(Number(text)));
    onTry(text.trim() === "" || Number.isNaN(n) ? others : { ...others, [count]: n });
  };
  const ready = READY.map((id) => ({ id, counts: triedOf(keepFields(id, "hour")) }));
  const own = usePresets(Object.fromEntries(COUNTS.flatMap((c) => { const n = tried[c] ?? inForce?.[c]; return typeof n === "number" ? [[c, n]] : []; })), onTry);
  return (
    <fieldset aria-label={t("simulate:numbers")} className="flex flex-wrap items-end gap-x-2 gap-y-2">
      <span className="flex flex-col text-xs text-muted phone:hidden"><span>&nbsp;</span><span className="leading-6">{t("simulate:inForce")}</span><span className="leading-(--ctl-h)">{t("simulate:yourTry")}</span></span>
      {COUNTS.map((count) => {
        const now = inForce?.[count];
        const isOther = tried[count] !== undefined && tried[count] !== now;
        return (
          <label key={count} className="flex w-16 flex-col text-xs phone:w-[calc((100%-1rem)/3)]">
            <span className="text-muted">{t(`simulate:rules.${count}`)}</span>
            <span data-testid={`in-force-${count}`} className="px-2 leading-6 tabular-nums"><span className="hidden text-muted phone:inline">{t("simulate:now")} </span>{now === undefined ? "…" : now ?? <span className="text-muted">{t("simulate:differs")}</span>}</span>
            <LateInput type="number" min={0} value={tried[count] === undefined ? "" : String(tried[count])} placeholder={now === null || now === undefined ? "–" : String(now)} onCommit={(text) => set(count, text)} data-testid={`simulate-${count}`}
              aria-label={`${t("simulate:yourTry")}: ${t(`simulate:rules.${count}`)}`} className={cn("h-(--ctl-h) bg-surface text-(length:--fs-sm) tabular-nums placeholder:text-faint", isOther && "border-link")} />
          </label>
        );
      })}
      <span className="flex flex-col text-xs phone:w-full">
        <span className="leading-6 text-muted">{from}</span>
        <DropMenu button={<Button data-testid="start-from">{t("simulate:startFrom")}<CaretDown size={12} className="text-muted" /></Button>} entries={[
          { id: "now", label: t("simulate:start.now"), checked: !COUNTS.some((c) => tried[c] !== undefined), run: () => onTry({}) },
          ...ready.map(({ id, counts }) => ({ id, label: t(`newbackup:keep.${id}.name`), aside: COUNTS.map((c) => counts[c] ?? 0).join(" / "), checked: same(tried, counts), run: () => onTry(counts) })),
          ...(["kopia", "light"] as const).map((id) => ({ id, label: t(`simulate:start.${id}`), aside: inShort(USUAL[id]), checked: same(tried, USUAL[id]), run: () => onTry(USUAL[id]) })),
          ...own,
        ]} />
      </span>
    </fieldset>
  );
}

/** Whether a try is anything else than what is in force. */
export const isDifferent = (tried: Tried, inForce: Counts): boolean => COUNTS.some((c) => tried[c] !== undefined && tried[c] !== inForce[c]);
export const shortOf = (counts: Counts): string => COUNTS.map((c) => counts[c]).join(" / ");
