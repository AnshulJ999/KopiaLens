import { ArrowLeft, DotsThree } from "@phosphor-icons/react";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { appQuery } from "@/data/app";
import { folderKey, folderOf, useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import { pinPill, type RetentionChips, retentionPill, useRetentionChips } from "@/look/retention";
import { savePrefs, usePref } from "@/state/prefs";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { Choice } from "@/ui/Choice";
import { Help } from "@/ui/Help";
import { DropMenu } from "@/ui/menu/DropMenu";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure } from "@/ui/notice";
import { Input } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { useSourceChoices } from "./parts";
import { type Policy, RULES, startRun, type usePlace } from "./place";
import { lineOfAll, lineOfOne, type SimulatedSnapshot, type SimulatedSource, useFirstPolicy, useSimulation } from "./simulation";

const snapshotsTable = (chips: RetentionChips): TableSpec<SimulatedSnapshot> => ({
  id: "simulate-snapshots", rowId: (r) => r.id, sort: { column: "kept", descending: false }, select: "one", empty: "simulate:start", actions: [], faded: (r) => r.kept,
  columns: [
    { id: "start_time", title: "snapshots:columns.time", card: "title", cell: { kind: "time", value: (r) => r.start_time } },
    { id: "kept", title: "simulate:columns.result", tip: "simulate:tips.result", card: "note", sort: { by: "value", key: (r) => Number(r.kept) },
      cell: { kind: "pills", value: (r) => [r.kept ? { label: say({ key: "simulate:kept" }), tone: "ok" } : { label: say({ key: "simulate:deleted" }), tone: "danger" }] } },
    { id: "reasons", title: "simulate:columns.reasons", tip: "simulate:tips.reasons", grows: true, min: 9, max: 60, card: "note", cardText: (r) => r.reasons.join(", "), cell: { kind: "pills", value: (r) => r.reasons.map((rule) => retentionPill(rule, chips)) } },
    { id: "frees", title: "snapshots:columns.reclaimable", tip: "simulate:tips.frees", card: "value", min: 6, cell: { kind: "size", value: (r) => r.frees } },
    { id: "description", title: "snapshots:columns.description", min: 7, max: 24, cell: { kind: "text", value: (r) => r.description || NOTHING } },
    { id: "pins", title: "snapshots:columns.pins", min: 5, max: 24, cell: { kind: "pills", value: (r) => r.pins.map(pinPill) } },
    { id: "id", title: "snapshots:columns.id", max: 17, cell: { kind: "text", value: (r) => r.id } },
  ],
});

interface SourceRow extends SimulatedSource { name: string }
const sourcesTable = (repo: string): TableSpec<SourceRow> => ({
  id: "simulate", rowId: (r) => r.source, sort: { column: "reclaim", descending: true }, select: "one", empty: "simulate:start", actions: [], open: (r) => openTab(repo, "snapshots", { source: r.source }),
  columns: [
    { id: "source", title: "snapshots:columns.source", card: "title", grows: true, min: 15, max: 200, raw: (r) => r.source, cell: { kind: "path", value: (r) => r.name }, sort: { by: "value", key: (r) => folderKey(r.source) } },
    { id: "total_snapshots", title: "simulate:columns.total", cell: { kind: "count", value: (r) => r.total_snapshots } },
    { id: "keep_snapshots", title: "simulate:columns.keep", card: "note", cardText: (r) => say({ key: "simulate:line.keeps", values: { keep: r.keep_snapshots, count: r.total_snapshots } }), cell: { kind: "count", value: (r) => r.keep_snapshots } },
    { id: "delete_snapshots", title: "simulate:columns.delete", card: "note", cardText: (r) => say({ key: "simulate:line.deletes", values: { count: r.delete_snapshots } }), cell: { kind: "count", value: (r) => r.delete_snapshots } },
    { id: "reclaim", title: "snapshots:columns.reclaimable", tip: "simulate:tips.reclaim", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.reclaim } },
    { id: "pins", title: "snapshots:columns.pins", cell: { kind: "count", value: (r) => r.pins } },
  ],
});

/** A control with a small name over it, so that six numbers and their names fit in one row. */
const Labelled = ({ label, tip, className, children }: { label: string; tip?: string; className?: string; children: ReactNode }) => (
  <div title={tip} className={className}><p className="mb-0.5 text-xs text-muted">{label}</p>{children}</div>
);

/** Tries a retention policy without changing anything. It opens from Snapshots, whose source it shares. */
export function Simulate({ repo, place: { source, every, sources, choose, show } }: { repo: string; place: ReturnType<typeof usePlace> }) {
  const { t } = useTranslation(["simulate", "snapshots", "shell", "common"]);
  const may = usePermissions(repo);
  const sourceName = useSourceName(repo);
  const choices = useSourceChoices(repo, sources);
  const { chips, style } = useRetentionChips();
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const saved = usePref("sim_policy_by_repo") as Record<string, Policy> | undefined;
  const first = useFirstPolicy(repo);
  const [typed, setTyped] = useState<Partial<Record<keyof Policy, string>>>({});
  const { one, all, snapshots, running, error } = useSimulation(repo, source, first);
  const spec = useMemo(() => snapshotsTable(chips), [chips]);
  const allSpec = useMemo(() => sourcesTable(repo), [repo]);
  const allRows = (all?.rows ?? []).map((r): SourceRow => ({ ...r, name: sourceName(r.source) }));

  const run = (refresh = false) => {
    if (!first) return;
    const policy = Object.fromEntries(RULES.map((rule) => [rule, Math.max(0, Math.round(Number(typed[rule] ?? first[rule]) || 0))])) as Policy;
    void savePrefs({ sim_policy_by_repo: { ...saved, [repo]: policy } }).catch(notifyFailure);
    setTyped({});
    startRun(repo, source, policy, refresh);
  };
  const names = { name: t("simulate:title"), repo: here, about: every ? t("simulate:everySource") : folderOf(source), as: "simulate" };
  const { exportCsv, layout } = every ? tableEntries(allSpec, allRows, names) : tableEntries(spec, snapshots ?? [], names);
  const menu: MenuEntry[] = [{ id: "recompute", label: t("simulate:recompute"), off: running ? t("simulate:running") : null, run: () => run(true) }, exportCsv, layout];
  const empty = error ? <span role="alert" className="text-danger">{error.message}</span> : undefined;
  const line = one && snapshots ? lineOfOne(sourceName(one.source), one, snapshots) : all ? lineOfAll(all) : "";
  return (
    <section className="flex h-full flex-col gap-2" style={style}>
      <form aria-label={t("simulate:title")} className="flex shrink-0 flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); run(); }}>
        <Button icon={ArrowLeft} data-testid="simulate-back" title={t("simulate:back")} onClick={() => show("")}>{t("shell:tabs.snapshots")}</Button>
        <Labelled label={t("snapshots:source")} tip={t("simulate:sameSource")} className="min-w-0 phone:w-full">
          <Choice label={t("snapshots:source")} value={source} choices={choices} onChoose={choose} className="h-(--ctl-h) max-w-72 bg-surface text-(length:--fs-sm) phone:w-full phone:max-w-none" />
        </Labelled>
        {RULES.map((rule) => (
          <Labelled key={rule} label={t(`simulate:rules.${rule}`)} className="w-20 phone:w-[calc((100%-1rem)/3)]">
            <Input type="number" min={0} aria-label={t(`simulate:rules.${rule}`)} data-testid={`simulate-${rule}`} value={typed[rule] ?? first?.[rule] ?? ""} onChange={(e) => setTyped((now) => ({ ...now, [rule]: e.target.value }))}
              className="h-(--ctl-h) bg-surface text-(length:--fs-sm) tabular-nums" />
          </Labelled>
        ))}
        <Button type="submit" look="primary" data-testid="simulate-run" disabled={running || !first}>{t(running ? "simulate:running" : "simulate:run")}</Button>
        <span className="flex-1" />
        <span className="grid h-(--ctl-h) place-items-center"><Help docs="simulate">{t("simulate:help")}</Help></span>
        <DropMenu align="end" entries={menu} button={<Button aria-label={t("common:more")} title={t("common:more")} className="w-(--ctl-h) px-0"><DotsThree size={18} weight="bold" /></Button>} />
      </form>
      {line && <p data-testid="simulate-line" className="shrink-0 text-sm">{line}</p>}
      {every ? <Table spec={allSpec} rows={allRows} may={may} waiting={running} empty={empty} />
        : <Table spec={spec} rows={snapshots ?? []} may={may} about={source} waiting={running} empty={empty} />}
    </section>
  );
}
