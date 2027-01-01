import { ArrowLeft, Flask, SlidersHorizontal } from "@phosphor-icons/react";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import { appQuery } from "@/data/app";
import { EVERY_SOURCE, folderKey, folderOf, useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { targetOf } from "@/data/policies";
import { COUNTS, fieldsOf, originsOf, setTried, type Tried, useTried } from "@/data/retention";
import { useTabQuery } from "@/data/tabQuery";
import { pinPill, type RetentionChips, retentionPill, useRetentionChips } from "@/look/retention";
import { useSettled } from "@/look/settled";
import { usePolicyName } from "@/panels/exclude/names";
import { showApplyRetention } from "@/panels/policy/ApplyRetention";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { editSeveral } from "@/screens/policies/severalStart";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { isDifferent, Numbers, shortOf } from "./Numbers";
import { useSourceChoices } from "./parts";
import { simulateSource, type usePlace } from "./place";
import { allOf, commonOf, lineOfAll, lineOfOne, oneOf, type SimulatedSnapshot, type SimulatedSource, simulationQuery } from "./simulation";
import { Timeline } from "./Timeline";

const snapshotsTable = (chips: RetentionChips): TableSpec<SimulatedSnapshot> => ({
  id: "simulate-snapshots", rowId: (r) => r.id, sort: { column: "kept", descending: false }, select: "one", empty: "snapshots:empty", actions: [], faded: (r) => r.kept,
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

interface SourceRow extends SimulatedSource { name: string; origin: string }
/** Several go through the page that writes the same setting to several policies; one is applied where it is tried. */
function applyTo(repo: string, rows: readonly SourceRow[], tried: Tried): void {
  const [only] = rows;
  if (only && rows.length === 1) simulateSource(repo, only.source, tried);
  else if (only) editSeveral(repo, rows.map((r) => r.source), fieldsOf(tried));
}
function sourcesTable(repo: string, tried: Tried): TableSpec<SourceRow> {
  const open: Action<SourceRow> = { id: "simulate-source", icon: Flask, label: () => ({ key: "simulate:openOne" }), applies: (rows) => rows.length === 1, run: ([row]) => row && simulateSource(repo, row.source, tried) };
  const change: Action<SourceRow> = {
    id: "change-retention", icon: SlidersHorizontal, label: (rows) => ({ key: "simulate:change", values: { count: rows.length } }), blocked: () => (Object.keys(tried).length ? null : { key: "simulate:typeFirst" }),
    run: (rows) => applyTo(repo, rows, tried),
  };
  return {
    id: "simulate", rowId: (r) => r.source, sort: { column: "reclaim", descending: true }, select: "many", empty: "simulate:none", actions: [open, change], open: (r) => simulateSource(repo, r.source, tried), copy: { path: (r) => folderOf(r.source), source: (r) => r.source },
    columns: [
      { id: "source", title: "snapshots:columns.source", card: "title", grows: true, min: 15, max: 200, raw: (r) => r.source, cell: { kind: "path", value: (r) => r.name }, sort: { by: "value", key: (r) => folderKey(r.source) } },
      { id: "in_force", title: "simulate:columns.inForce", tip: "simulate:tips.inForce", min: 11, max: 18, cell: { kind: "text", value: (r) => shortOf(r.in_force) } },
      { id: "from", title: "simulate:columns.from", tip: "simulate:tips.from", min: 6, max: 18, cell: { kind: "text", value: (r) => r.origin } },
      { id: "total_snapshots", title: "simulate:columns.total", cell: { kind: "count", value: (r) => r.total_snapshots } },
      { id: "keep_snapshots", title: "simulate:columns.keep", card: "note", cardText: (r) => say({ key: "simulate:line.keeps", values: { keep: r.keep_snapshots, count: r.total_snapshots } }), cell: { kind: "count", value: (r) => r.keep_snapshots } },
      { id: "delete_snapshots", title: "simulate:columns.delete", card: "note", cardText: (r) => say({ key: "simulate:line.deletes", values: { count: r.delete_snapshots } }), cell: { kind: "count", value: (r) => r.delete_snapshots } },
      { id: "reclaim", title: "snapshots:columns.reclaimable", tip: "simulate:tips.reclaim", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.reclaim } },
      { id: "pins", title: "snapshots:columns.pins", cell: { kind: "count", value: (r) => r.pins } },
    ],
  };
}

const NO_ROWS: readonly SimulatedSource[] = [];
/** The rows with their names. They stay the same ones as long as nothing in them changes: a selection belongs to them. */
function useSourceRows(repo: string, rows: readonly SimulatedSource[] = NO_ROWS): SourceRow[] {
  const { t } = useTranslation("policy");
  const sourceName = useSourceName(repo);
  const policyName = usePolicyName(repo);
  return rows.map((r) => ({ ...r, name: sourceName(r.source), origin: originsOf(r.from).map((o) => (o === "global" ? t("globalPolicy") : policyName(o))).join(", ") }));
}

/** Numbers and what they do, over the table. */
const Band = ({ numbers, chart, line, waiting, children }: { numbers: ReactNode; chart?: ReactNode; line: string; waiting: boolean; children?: ReactNode }) => (
  <div className="shrink-0 space-y-2 rounded-md border border-bd bg-surface px-3 py-2">
    <div className="flex flex-wrap items-end gap-x-8 gap-y-2">{numbers}<div className="min-w-52 flex-1">{chart}</div></div>
    <div className="flex min-h-(--ctl-h) flex-wrap items-center gap-x-3 gap-y-1.5"><p data-testid="simulate-line" aria-live="polite" className={cn("min-w-52 flex-1 text-sm", waiting && "opacity-60")}>{line}</p>{children}</div>
  </div>
);

/** Tries a retention without changing anything, and takes it over from there. It opens from Snapshots, whose source it shares. */
export function Simulate({ repo, place: { source, every, sources, choose, show } }: { repo: string; place: ReturnType<typeof usePlace> }) {
  const { t } = useTranslation(["simulate", "snapshots", "shell", "policy"]);
  const may = usePermissions(repo);
  const policyName = usePolicyName(repo);
  const choices = useSourceChoices(repo, sources);
  const { chips, style } = useRetentionChips();
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const tried = useTried(repo, source);
  const onTry = (next: Tried) => setTried(repo, source, next);
  const settled = JSON.parse(useSettled(JSON.stringify([source, tried]), 300)) as [string, Tried];
  // Another source never waits for the typing to stop.
  const asked = settled[0] === source ? settled[1] : tried;
  const { data, error, isPlaceholderData, isPending } = useTabQuery(simulationQuery(repo, source, asked));
  const [one, all] = [oneOf(data), allOf(data)];
  const spec = useMemo(() => snapshotsTable(chips), [chips]);
  // By what was typed, not by the object it is in: a new description builds the table anew, without its selection.
  const typed = JSON.stringify(asked);
  const allSpec = useMemo(() => sourcesTable(repo, JSON.parse(typed) as Tried), [repo, typed]);
  const nameOf = (target: string) => (target === "global" ? t("policy:globalPolicy") : policyName(target));
  const allRows = useSourceRows(repo, all?.rows);
  // The ones that go come first, and among them what frees most.
  const rows = one?.snapshots.toSorted((a, b) => (b.frees ?? -1) - (a.frees ?? -1)) ?? [];
  const names = { name: t("simulate:title"), repo: here, about: every ? t("simulate:everySource") : folderOf(source), as: "simulate" };
  const { exportCsv, layout } = every ? tableEntries(allSpec, allRows, names) : tableEntries(spec, rows, names);
  const items: ToolItem[] = [
    { id: "back", button: t("shell:tabs.snapshots"), icon: ArrowLeft, tip: t("simulate:back"), testId: "simulate-back", run: () => show("") },
    { id: "source", choice: t("snapshots:source"), tip: t("simulate:sameSource"), testId: "simulate-source", wide: true, value: source, choices, onChoose: choose },
    { id: "help", end: true, node: <Help docs="simulate">{t("simulate:help")}</Help> },
  ];
  const [picked, setPicked] = useState<SourceRow[]>([]);
  // Until what is typed was asked for, nothing may be applied
  const isBehind = JSON.stringify(tried) !== typed;
  const waiting = isPlaceholderData || isPending || isBehind;
  const isOther = !!one && isDifferent(asked, one.in_force);
  const [origin, ...more] = one ? originsOf(one.from) : [];
  const line = one ? isOther ? lineOfOne(one) : [t("simulate:line.asNow"), one.delete_snapshots ? t("simulate:line.going", { count: one.delete_snapshots }) : t("simulate:line.nothing")].join(" ")
    : all ? Object.keys(asked).length ? lineOfAll(all) : t("simulate:line.typeSome") : error ? "" : t("simulate:running");
  return (
    <section className="flex h-full flex-col gap-2" style={style}>
      <Toolbar items={items} menu={[exportCsv, layout]} label={t("simulate:title")} />
      <Band line={line} waiting={waiting}
        numbers={<Numbers key={source} tried={tried} onTry={onTry} inForce={one?.in_force ?? (all && commonOf(all.rows))}
          from={origin && <span title={one && COUNTS.map((c) => `${t(`simulate:rules.${c}`)}: ${nameOf(targetOf(one.from[c]))}`).join("\n")}>{t("simulate:from")} <button type="button" data-testid="simulate-policy" className="tap text-fg underline underline-offset-2" onClick={() => showPolicy(repo, origin)}>{nameOf(origin)}</button>{more.length > 0 && ` +${more.length}`}</span>} />}
        chart={one && <Timeline snapshots={one.snapshots} />}>
        {one && <Button look="primary" data-testid="simulate-apply" disabled={!isOther || waiting} title={isOther ? undefined : t("simulate:applyFirst")} onClick={() => showApplyRetention({ repo, source, inForce: one.in_force, from: one.from, counts: one.policy })}>{t("simulate:apply")}…</Button>}
        {every && (
          <>
            {!picked.length && <span className="text-xs text-muted phone:hidden">{t("simulate:pick")}</span>}
            <Button look="primary" data-testid="simulate-apply" disabled={!picked.length || !Object.keys(asked).length || isBehind} title={Object.keys(asked).length ? undefined : t("simulate:typeFirst")} onClick={() => applyTo(repo, picked, asked)} className="phone:hidden">{picked.length ? t("simulate:applyTo", { count: picked.length }) : t("simulate:applyToSome")}…</Button>
          </>
        )}
      </Band>
      {error && <p role="alert" className="shrink-0 px-1 text-sm text-danger">{error.message}</p>}
      {every ? <Table spec={allSpec} rows={allRows} may={may} about={EVERY_SOURCE} onSelect={(rows) => setPicked((before) => (rows.length || before.length ? rows : before))} waiting={waiting} />
        : <Table spec={spec} rows={rows} may={may} about={source} waiting={waiting} />}
    </section>
  );
}

