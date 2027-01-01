import { ClockCounterClockwise, Flask, Pause, Play, SlidersHorizontal, Stop, Trash, TreeStructure, UploadSimple, WarningCircle } from "@phosphor-icons/react";
import { openTab } from "@/address/view";
import type { Action } from "@/actions/action";
import { pauseChoices, pauseOne, resumeOne, snapshotNow, stopBackup } from "@/actions/backups";
import { api } from "@/api/client";
import { runsHere } from "@/data/backups";
import { folderKey, folderOf, ownerOf } from "@/data/owners";
import * as format from "@/format/format";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { DeleteSource } from "@/panels/source/DeleteSource";
import { simulateSource } from "@/screens/snapshots/place";
import { say, type Text } from "@/text/text";

import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import type { Column, Pill, TableSpec } from "@/ui/table/columns";
import type { OverdueAs, SourceRow, SourcesView } from "./rows";
import { stoppedLines } from "./stopped";
import { showStopped } from "./StoppedWindow";

const uploading = ({ live, job }: SourceRow) => live?.status === "UPLOADING" || !!job;
const paused = ({ live }: SourceRow) => live?.paused ?? null;

/** Why pausing isn't possible: only KopiaLens's own backups can be paused from here. */
const cantPause = ({ engine }: SourceRow): Text | null => {
  if (runsHere(engine)) return null;
  if (engine?.choice !== "kopialens") return { key: "dashboard:off.notOurs" };
  if (engine.state === "maintenance") return { key: "dashboard:off.maintenance" };
  return { key: engine.state === "paused" ? "dashboard:off.paused" : "dashboard:off.notRunning" };
};

/** What is happening with a folder right now, in place of its buttons. */
function status(row: SourceRow): Pill | null {
  const { live, job } = row;
  if (live?.status === "UPLOADING") {
    const { hashedBytes = 0, cachedBytes = 0, estimatedBytes = 0, directory } = live.progress ?? {};
    const done = hashedBytes + cachedBytes;
    const size = format.size(done);
    const percent = estimatedBytes ? Math.min(100, Math.round((done * 100) / estimatedBytes)) : null;
    const words = percent === null ? say({ key: "dashboard:status.running" }) : say({ key: "dashboard:status.share", values: { percent } });
    const soFar = estimatedBytes ? say({ key: "dashboard:status.of", values: { size, all: format.size(estimatedBytes) } }) : size;
    const tip = [say({ key: "dashboard:status.soFar", values: { size: soFar } }), directory].filter(Boolean).join("\n");
    if (row.running === "circle") return { label: percent === null ? size : `${percent}% · ${size}`, tone: "warn", tip, progress: percent };
    return { label: row.running === "words" ? `${words} · ${size}` : words, tone: "warn", tip };
  }
  if (live?.status === "PENDING") return { label: say({ key: "dashboard:status.waiting" }), tone: "warn", tip: say({ key: "dashboard:status.waitingTip" }) };
  if (job) return { label: say({ key: "dashboard:status.running" }), tone: "warn", ...(row.running === "circle" && { progress: null }) };
  const pause = paused(row);
  if (!pause) return null;
  const tip = pause.until ? say({ key: "dashboard:status.until", values: { when: format.moment(pause.until) } }) : say({ key: "dashboard:status.untilResume" });
  return { label: say({ key: "dashboard:status.paused" }), tone: "neutral", tip };
}

const LATE = 15 * 60_000;
const nextOf = ({ live, next_snapshot }: SourceRow) => live?.next ?? next_snapshot;
/** Another app makes these backups, and kopia saves nothing when nothing changed: a missed time is then no warning. */
const quietly = ({ quiet, engine }: SourceRow) => !!quiet || (!!engine && engine.choice !== "kopialens" && !!engine.engine && engine.engine !== "none");

const OVERDUE: Readonly<Record<OverdueAs, Pick<Pill, "tone" | "sign">>> = {
  word: { tone: "warn" }, clock: { tone: "warn", sign: "clock" }, greyclock: { tone: "neutral", sign: "clock" }, warning: { tone: "warn", sign: "warning" }, redwarning: { tone: "danger", sign: "warning" },
};

const overdue = (as: OverdueAs) => (row: SourceRow): Pill | null => {
  const next = nextOf(row);
  if (!next || row.hideOverdue) return null;
  const pill = (tip: Text): Pill => ({ ...OVERDUE[as], label: say({ key: "dashboard:overdue.label" }), tip: say(tip) });
  if (row.live) {
    const late = format.toDate(next).getTime() < Date.now() - LATE && !uploading(row) && row.live.status !== "PENDING";
    return late ? pill({ key: "dashboard:overdue.here" }) : null;
  }
  if (!row.missed_at || !row.overdue || quietly(row)) return null;
  return pill({ key: "dashboard:overdue.nobody", values: { when: format.moment(row.missed_at) } });
};

/** A stopped backup looks like any other until someone restores from it. One that runs right now is only not done yet. */
const wasStopped = (row: SourceRow): boolean => !!row.stopped && !uploading(row);
const stoppedTip = (row: SourceRow): string => stoppedLines(row).join("\n");
/** Where a row's last backup is written, for a window that opens from the row's menu. */
function placeOf(row: SourceRow): DOMRect {
  const drawn = [...document.querySelectorAll<HTMLElement>("[data-row]")].find((e) => e.dataset.row === row.source && e.offsetParent);
  return (drawn?.querySelector(".kl-flag") ?? drawn?.querySelector("[data-column=last_time]") ?? drawn ?? document.body).getBoundingClientRect();
}

const noChanges = (row: SourceRow): string | null => {
  if (row.live || !row.missed_at || !quietly(row)) return null;
  return row.last_time ? say({ key: "dashboard:noChanges", values: { when: format.moment(row.last_time) } }) : say({ key: "dashboard:noChangesEver" });
};

/** What somebody new to backups asks: how big, how many, what it costs, and when. The other columns are off until they are turned on. */
const SIMPLE: readonly string[] = ["source", "logical_latest", "files_latest", "snaps", "physical", "last_time", "next_snapshot", "actions"];
function simply(columns: readonly Column<SourceRow>[]): Column<SourceRow>[] {
  const place = (id: string) => (SIMPLE.includes(id) ? SIMPLE.indexOf(id) : SIMPLE.length);
  const roomy = (c: Column<SourceRow>) => (c.grows ? { ...c, max: 90 } : c.min ? c : { ...c, min: 6 });
  return columns.map((c) => (SIMPLE.includes(c.id) ? roomy(c) : { ...c, optional: true })).toSorted((a, b) => place(a.id) - place(b.id));
}

/** `oneOwner`: every folder is backed up by the same user on the same computer, so a column that says who would only repeat it. */
export function dashboardTable(repo: string, { pageSize, oneOwner, late, view }: { pageSize: number | undefined; oneOwner: boolean; late: OverdueAs; view: SourcesView }): TableSpec<SourceRow> {
  const one = (run: (row: SourceRow) => void | Promise<void>) => ([row]: readonly SourceRow[]) => row && run(row);

  const showSnapshots: Action<SourceRow> = {
    id: "show-snapshots", icon: ClockCounterClockwise, label: () => ({ key: "dashboard:actions.showSnapshots" }), run: one((row) => openTab(repo, "snapshots", { source: row.source })),
  };
  const showInTree: Action<SourceRow> = { id: "show-in-tree", icon: TreeStructure, label: () => ({ key: "dashboard:actions.showInTree" }), run: one((row) => openTab(repo, "tree", { source: row.source })) };
  const simulate: Action<SourceRow> = { id: "simulate-source", icon: Flask, label: () => ({ key: "dashboard:actions.simulate" }), run: one((row) => simulateSource(repo, row.source)) };
  const now: Action<SourceRow> = {
    id: "snapshot-now", icon: UploadSimple, needs: "non_destructive",
    label: () => ({ key: "dashboard:actions.snapshotNow" }),
    blocked: ([row]) => (row?.starting ? { key: "dashboard:actions.starting" } : null),
    run: one((row) => snapshotNow(repo, row.source, !!paused(row))),
  };
  const pause: Action<SourceRow> = {
    id: "pause", icon: Pause, label: () => ({ key: "dashboard:actions.pause" }), choices: pauseChoices,
    applies: ([row]) => !!row?.engine && !paused(row),
    blocked: ([row]) => (row ? cantPause(row) : null),
    run: ([row], choice) => row && choice !== undefined ? pauseOne(repo, row.source, choice, uploading(row)) : undefined,
  };
  const resume: Action<SourceRow> = {
    id: "resume", icon: Play, label: () => ({ key: "dashboard:actions.resume" }),
    applies: ([row]) => !!row && !!paused(row), run: one((row) => resumeOne(repo, row.source)),
  };
  const seeStopped: Action<SourceRow> = {
    id: "stopped", icon: WarningCircle, label: () => ({ key: "dashboard:actions.stopped" }), applies: ([row]) => !!row && wasStopped(row), run: one((row) => showStopped(row, placeOf(row))),
  };
  const openPolicy: Action<SourceRow> = { id: "open-policy", icon: SlidersHorizontal, label: () => ({ key: "dashboard:actions.openPolicy" }), run: one((row) => showPolicy(repo, row.source)) };

  const deleteSource: Action<SourceRow> = {
    id: "delete-source", icon: Trash, label: () => ({ key: "dashboard:actions.delete" }),
    run: one((row) => showPanel((close) => <DeleteSource repo={repo} source={row.source} reclaimable={row.freeable} onClose={close} />)),
  };

  // The same actions with the short words that fit in a row, and only the ones that make sense there now.
  const inRow: Action<SourceRow>[] = [
    { ...now, label: ([row]) => ({ key: row?.starting ? "dashboard:actions.starting" : "dashboard:actions.now" }), applies: ([row]) => !!row && !status(row) },
    { ...openPolicy, label: () => ({ key: "dashboard:actions.policy" }), applies: ([row]) => !!row && !status(row) },
    { ...resume, label: () => ({ key: "dashboard:actions.resumeShort" }) },
    {
      id: "stop-backup", icon: Stop, label: () => ({ key: "dashboard:actions.stop" }), applies: ([row]) => !!row && uploading(row),
      run: one((row) => (row.job ? api.post("/api/jobs/stop", { job_id: row.job.job_id }).then(() => undefined, notifyFailure) : stopBackup(repo, row.source))),
    },
  ];

  // The latest snapshot, then all snapshots, then what the folder costs the repository, and the times beside the buttons
  const columns: Column<SourceRow>[] = [
    { id: "source", title: "dashboard:columns.source", tip: "dashboard:tips.source", card: "title", grows: true, min: 13, max: 44, raw: (r) => r.source,
      cell: { kind: "path", value: (r) => folderOf(r.source) }, sort: { by: "value", key: (r) => folderKey(r.source) } },
    { id: "owner", title: "dashboard:columns.owner", tip: "dashboard:tips.owner", max: 14, optional: oneOwner, cell: { kind: "text", value: (r) => ownerOf(r.source) } },
    { id: "logical_latest", title: "dashboard:columns.size", tip: "dashboard:tips.size", card: "value", cell: { kind: "size", value: (r) => r.logical_latest } },
    { id: "files_latest", title: "dashboard:columns.files", tip: "dashboard:tips.files", cell: { kind: "count", value: (r) => r.files_latest } },
    { id: "physical_latest", title: "dashboard:columns.physical", tip: "dashboard:tips.physical", cell: { kind: "size", value: (r) => r.physical_latest } },
    { id: "snaps", title: "dashboard:columns.snaps", tip: "dashboard:tips.snaps", cell: { kind: "count", value: (r) => r.snaps } },
    { id: "files_distinct", title: "dashboard:columns.filesAll", tip: "dashboard:tips.filesAll", cell: { kind: "count", value: (r) => r.files_distinct } },
    { id: "physical", title: "dashboard:columns.physicalAll", tip: "dashboard:tips.physicalAll", cell: { kind: "size", value: (r) => r.physical } },
    { id: "accum", title: "dashboard:columns.accum", tip: "dashboard:tips.accum", cell: { kind: "ratio", value: (r) => r.accum || null } },
    { id: "dedup", title: "dashboard:columns.dedup", tip: "dashboard:tips.dedup", cell: { kind: "ratio", digits: 0, value: (r) => r.dedup } },
    { id: "repo_pct", title: "dashboard:columns.share", tip: "dashboard:tips.share", cell: { kind: "percent", value: (r) => r.repo_pct } },
    { id: "freeable", title: "dashboard:columns.reclaimable", tip: "dashboard:tips.reclaimable", cell: { kind: "size", value: (r) => r.freeable } },
    { id: "pins", title: "dashboard:columns.pins", tip: "dashboard:tips.pins", cell: { kind: "count", value: (r) => r.pins } },
    { id: "last_time", title: "dashboard:columns.last", tip: "dashboard:tips.last", card: "note",
      cell: {
        kind: "time", fresh: true, value: (r) => r.last_time, flag: (r) => (wasStopped(r) && !r.isPutAside ? { tip: stoppedTip(r), open: (from) => showStopped(r, from) } : null),
        tip: (r) => (wasStopped(r) && r.isPutAside ? stoppedTip(r) : null),
      } },
    { id: "next_snapshot", title: "dashboard:columns.next", tip: "dashboard:tips.next", cell: { kind: "time", fresh: true, value: nextOf, mark: overdue(late), tip: noChanges } },
    { id: "actions", title: "dashboard:columns.actions", align: "center", min: 9, cell: { kind: "actions", actions: inRow, status } },
  ];

  return {
    id: view === "simple" ? "dashboard-simple" : "dashboard",
    rowId: (row) => row.source,
    sort: { column: "source", descending: false },
    select: "one",
    open: (row) => openTab(repo, "snapshots", { source: row.source }),
    empty: "dashboard:empty",
    ...(pageSize && { pageSize }),
    actions: [showSnapshots, showInTree, simulate, null, seeStopped, now, pause, resume, openPolicy, null, deleteSource],
    copy: { path: (r) => folderOf(r.source), source: (r) => r.source },
    columns: view === "simple" ? simply(columns) : columns,
  };
}
