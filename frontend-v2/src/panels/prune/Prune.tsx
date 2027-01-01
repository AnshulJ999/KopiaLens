import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { closeThing } from "@/address/panel";
import { useSourceName } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { useSettled } from "@/look/settled";
import { DryRunBar } from "@/panels/dryRun/DryRun";
import { type DeleteJob, type DryRun, useDryRun } from "@/panels/dryRun/useDryRun";
import { startJob } from "@/panels/job/job";
import type { Fact } from "@/panels/remove/parts";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, List, Pill, Section } from "@/ui/panel/parts";
import { Callout, Input, Note } from "@/ui/parts";
import { proAllows, ProMark } from "@/ui/pro";
import { priceQuery, type PrunePlan, type PruneRow, pruneQuery } from "./data";
import { biggest, KEEP, type Keep, ticksOf } from "./ticks";

const SAVERS_MARKED = 3;
/** With more versions than this, the bars stand side by side: the gaps alone would fill the window. */
const SPACED = 200;
const NONE: ReadonlySet<number> = new Set();

/** What is ticked to go, and what that comes to. */
function usePrune(repo: string, plan: PrunePlan | undefined) {
  const [ticked, setTicked] = useState(NONE);
  const [keep, setKeep] = useState(KEEP);
  const [newest, setNewest] = useState(3);
  const rows = plan?.rows ?? [];
  const remove = rows.filter((r) => ticked.has(r.id)).map((r) => r.id);
  const wanted = JSON.stringify(remove);
  const settled = useSettled(wanted);
  const { data, error, isFetching } = useQuery({ ...priceQuery(repo, plan?.token ?? "", JSON.parse(settled) as number[]), enabled: settled !== "[]" });
  const pricing = wanted !== settled || isFetching;
  // The price's commands are what runs, so an older one must never stand for these ticks.
  const price = pricing || wanted === "[]" ? undefined : data;
  const mayRun = !!price?.commands.length && remove.length < rows.length;
  const job: DeleteJob | null = mayRun && plan ? { kind: "prune_versions", params: { items: price.commands, full_path: plan.full_path } } : null;
  const apply = (rules: Keep, count: number) => { const next = ticksOf(rows, rules, count); if (next) setTicked(next); };
  return {
    rows, ticked, keep, newest, price, pricing, job, error: wanted === settled ? error : null, dry: useDryRun(repo, wanted),
    toggle: (id: number) => { const next = new Set(ticked); if (!next.delete(id)) next.add(id); setTicked(next); },
    clear: () => { setTicked(NONE); setKeep({ ...KEEP, pinned: keep.pinned }); },
    setRule: (rule: keyof Keep) => { const next = { ...keep, [rule]: !keep[rule] }; setKeep(next); apply(next, newest); },
    setNewest: (count: number) => { setNewest(count); apply(keep, count); },
    tickBiggest: (count: number) => {
      setTicked(new Set(biggest(rows.filter((r) => !(keep.pinned && r.pinned)), count).map((r) => r.id)));
      setKeep({ ...KEEP, pinned: keep.pinned });
    },
  };
}
type Pruning = ReturnType<typeof usePrune>;

function Go({ repo, plan, folder, p, dry }: { repo: string; plan: PrunePlan | undefined; folder: boolean; p: Pruning; dry: DryRun }) {
  const { t } = useTranslation(["prune", "remove", "common"]);
  const sourceName = useSourceName(repo);
  const close = useClosePanel();
  const off = useWhyOff(repo, "full");
  const [busy, setBusy] = useState(false);
  const count = p.ticked.size;
  const action = t(folder ? "action.folder" : "action.file", { count });
  const run = async () => {
    if (!p.job || !p.price || !plan || !proAllows("prune", repo)) return;
    const kept = p.rows.filter((r) => !p.ticked.has(r.id));
    const days = kept.slice(0, kept.length <= 4 ? 4 : 3).map((r) => format.day(r.last)).join(", ");
    const elsewhere = p.rows.filter((r) => p.ticked.has(r.id) && r.elsewhere).length;
    const whole = p.rows.filter((r) => p.ticked.has(r.id) && r.whole_snapshot).length;
    const noun = folder ? "snapshots" : "versions";
    const facts: Fact[] = [
      [t(folder ? "facts.folder" : "facts.file"), plan.full_path],
      [t("facts.keeps"), t(kept.length > 4 ? "facts.keepsMore" : "facts.keepsAll", { what: t(noun, { count: kept.length }), days, more: kept.length - 3 })],
      [t("facts.removes"), t("facts.from", { what: t(noun, { count }), snapshots: t("snapshots", { count: p.price.snapshots }) })],
      ...(whole ? [[t("facts.whole"), t("facts.wholeAre", { count: whole })] as const] : []),
      ...(elsewhere ? [[t("facts.also"), t("facts.alsoAt", { count: elsewhere })] as const] : []),
      [t("remove:reclaimable"), t("remove:afterMaintenance", { size: format.size(p.price.frees) })],
      [t("facts.source", { count: plan.holders.length }), plan.holders.map(sourceName).join(", ")],
    ];
    const yes = await ask({
      title: t(folder ? "ask.folder" : "ask.file", { count, name: nameOf(plan.full_path) }), facts, callout: t(folder ? "forever.folder" : "forever.file"),
      ...(!dry.checked && { note: t("remove:noDryRun") }), confirm: action, danger: true,
    });
    if (!yes) return;
    setBusy(true);
    const id = await startJob("prune_versions", repo, p.job.params, `${nameOf(plan.full_path)} · ${t(noun, { count })}`);
    setBusy(false);
    if (!id) return;
    close();
    closeThing();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="danger" data-testid="prune-go" disabled={!p.job || dry.running || busy || off !== null} onClick={() => void run()}>{action}… <ProMark feature="prune" repo={repo} /></Button>
    </>
  );
}

const NUMBER = "h-(--ctl-h) w-14 text-xs";

function Picks({ p, folder }: { p: Pruning; folder: boolean }) {
  const { t } = useTranslation("prune");
  const [savers, setSavers] = useState(3);
  const rule = (id: keyof Keep, tip?: string) => <Button aria-pressed={p.keep[id]} title={tip} data-testid={`keep-${id}`} className={cn(p.keep[id] && "border-fg bg-sel")} onClick={() => p.setRule(id)}>{t(`keep.${id}`)}</Button>;
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <span className="font-medium">{t("keep.label")}</span>
      {rule("firstLast")}
      <span className="flex items-center gap-1">{rule("newest")}<Input type="number" min={1} value={p.newest || ""} aria-label={t("keep.howMany")} className={NUMBER} onChange={(e) => p.setNewest(Number(e.target.value))} /></span>
      {rule("monthly")}{rule("pinned", t("keep.pinnedTip"))}
      <span aria-hidden className="mx-1 h-4 w-px bg-bd" />
      <span className="font-medium">{t("take.label")}</span>
      <span className="flex items-center gap-1"><Button title={t(folder ? "take.tipFolder" : "take.tip")} onClick={() => p.tickBiggest(savers)}>{t("take.biggest")}</Button><Input type="number" min={1} value={savers || ""} aria-label={t("take.howMany")} className={NUMBER} onChange={(e) => setSavers(Number(e.target.value))} /></span>
      <Button look="quiet" onClick={p.clear}>{t("take.clear")}</Button>
    </div>
  );
}

function Rows({ p, folder }: { p: Pruning; folder: boolean }) {
  const { t } = useTranslation(["prune", "remove"]);
  const { rows, ticked } = p;
  const savers = new Set(biggest(rows, SAVERS_MARKED).map((r) => r.id));
  const when = (r: PruneRow) => (r.snapshots.length === 1 ? format.time(r.first).shown : t("span", { from: format.day(r.first), to: format.day(r.last), count: r.snapshots.length }));
  return (
    <Section title={t(folder ? "list.snapshots" : "list.versions")} count={t("list.ticked", { count: ticked.size, all: rows.length })}>
      <List className="max-h-72">
        {rows.toReversed().map((r) => (
          <li key={r.id} className={cn("border-b border-bd [content-visibility:auto] last:border-b-0", ticked.has(r.id) ? "bg-danger-bg" : "even:bg-surface2")}>
            <label className="flex cursor-pointer items-center gap-2 px-2 py-1 touch:min-h-11 phone:flex-wrap">
              <input type="checkbox" autoComplete="off" checked={ticked.has(r.id)} onChange={() => p.toggle(r.id)} />
              <span className="w-44 shrink-0 tabular-nums">{when(r)}</span><span className="w-20 shrink-0 text-right text-muted tabular-nums">{format.size(r.size)}</span>
              <span className="w-24 shrink-0 text-right tabular-nums" title={`${t("remove:reclaimable")}${r.since_index ? ` ${t("sinceIndex")}` : ""}`}>{r.since_index && "≈ "}{r.frees ? format.size(r.frees) : "-"}</span>
              <span className="flex min-w-0 flex-1 flex-wrap gap-1">
                {r.id === rows.at(-1)?.id && <Pill>{t("mark.newest")}</Pill>}{r.id === rows[0]?.id && <Pill>{t("mark.first")}</Pill>}{r.pinned && <Pill tone="warn">{t("remove:pinned")}</Pill>}
                {savers.has(r.id) && <Pill>{t("mark.saver")}</Pill>}{r.elsewhere && <Pill tip={t("mark.elsewhereTip")}>{t("mark.elsewhere")}</Pill>}
                {r.whole_snapshot && <Pill tip={t("mark.wholeTip")}>{t("mark.whole")}</Pill>}{r.unreadable && <Pill tone="warn">{t("mark.unreadable")}</Pill>}
              </span>
              <span className={cn("shrink-0 text-xs font-medium", ticked.has(r.id) ? "text-danger" : "text-ok")}>{t(ticked.has(r.id) ? "removed" : "kept")}</span>
            </label>
          </li>
        ))}
      </List>
    </Section>
  );
}

function Body({ repo, plan, p }: { repo: string; plan: PrunePlan; p: Pruning }) {
  const { t } = useTranslation(["prune", "remove"]);
  const { rows, ticked, price, pricing } = p;
  const folder = plan.kind === "folder";
  const largest = Math.max(1, ...rows.map((r) => r.size));
  const noun = folder ? "snapshots" : "versions";
  const elsewhere = rows.filter((r) => ticked.has(r.id) && r.elsewhere).length;
  const others = Array.isArray(plan.other_machines) ? plan.other_machines.length : 0;
  const why = !ticked.size ? t(folder ? "why.tickSnapshots" : "why.tickVersions") : ticked.size >= rows.length ? t(folder ? "why.keepSnapshot" : "why.keepVersion") : "";
  return (
    <div className="space-y-4">
      <div>
        <p className="mb-1 text-xs font-medium">{t(folder ? "bars.snapshot" : "bars.version")} <span className="text-(length:--fs-xs) font-normal text-muted">{t("bars.key")}</span></p>
        <div className={cn("flex h-12 items-end overflow-hidden rounded-md border border-bd-soft bg-surface2 px-1 pt-1", rows.length <= SPACED && "gap-px")}>
          {rows.map((r) => (
            <button key={r.id} type="button" tabIndex={-1} aria-hidden onClick={() => p.toggle(r.id)} title={t("bars.tip", { when: format.moment(r.first), size: format.size(r.size), frees: format.size(r.frees) })}
              className={cn("min-w-0 flex-1 rounded-t transition-colors", ticked.has(r.id) ? "bg-danger" : "bg-ok")} style={{ height: `${Math.max(4, Math.round((r.size / largest) * 100))}%` }} />
          ))}
        </div>
      </div>
      <Picks p={p} folder={folder} />
      <Rows p={p} folder={folder} />
      <Cards>
        <Card field="keep" name={t("cards.keep")} value={t(noun, { count: rows.length - ticked.size })} />
        <Card field="remove" name={t("cards.remove")} value={t(noun, { count: ticked.size })} />
        <Card field="reclaimable" look="ok" name={t("remove:reclaimable")} tip={t("remove:reclaimableTip")} value={price ? format.size(price.frees) : pricing && ticked.size ? "…" : "-"} />
        <Card field="stays" name={t("cards.stays")} value={price ? format.size(price.stays) : pricing && ticked.size ? "…" : format.size(plan.stored)} />
      </Cards>
      <div className="space-y-1">
        {elsewhere > 0 && <Note>{t("note.elsewhere", { count: elsewhere })}</Note>}
        {plan.holders.length > 1 && <Note>{t("note.holders", { count: plan.holders.length })}</Note>}
        {others > 0 && <Note>{t("note.others", { count: others })}</Note>}
        {price?.uncertain && <Note>{t("note.uncertain")}</Note>}
      </div>
      <DryRunBar dry={p.dry} repo={repo} job={p.job} feature="prune" note={why} />
    </div>
  );
}

function Prune({ repo, path, source, folder, onClose }: { repo: string; path: string; source: string | null; folder: boolean; onClose: () => void }) {
  const { t } = useTranslation(["prune", "remove"]);
  const { data, error, isPending } = useQuery(pruneQuery(repo, path, source));
  const plan = data?.found ? data : undefined;
  const p = usePrune(repo, plan);
  const [first, last] = [plan?.rows[0], plan?.rows.at(-1)];
  const problem = error?.message ?? (data?.found === false ? t("gone") : plan && plan.rows.length < 2 ? t(folder ? "onlySnapshot" : "onlyVersion") : p.error?.message);
  return (
    <Panel id="prune" size="large" title={<span className="truncate">{t(folder ? "title.folder" : "title.file", { name: nameOf(path) })}</span>} help={t("help")} docs="prune" onClose={onClose}
      subtitle={<><span translate="no" className="font-mono">{path}</span>{first && last && ` · ${t("range", { what: t(folder ? "snapshots" : "versions", { count: plan?.rows.length ?? 0 }), from: format.day(first.first), to: format.day(last.last) })}`}</>}
      footer={{ start: <Note className="phone:hidden">{t("remove:spaceLater")}</Note>, end: <Go repo={repo} plan={plan} folder={folder} p={p} dry={p.dry} /> }}>
      <div className="space-y-4 p-4">
        {isPending && <Note>{t("reading")}</Note>}
        {problem && <Callout role="alert">{problem}</Callout>}
        {plan && plan.rows.length > 0 && <Body repo={repo} plan={plan} p={p} />}
      </div>
    </Panel>
  );
}

/** Keeps the versions of a file, or the snapshots of a folder, that are wanted and removes the rest. */
export const showPrune = (repo: string, path: string, source: string | null, folder: boolean): void => showPanel((close) => <Prune repo={repo} path={path} source={source} folder={folder} onClose={close} />);
