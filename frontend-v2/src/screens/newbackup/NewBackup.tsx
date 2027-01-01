import { ArrowLeft, CaretRight, Check } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useRefresh } from "@/data/refresh";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { Loading } from "@/ui/Loading";
import { notifyInfo } from "@/ui/notice";
import { Note } from "@/ui/parts";
import { choose, isStarted, type SetId, startOver, takeSet } from "./choices";
import { lookAgain, placesQuery, useFolderFacts, useSystem } from "./facts";
import { goBack } from "./finish";
import { Leave } from "./parts/Leave";
import { Summary } from "./parts/Summary";
import { setsOf, What } from "./parts/What";
import { When } from "./parts/When";
import { figuresOf } from "./plan";
import { type Plan, usePlan } from "./usePlan";

const PARTS = ["what", "leave", "when"] as const;
const BODY = { what: What, leave: Leave, when: When };

function Part({ id, plan }: { id: (typeof PARTS)[number]; plan: Plan }) {
  const { t } = useTranslation("newbackup");
  const Body = BODY[id];
  return (
    <section data-testid={`part-${id}`} aria-labelledby={`part-${id}`} className="@container rounded-lg border border-bd bg-surface">
      <h2 id={`part-${id}`} className="flex items-center gap-2 px-3.5 pt-3 text-sm font-semibold"><span className="kl-pill">{PARTS.indexOf(id) + 1}</span>{t(`part.${id}`)}</h2>
      <div className="px-3.5 pt-2.5 pb-3.5"><Body {...plan} /></div>
    </section>
  );
}

/** Everything at once, with what it adds up to beside it. */
const OnePage = ({ plan }: { plan: Plan }) => (
  <div className="grid items-start gap-3 @4xl:grid-cols-[minmax(0,1fr)_19rem]">
    <div className="space-y-3">{PARTS.map((id) => <Part key={id} id={id} plan={plan} />)}</div>
    <div className="@4xl:sticky @4xl:top-0"><Summary plan={plan} /></div>
  </div>
);

/** One part at a time, the summary last. */
function Steps({ plan }: { plan: Plan }) {
  const { t } = useTranslation(["newbackup", "common"]);
  const { step } = plan.choices;
  const open = PARTS[step];
  const hasFolders = plan.folders.length > 0;
  const go = (to: number) => choose({ step: to });
  return (
    <div className="mx-auto max-w-3xl space-y-3">
      <ol className="flex flex-wrap items-center justify-center gap-1">
        {[...PARTS, "check" as const].map((id, i) => (
          <li key={id} className="flex items-center gap-1">
            {i > 0 && <span aria-hidden className="text-muted">–</span>}
            <Button look={i === step ? "normal" : "quiet"} aria-current={i === step ? "step" : undefined} disabled={i > 0 && !hasFolders} onClick={() => go(i)}>{i < step ? <Check size={13} className="text-ok" /> : i + 1} {t(`newbackup:part.${id}`)}</Button>
          </li>
        ))}
      </ol>
      {open ? <Part id={open} plan={plan} /> : <Summary plan={plan} />}
      <div className="flex items-center gap-2">
        {step > 0 && <Button onClick={() => go(step - 1)}>{t("common:back")}</Button>}
        <span className="flex-1" />
        {open && plan.figures.left !== null && <span className="text-xs text-muted tabular-nums">{t("newbackup:toBackUp", { size: format.size(plan.figures.left) })}</span>}
        {open && <Button look="primary" data-testid="backup-next" disabled={!hasFolders} onClick={() => go(step + 1)}>{t("newbackup:continue")}</Button>}
      </div>
    </div>
  );
}

function Suggestion({ repo, set, isBest, onTake }: { repo: string; set: { id: SetId; name: string; folders: string[] }; isBest: boolean; onTake: () => void }) {
  const { t } = useTranslation("newbackup");
  const facts = useFolderFacts(repo, set.folders, []);
  const { left, out, isMeasuring } = figuresOf(facts, useSystem(), { lists: {}, rules: [] });
  return (
    <li className="flex items-center gap-3.5 rounded-lg border border-bd bg-surface p-3.5 phone:flex-wrap" data-testid={`suggestion-${set.id}`}>
      <ItemIcon path={set.folders[0] ?? ""} folder />
      <div className="min-w-0 flex-1">
        <p className="font-medium">{t(`what.set.${set.id}`, { path: set.name })}{isBest && <span className="ml-2"><span className="kl-pill kl-ok">{t("suggest.best")}</span></span>}</p>
        <Note>{t(`what.about.${set.id}`, { path: set.name })}</Note>
      </div>
      <div className={cn("text-right tabular-nums", isMeasuring && "kl-waiting")}><p className="font-medium">{left === null ? "—" : format.size(left)}</p>{out > 0 && <Note>{t("sum.leftOut", { size: format.size(out) })}</Note>}</div>
      <Button look={isBest ? "primary" : "normal"} onClick={onTake}>{t("suggest.take")}</Button>
    </li>
  );
}

/** Ready-made backups first; one of them, or none, then leads to the page itself. */
function Suggestions({ plan }: { plan: Plan }) {
  const { t } = useTranslation("newbackup");
  const { data: places } = useTabQuery(placesQuery(plan.repo));
  const sets = setsOf(places);
  if (plan.choices.taken || (places && !sets.length)) return <OnePage plan={plan} />;
  return (
    <div className="mx-auto max-w-4xl space-y-3">
      <Note>{t("suggest.lead")}</Note>
      <ul className="space-y-2">{sets.map((s, i) => <Suggestion key={s.id + s.name} repo={plan.repo} set={s} isBest={i === 0} onTake={() => { takeSet(s.folders); choose({ taken: true }); }} />)}</ul>
      <button type="button" onClick={() => choose({ taken: true })} className="flex w-full items-center gap-3.5 rounded-lg border border-dashed border-bd p-3.5 text-left hover:bg-hover">
        <span className="min-w-0 flex-1"><span className="block font-medium">{t("suggest.own")}</span><span className="block text-xs text-muted">{t("suggest.ownAbout")}</span></span><CaretRight size={14} className="text-muted" />
      </button>
    </div>
  );
}

const WAYS: Record<string, (props: { plan: Plan }) => ReactNode> = { page: OnePage, steps: Steps, suggest: Suggestions };

/**
 * Starts backing up folders of this computer: what, what to leave out, when and for how long, and
 * where to. The parts work out nothing themselves (`usePlan`), so they can be arranged in other ways.
 */
export function NewBackup({ repo }: { repo: string }) {
  const { t } = useTranslation("newbackup");
  const plan = usePlan(repo);
  const name = useDesign<"backup" | "snapshot">("nbname", "backup");
  const Way = WAYS[useDesign("nbway", "page")] ?? OnePage;
  useRefresh(lookAgain);
  if (!plan.isKnown) return <Loading />;
  const clear = () => { const before = startOver(); notifyInfo(t("cleared"), { label: t("undo"), run: () => choose(before) }); };
  return (
    <div className="h-full overflow-auto" data-testid="new-backup">
      <div className="@container mx-auto max-w-6xl space-y-3 pb-4">
        <header className="flex items-center gap-2">
          <IconButton icon={ArrowLeft} label={t("back")} data-testid="backup-back" onClick={() => goBack(repo)} />
          <h1 className="text-lg font-semibold">{plan.isFirst ? t("name.first") : t(`name.${name}`)}</h1>
          {plan.isFirst && <span className="min-w-0 truncate text-xs text-muted">{t("firstNote")}</span>}
          {isStarted(plan.choices) && <Button look="quiet" className="ml-auto" data-testid="start-over" onClick={clear}>{t("startOver")}</Button>}
        </header>
        <Way plan={plan} />
      </div>
    </div>
  );
}
