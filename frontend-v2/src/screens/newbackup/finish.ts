import { api } from "@/api/client";
import { openTab } from "@/address/view";
import { queryClient } from "@/data/client";
import type { JobStatus } from "@/data/jobs";
import { markStale } from "@/data/stale";
import { designNow } from "@/look/design";
import { startJob } from "@/panels/job/job";
import { inWriteOrder } from "@/panels/exclude/data";
import { i18next } from "@/text/i18n";
import { startOver } from "./choices";
import type { FolderFacts } from "./facts";
import type { Write } from "./plan";
import type { Plan } from "./usePlan";

/** A policy that couldn't be written, so nothing after it was done. */
export class NotSaved extends Error {
  readonly target: string;
  constructor(target: string, why: string) {
    super(why);
    this.target = target;
  }
}

const LOOK_EVERY = 300;
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

/**
 * Writes the policies in one job, which reads each back and tells what runs the backups about them.
 * It is waited for: a first backup without its rules would copy what was to be left out.
 */
export async function savePolicies(repo: string, writes: readonly Write[], label: string): Promise<void> {
  const [first] = writes;
  if (!first) return;
  const { job_id } = await api.post("/api/jobs/start", { kind: "policy_write", repo, params: { writes: inWriteOrder(writes) }, label })
    .catch((error: Error) => { throw new NotSaved(first.target, error.message); }) as { job_id: string };
  let job: JobStatus;
  do {
    await wait(LOOK_EVERY);
    job = await api.get("/api/jobs/status", { query: { job_id } }) as JobStatus;
  } while (job.state === "running");
  markStale(queryClient, { type: "policies-changed", repo });
  const failed = job.results?.find((r) => !r.ok || r.matches === false);
  if (failed || job.state !== "done") throw new NotSaved(failed?.target ?? first.target, failed?.error || job.error || "");
}

/** Folders without a snapshot or a policy are unknown to kopia, and no schedule would ever reach them: they get a policy that only follows the others. */
export const withKnown = (writes: readonly Write[], folders: readonly FolderFacts[]): Write[] => [
  ...writes, ...folders.filter((f) => !f.snapshots && !f.policy?.own && !writes.some((w) => w.target === f.source)).map((f): Write => ({ target: f.source, add: [], fields: {} })),
];

/**
 * Starts all the backups. Only one shows its progress at once; several are followed on the Dashboard.
 * `byServer`: KopiaLens's own kopia server makes them. It may have started a new folder by itself
 * already, and the job then follows that one instead of adding a second.
 */
export async function backUp(repo: string, folders: readonly FolderFacts[], description: string, byServer: boolean, quiet = false): Promise<number> {
  const only = folders.length === 1 && !quiet;
  const started = await Promise.all(folders.map((f) => startJob("snapshot_create", repo, byServer ? { source: f.source, via_server: true, first: !f.snapshots } : { source: f.source, description }, f.path, { quiet: !only })));
  return started.filter(Boolean).length;
}

/** Both in one, for a page that has no room to show how they go. */
export async function startBackups({ repo, folders, writes, choices }: Pick<Plan, "repo" | "folders" | "writes" | "choices">, byServer: boolean): Promise<void> {
  await savePolicies(repo, byServer ? withKnown(writes, folders) : writes, folders.map((f) => f.path).join(", "));
  if (!await backUp(repo, folders, choices.description, byServer, true)) throw new Error(i18next.t("setup:first.failed"));
}

/** Back to where most people came from. What was chosen stays for the next time. */
export const goBack = (repo: string): void => openTab(repo, designNow("newdash", "on") === "on" ? "dashboard" : "sources");
/** The backup is made or saved, so nothing of it is left to choose. */
export function leave(repo: string): void {
  startOver();
  goBack(repo);
}
