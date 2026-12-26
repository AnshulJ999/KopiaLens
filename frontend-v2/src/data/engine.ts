import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { inDesktopApp } from "@/boot";
import { notifyFailure, notifyInfo, notifyWarning } from "@/ui/notice";
import { appKey } from "./areas";
import { queryClient } from "./client";
import { isHeld, newDataWaits } from "./held";
import { reloadIndexNotices } from "./notices";
import { markStale } from "./stale";

export interface BackupPause {
  on: boolean;
  /** Seconds since 1970; null until someone resumes. */
  until?: number | null;
}

/** Who makes a repository's backups, and how that is going. */
export interface RepoEngine {
  repo: string;
  choice: string;
  state: string;
  engine: string;
  /** In words: which other app is making them. */
  conflict?: string | null;
  until_restart?: boolean;
  pause?: BackupPause;
  next?: string | number | null;
  error?: string | null;
  retry_at?: number | null;
  /** Counts finished backups and maintenance runs. */
  done_seq?: number;
  /** Maintenance that runs on this computer now, whoever started it. `since`: seconds since 1970. */
  maintenance?: { app: string; label: string; full: boolean; since: number } | null;
  /** What the snapshots say, where KopiaLens doesn't make them. */
  evidence?: { known?: boolean; last_snapshot?: string | null; by?: string; overdue?: boolean };
}

interface EngineState {
  pause?: BackupPause;
  repos: RepoEngine[];
  running_tasks?: number;
  alert_seq?: number;
  approvals_waiting?: number;
}

interface Alert { title: string; body?: string; level: string }

/** In the desktop app the system shows these; a browser shows them here. */
async function showAlerts(after: number): Promise<void> {
  const { alerts = [] } = await api.get("/api/engine/alerts", { query: { after } }) as { alerts?: Alert[] };
  for (const { title, body, level } of alerts) {
    if (level === "info") continue;
    const message = body ? `${title}. ${body}` : title;
    if (level === "notice") notifyInfo(message);
    else if (level === "error") notifyFailure(message);
    else notifyWarning(message);
  }
}

export const engineQuery = queryOptions({
  queryKey: appKey("engine"),
  queryFn: async ({ signal, queryKey }) => {
    const before = queryClient.getQueryData<EngineState>(queryKey);
    const now = await api.get("/api/engine/status", { signal }) as EngineState;
    if (!before) return now;
    if ((before.approvals_waiting ?? 0) !== (now.approvals_waiting ?? 0)) void queryClient.invalidateQueries({ queryKey: appKey("approvals") });
    const seen = before.alert_seq ?? 0;
    if ((now.alert_seq ?? 0) > seen) {
      void reloadIndexNotices();
      if (!inDesktopApp) void showAlerts(seen).catch(() => { /* they stay in Logs */ });
    }
    for (const { repo, done_seq = 0 } of now.repos) {
      const old = before.repos.find((r) => r.repo === repo);
      if (!old || (old.done_seq ?? 0) === done_seq) continue;
      if (markStale(queryClient, { type: "snapshots-changed", repo, created: true }, isHeld())) newDataWaits();
    }
    return now;
  },
  staleTime: 0,
  refetchInterval: 10_000,
});

export async function resumeBackups(repo: string | null): Promise<void> {
  await api.post("/api/engine/resume", { repo });
  await queryClient.invalidateQueries({ queryKey: engineQuery.queryKey });
}
