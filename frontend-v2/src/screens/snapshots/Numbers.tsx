import { CaretDown } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { type Count, COUNTS, type Counts, type Tried, triedOf } from "@/data/retention";
import { KEEPS, keepFields } from "@/screens/newbackup/plan";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { DropMenu } from "@/ui/menu/DropMenu";
import { LateInput } from "@/ui/parts";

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

/** The six counts, those in force above the ones to try. An empty box means "as it is now". */
export function Numbers({ tried, onTry, inForce, from }: Props) {
  const { t } = useTranslation(["simulate", "newbackup"]);
  const set = (count: Count, text: string) => {
    const { [count]: _before, ...others } = tried;
    const n = Math.max(0, Math.round(Number(text)));
    onTry(text.trim() === "" || Number.isNaN(n) ? others : { ...others, [count]: n });
  };
  const ready = READY.map((id) => ({ id, counts: triedOf(keepFields(id, "hour")) }));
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
        ]} />
      </span>
    </fieldset>
  );
}

/** Whether a try is anything else than what is in force. */
export const isDifferent = (tried: Tried, inForce: Counts): boolean => COUNTS.some((c) => tried[c] !== undefined && tried[c] !== inForce[c]);
export const shortOf = (counts: Counts): string => COUNTS.map((c) => counts[c]).join(" / ");
