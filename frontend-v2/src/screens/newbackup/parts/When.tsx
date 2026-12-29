import { CaretDown } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { PolicySummary } from "@/data/newSnapshot";
import { GLOBAL, targetOf } from "@/data/policies";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { usePolicyName } from "@/panels/exclude/names";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { Select, SavedInput } from "@/panels/settings/controls";
import { Estimate } from "@/panels/source/NewSnapshot";
import { usePolicyWords } from "@/panels/source/policyWords";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Fold } from "@/ui/Fold";
import { Help } from "@/ui/Help";
import { Options } from "@/ui/Options";
import { Callout, Field, Input, Note, Segments } from "@/ui/parts";
import { choose, type Choices, type Keep, type When as WhenId } from "../choices";
import { inEffect } from "../facts";
import { KEEPS } from "../plan";
import type { Plan } from "../usePlan";


const DAYS = [1, 2, 3, 4, 5, 6, 0] as const;
/** A Sunday, to take the names of the days from. */
const SUNDAY = Date.UTC(2023, 0, 1);

/** Each dot is a backup that is kept, the newest on the left; older ones are bigger, since each stands for more time. */
function Dots({ of }: { of: Exclude<Keep, "follow"> }) {
  const [days, weeks, months, years] = KEEPS[of];
  // The first weeks and months are covered by the days and weeks before them.
  const groups = [[days, "size-[3px] opacity-60"], [Math.max(0, weeks - 4), "size-[5px]"], [Math.max(0, months - 3), "size-[7px]"], [Math.max(0, years - 1), "size-[9px]"]] as const;
  return <span aria-hidden className="mt-1.5 flex flex-wrap items-center gap-0.5">{groups.map(([n, look]) => n > 0 && <span key={look} className="mr-1.5 flex flex-wrap items-center gap-0.5">{Array.from({ length: n }, (_, i) => <i key={i} className={cn("rounded-full bg-ok", look)} />)}</span>)}</span>;
}

/** How the schedule and what is kept read that a folder follows now. */
export function useFollowed({ repo, folders, now }: Plan): { name: string; schedule: string; keepName: string; keeps: string } {
  const { t } = useTranslation("newbackup");
  const words = usePolicyWords();
  const policyName = usePolicyName(repo);
  const { scheduling = {}, retention = {} } = inEffect(now);
  const summary: PolicySummary = {
    own: false, from: GLOBAL, rules: 0, manual: !!scheduling.manual, interval: scheduling.intervalSeconds ?? 0, cron: scheduling.cron ?? [],
    times: (scheduling.timeOfDay ?? []).map(({ hour = 0, min = 0 }) => `${String(hour).padStart(2, "0")}:${String(min).padStart(2, "0")}`),
    retention: Object.fromEntries(Object.entries(retention).flatMap(([kind, n]) => (kind.startsWith("keep") && typeof n === "number" && n > 0 ? [[kind.slice(4).toLowerCase(), n]] : []))),
  };
  const meaning = new Map(now?.cron.map((c) => [c.line, c.meaning]));
  // What someone wrote behind a line says it best.
  const cron = (line: string) => line.split("#")[1]?.trim() || meaning.get(line) || line.trim();
  const from = targetOf(Object.entries(now?.definition ?? {}).find(([field]) => field.startsWith("scheduling."))?.[1] ?? "(global)");
  const differ = (part: "scheduling" | "retention") => new Set(folders.flatMap((f) => (f.draft ? [JSON.stringify(inEffect(f.draft)[part] ?? null)] : []))).size > 1;
  const isMixed = differ("scheduling");
  const name = from === GLOBAL ? t("when.followGlobal") : t("when.followOther", { policy: policyName(from) });
  return {
    name: isMixed ? t("when.followEach") : name, schedule: isMixed ? t("when.differ") : words.schedule(summary, cron),
    keepName: differ("retention") ? t("when.followEach") : name, keeps: differ("retention") ? t("keep.differ") : words.keeps(summary),
  };
}

function useDayName(): (day: number) => string {
  const { i18n } = useTranslation();
  return (day) => new Intl.DateTimeFormat(i18n.language, { weekday: "long", timeZone: "UTC" }).format(SUNDAY + day * 86_400_000);
}

/** When it runs, in words that go on in a sentence: "every Sunday at 10:00 PM". */
export function useRuns(): (when: Exclude<WhenId, "follow">, at: Pick<Choices, "time" | "day">) => string {
  const { t } = useTranslation("newbackup");
  const dayName = useDayName();
  return (when, { time: at, day }) => {
    const time = format.timeOfDay(at);
    return when === "week" ? t("runs.week", { day: dayName(day), time }) : when === "day" ? t("runs.day", { time }) : t(`runs.${when}`);
  };
}

/** A time that is near by the name of its day. */
export function useSoon(): (time: string) => string {
  const { t } = useTranslation("newbackup");
  return (time) => {
    const at = format.toDate(time);
    const days = Math.round((new Date(at).setHours(0, 0, 0, 0) - new Date().setHours(0, 0, 0, 0)) / 86_400_000);
    return days === 0 || days === 1 ? t(days ? "soon.tomorrow" : "soon.today", { time: format.clock(at) }) : format.moment(time);
  };
}

export function When(plan: Plan) {
  const { t } = useTranslation(["newbackup", "sources"]);
  const { repo, choices, folders, isFirst, when, keep, leftover } = plan;
  const words = usePolicyWords();
  const followed = useFollowed(plan);
  const phone = useIsPhone();
  const dots = useDesign("nbkeep", "dots") === "dots";
  const [more, setMore] = useState(false);
  const [only] = folders;
  const dayName = useDayName();
  const whens: WhenId[] = [...(isFirst ? [] : ["follow" as const]), "hour", "day", "week", "hand"];
  const nameOf = (id: WhenId) => (id === "follow" ? followed.name : t(`newbackup:when.${id}`));
  const keeps: Keep[] = [...(isFirst ? [] : ["follow" as const]), "month", "year", "years"];
  return (
    <div className="space-y-4">
      <div className="space-y-1.5">
        <div className="flex flex-wrap items-center gap-2">
          {phone
            ? <Select value={when} aria-label={t("newbackup:when.label")} data-testid="backup-when" onChange={(e) => choose({ when: e.target.value as WhenId })} className="w-full">{whens.map((id) => <option key={id} value={id}>{nameOf(id)}</option>)}</Select>
            : <Segments tall="form" label={t("newbackup:when.label")} value={when} data-testid="backup-when" onChoose={(id) => choose({ when: id })} choices={whens.map((id) => ({ id, label: nameOf(id) }))} />}
          {when === "week" && <Select value={choices.day} aria-label={t("newbackup:when.dayLabel")} onChange={(e) => choose({ day: Number(e.target.value) })}>{DAYS.map((d) => <option key={d} value={d}>{dayName(d)}</option>)}</Select>}
          {(when === "day" || when === "week") && <SavedInput type="time" value={choices.time} aria-label={t("newbackup:when.timeLabel")} data-testid="backup-time" onSave={(time) => { if (time) choose({ time }); }} className="w-28 phone:w-36" />}
        </div>
        <Note className="first-letter:uppercase">{when === "follow" ? followed.schedule : t(`newbackup:when.about.${when}`)}{(when === "day" || when === "week") && ` ${t("newbackup:when.missed")}`}</Note>
        {leftover !== null && <Callout>{t("newbackup:when.leftover", { every: words.every(leftover) })}</Callout>}
      </div>
      <div className="space-y-1.5">
        <h3 className="flex items-center gap-1 text-sm font-medium">{t("newbackup:keep.title")}<Help>{t("newbackup:keep.help")}</Help></h3>
        <Options label={t("newbackup:keep.title")} columns={keeps.length === 3 ? "three" : "two"} value={keep} onChoose={(id) => choose({ keep: id })} choices={keeps.map((id) => ({
          id, name: id === "follow" ? followed.keepName : t(`newbackup:keep.${id}.name`),
          about: id === "follow" ? followed.keeps : `${t(`newbackup:keep.${id}.about`)}${when === "hour" ? ` ${t("newbackup:keep.hourly")}` : ""}`,
          more: dots && id !== "follow" ? <Dots of={id} /> : null,
        }))} />
      </div>
      <div>
        <div className="flex flex-wrap items-center gap-x-1.5"><Button look="quiet" aria-expanded={more} data-testid="backup-more" onClick={() => setMore(!more)} className="-ml-2.5"><CaretDown size={13} className={cn("transition-transform", more && "rotate-180")} />{t("newbackup:more.title")}</Button>
        {!more && <span className="text-xs text-muted">{t("newbackup:more.about")}</span>}</div>
        <Fold open={more}>
          <div className="space-y-3 pt-2">
            <Field label={t("sources:new.description")}><Input value={choices.description} onChange={(e) => choose({ description: e.target.value })} placeholder={t("sources:new.descriptionHint")} className="max-w-md" /></Field>
            {only?.source && folders.length === 1
              ? <Estimate key={only.path} repo={repo} path={only.path} before={<Button onClick={() => showPolicy(repo, only.source, { create: true })}>{t("newbackup:more.editor")}</Button>} />
              : <Note>{t("newbackup:more.several")}</Note>}
          </div>
        </Fold>
      </div>
    </div>
  );
}
