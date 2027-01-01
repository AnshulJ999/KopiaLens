/** The sections of Settings, in the order of their list. */
export const GROUPS = [
  ["app", ["general", "appearance", "desktop", "notifications"]],
  ["data", ["repositories", "indexing", "diskscan", "backblaze"]],
  ["access", ["account", "encryption", "recovery", "remote", "permissions", "tokens"]],
  ["more", ["licence", "updates", "config", "advanced", "experimental", "about"]],
] as const;
export type SectionId = (typeof GROUPS)[number][1][number];

/** Small apps of their own rather than lists of settings: a search names them and offers to open them. */
export const APPS: ReadonlySet<SectionId> = new Set(["notifications", "repositories", "account", "encryption", "recovery", "remote", "permissions", "tokens", "licence", "config", "about"]);

interface Common {
  in: SectionId;
  /** Read once when KopiaLens starts. */
  restart?: true;
  /** Seen after the page is loaded again. */
  reload?: true;
  /** Where settings.json keeps it; "kopialens" when left out. */
  at?: "backblaze" | "top";
  /** What it is where KopiaLens doesn't know it yet: an older one behind a newer page. */
  otherwise?: string | number | boolean;
  /** What it changes is seen at once, so nothing says "Saved". */
  seen?: true;
}
export type Field = Common & (
  | { kind: "pick"; of: readonly (string | number)[] }
  | { kind: "switch" }
  /** A length of time, kept in seconds. */
  | { kind: "time"; min?: number }
  | { kind: "number"; min?: number; max?: number; step?: number }
  | { kind: "text" }
  /** Several, typed with commas between them. */
  | { kind: "list" }
);

/**
 * Every setting that a control of its own saves. Its texts are in text/en/settings.json under the
 * same name: `labels`, `notes`, and the names of its choices in `choices`.
 */
export const FIELDS = {
  number_style: { in: "general", kind: "pick", of: ["system", "en-US", "de-DE", "fr-FR", "en-IN"] },
  byte_units: { in: "general", kind: "pick", of: ["decimal", "binary"] },
  date_style: { in: "general", kind: "pick", of: ["system", "dmy", "mdy", "iso"] },
  clock: { in: "general", kind: "pick", of: ["system", "12", "24"] },
  time_format: { in: "general", kind: "pick", of: ["auto", "relative", "absolute"], seen: true },
  header_search_only: { in: "general", kind: "switch" },
  search_dedupe_by: { in: "general", kind: "pick", of: ["path", "content"] },
  ask_snapshot_now: { in: "general", kind: "switch" },
  snapshot_progress: { in: "general", kind: "pick", of: ["panel", "button"], otherwise: "panel" },
  start_page: { in: "general", kind: "pick", of: ["dashboard", "sources", "search", "tree", "last"], otherwise: "dashboard" },
  page_address: { in: "general", kind: "switch", reload: true, otherwise: true },
  folder_picker: { in: "general", kind: "pick", of: ["auto", "native", "browser"] },
  mount_dir: { in: "general", kind: "text" },
  mount_host_path: { in: "general", kind: "text" },

  theme: { in: "appearance", kind: "text", seen: true },
  density: { in: "appearance", kind: "pick", of: ["comfortable", "normal", "compact", "dense", "custom"], seen: true },
  density_pct: { in: "appearance", kind: "number", min: 70, max: 140, seen: true },
  density_space: { in: "appearance", kind: "number", min: 40, max: 160, seen: true, otherwise: 100 },
  font: { in: "appearance", kind: "text", seen: true },
  file_icons: { in: "appearance", kind: "pick", of: ["material", "filled", "outline", "fluent", "emoji"], seen: true },
  sort_arrows: { in: "appearance", kind: "pick", of: ["sorted", "all"], seen: true },
  tab_motion: { in: "appearance", kind: "pick", of: ["fade", "slide", "none"], seen: true, otherwise: "fade" },
  table_align: { in: "appearance", kind: "pick", of: ["auto", "left", "center", "right"], seen: true },
  panel_layout: { in: "appearance", kind: "pick", of: ["classic", "tabbed"] },
  hide_overdue: { in: "appearance", kind: "switch" },
  docs_view: { in: "appearance", kind: "pick", of: ["popup", "side"] },
  policy_layout: { in: "appearance", kind: "pick", of: ["tabs", "scroll"] },
  policy_leave: { in: "appearance", kind: "pick", of: ["ask", "keep"] },
  repo_labels: { in: "appearance", kind: "pick", of: ["short", "full"] },
  repo_status: { in: "appearance", kind: "pick", of: ["auto", "one", "top"], seen: true, otherwise: "auto" },
  repo_chip_click: { in: "appearance", kind: "pick", of: ["card", "switch"], otherwise: "card" },
  logo: { in: "appearance", kind: "pick", of: ["k3g", "k6s", "k3a", "tile", "none"], seen: true },
  retention_chips: { in: "appearance", kind: "pick", of: ["uniform", "kopiaui", "custom"] },
  retention_chip_color: { in: "appearance", kind: "text" },
  show_pro_badge: { in: "appearance", kind: "switch", seen: true },
  show_beta_badge: { in: "appearance", kind: "switch", seen: true, otherwise: true },

  desktop_signin: { in: "desktop", kind: "switch" },
  tray_click: { in: "desktop", kind: "pick", of: ["window", "menu"] },
  tray_double_click: { in: "desktop", kind: "pick", of: ["window", "none"] },
  tray_icon: { in: "desktop", kind: "pick", of: ["k3g", "k6s", "k3a", "tile", "mono", "q3", "q1", "s3", "r4", "slice", "q"] },
  notifications: { in: "desktop", kind: "pick", of: ["all", "warnings", "off"] },

  index_mode: { in: "indexing", kind: "pick", of: ["daily", "changes", "interval", "off"] },
  index_min_gap: { in: "indexing", kind: "pick", of: [1800, 3600, 7200, 14400, 21600] },
  index_time: { in: "indexing", kind: "text" },
  index_interval: { in: "indexing", kind: "pick", of: [14400, 21600, 43200, 86400] },
  dashboard_mode: { in: "indexing", kind: "pick", of: ["nightly", "interval"] },
  index_keep_versions: { in: "indexing", kind: "pick", of: [0, 1, 2, 3] },
  index_backup_dir: { in: "indexing", kind: "text" },
  light_interval: { in: "indexing", kind: "pick", of: [300, 600, 900, 1800, 3600, 7200, 14400, 21600] },
  light_mode: { in: "indexing", kind: "pick", of: ["in_use", "always", "off"] },
  dashboard_refresh: { in: "indexing", kind: "pick", of: [0, 300, 900, 1800, 3600] },
  dashboard_interval: { in: "indexing", kind: "pick", of: [3600, 7200, 14400, 28800] },

  disk_lookup: { in: "diskscan", kind: "pick", of: ["auto", "everything", "scan", "off"] },
  disk_scan_budget: { in: "diskscan", kind: "time", min: 1 },
  disk_scan_background: { in: "diskscan", kind: "switch" },
  disk_count_drives: { in: "diskscan", kind: "switch" },
  disk_ignore_search: { in: "diskscan", kind: "switch" },
  disk_follow_links: { in: "diskscan", kind: "switch" },
  disk_scan_threads: { in: "diskscan", kind: "pick", of: [0, 1, 2, 4, 8, 16] },
  disk_sizes_minutes: { in: "diskscan", kind: "pick", of: [0, 60, 15, 5] },
  es_path: { in: "diskscan", kind: "text" },
  excluded_tolerance: { in: "diskscan", kind: "pick", of: [0, 0.02, 0.05, 0.1, 0.15] },
  disk_show_local: { in: "diskscan", kind: "switch" },
  drive_gone_hours: { in: "diskscan", kind: "pick", of: [1, 6, 24, 48, 168, 0], otherwise: 24 },

  updates: { in: "backblaze", kind: "pick", of: ["auto", "off"], at: "backblaze" },
  bzdata_path: { in: "backblaze", kind: "text", at: "backblaze" },
  computer: { in: "backblaze", kind: "pick", of: ["auto", "this", "other"], at: "backblaze" },
  store: { in: "backblaze", kind: "pick", of: ["parquet", "sqlite"], at: "backblaze" },
  bz_reindex_min_gap: { in: "backblaze", kind: "pick", of: [3600, 7200, 10800, 14400, 21600, 28800, 36000, 43200, 86400], at: "backblaze" },
  history_days: { in: "backblaze", kind: "number", min: 7, at: "backblaze" },
  collapse_prefixes: { in: "backblaze", kind: "list", at: "backblaze" },

  update_check: { in: "updates", kind: "switch" },
  update_channel: { in: "updates", kind: "pick", of: ["stable", "beta"] },
  usage_stats: { in: "updates", kind: "switch" },

  duckdb_memory: { in: "advanced", kind: "pick", of: ["", "512MB", "1GB", "2GB", "3GB", "4GB", "6GB", "8GB"], restart: true },
  duckdb_threads: { in: "advanced", kind: "pick", of: [0, 1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64], restart: true },
  index_worker_timeout: { in: "advanced", kind: "time", min: 600 },
  index_first_timeout: { in: "advanced", kind: "time", min: 600 },
  index_wait_unreachable: { in: "advanced", kind: "time", min: 60 },
  index_stall_timeout: { in: "advanced", kind: "time" },
  reindex_after_delete_delay: { in: "advanced", kind: "time" },
  remove_plan_cap: { in: "advanced", kind: "number", min: 1000, step: 1000 },
  index_retry_delay: { in: "advanced", kind: "time", min: 60 },
  index_max_retries: { in: "advanced", kind: "number", min: 0, max: 5 },
  quit_indexing: { in: "advanced", kind: "pick", of: ["finish", "stop"] },
  folder_prewarm_budget: { in: "advanced", kind: "time" },
  startup_delay: { in: "advanced", kind: "time", restart: true },
  rank_count: { in: "advanced", kind: "pick", of: [1000, 5000, 10000, 25000, 50000] },
  listing_backend: { in: "advanced", kind: "pick", of: ["subprocess", "server"], restart: true, at: "top" },
  debug_log: { in: "advanced", kind: "switch" },
  experimental: { in: "advanced", kind: "switch" },
  control_api: { in: "advanced", kind: "switch", restart: true },
  port: { in: "advanced", kind: "number", min: 1024, max: 65535, restart: true },
  control_port: { in: "advanced", kind: "number", min: 1024, max: 65535, restart: true },
  log_cleanup_days: { in: "advanced", kind: "pick", of: [0, 30, 60, 90, 180, 365] },
  task_history_days: { in: "advanced", kind: "pick", of: [0, 30, 90, 180, 365] },
  task_routine_seconds: { in: "advanced", kind: "pick", of: [0.5, 1, 2, 5, 10] },
  task_routine_hours: { in: "advanced", kind: "pick", of: [24, 48, 168] },
  engine_takeback: { in: "advanced", kind: "pick", of: ["auto", "wait"] },

  exp_notes: { in: "experimental", kind: "switch", reload: true },
} as const satisfies Record<string, Field>;

export type Key = keyof typeof FIELDS;
export const isKey = (name: string): name is Key => name in FIELDS;
export const fieldOf = (key: Key): Field => FIELDS[key];

/** Reset only one at a time: a port needs a restart, and what is sent out is the user's own choice. */
const RESET_ALONE: ReadonlySet<string> = new Set(["port", "control_port", "update_check", "usage_stats"]);
export const KEYS = Object.keys(FIELDS).filter(isKey);
export const RESET_TOGETHER = KEYS.filter((key) => !RESET_ALONE.has(key));
