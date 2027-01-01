/**
 * Every answer the app keeps belongs to an area, and an area says what its answers are made from.
 * That is all the app needs to know what to load again after something happened (data/stale.ts).
 */
const AREAS = {
  dashboard: "index",
  tree: "index",
  search: "index",
  churn: "index",
  excluded: "index",
  stats: "index",
  file: "index",
  folder: "index",
  /** Column values worked out in the background, row by row. */
  rowValues: "index",
  simulate: "snapshots",
  snapshots: "snapshots",
  sources: "snapshots",
  policies: "policies",
  /** What a new snapshot would do, which depends on the folder's policy. */
  newSnapshot: "policies",
  engine: "live",
  tasks: "live",
  jobs: "live",
  indexStatus: "live",
  logs: "live",
  backblaze: "backblaze",
} as const satisfies Record<string, "index" | "snapshots" | "policies" | "backblaze" | "live">;

export type Area = keyof typeof AREAS;
export type MadeFrom = (typeof AREAS)[Area];

export const madeFrom = (area: Area): MadeFrom => AREAS[area];
export const isArea = (value: unknown): value is Area => typeof value === "string" && value in AREAS;

/** Answers of one repository. The repository is part of the key, so switching it needs no resets. */
export const repoKey = <Inputs extends unknown[]>(area: Area, repo: string, ...inputs: Inputs) =>
  [area, repo, ...inputs] as const;

/** Answers about KopiaLens itself: repositories and settings, licence, write mode. */
export const appKey = <Inputs extends unknown[]>(...inputs: Inputs) => ["app", ...inputs] as const;
