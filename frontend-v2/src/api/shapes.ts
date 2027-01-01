// The shapes of what the server takes and answers. `routes.ts` says which route has which.

export interface About {
  notices: boolean;
  version: string;
  commit: string | null;
  profile: "desktop" | "server";
  data_dir: string;
  config_dir: string;
  data_format: number;
  kopia: KopiaProgram;
  python: string;
  os: string;
  compiled: boolean;
  platform: string;
  certificates: string;
}

export interface AccessUpdate {
  access?: string | null;
  access_addresses?: string[] | null;
  https?: string | null;
  https_cert?: string | null;
  https_key?: string | null;
  trusted_proxies?: string[] | null;
  allowed_hosts?: string[] | null;
}

export interface Account {
  has_account: boolean;
  username: string | null;
  sign_in_on: boolean;
  protected: boolean;
  /** The sign-in password is the encryption password too. */
  unlocks_encryption: boolean;
  session_days: number;
  session_choices: number[];
  encryption: AccountEncryption;
  first_run: FirstRun;
}

export interface AccountChange {
  ok: boolean;
  /** The encryption password changed with the sign-in password. */
  both?: boolean;
  state: Account;
}

export interface AccountEncryption {
  configured: boolean;
  enabled: boolean;
  unlocked: boolean;
}

export interface AllReposSearchPage {
  results: SearchFile[];
  total: number;
  offset: number;
  limit: number;
  sort: string;
  searched: string[];
  skipped: SkippedRepo[];
  max_depth: number;
  typed: TypedSearch | null;
}

export interface AllSourcesSimulation {
  rows: SimulatedSource[];
  /** The true total: what several sources share is counted once. */
  combined_reclaim: number;
  combined_reclaim_gb: number;
  sum_per_source: number;
  shared_between_sources: number;
  shared_between_sources_gb: number;
  policy: Record<string, number | null>;
  cached: boolean;
  computed_at: number;
  note: string | null;
}

export interface AnalysisResult {
  saved: boolean;
  reason: string | null;
}

export interface AnalysisStart {
  started: boolean;
  reason?: string;
  source?: string;
  repo?: string;
}

export interface AnalysisStatus {
  repo: string;
  analyzing_all: boolean;
  last_run: AnalysisResult | null;
}

export interface AnswerRequest {
  kopia_user?: string;
}

export interface ApiToken {
  id: string;
  name: string;
  mode: WriteMode | null;
  created: number | null;
  created_by: string;
  /** None: never. */
  expires: number | null;
  expired: boolean;
  last_used: number | null;
}

export interface ApiTokens {
  tokens: ApiToken[];
  modes: WriteMode[];
  labels: Record<string, string>;
  expiry_days: number[];
  default_expiry_days: number;
  default_mode: WriteMode;
  sign_in: boolean;
}

export interface AppLog {
  /** Newest first. */
  records: LogRecord[];
  path: string;
  file: "app" | "debug";
  debug_available: boolean;
  truncated: boolean;
}

/** The repositories in the user's order, and every setting. */
export interface AppState {
  repos: Repo[];
  kopia: KopiaProgram;
  data: DataFolder;
  settings: ServedSettings;
}

/** Something an API token asked to do that needs the user's yes. */
export interface Approval {
  id: string;
  token_id: string;
  token_name: string;
  token_mode: string;
  method: string;
  route: string;
  label: string;
  detail: string;
  /** Name and value pairs. */
  facts: string[][];
  sample: string[];
  sample_total: number;
  request: string;
  needs_password: boolean;
  created: number;
  expires: number;
  status: string;
  decided_by: string | null;
  decided: number | null;
}

export interface Approvals {
  approvals: Approval[];
  waiting: number;
  ttl: number;
  has_account: boolean;
}

export interface AttachRequest {
  config_file?: string | null;
  name?: string;
  short_name?: string;
  counts_as_backup?: boolean;
  allow_duplicate?: boolean;
}

export interface AuditLog {
  /** Oldest first. */
  records: AuditRecord[];
  size: number;
  /** Per filter: "changes", "snapshots", "previews", "failed". */
  counts: Record<string, number>;
}

/** One recorded action. A damaged line has only ``ts``, ``event`` and ``action``. */
export interface AuditRecord {
  ts: string | null;
  event: string;
  action: string;
  repo?: string | null;
  summary?: Record<string, unknown>;
  rc?: number | null;
  duration_s?: number | null;
  log_file?: string | null;
  actor?: string | null;
}

export interface Autostart {
  available: boolean;
  on: boolean;
  pending: boolean;
}

export interface AutostartRequest {
  on: boolean;
}

export interface BackblazeAddRequest {
  index?: boolean;
}

export interface BackblazeAdded {
  ok: boolean;
  repo: Repo;
  drives: number;
  started: boolean;
}

/** A day on which very many files left the backup. */
export interface BackblazeLeft {
  day: string;
  files: number;
  /** They only went to another folder. */
  is_moved: boolean;
  /** Some of them did, so nobody knows the exact number. */
  is_about: boolean;
}

export interface BackblazeLeftFrom {
  files: number;
  /** How many folders there are, of which the largest come with the answer. */
  count: number;
  folders: { folder: string; files: number }[];
}

export interface BackblazeCategory {
  num: number;
  bytes: number;
}

export interface BackblazeChurn {
  total_recent: number;
  rows: BackblazeChurnRow[];
  depth: number;
  cached_at?: number;
}

export interface BackblazeChurnRow {
  folder: string;
  count: number;
  pct: number;
  drive: string;
  status: "active" | "excluded" | "gone";
  backed_now: number;
  bytes_now: number;
  /** Backed files compared with the oldest day on record; None without one. */
  delta: number | null;
}

/** When Backblaze last finished a backup, as text: YYYYMMDDhhmmss and milliseconds. */
export interface BackblazeCompleted {
  localdatetime?: string;
  gmt_millis?: string;
}

export interface BackblazeCoverageDrive {
  drive: string;
  label: string;
  path: string;
  total_files: number;
  backed_files: number;
  backed_bytes: number;
  excluded_files: number;
  excluded_bytes: number;
  auth_files: number | null;
  diff: number | null;
  kopia_backed_files: number;
  kopia_backed_bytes: number;
}

export interface BackblazeCoverageDrives {
  drives: BackblazeCoverageDrive[];
  grand_files: number;
  grand_bytes: number;
  /** The Kopia figures mean something: this is the same computer. */
  cross_check: boolean;
}

export interface BackblazeCoverageList {
  prefix: string;
  items: BackblazeEntry[];
  count: number;
}

export interface BackblazeDay {
  day: string;
  files: number | null;
  bytes: number | null;
  /** Without the files whose content Backblaze already had. */
  uploaded?: number;
  /** Files that left the backup that day, because they were deleted or moved. */
  gone?: number;
}

export interface BackblazeDrive {
  drive: string;
  label: string;
  root: string;
  total: number;
  backed: number;
}

export interface BackblazeDriveTotals {
  drive: string;
  label: string;
  root: string;
  total: number;
  backed_files: number;
  backed_bytes: number;
  excluded_files: number;
  excluded_bytes: number;
  /** Backblaze's own figures; None when it reports none for the drive. */
  auth_files: number | null;
  auth_bytes: number | null;
  /** backed_files - auth_files. Files still in the upload queue explain a difference. */
  diff: number | null;
  queue_files: number;
}

export interface BackblazeEncryption {
  repo: string;
  generation: number | null;
  encrypted: boolean;
  pending: boolean;
  exists: boolean;
}

export interface BackblazeEntry {
  name: string;
  is_dir: boolean;
  total_files: number;
  total_bytes: number;
  backed_files: number;
  backed_bytes: number;
  excluded_files: number;
  excluded_bytes: number;
  status: BackupState;
  excl_rule: string | null;
}

export interface BackblazeExclusions {
  layers: BackblazeRuleLayers;
  impact: BackblazeRuleImpact[];
  /** Folder rules that match no file. */
  dormant_folders: string[];
}

export interface BackblazeFile {
  drive: string;
  full_path: string;
  name: string;
  ext: string | null;
  size: number;
  /** 1 when a rule leaves it out, else 0. */
  excluded: number;
  excl_rule: string | null;
}

export interface BackblazeFolder {
  prefix: string;
  children: BackblazeEntry[];
}

export interface BackblazeFolderGroup {
  folder: string;
  files: number;
  bytes: number;
}

export interface BackblazeFolderGroups {
  depth: number;
  rows: BackblazeFolderGroup[];
}

export interface BackblazeFolderRequest {
  path: string;
}

export interface BackblazeHealth {
  ok: boolean;
  issues: string[];
  notices: BackblazeNotice[];
  left: BackblazeLeft[];
  drives: BackblazeDriveTotals[];
  remaining: BackblazeRemaining;
  version: BackblazeVersion;
}

export interface BackblazeKopiaCoverage {
  prefix: string;
  /** By child name: lower case on Windows, exact on a Mac. */
  coverage: Record<string, KopiaCoverage>;
}

export interface BackblazeNamingGap {
  folder: string;
  backed_files: number;
  backed_bytes: number;
  excluded_files: number;
  excluded_bytes: number;
  total_files: number;
  total_bytes: number;
  status: BackupState;
}

export interface BackblazeNamingGaps {
  query: string;
  rows: BackblazeNamingGap[];
}

/** What to paste into Backblaze, or ``error``. */
export interface BackblazeNewRule {
  how?: string;
  snippet?: string;
  error?: string;
}

export interface BackblazeNotice {
  id: string;
  level: "info";
  text: string;
}

export interface BackblazeOverview {
  rows: BackblazeDriveTotals[];
  auth_grand_files: number;
  auth_grand_bytes: number;
  cached_at: number | null;
}

export interface BackblazePathStatus {
  found: boolean;
  excluded?: boolean;
  rule?: string | null;
  size?: number | null;
}

/** The drive being read. There is none before the first and after the last, while the share is None or 1. */
export interface BackblazeProgress {
  drive: string | null;
  /** Which drive it is, counted from 1. */
  at: number | null;
  of: number | null;
  /** How much of Backblaze's file lists is read, from 0 to 1. */
  share: number | null;
}

export interface BackblazeQueue {
  total_files: number;
  total_bytes: number;
  by_drive: BackblazeQueueDrive[];
  by_folder: BackblazeFolderGroup[];
  /** When Backblaze last wrote its queue. None: KopiaLens never found it. */
  updated: number | null;
  has_list: boolean;
  /** Backblaze's own count, which exists even without a queue to read. */
  left_files: number;
  left_bytes: number;
}

export interface BackblazeQueueDrive {
  drive: string | null;
  files: number;
  bytes: number | null;
}

export interface BackblazeRefresh {
  started: boolean;
  reason?: string;
}

/** Backblaze's own count of what is left to upload, as text. Empty until it writes one. */
export interface BackblazeRemaining {
  remaining_files?: string;
  remaining_bytes?: string;
}

export interface BackblazeRuleImpact {
  rule: string;
  files: number;
  bytes: number;
}

export interface BackblazeRuleLayers {
  folders: string[];
  extensions: string[];
  editable_count: number;
  mandatory_count: number;
}

export interface BackblazeRun {
  started: string;
  ended: string;
  files: number;
  bytes: number;
}

export interface BackblazeSearchPage {
  total: number;
  rows: BackblazeFile[];
  typed: TypedSearch | null;
}

export interface BackblazeSessions {
  runs: BackblazeRun[];
  uploads: BackblazeUploadDay[];
  backup_days: BackblazeDay[];
  last_30d: BackblazeWindow;
}

export interface BackblazeSettings {
  bzdata_path: string;
  computer: "auto" | "this" | "other";
  updates: "auto" | "off";
  store: "parquet" | "sqlite";
  history_days: number;
  bz_reindex_min_gap: number;
  collapse_prefixes: string[];
  eventlog_archive_path: string;
  [name: string]: unknown;
}

export interface BackblazeSetup {
  found: boolean;
  path: string;
  /** The folder is there, but this account can't read it. */
  blocked: boolean;
  blocked_path: string;
  host_mac: boolean;
  added: boolean;
  drives: number;
  default: string;
  computer: string;
  this_computer: boolean;
  platform: string;
}

export interface BackblazeStats {
  grand_files: number;
  grand_bytes: number;
  /** By Backblaze's category: "docs", "pict", "music", "video", "zips", "everything" and so on. */
  filestats: Record<string, BackblazeCategory>;
  remaining: BackblazeRemaining;
  last_completed: BackblazeCompleted;
  overview: Record<string, string>;
  zbytes_history: unknown[];
  fileids_total: number | null;
}

export interface BackblazeStatus {
  building: boolean;
  /** While building: what it is busy with, once it has said so. */
  progress: BackblazeProgress | null;
  /** The Backblaze data folder can be reached. */
  available: boolean;
  last_run: number | null;
  last_error: string | null;
  rebuild_queued: boolean;
  last_check_ts: number | null;
  last_reindex_ts: number | null;
  /** Backblaze's own last scan. */
  last_scan: number | null;
  /** Backblaze has newer data that is not indexed yet. */
  pending: boolean;
  waiting_for_scan: boolean;
  folder_change_pending: boolean;
  computer: string;
  built?: boolean;
  drives?: BackblazeDrive[];
  total_files?: number;
  backed_files?: number;
  cached_at?: number | null;
  remaining?: BackblazeRemaining;
  platform?: "windows" | "mac";
  sep?: string;
  /** False: another computer's data, so nothing is compared with this one's Kopia backups. */
  this_computer?: boolean;
  error?: string;
}

export interface BackblazeUploadDay {
  date: string;
  success: number | null;
  fail: number | null;
}

export interface BackblazeVersion {
  installed: string;
  newest: string;
  platform: "windows" | "mac";
  outdated: boolean;
}

export interface BackblazeWindow {
  files: number;
  bytes: number;
  uploaded?: number;
}

/** The path this folder has in the backups, when it is another computer's. */
export interface BackedUpAs {
  path: string;
  computer: string;
}

export interface BackupBody {
  repo: string;
}

export interface BackupComputers {
  computers: string[];
}

/** What the snapshot list says about backups another app runs. Empty when no list is in memory. */
export interface BackupEvidence {
  known?: boolean;
  last_snapshot?: string | null;
  by?: string;
  overdue?: boolean;
}

/** What there is to back up on this computer. */
export interface BackupPlaces {
  /** The user's folder; empty where there is none, as in a container. */
  home: string;
  folders: UserFolder[];
  drives: DriveSpace[];
}

export type BackupState = "backed" | "excluded" | "mixed";

export interface BackupsDetail {
  status: RepoBackups | DemoBackups;
  view: BackupsView;
  health: BackupsMessage[] | null;
  /** Signs of another app; nothing is wrong by itself. */
  hints: BackupsMessage[];
  identity: NameCheck | null;
  sources: EngineSource[];
}

export interface BackupsMessage {
  level: "info" | "warn" | "error";
  title: string;
  detail: string;
}

/** What was found on this computer. A demo repository sends only the first three. */
export interface BackupsView {
  engine: string;
  running: RunningKopia[];
  conflict: string | boolean;
  repo?: string;
  choice?: "kopialens" | "external";
  config?: string;
  identity?: string;
  kopiaui_config?: string;
  kopiaui_shares_file?: boolean;
  kopiaui_installed?: boolean;
  kopiaui_running?: boolean;
  kopiaui_autostart?: boolean;
  /** KopiaLens took it over from KopiaUI, and handing it back puts KopiaUI's connection in its place again. */
  kopiaui_gets_back?: boolean;
  blinkdisk_vault?: string;
  blinkdisk?: boolean;
  /** The computer that runs the repository's maintenance. */
  owner?: string | null;
  owner_is_us?: boolean | null;
}

export interface BasicPolicySummary {
  schedule: string;
  retention: string;
  ignore: string[];
  compression: string;
  ignore_dot_files?: string[];
  ignore_cache_dirs?: boolean;
  max_file_size?: number | null;
  ignore_identical?: boolean;
}

export interface BatchDetailRequest {
  repo: string;
  files: Record<string, unknown>[];
  all_versions?: boolean;
}

/** What the certificate says, or ``error``. */
export interface Certificate {
  subject?: string;
  names?: string[];
  expires?: string;
  sha256?: string;
  error?: string;
}

export interface ChangePasswordRequest {
  old: string;
  new: string;
}

export interface Changes {
  add?: string[];
  remove?: string[];
  delete_policy?: boolean;
  fields?: Record<string, unknown>;
  order?: string[] | null;
}

export interface ChoiceRequest {
  repo: string;
  choice: string;
  how?: string;
  password?: string;
}

export interface Churn {
  repo: string;
  days: number;
  depth: number;
  cutoff: string;
  stamp: string;
  v: number;
  computed_at: number;
  elapsed: number;
  cached: boolean;
  total_bytes: number;
  /** What the repository really grew by: content in several places counted once. */
  total_bytes_deduped: number;
  total_files: number;
  total_versions: number;
  group_count: number;
  by_source: ChurnSource[];
  by_folder: ChurnFolder[];
  by_ext: ChurnFileType[];
}

export interface ChurnFileType {
  bytes: number;
  logical: number;
  files: number;
  versions: number;
  size_now?: number;
  physical_latest?: number;
  ext: string;
}

export interface ChurnFolder {
  bytes: number;
  logical: number;
  files: number;
  versions: number;
  size_now?: number;
  physical_latest?: number;
  folder: string;
  sources: string[];
  source_count: number;
}

export interface ChurnSource {
  bytes: number;
  logical: number;
  files: number;
  versions: number;
  size_now?: number;
  physical_latest?: number;
  source: string;
  top_folder: string;
  top_folder_bytes: number;
  /** A source that contains this one, so its new data counts there too. */
  nested_in: string | null;
  physical_all?: number | null;
}

export interface CodeRequest {
  code?: string;
}

export interface ComputerFolder {
  name: string;
  path: string;
}

export interface ComputerFolders {
  path: string;
  parent: string;
  folders: ComputerFolder[];
  truncated: boolean;
}

/** This computer's own formats; one that can't be told is left out. */
export interface ComputerFormats {
  /** The browser runs on this computer, so these formats are the user's. */
  local: boolean;
  locale?: string | null;
  clock?: "12" | "24";
  date?: "dmy" | "mdy" | "iso";
  number?: "en-US" | "en-IN" | "de-DE" | "fr-FR";
}

export interface ConfigBackup {
  id: string;
  kind: string | null;
  at: number | null;
  app_version: string;
  note: string;
  files: string[];
  groups: string[];
  size: number;
}

export interface ConfigBackups {
  backups: ConfigBackup[];
  notices: ConfigNotice[];
  keep: Record<string, number>;
  groups: string[];
}

/** A settings file that could not be read, and what replaced it. */
export interface ConfigNotice {
  id: string;
  at: number;
  file: string;
  kept_as: string | null;
  kind: "recovered" | "reset";
  backup_id?: string;
  backup_at?: number;
}

export interface ConnectRequest {
  provider: string;
  fields?: Record<string, unknown>;
  password?: string;
  name?: string;
  short_name?: string;
  counts_as_backup?: boolean;
  allow_duplicate?: boolean;
  config_location?: string;
  config_folder?: string;
}

export interface ConnectionCheck {
  ok: boolean;
  config_file: string;
  error: string;
  type: string;
  kind: string;
  unique_id: string;
  capacity: number | null;
  available: number | null;
  config: Record<string, unknown>;
  missing_config?: true;
  /** With ``missing_config``. */
  reconnect?: ReconnectNeeds;
}

export interface ConnectionMove {
  repo: string;
  from: string;
  to: string;
  ours: boolean;
  default: boolean;
  used_by: string[];
}

export interface ConnectionMoved {
  ok: boolean;
  repo: Repo;
  to: string;
}

export interface ConnectionRestored {
  ok: boolean;
  status: ConnectionCheck;
}

export interface ContainerFolders {
  docker: boolean;
  attached: string[];
  folders: FoundRepositoryFolder[];
}

export interface ContentStats {
  count: number;
  total_bytes: number;
  packed_bytes: number;
  compression_pct: number | null;
}

export interface CopiesShare {
  bytes: number;
  count: number;
  paths: FileAt[];
}

export interface CountRequest {
  path: string;
}

/** One of kopia's own task counters, keyed by kopia's name for it. */
export interface Counter {
  value: number;
  /** "bytes"; empty or left out for a plain count. */
  units?: string;
  /** "error", "warning", "notice" or empty. */
  level: string;
}

export interface CronLine {
  line: string;
  error: string;
  meaning: string;
  next: string[];
}

export interface Dashboard {
  rows: DashboardRow[];
  /** Stored size of the whole repository, each piece once. */
  union_total: number;
  elapsed: number;
  cached: boolean;
  /** Changes when the set of snapshots does. */
  hash: string;
  computed_at: number;
  /** These are the previous numbers; the new ones are being worked out. */
  stale?: boolean;
  stale_build_in_progress?: boolean;
}

/** One backed-up source. */
export interface DashboardRow {
  /** Position by physical size, largest first, from 0. */
  rank: number;
  source: string;
  snaps: number;
  logical_latest: number;
  logical_sum: number;
  /** Stored size of every version, each piece once within the source. */
  physical: number;
  physical_latest: number;
  /** physical / physical_latest; 0 when the latest version is too small to compare. */
  accum: number;
  /** Share of the repository's stored size, 0-100. */
  repo_pct: number;
  freeable: number;
  /** logical_sum / physical. */
  dedup: number;
  pins: number;
  /** Date only (YYYY-MM-DD), "?" with no snapshot. ``first_time`` has the exact moment. */
  first: string;
  last: string;
  first_time: string;
  last_time: string;
  /** An ISO time; without a zone it is the server's local time. */
  next_snapshot: string | null;
  status: string | null;
  files_latest: number;
  /** Paths ever backed up, across every snapshot. */
  files_distinct: number;
  missed_at: string | null;
  /** A slot passed with no snapshot, but the same computer backed up after it: nothing was new here. */
  quiet: boolean;
  overdue: boolean;
}

export interface DataFile {
  path: string;
  bytes: number;
}

export interface DataFolder {
  version: number;
  app_version: number;
  unversioned: boolean;
  /** Written by a newer KopiaLens, so this one leaves it alone. */
  newer: boolean;
  pending: UpgradeStep[];
  running: boolean;
  last: UpgradeRun | null;
  error: string;
  detail: string;
}

export interface DecideRequest {
  password?: string | null;
}

export type DeletePlan = RemovalPlan | HoldingSnapshotsPlan;

export interface DeleteStats {
  freeable: number;
  physical: number;
  capped: boolean;
  /** The same with the other way of matching. */
  alt_freeable: number;
  kept?: number;
  kept_files?: MatchedFile[];
  kept_count?: number;
}

export interface DemoBackups {
  repo: string;
  choice: "kopialens";
}

export interface DescriptionChange {
  ok: boolean;
  /** kopia's saved password was not found: ask for it and send again. */
  need_password?: boolean;
}

export interface DescriptionSaved {
  ok: boolean;
  description: string;
}

export interface DiagnosticsPreview {
  id: string;
  /** Each file's name and text. */
  files: Record<string, string>;
  file_name: string;
}

export interface DiffBody {
  repo: string;
  target: string;
  changes: Changes;
  price?: boolean;
}

export interface DiskLookup {
  mode: "auto" | "everything" | "scan" | "off";
  provider: "everything" | "scan" | null;
  available: boolean;
  everything: EverythingState;
  scanner?: ScannerState;
  note: string;
  scan_budget: number;
  scans: DiskScan[];
}

export interface DiskNotes {
  unreadable: string[];
  other_fs: string[];
}

export interface DiskScan {
  id: number;
  path: string;
  kind: string;
  state: "queued" | "running" | "done" | "stopped";
  /** "long" is a count the user started, shown with Stop. */
  lane: "short" | "long";
  why: string;
  files: number;
  folders: number;
  bytes: number;
  seconds: number;
}

export interface DiskScanStart {
  scan: DiskScan;
}

export interface DiskScanStop {
  stopped: boolean;
}

export interface Docs {
  pages: Record<string, DocsPage>;
  groups: DocsGroup[];
  files: string[];
}

export interface DocsGroup {
  title: string;
  pages: string[];
}

export interface DocsPage {
  title: string;
  md: string;
}

export interface DriveSpace {
  path: string;
  used: number;
  total: number;
}

export interface DryRunSummary {
  entries?: number;
  snapshots?: number;
  final_line?: string;
}

export interface EditRequest {
  name?: string | null;
  mode?: string | null;
  days?: number | null;
  password?: string | null;
}

export interface EnabledRequest {
  on: boolean;
  code?: string;
  password?: string;
}

export interface EncryptionChange {
  ok: boolean;
  status: EncryptionStatus;
}

export interface EncryptionLevelStart {
  /** The job's id. */
  started: string;
  job: JobStatus;
  status: EncryptionStatus;
}

export interface EncryptionReset {
  ok: boolean;
  removed: number;
  failed: number;
  kept_copy: string;
  reindex: string[];
  failed_paths: UnremovedFile[];
  status: EncryptionStatus;
}

export interface EncryptionResetPreview {
  configured: boolean;
  remove: LostFile[];
  /** Files that lose only their encrypted lines. */
  trim: LostFile[];
  reindex: string[];
  backblaze: boolean;
  bytes: number;
  history_lost: number;
  drives: number;
  aside_dir: string;
}

export interface EncryptionStatus {
  configured: boolean;
  level: "off" | "index" | "full";
  enabled: boolean;
  unlocked: boolean;
  remembered: boolean;
  remember_state: "waiting" | "unavailable" | "on" | "off";
  has_recovery: boolean;
  pending: string[];
  repos: RepoEncryption[];
  backblaze: BackblazeEncryption;
  files_pending: number;
  /** Lists of drives that still have to be written anew. */
  drives_pending: number;
  set_aside: SetAsideFolder[];
}

export interface EngineAlert {
  id: number;
  ts: number;
  repo: string | null;
  level: "info" | "warn" | "error";
  title: string;
  body: string;
}

export interface EngineAlerts {
  alerts: EngineAlert[];
}

export interface EnginePause {
  on: boolean;
  /** None while on: until resumed. */
  until: number | null;
  scope: "all" | "repo";
}

export interface EngineSource {
  source: string;
  status: string;
  next: string | null;
  task: string;
  paused: PausedSource | null;
  progress: UploadProgress | null;
}

export interface EngineSources {
  running: boolean;
  sources: EngineSource[];
}

export interface EngineStatus {
  pause: EnginePause;
  repos: RepoBackups[];
  running_tasks: number;
  alert_seq: number;
  approvals_waiting: number;
}

export interface EverythingState {
  supported: boolean;
  /** None when it was not looked for. */
  installed: boolean | null;
  running: boolean | null;
  es_path?: string;
  es_found?: boolean;
}

export interface ExcludedDrive {
  path: string;
  used: number;
  total_size: number | null;
  total_files: number | null;
  counting: boolean;
  state: string;
  counted_at: number | null;
  backed_bytes: number;
  backed_files: number;
  excluded_bytes: number;
  excluded_files: number;
  bz_backed_bytes: number;
  bz_backed_files: number;
  /** A folder or network place added in Settings, not a drive. */
  place: boolean;
  backed_up_as: BackedUpAs | null;
  /** The id of its list. */
  drive?: string;
  /** Another computer it belongs to, and whether that is connected now. */
  computer?: { id: string; name: string; host: string };
  here?: boolean;
  states?: Partial<Record<FileState, FilesAndBytes>>;
  reasons?: ExcludedReasons | null;
  without?: NotCompared[];
}

export interface ExcludedDrives {
  drives: ExcludedDrive[];
  everything_ok: boolean;
  /** Somebody has set up the lists of the drives. */
  has_lists: boolean;
  without: NotCompared[];
  disk_lookup: DiskLookup;
}

export interface ExcludedEntry {
  name: string;
  is_dir: boolean;
  status: "backed" | "partial" | "excluded" | "new" | "changed" | "missed" | "repository" | "empty" | "counting" | "not_counted" | "other_disk" | "unreadable" | "in_cloud";
  disk_bytes: number;
  backed_bytes: number;
  excluded_bytes: number;
  pct_excluded: number | null;
  backed_files: number;
  excluded_files: number;
  total_size: number;
  total_files: number;
  last_backed: string;
  /** The repositories that hold it, joined with "+"; "bz" is Backblaze. */
  repo: string;
  bz_backed_bytes: number;
  bz_backed_files: number;
  mtime: string | null;
  /** Folders only. */
  counted_at?: number | null;
  /** A kopia repository whose size nobody knows. */
  is_uncounted?: boolean;
  /** On a drive with a list: files and bytes by what they are to the backups, only the states there are. */
  states?: Partial<Record<FileState, FilesAndBytes>>;
  /** Folders only: why parts of it aren't in a backup. */
  reasons?: ExcludedReasons | null;
  /** Files only: what it is, the rule that leaves it out, or the limit of the policy that does. */
  state?: FileState;
  rule?: string | null;
  limit?: "too_large" | "cache" | null;
}

export interface ExcludedList {
  folder: string;
  items: ExcludedEntry[];
  total_excluded: number;
  total_backed: number;
  count: number;
  /** While above 0, ask again shortly. */
  counting: number;
  not_counted: number;
  counted_at: number | null;
  notes: DiskNotes;
  not_indexed: boolean;
  backed_up_as: BackedUpAs | null;
  scans: DiskScan[];
  /** On a drive with a list: the drive, its computer when that is another one, and what there is by state. */
  drive?: string;
  computer?: string | null;
  states?: Partial<Record<FileState, FilesAndBytes>>;
  without?: NotCompared[];
  /** The folder isn't on the drive any more. */
  gone?: boolean;
  /** The folder is a kopia repository, or lies in one, so its folders aren't listed. */
  is_repository?: boolean;
}

export interface ExclusionCover {
  source: string;
  root: string;
  rel_path: string;
  matches: boolean;
  already_excluded: boolean;
}

export interface ExclusionImpact {
  files: number;
  bytes: number;
  by_source: SourceImpact[];
}

export interface ExclusionLevel {
  level: number;
  name: string;
  folder: boolean;
  root: boolean;
}

export interface ExclusionReason {
  rule: string;
  kind: string | null;
  owner: string | null;
  anchor: string | null;
  name: string | null;
  path: string | null;
  /** The folder above the path that the rule leaves out. */
  via?: string;
}

export interface ExclusionSource {
  source: string;
  root: string;
  origin: RuleOrigin;
  owner: string | null;
  already_excluded: boolean;
}

/** A policy that can take the rule. */
export interface ExclusionTarget {
  target: string;
  role: "owner" | "start" | "child" | "folder" | "global";
  is_global: boolean;
  existing_rule_count: number;
  will_create_policy: boolean;
  inherits_from: string | null;
  /** Copied into the new policy, which would otherwise replace them. */
  inherited_rules: string[];
  uses_count: number;
  pattern: string | null;
  patterns: string[];
  pattern_roots: PatternRoots[];
  pattern_anchored: boolean;
  covers: ExclusionCover[];
  /** Sources it newly leaves the path out of. */
  protects: number;
  smart: boolean;
  impact: ExclusionImpact | null;
}

export interface ExclusionTargets {
  repo: string;
  path: string;
  shape: string;
  sources: ExclusionSource[];
  /** The suggested ones first. */
  targets: ExclusionTarget[];
  smart_shape: string | null;
  /** The path and each folder above it. */
  levels: ExclusionLevel[];
  similar_default: string | null;
  sep: string | null;
  note?: string;
}

export interface FailedFile {
  path: string;
  error: string;
}

export interface FeedbackRequest {
  message?: string;
  email?: string;
  rating?: number | null;
  quote?: boolean;
}

export interface FieldPlan {
  field: string;
  value: unknown;
  rows: FieldPlanRow[];
  /** The one policy every target takes the value from, where a single edit would do. */
  common_parent: string | null;
}

export interface FieldPlanRow {
  target: string;
  own: unknown;
  effective: unknown;
  from: string;
  inherits: boolean;
  creates_policy: boolean;
  no_effect: boolean;
}

export interface FileAt {
  source: string;
  full_path: string;
}

export interface FileChunk {
  /** kopia's id with Pro, else "#1", "#2" and so on, numbered as in the breakdown's ``pieces``. */
  cid: string;
  packed: number;
  refs: number;
  /** Removing the file frees it. */
  exclusive: boolean;
}

export type FileDetail = FoundFile | NotFound;

export interface FileDetailVersion {
  snapshot_id: string;
  start_time: string;
  size: number;
  /** With Pro. */
  content_id?: string | null;
}

export interface FileSpace {
  source: string;
  full_path: string;
  /** Every version together. None while the index does not know the file's pieces. */
  stored: number | null;
  frees: number | null;
}

export interface FileVersion {
  snapshot_id: string;
  start_time: string;
  size: number | null;
  mtime: string | null;
  /** With Pro. */
  content_id?: string | null;
}

export interface FileVersions {
  /** Newest first. */
  versions: FileVersion[];
  /** How many different contents they hold. */
  contents: number;
}

export interface FilesSpace {
  rows: FileSpace[];
}

export interface FirstIndexStart {
  ok: boolean;
  queued: string[];
  started: boolean;
}

export interface FirstRun {
  /** A server install where nobody has chosen a protection yet. */
  required: boolean;
  open: boolean;
  closes_at: number | null;
  needs_code: boolean;
}

export interface FolderChild {
  child: string;
  physical: number;
  files: number;
  is_folder: boolean;
}

export interface FolderContents {
  prefix: string;
  rows: FolderEntry[];
}

/** The folder's exact space, over every version. */
export interface FolderDetail {
  prefix: string;
  source: string | null;
  logical: number;
  physical: number;
  physical_newest?: number | null;
  freeable: number;
  /** When the identical copies elsewhere go too. */
  freeable_with_copies?: number;
  shared: number;
  files: number;
  objects: number;
  all_versions: boolean;
  /** Worked out on an older index; a newer answer is on its way. */
  stale: boolean;
  cached: boolean;
  computed_at: number;
  elapsed: number;
  stamp: string;
  rules?: number;
  versions?: number;
  capped?: boolean;
}

export interface FolderDetailRequest {
  repo: string;
  prefix: string;
  source?: string | null;
}

export interface FolderEntry {
  child: string;
  is_folder: boolean;
  files: number;
  physical: number;
  logical: number;
  versions: number;
  last_seen: string | null;
  deleted_files: number;
  source: string;
}

export interface FolderFileType {
  /** Empty: no extension. None: all the remaining types together. */
  ext: string | null;
  files: number;
  physical: number;
  logical: number;
}

export interface FolderGroup {
  folder: string;
  loose: boolean;
  /** The files' own Physical added up, which ranks the list; ``physical`` is the exact figure. */
  phys: number | null;
  logical: number | null;
  files: number;
  deleted_files: number;
  first_seen: string | null;
  last_seen: string | null;
  excl: number;
  sources: number;
  source: string | null;
  physical: number | null;
  physical_all: number | null;
  freeable: number | null;
  /** When the identical copies elsewhere go too. */
  freeable_with_copies?: number | null;
  folder_versions: number | null;
}

export interface FolderGroups {
  rows: FolderGroup[];
  depth: number;
  mode: "deepest" | "nested" | "own";
  typed: TypedSearch | null;
}

/** How big a folder is, and what lists of exclusion rules would leave out of it. */
export interface FolderMeasure {
  provider: "everything" | "scan" | null;
  available: boolean;
  note: string;
  size: number | null;
  files: number | null;
  complete: boolean;
  /** False where only the number of finds is known. */
  sized: boolean;
  parts: LeftOutPart[];
  /** By list. */
  found: Record<string, LeftOutFinds>;
  /** Rules that kopia couldn't read either. */
  unread: string[];
}

export interface FolderPolicy {
  prefix: string;
  source: string;
  policy: PolicySummary;
  found: boolean;
}

export interface FolderSource {
  source: string;
  files: number;
  physical: number;
  logical: number;
  first_seen: string | null;
  last_seen: string | null;
  deleted_files: number;
  /** "covers" backs up the whole folder; "inside" starts at a folder within it. */
  relation: "covers" | "inside";
  overlap: number;
  policy: PolicySummary | null;
}

export interface FolderSummary {
  prefix: string;
  files: number;
  physical: number;
  logical: number;
  first_seen: string | null;
  last_seen: string | null;
  deleted_files: number;
  versions: number;
  source_count: number;
  sources: FolderSource[];
  /** The five biggest. */
  children: FolderChild[];
  file_types: FolderFileType[];
  last_30_days: FolderWindow | null;
  covers: number;
  sub_policies: number;
  max_overlap: number;
  /** Several sources back up the folder itself, so deleting from one leaves it in the others. */
  multi_source: boolean;
}

export interface FolderValues {
  folder: string;
  loose: boolean;
  physical: number | null;
  physical_all: number | null;
  freeable: number | null;
  /** When the identical copies elsewhere go too. */
  freeable_with_copies?: number | null;
  files: number | null;
  logical: number | null;
}

export interface FolderValuesRequest {
  repo: string;
  folder: string;
  loose?: boolean;
  q?: string;
  words?: string;
  source?: string | null;
  ext?: string | null;
  ext_exclude?: string | null;
  deleted_only?: boolean;
  over_gb?: number;
  file_min_gb?: number;
  file_max_gb?: number;
  date_from?: string | null;
  date_to?: string | null;
  first_from?: string | null;
  min_versions?: number;
  shared_min?: number;
}

export interface FolderVersionCounts {
  /** By folder. */
  versions: Record<string, number>;
}

export interface FolderVersions {
  prefix: string;
  folder_versions: number;
  snapshots: number;
  sources: number;
}

export interface FolderVersionsRequest {
  repo: string;
  folders: string[];
}

export interface FolderWindow {
  bytes: number;
  files: number;
  versions: number;
  days: number;
}

export interface FoundBreakdown {
  found: true;
  all_versions: number;
  frees: number;
  copies: CopiesShare;
  shared: OthersShare;
  /** Bytes something else uses that the index can't name yet. */
  unmatched: number;
  /** The figures for removing those files too; None when there are too many. */
  together: TogetherShare | null;
  pieces: Record<string, PieceUse>;
}

export interface FoundConnection {
  config_file: string;
  filename: string;
  folder: "data" | "kopia" | "blinkdisk";
  kopiaui: boolean;
  is_default: boolean;
  managed: boolean;
  type: string;
  kind: string;
  label: string;
  /** Credentials are replaced by "***". */
  config: Record<string, unknown>;
  description: string;
  in_store: boolean;
  repo_id: string;
}

export interface FoundConnections {
  dir: string;
  configs: FoundConnection[];
  container: ContainerFolders;
}

export interface FoundFile {
  found: true;
  source: string;
  full_path: string;
  /** With Pro. */
  content_id?: string | null;
  versions: FileDetailVersion[];
  logical: number;
  /** The newest version's. */
  physical: number;
  physical_all_versions: number;
  /** What removing every version from every holder frees. */
  freeable: number;
  shared: number;
  /** The newest version's 200 largest; ``chunk_count`` counts all. */
  chunks: FileChunk[];
  chunk_count: number;
  other_paths: FileAt[];
  holders: string[];
  locations: number;
  /** Files with this content, this one included. */
  instances: number;
  reclaim_everywhere: number;
}

export interface FoundPrunePlan {
  found: true;
  token: string;
  kind: "file" | "folder";
  full_path: string;
  holders: string[];
  other_machines: unknown;
  stored: number;
  unknown: number;
  rows: PruneVersion[];
}

export interface FoundRepositoryFolder {
  path: string;
  in_store: boolean;
}

/** The repository folder around a maintenance run. */
export interface FreedSpace {
  before: number;
  after: number;
  freed: number;
}

export interface Freshness {
  repos: RepoFreshness[];
  now: number;
  pause: Pause;
}

export interface GlobalPolicyEntry {
  target: "global";
  defined: boolean;
  rule_count: number;
  no_parent_ignore: boolean;
  summarized: BasicPolicySummary;
}

export interface GroupsRequest {
  groups?: string[];
  keep?: string[];
}

export interface HealthNote {
  id: string;
  status: "ok" | "info" | "warn";
  title: string;
  detail: string;
  /** What the index holds, in the note about its size. */
  paths?: number;
  versions?: number;
  tip?: string;
  fix_command?: string | null;
}

export interface HelpInfo {
  version: string;
  install_type: string;
  os: string;
  pro: boolean;
  access: string;
  links: HelpLinks;
  update: UpdateStatus;
  /** KopiaLens was updated and nobody has seen what is new yet. */
  changes_unseen: boolean;
}

export interface HelpLinks {
  docs: string;
  repo: string;
  issues: string;
  support_email: string;
  discord: string;
  support: unknown;
}

export interface HoldersBody {
  repo: string;
  full_paths: string[];
  detail?: boolean;
  folders?: boolean;
}

export interface HoldingSnapshot {
  /** Empty without Pro. */
  snapshot_id: string;
  source: string;
  start_time: string;
  pinned: boolean;
  retention: string[];
  paths: string[];
}

/** Delete every snapshot that holds the files. */
export interface HoldingSnapshotsPlan {
  method: "snapshots";
  repo: string;
  by: MatchBy;
  files: PickedFile[];
  holders: string[];
  content_sources: string[];
  candidates: string[];
  versions: number;
  object_count: number;
  names: string[];
  scope: string[];
  snapshots: HoldingSnapshot[];
  pinned_count: number;
  retained_count: number;
  capped: boolean;
  /** Empty without Pro. */
  command: string;
}

export interface Host {
  formats: ComputerFormats;
  os: "windows" | "macos" | "linux";
  docker: boolean;
  /** The server can show a folder on a screen. */
  can_open: boolean;
  file_manager: string;
  folder_picker: "native" | "browser";
  native_picker_possible: boolean;
  mount: MountSupport;
  data_persistent: boolean;
  restart: "desktop" | "addon" | "container" | "";
}

export interface IdentityRequest {
  repo: string;
  identity: string;
}

export interface IgnoreFile {
  path: string;
  name: string | null;
  folder: string;
  source: string;
  from: string | null;
  readable: boolean;
  error: string | null;
  rules: string[];
  rule_count: number;
  in_effect: boolean;
  files: number;
  bytes: number;
  dirs: number;
  by_source: IgnoreFileShare[];
  priced: boolean;
  ts: number;
}

export interface IgnoreFileShare {
  source: string;
  anchor: string | null;
  files: number;
  bytes: number;
}

export interface IgnoreFiles {
  repo: string;
  target: string | null;
  stored: boolean;
  ts: number | null;
  count: number;
  files: IgnoreFile[];
  detail?: string;
  budget_hit?: boolean;
  stopped_early?: string[];
}

export interface ImportApply {
  token: string;
  groups?: string[];
  keep?: string[];
}

export interface IncludeCommand {
  repo: string;
  name: string;
  command: string;
}

export interface IncludeCommands {
  path: string;
  commands: IncludeCommand[];
}

/** The repositories that are indexed one after another now. */
export interface IndexAllStart {
  ok: boolean;
  queued: string[];
}

export interface IndexBackups {
  keep: number;
  dir: string;
  copying: boolean;
  repos: RepoIndexBackups[];
  drives: { drive: string; path: string | null; copy: Record<string, unknown> | null }[];
  config: Record<string, unknown> | null;
  /** Connections that came with a copy and couldn't be made again yet. */
  waiting: { repo: string; error: string | null }[];
}

export interface IndexCounts {
  file_versions: number;
}

/** What a first index will take, each as [low, high]. */
export interface IndexEstimate {
  entries: number[];
  folders: number[];
  exact: boolean;
  bytes: number[];
  seconds: number[];
  stage_seconds: Record<string, number>;
}

export interface IndexLog {
  repo: string;
  lines: string[];
  /** Send it back as ``after`` for the lines that follow. */
  cursor: number;
}

export interface IndexNotice {
  id: string;
  repo: string;
  from: "kept" | "copy";
  generation: number;
  version_at: number | null;
  reason: string;
  at: number;
  kind: "recovered";
  alerted?: boolean;
}

/** Damaged indexes that were replaced by a backup copy, and snapshots that came back after a delete. */
export interface IndexNotices {
  notices: (IndexNotice | SnapshotsBack)[];
}

/** What the indexing panel shows, in one place. */
export interface IndexPanelProgress {
  stage: string | null;
  pct: number | null;
  eta_seconds: number | null;
  estimated: boolean;
  first_estimate: boolean;
  estimate: IndexEstimate | null;
  stages: IndexStage[] | null;
  phase: string | null;
  sync: IndexSync | null;
  seed: IndexSeed | null;
  current_source: string | null;
  /** Why this run takes many times as long as it could: the password isn't known, or kopia's server can't be used. */
  slow?: { why: "password" | "server"; said: string } | null;
}

/** One finished index run. A damaged record has only ``ts``, ``repo``, ``ok`` and ``reason``. */
export interface IndexRun {
  ts: string | null;
  repo: string;
  ok: boolean;
  reason: string | null;
  ts_epoch?: number;
  /** "nightly" (the schedule), "new" (new backups), "delete", "first", or "manual". */
  trigger?: string;
  /** Who started it by hand. */
  actor?: string;
  full?: boolean;
  elapsed?: number;
  log?: unknown;
  stages?: Record<string, number>;
  errors?: Record<string, string>;
  skipped?: string[] | boolean;
  analysis_failed_sources?: unknown;
  refcount_misses?: unknown;
  unreadable_dirs?: unknown;
  warnings?: unknown;
}

export interface IndexRunProgress {
  stage: string | null;
  pct: number | null;
  eta_seconds: number | null;
  estimated: boolean;
  first_estimate?: boolean;
  stages: IndexStage[];
  error?: string;
}

export interface IndexRuns {
  runs: IndexRun[];
}

export interface IndexSeed {
  done: number;
  total: number;
}

export interface IndexStage {
  name: string;
  /** How long it usually takes. */
  seconds: number | null;
  state: "pending" | "current" | "done";
}

/** Whether an index run began. */
export interface IndexStart {
  started: boolean;
  repo?: string;
  full?: boolean;
  /** Why it did not start. */
  reason?: string;
}

export interface IndexStatus {
  repo: string;
  building: boolean;
  never_indexed: boolean;
  /** Set only for a repository reached through a kopia server, which has no index and nothing below. */
  via_server?: boolean;
  snapshots?: number;
  indexed_snapshots?: number;
  files?: number | null;
  error?: string | null;
  /** The steps a run has, in order. Without it, a run has all of them. */
  steps?: string[];
  missing_snapshots?: number;
  last_indexed_at?: string | null;
  summary?: IndexSummary;
  stage?: string | null;
  phase?: string | null;
  pct?: number | null;
  sync?: IndexSync | null;
  seed?: IndexSeed | null;
  current_source?: string | null;
  /** How many sources this run rebuilds. */
  targets?: number | null;
  offline?: boolean;
  offline_reason?: string | null;
  offline_since?: number | null;
  run?: IndexRunProgress;
  progress?: IndexPanelProgress;
  log_tail?: string[];
  queued_repo?: string | null;
}

/** Whether a running index was asked to stop. */
export interface IndexStop {
  stopped: boolean;
  pid?: number;
  /** Why there was nothing to stop. */
  reason?: string;
}

export interface IndexSummary {
  rows: number;
  sources: number;
  snapshots: number;
  distinct_paths: number;
  logical_sum: number;
}

/** Live counters while the backup's folders are read, level by level. */
export interface IndexSync {
  /** When this run began reading, and how many folders an earlier, stopped run had already read: together with ``read`` and ``at`` they give the speed. */
  since: number;
  read0: number;
  read: number;
  at: number;
  level?: number;
  level_folders?: number;
  level_read?: number;
  pieces?: number;
  pieces_read?: number;
  /** The repository can't be reached; the run is waiting for it. */
  waiting_since?: number;
}

/** One job. A job from before the last restart comes from the history file and has fewer fields. */
export interface Job {
  job_id: string;
  kind: JobKind;
  kind_label: string;
  /** It adds policy rules and then deletes what they leave out. */
  also_deletes?: boolean;
  repo: string;
  label: string;
  dry: boolean;
  mutating: boolean;
  state: JobState;
  rc: number | null;
  error: string | null;
  created: number;
  /** None while it waits for indexing or for another change of the repository; ``progress_text`` says which. */
  started: number | null;
  /** Only while it waits: its place among the jobs of the repository that do. */
  in_line?: number;
  finished: number | null;
  elapsed: number;
  /** Commands to run; ``done`` counts the finished ones. */
  total: number;
  done: number;
  errors: number;
  log_path: string;
  counters?: Record<string, Counter>;
  /** History only. */
  detail?: Record<string, unknown>;
  results?: PolicyWriteResult[];
  /** A rule was not saved, so the delete after it waits for the user. */
  held?: boolean;
  target?: string | null;
  line_count?: number;
  commands_text?: string;
  dry_summary?: DryRunSummary;
  summary?: DryRunSummary;
  progress_pct?: number | null;
  progress_text?: string;
  stop_requested?: boolean;
  actor?: string | null;
  note?: string;
  freed?: FreedSpace | null;
  not_restored?: NotRestored;
  /** It was to remove something, and nothing of it was there any more. */
  removed_nothing?: boolean;
  /** Snapshots it named that weren't there any more. */
  already_gone?: number;
  /** Snapshots it left alone, since no newer copy of them was there any more. */
  kept_last?: number;
  /** Files a restore kept as they are, though they differ from the backup. */
  kept_existing?: number;
  /** Files a restore had begun when it ended early. They were taken away again, so that the next one brings them back. */
  removed_unfinished?: number;
  /** Files a restore was replacing when it ended early. They may be neither the old nor the new ones. */
  maybe_incomplete?: string[];
  /** A restore that replaces files which differ from the backup. */
  replaces_files?: boolean;
  /** Only while a backup runs whose storage doesn't answer: since when. */
  storage_silent_since?: number;
  level?: Record<string, unknown>;
  server_task?: string;
  snapshot_id?: string | null;
}

export type JobKind = "remove_files" | "prune_versions" | "snapshot_delete" | "maintenance" | "restore" | "policy_write" | "snapshot_create" | "snapshot_pin" | "snapshot_estimate" | "source_delete" | "move_history" | "snapshot_verify" | "encryption_level" | "blob_stats";

export interface JobList {
  jobs: Job[];
}

export interface JobStartRequest {
  kind: string;
  repo: string;
  params?: Record<string, unknown>;
  label?: string | null;
}

export type JobState = "running" | "done" | "failed" | "stopped" | "interrupted";

export interface JobStatus {
  job_id: string;
  kind: JobKind;
  kind_label: string;
  also_deletes?: boolean;
  repo: string;
  label: string;
  dry: boolean;
  mutating: boolean;
  state: JobState;
  rc: number | null;
  error: string | null;
  created: number;
  started: number | null;
  in_line?: number;
  finished: number | null;
  elapsed: number;
  total: number;
  done: number;
  errors: number;
  log_path: string;
  counters?: Record<string, Counter>;
  detail?: Record<string, unknown>;
  results?: PolicyWriteResult[];
  held?: boolean;
  target?: string | null;
  line_count: number;
  commands_text?: string;
  dry_summary?: DryRunSummary;
  summary?: DryRunSummary;
  progress_pct?: number | null;
  progress_text?: string;
  stop_requested?: boolean;
  actor?: string | null;
  note?: string;
  freed?: FreedSpace | null;
  not_restored?: NotRestored;
  removed_nothing?: boolean;
  already_gone?: number;
  kept_last?: number;
  kept_existing?: number;
  removed_unfinished?: number;
  maybe_incomplete?: string[];
  replaces_files?: boolean;
  storage_silent_since?: number;
  level?: Record<string, unknown>;
  server_task?: string;
  snapshot_id?: string | null;
  /** Output after the ``after`` cursor, each line starting with its time. */
  lines: string[];
  cursor: number;
  /** Lines that left memory before they were asked for; the log file has them. */
  skipped: number;
  from_history?: boolean;
}

export interface JobStop {
  ok: boolean;
  state: JobState;
  how?: "event" | "terminated" | "flagged";
}

export interface JobStopRequest {
  job_id: string;
}

export interface JoinRequest {
  password: string;
  encryption_password: string;
}

export interface KeptIndex {
  generation: number | null;
  published_at: number | null;
  bytes: number;
}

export interface KeyBody {
  key?: string;
}

/** This computer's name in the repository (user@host). Empty when it can't be read. */
export interface KopiaClient {
  user: string;
  host: string;
  enable_actions: boolean;
  /** Only on a server: whether whoever starts it allows scripts to be turned on (``KOPIALENS_ALLOW_SCRIPTS``). */
  server_allows_scripts?: boolean;
}

export interface KopiaCommands {
  commands: string[];
}

export interface KopiaCoverage {
  bytes: number;
  files: number;
  repos: string[];
}

export interface KopiaFound {
  path: string;
  source: string;
  version: string;
  in_use: boolean;
  newest: boolean;
}

export interface KopiaLensSettings {
  columns: unknown[];
  last_panel: string;
  window: Record<string, unknown>;
  tables?: Record<string, unknown>;
  time_format: "auto" | "relative" | "absolute";
  number_style: "system" | "en-US" | "de-DE" | "fr-FR" | "en-IN";
  byte_units: "decimal" | "binary";
  date_style: "system" | "dmy" | "mdy" | "iso";
  /** "system", 12 or 24, as text or a number. */
  clock: string | number;
  theme: string;
  density: "comfortable" | "normal" | "compact" | "dense" | "custom";
  density_pct: number;
  density_space: number;
  font: "inter" | "geist" | "plex" | "system" | "own";
  font_name: string;
  own_themes: unknown[];
  theme_changes: unknown[];
  sort_arrows: "sorted" | "all";
  file_icons: "material" | "filled" | "outline" | "fluent" | "emoji";
  table_align: "auto" | "left" | "center" | "right";
  light_theme: string;
  dark_theme: string;
  logo: string;
  tray_icon: string;
  show_pro_badge: boolean;
  show_beta_badge: boolean;
  repo_labels: "short" | "full";
  retention_chips: "kopiaui" | "uniform" | "custom";
  retention_chip_color: string;
  /** What "/" opens. */
  ui: "classic" | "new";
  page_address: boolean;
  dashboard_page_size: string | number;
  tab_order: string[];
  repo_order?: string[];
  /** Rows per page in Search: a number, as text or not, or "Infinite". */
  page_size: string | number;
  docs_view: "popup" | "side";
  panel_layout: "classic" | "tabbed";
  policy_layout: "tabs" | "scroll";
  policy_leave: "ask" | "keep";
  policy_folded?: string[];
  task_view: string;
  header_search_only: boolean;
  hide_overdue: boolean;
  ask_snapshot_now: boolean;
  snapshot_progress: "panel" | "button";
  repo_status: "auto" | "one" | "top";
  repo_chip_click: "card" | "switch";
  churn_days: string | number;
  churn_depth: number;
  churn_view: "folder" | "source" | "ext";
  churn_default: boolean;
  group_depth: number;
  group_min_depth: number | string;
  group_loose: boolean;
  group_depth_mode: "deepest" | "nested" | "own";
  delete_top_n: number;
  tree_mode: "full" | "changed" | "reclaimable" | "all";
  tree_view: "list" | "tree";
  tree_dedupe: boolean;
  tree_up_row: boolean;
  search_sort: string;
  search_dir: "asc" | "desc";
  search_dedupe: boolean;
  search_kind: "files" | "folders" | "both";
  search_dedupe_by: "path" | "content";
  search_words: "any" | "together";
  recent_backup: string | number;
  snap_source?: string;
  snap_source_by_repo: Record<string, string>;
  tree_source_by_repo: Record<string, string>;
  owner_filter_by_repo: Record<string, string>;
  sim_policy_by_repo: Record<string, unknown>;
  bz_tree_drive?: string;
  bz_churn_depth?: number;
  bz_churn_collapse?: boolean;
  bz_queue_depth?: number;
  bz_queue_collapse?: boolean;
  bz_sessions_layout?: "stacked" | "beside";
  index_mode: "daily" | "changes" | "interval" | "off";
  index_time: string;
  index_interval: number;
  index_worker_timeout: number;
  index_first_timeout: number;
  index_retry_delay: number;
  index_max_retries: number;
  index_wait_unreachable: number;
  index_stall_timeout: number;
  index_keep_versions: number;
  index_backup_dir: string;
  quit_indexing: "finish" | "stop";
  reindex_after_delete_delay: number;
  folder_prewarm_budget: number;
  rank_count: number;
  light_interval: number;
  light_mode: "in_use" | "always" | "off";
  dashboard_mode: "nightly" | "interval";
  dashboard_interval: number;
  dashboard_refresh: number;
  startup_delay: number;
  store_idle_close: number;
  duckdb_memory: string;
  duckdb_threads: number;
  log_cleanup_days: number;
  task_history_days: number;
  task_routine_seconds: number;
  task_routine_hours: number;
  task_hide_routine: boolean;
  audit_hide_routine: boolean;
  audit_groups: string[];
  engine_takeback: "auto" | "wait";
  notify_webhook: Record<string, unknown>;
  notifications: "all" | "warnings" | "off";
  debug_log: boolean;
  kopia_path: string;
  kopia_config_location: string;
  kopia_timeout: number;
  es_path: string;
  disk_lookup: "everything" | "auto" | "scan" | "off";
  disk_scan_budget: number;
  disk_scan_threads: number;
  disk_scan_background: boolean;
  disk_count_drives: boolean;
  disk_ignore_search: boolean;
  disk_follow_links: boolean;
  disk_sizes_minutes: number;
  disk_show_local: boolean;
  drive_gone_hours: number;
  disk_paths: Record<string, unknown>[];
  folder_picker: "auto" | "native" | "browser";
  mount_dir: string;
  mount_host_path: string;
  excluded_tolerance: number;
  remove_plan_cap: number;
  update_check: boolean;
  usage_stats: boolean;
  update_channel: "stable" | "beta";
  experimental: boolean;
  exp_notes: boolean;
  control_api: boolean;
  port: number;
  control_port: number;
  tray_click: "window" | "menu";
  tray_double_click: "window" | "none";
  desktop_signin: boolean;
  write_mode?: WriteMode;
  encryption_level: "off" | "index" | "full";
  encryption: boolean;
  auth_enabled: boolean;
  session_days: number;
  bind_host: string;
  allowed_hosts: string[];
  base_path: string;
  access?: string;
  access_addresses?: string[];
  https?: string;
  https_cert?: string;
  https_key?: string;
  trusted_proxies?: string[];
  onboarded?: boolean;
  setup_skipped?: boolean;
  setup_step?: string;
  setup_rerun?: boolean;
  kopia_user?: string;
  [name: string]: unknown;
}

export interface KopiaPathRequest {
  path?: string;
}

export interface KopiaPlace {
  path: string;
  source: string;
}

export type KopiaPolicy = Record<string, unknown>;

export interface KopiaProgram {
  available: boolean;
  path: string;
  source: string;
  /** Empty until it was read once. */
  version: string;
  tested: string;
  minimum?: string;
  compat?: "older" | "behind" | "newer" | "ok" | "unknown";
  bundled: boolean;
  /** Filled only when kopia was not found. */
  searched: KopiaPlace[];
  detail: string;
}

export interface KopiaPrograms {
  available: boolean;
  path: string;
  source: string;
  version: string;
  tested: string;
  minimum?: string;
  compat?: "older" | "behind" | "newer" | "ok" | "unknown";
  bundled: boolean;
  searched: KopiaPlace[];
  detail: string;
  /** Every kopia on this computer. */
  found: KopiaFound[];
}

export interface LeftOutFinds {
  count: number;
  examples: LeftOutItem[];
}

export interface LeftOutItem {
  path: string;
  size: number | null;
  is_dir: boolean;
}

export interface LeftOutPart {
  /** All the lists these bytes fall under. They are left out when one of them is on. */
  lists: string[];
  bytes: number;
}

export interface LevelRequest {
  level?: string;
  password?: string;
}

export interface Licence {
  state: "none" | "invalid" | "banned" | "expired" | "not_covered" | "active";
  reason: string;
  pending_release: number;
  /** The Pro features this install has not unlocked. */
  locked: ProFeature[];
  /** Each Pro feature with the line that says it needs Pro. */
  features: Record<string, string>;
  pricing_url: string;
  offline_url: string;
  check_host: string;
  demo: boolean;
  demo_hint: boolean;
  id?: string;
  plan?: string;
  name?: string;
  email?: string;
  expires?: string | null;
  renewable?: boolean;
  renew_due?: boolean;
  renew_error?: string;
  source?: string;
  origin?: string;
  stored?: boolean;
  others?: OtherLicence[];
  checked_at?: string | null;
  patreon?: PatreonSupport;
}

export interface LimitsRequest {
  repo: string;
  upload?: number;
  download?: number;
}

export interface LimitsSaved {
  ok: boolean;
  limits: SpeedLimits;
  /** Apps that go by the new limits only after their next start. */
  restart_apps: string[];
}

export interface ListedTask {
  id: string;
  repo: string;
  origin: "kopialens" | "engine";
  kind: string;
  description: string;
  source: string;
  status: string;
  start: number | null;
  end: number | null;
  error: string;
  progress: string;
  counters: Record<string, Counter>;
  done?: number | null;
  total?: number | null;
  in_line?: number;
  storage_silent_since?: number;
  log_path?: string;
  removed?: RemovedSnapshots;
  /** Finished cleanly within a moment, such as a backup with nothing new. */
  routine: boolean;
}

export interface LogRecord {
  ts: number | null;
  level: string;
  logger: string;
  message: string;
}

export interface LostFile {
  path: string;
  what: "keystore" | "index" | "backblaze" | "cache" | "history" | "drives";
  bytes: number;
}

export interface MaintenanceFacts {
  owner: string | null;
  owner_match: boolean;
  full_enabled: boolean;
  quick_enabled?: boolean;
  next_full: string | null;
  next_quick: string | null;
  last_run: string | null;
  last_run_success: boolean | null;
  last_run_age_days: number | null;
  last_quick: string | null;
  last_quick_success: boolean | null;
  last_full: string | null;
  last_full_success: boolean | null;
}

export type MatchBy = "object-id" | "filename";

export interface MatchedFile {
  source: string;
  sources: string[];
  full_path: string;
  size: number | null;
  physical: number | null;
  in_latest: boolean;
}

export interface MeasureBody {
  path: string;
  lists?: RuleList[];
}

export interface MixedSearchPage {
  results: (SearchFile | SearchFolder)[];
  /** Files only; ``folders`` counts the folders of the whole list. */
  total: number;
  folders: number;
  offset: number;
  limit: number;
  typed: TypedSearch | null;
}

export interface ModeRequest {
  repo?: string | null;
  mode?: string | null;
  password?: string | null;
}

export interface Mount {
  pid: number;
  repo: string;
  snapshot_id: string;
  mountpoint: string;
  /** The mount point as the user finds it; in Docker, the folder on the host. */
  shown: string;
  started: number;
  log: string;
  source?: string;
  snap_time?: string;
  path?: string;
  open?: string | null;
}

export interface MountOpenRequest {
  repo: string;
  snapshot_id?: string | null;
  source: string;
  full_path?: string | null;
  mountpoint?: string | null;
}

export interface MountSupport {
  ok: boolean;
  reason: string;
  /** None on Windows, where a mount gets a drive letter. */
  dir: string | null;
  host_dir: string;
}

export interface Mounts {
  mounts: Mount[];
}

export interface MultiBody {
  repo: string;
  targets: string[];
  fields?: Record<string, unknown>;
}

export interface MultiPolicyPlan {
  plans: FieldPlan[];
}

/** This computer's name is in the repository in more than one letter case. */
export interface NameCheck {
  current: string;
  suggested: string;
  sources: number;
  connect_needed: boolean;
  merge_from: string | null;
  split: boolean;
  user: string;
  host: string;
  kopiaui_shares_file: boolean;
}

export interface NameFixed {
  ok: boolean;
  identity: string;
}

export interface NewApiToken {
  tokens: ApiToken[];
  modes: WriteMode[];
  labels: Record<string, string>;
  expiry_days: number[];
  default_expiry_days: number;
  default_mode: WriteMode;
  sign_in: boolean;
  created: ApiToken;
  /** Shown once; it is not stored. */
  secret: string;
}

export interface NewMount {
  pid: number;
  command: string[];
  mountpoint: string;
  shown: string;
  opening: string | null;
}

export interface NewPolicyBackup {
  name: string;
  path: string;
  verified: boolean;
  size: number;
}

export type NewSnapshotCheck = NewSnapshotPlace | NewSnapshotRefused;

/** Where a new snapshot of a path would go. */
export interface NewSnapshotPlace {
  ok: true;
  path: string;
  kind: "dir" | "file";
  source: string;
  identity: string;
  snapshots: number;
  policy: NewSnapshotPolicy;
}

export interface NewSnapshotPolicy {
  own: boolean;
  from: string;
  interval: number;
  times: string[];
  cron: string[];
  manual: boolean;
  retention: Record<string, number>;
  rules: number;
}

export interface NewSnapshotRefused {
  ok: false;
  path?: string;
  error: string;
}

export interface NoSavedSimulation {
  cached: false;
  empty: true;
}

export interface NotFound {
  found: false;
}

/** What a restore had to leave out. */
export interface NotRestored {
  count: number;
  folders: number;
  /** Only for one job that is followed, and the first ones where there are many. */
  items?: NotRestoredItem[];
}

export interface NotRestoredItem {
  path: string;
  /** A folder stands for everything in it. */
  is_dir: boolean;
  why: "unreadable" | "full" | "in_use" | "denied" | "name" | "other";
  /** Kopia's own words. */
  said: string;
}

export interface NotificationProfile {
  name: string;
  type: string;
  min_severity: number;
  /** Secrets are sent empty, with "<name>Set" beside them. */
  config: Record<string, unknown>;
}

export interface NotificationProfiles {
  profiles: NotificationProfile[];
  severities: string[];
}

export interface Ok {
  ok: boolean;
}

export interface OpenBody {
  path: string;
}

export interface Opening {
  opening: string;
}

export interface OtherLicence {
  id: string;
  plan: string;
  state: string;
  expires: string | null;
}

/** A policy on a folder, user or computer that is not a source itself. */
export interface OtherPolicyEntry {
  target: string;
  kind: "folder" | "computer";
  root: string;
  rule_count: number;
}

export interface OthersShare {
  bytes: number;
  count: number;
  files: SharedFile[];
}

export interface PasswordChanged {
  ok: boolean;
  /** Apps on this computer that have a connection of their own and need the new password. */
  ask_again: string[];
}

export interface PathHolder {
  source: string;
  /** This and ``latest`` only when asked for with ``detail``. */
  snapshots?: number;
  latest?: string | null;
}

export interface PathHolders {
  paths: Record<string, PathHolder[]>;
  /** Too many paths for ``detail``: nothing was looked up. */
  capped: boolean;
}

export interface PathOnDisk {
  /** False: another computer's source, so there is nothing to compare with. */
  checked: boolean;
  /** None: the disk could not answer (``error``). */
  exists?: boolean | null;
  error?: string;
  is_dir?: boolean;
  size?: number;
  mtime?: string;
}

export interface PathRules {
  source: string;
  origin: string;
  owner: string | null;
  rule_count: number;
  excluded: boolean;
  why: ExclusionReason | null;
}

export type PatreonClaim = PatreonWaiting | PatreonDone;

export interface PatreonDone {
  state: "none" | "invalid" | "banned" | "expired" | "not_covered" | "active";
  reason: string;
  pending_release: number;
  locked: ProFeature[];
  features: Record<string, string>;
  pricing_url: string;
  offline_url: string;
  check_host: string;
  demo: boolean;
  demo_hint: boolean;
  id?: string;
  plan?: string;
  name?: string;
  email?: string;
  expires?: string | null;
  renewable?: boolean;
  renew_due?: boolean;
  renew_error?: string;
  source?: string;
  origin?: string;
  stored?: boolean;
  others?: OtherLicence[];
  checked_at?: string | null;
  patreon?: PatreonSupport;
  pending: false;
}

export interface PatreonSignIn {
  url: string;
  session: string;
}

export interface PatreonSupport {
  support_cents: number;
  threshold_cents: number;
}

export interface PatreonWaiting {
  pending: true;
}

export interface PatternRoots {
  pattern: string;
  roots: string[];
}

export interface Pause {
  paused: boolean;
  since: number | null;
  /** None with ``paused``: until resumed. */
  until: number | null;
}

export interface PausedSource {
  on: boolean;
  until: number | null;
  since: number | null;
}

export interface PickedFile {
  source: string;
  full_path: string;
  holders: string[];
}

export interface PickedFolder {
  /** None when the dialog was cancelled. */
  path: string | null;
}

export interface PieceUse {
  files: string[];
  /** The piece's number; left out without Pro, where the key is the number. */
  n?: number;
  /** An identical copy of the file uses it too. */
  copy?: true;
}

export interface PlanBreakdown {
  folders: PlanFolder[];
  types: PlanFileType[];
  sources: PlanSource[];
  folder_count: number;
  type_count: number;
}

export interface PlanFile {
  source: string;
  full_path: string;
}

export interface PlanFilePreview {
  host: string;
  source: string;
  sources: string[];
  full_path: string;
  ext: string | null;
  size: number | null;
  physical: number | null;
}

export interface PlanFileType {
  ext: string;
  files: number;
  size: number;
  physical: number;
}

export interface PlanFolder {
  folder: string;
  files: number;
  size: number;
  physical: number;
  /** The files lying directly in the picked folder. */
  direct: boolean;
}

export interface PlanMatch {
  source: string;
  sources: string[];
  full_path: string;
  size: number | null;
  physical: number | null;
  in_latest: boolean;
  /** One of the picked files, not a copy or a namesake that goes with them. */
  selected: boolean;
}

export interface PlanRequest {
  repo: string;
  full_path: string;
  source?: string | null;
}

export interface PlanSource {
  source: string;
  files: number;
  size: number;
  physical: number;
}

export interface PoliciesOverview {
  repo: string;
  stale: boolean;
  global: GlobalPolicyEntry;
  sources: SourcePolicyEntry[];
  others: OtherPolicyEntry[];
}

export interface PolicyBackup {
  name: string;
  ts: string;
  trigger: "pre-write" | "pre-restore" | "nightly" | "manual";
  size: number;
}

export interface PolicyBackupFile {
  repo: string;
  name: string;
  content: string;
}

export interface PolicyBackups {
  repo: string;
  dir: string;
  /** Newest first. */
  backups: PolicyBackup[];
}

export interface PolicyChangeImpact {
  added: (RulePrice | null)[];
  removed: (RulePrice | null)[];
}

export interface PolicyDetail {
  repo: string;
  target: string;
  is_global: boolean;
  defined: KopiaPolicy;
  effective: KopiaPolicy;
  rules: PolicyRules;
  summarized: PolicySummary | null;
  stale: boolean;
}

export interface PolicyDiff {
  repo: string;
  target: string;
  current_rules: string[];
  resulting_rules: string[];
  added: string[];
  removed: string[];
  order_changed: boolean;
  field_changes: PolicyFieldChange[];
  errors: string[];
  retention_impact: RetentionChange[];
  impact: PolicyChangeImpact;
  will_create_policy: boolean;
  /** Empty when no single command does it. */
  command: string;
  backup_dir: string;
}

/** The policy with the unsaved changes applied, and what it was. */
export interface PolicyDraft {
  target: string;
  exists: boolean;
  /** The policies it inherits from, nearest first, itself included. */
  chain: string[];
  global_defined: KopiaPolicy;
  cron: CronLine[];
  defined: KopiaPolicy;
  draft: KopiaPolicy;
  effective: KopiaPolicy;
  /** Which policy sets each field, by field path. */
  definition: Record<string, string>;
  effective_before: KopiaPolicy;
  definition_before: Record<string, string>;
  errors: string[];
  next_snapshots: string[];
  next_snapshots_before: string[];
  inheritors: string[];
  retention_impact?: RetentionChange[];
}

export interface PolicyField {
  path: string;
  section: "retention" | "schedule" | "files" | "compression" | "advanced";
  label: string;
  help: string;
  type: "int" | "bool" | "flag" | "interval" | "tod" | "cron" | "strlist" | "bytes" | "select" | "action" | "vss" | "loglevel";
  /** How it inherits: "optional" can be set back to inherited, "plain" can be changed but not cleared, "list" replaces the list above it, "concat" adds to it, "local" is never inherited. */
  kind: "optional" | "plain" | "list" | "concat" | "local";
  group?: string;
  default?: boolean | number;
  /** The field that stops adding to the list above. */
  flag?: string;
  options?: "compressors" | "splitters";
  global_only?: boolean;
}

export interface PolicyFieldChange {
  field: string;
  before: unknown;
  after: unknown;
  effective_before: unknown;
  from_before: string;
  effective_after: unknown;
  from_after: string;
}

export interface PolicyFields {
  fields: PolicyField[];
  compressors: string[];
  splitters: string[];
  client: KopiaClient;
}

export interface PolicyRestore {
  ok: boolean;
  returncode: number | null;
  output_tail: string;
  command: string;
  pre_restore_backup: NewPolicyBackup | null;
}

export interface PolicyRestoreCommand {
  repo: string;
  name: string;
  mode: "merge" | "mirror";
  command: string;
  encrypted: boolean;
  note: string;
}

export interface PolicyRules {
  own: string[];
  inherited: string[];
  inherited_origin: string | null;
  inherited_active: boolean;
}

export interface PolicySave {
  ok: boolean;
  returncode: number | null;
  output_tail: string;
  command: string;
  backup: NewPolicyBackup;
  diff: PolicyDiff;
  /** What kopia has now, read back after saving. */
  stored_rules: string[];
  stored_matches: boolean;
}

export interface PolicySummary {
  schedule: string;
  retention: string;
  ignore: string[];
  ignore_dot_files: string[];
  ignore_cache_dirs: boolean;
  max_file_size: number | null;
  compression: string;
  ignore_identical: boolean;
}

export interface PolicyWriteResult {
  target: string;
  ok: boolean;
  error: string;
  before?: string[];
  after?: string[];
  /** The rules kopia has now, read back after saving. */
  stored?: string[];
  fields?: unknown[];
  matches?: boolean;
  backup?: string;
}

export interface PreviewBody {
  repo: string;
  target: string;
  pattern: string;
  source?: string | null;
  mode?: string;
  rules?: string[] | null;
  limit?: number;
}

export interface PriceBody {
  repo: string;
  target: string;
  patterns?: string[];
  limit?: number;
}

export interface PriceLayers {
  root?: string[];
  folder?: string[];
}

export interface PriceRequest {
  token: string;
  remove?: number[];
}

export interface PriceScope {
  sources: string[];
  layers: PriceLayers;
  inheriting_global?: number;
}

export interface PriceTotals {
  files: number;
  bytes: number;
  dirs: number;
}

export type ProFeature = "remove" | "purge" | "prune" | "exclude_smart" | "exclude_delete" | "recover" | "history" | "dashboard" | "themes";

export interface ProbeRequest {
  config_file?: string | null;
  repo?: string | null;
}

export interface ProfileName {
  repo: string;
  name: string;
}

export interface ProfileRequest {
  repo: string;
  name: string;
  type: string;
  min_severity?: string;
  fields?: Record<string, unknown>;
  headers?: string[];
  test?: boolean;
}

export interface Provider {
  key: string;
  label: string;
  summary: string;
  cloud: boolean;
  password: boolean;
  can_create: boolean;
  /** In each group, at least one field must be filled. */
  requires_any: string[][];
  requires_any_unless: string;
  fields: ProviderField[];
}

export interface ProviderField {
  key: string;
  flag: string;
  label: string;
  kind: "text" | "password" | "path" | "file" | "int" | "bool" | "lines";
  required: boolean;
  secret: boolean;
  default: string | number | boolean | null;
  help: string;
  /** Shown on Create instead of ``help``. */
  help_create: string;
  placeholder: string;
  /** Shown when the box is ticked. */
  warn: string;
  warn_create: string;
  advanced: boolean;
  env: string;
  negate?: string;
  identity?: "username" | "hostname";
  connect_only?: boolean;
}

export interface Providers {
  providers: Provider[];
  config_location: "data" | "kopia";
  kopia_folder_ok: boolean;
  /** What Create can choose, kopia's default first. */
  format_choices: Record<string, string[]>;
}

export interface PruneCommand {
  /** None: these snapshots are deleted whole. */
  obj: string | null;
  snapshot_ids: string[];
}

export interface PruneOutlier {
  source: string;
  full_path: string;
  /** Empty without Pro. */
  obj: string;
  first: string;
  size: number;
  versions: number;
  frees: number;
}

export interface PruneOutliers {
  /** False until an index run has worked them out. */
  ready: boolean;
  rows: PruneOutlier[];
}

export type PrunePlan = FoundPrunePlan | NotFound;

export interface PrunePrice {
  frees: number;
  unknown: number;
  uncertain: boolean;
  remove: number;
  keep: number;
  stays: number;
  snapshots: number;
  commands: PruneCommand[];
}

export interface PruneSnapshot {
  /** Empty without Pro. */
  id: string | null;
  source: string;
  start_time: string;
  pinned: boolean;
}

/** One version of the file or folder, held by one or more snapshots. */
export interface PruneVersion {
  id: number;
  /** Empty without Pro. */
  obj: string;
  size: number;
  /** None for a file. */
  files: number | null;
  /** What removing only this version frees; for several, ask for a price. */
  frees: number;
  first: string;
  last: string;
  pinned: boolean;
  retention: string[];
  /** The same content is stored at another path. */
  elsewhere: boolean;
  /** The folder is all the snapshot holds, so the snapshot itself is deleted. */
  whole_snapshot: boolean;
  unreadable: boolean;
  /** Newer than the index, so its figure reads low. */
  since_index: boolean;
  snapshots: PruneSnapshot[];
}

export interface PurgeItem {
  /** Empty without Pro. */
  id: string;
  retention: string[];
  pinned: boolean;
  start_time: string;
}

/** Every snapshot that holds the file. */
export interface PurgePlan {
  repo: string;
  source: string;
  full_path: string;
  snapshot_ids: string[];
  items: PurgeItem[];
  commands: string[][];
  executes: false;
  /** Snapshots nobody can look into. */
  unknown?: number;
}

export interface QueuedIndex {
  repo: string;
  requested: number;
  due: number;
  reason: "delete" | "first";
}

export interface QueuedIndexes {
  pending: QueuedIndex[];
  delay: number;
  now: number;
}

export interface RankedSort {
  /** False: no nightly ranking yet, so the list is sorted by Physical instead. */
  available: boolean;
  kind: "stored" | "frees" | null;
  count: number;
}

export interface ReadonlyRequest {
  on: boolean;
  shared_ok?: boolean;
}

export interface ReclaimedFile {
  full_path: string;
  source?: string;
  size: number | null;
}

export interface ReconnectNeeds {
  /** False: remove the repository and add it again. */
  possible: boolean;
  keys: StorageKey[];
}

export interface ReconnectRequest {
  password?: string;
  keys?: Record<string, string>;
}

export interface RecoveryAnswer {
  ok: boolean;
  state: RecoveryState;
}

export interface RecoveryChecked extends RecoveryAnswer {
  kopialens: boolean;
  /** The repositories the key really opened. */
  repos: string[];
  /** It is the key of this one repository only. */
  only: string | null;
}

export interface RecoveryConfirmed extends RecoveryAnswer {
  /** Proof that the password was given just now, for what follows. */
  ticket: string;
}

export interface RecoveryFile extends RecoveryAnswer {
  file: string;
}

export interface RecoveryFound {
  /** `is_proven`: kopia has just opened the repository with it. */
  found: { name: string; password: string; is_proven: boolean }[];
}

export interface RecoveryKeyFacts {
  id: string;
  created: number;
  checked: number;
  file: number | null;
}

/** A key as it is shown once. It counts only after it was confirmed. */
export interface RecoveryNew {
  id: string;
  key: string;
  file: string;
  repos: { repo: string; state: "covered" | "needs_password" | "wrong" | "away" }[];
}

export interface RecoveryNewRequest {
  /** KopiaLens's own, where it has one. */
  password?: string;
  /** By repository. */
  passwords?: Record<string, string>;
  /** One that somebody has already. */
  key?: string;
  /** For this repository only. */
  repo?: string;
}

export interface RecoveryOff extends RecoveryAnswer {
  /** Repositories whose storage still holds the file. */
  left: string[];
  copy_left: boolean;
}

export interface RecoveryRenewed extends RecoveryAnswer {
  /** Apps on this computer that need the new password. */
  ask_again: string[];
}

export interface RecoveryRenewRequest {
  repo: string;
  new: string;
  ticket?: string;
  password?: string;
  current?: string;
}

export interface RecoveryRepo {
  repo: string;
  state: "impossible" | "left_out" | "none" | "new_password" | "needs_password" | "covered" | "only_here";
  why: "backblaze" | "server" | null;
  /** The locked password lies in the repository's storage. */
  in_storage: boolean;
  /** It lies in the copy folder on another disk. */
  in_copy: boolean;
  may_write: boolean;
  can_allow: boolean;
  error: string | null;
  is_proven: boolean;
  own_key: RecoveryKeyFacts | null;
  /** Only an earlier key opens it. */
  older_key: boolean;
  changed: number | null;
}

export interface RecoveryState {
  key: RecoveryKeyFacts | null;
  kopialens: boolean;
  repos: RecoveryRepo[];
  /** Whose password is asked for before a key is made. */
  asks_for: "account" | "encryption" | "repositories";
  /** One from before, which opens KopiaLens only. */
  old_key: boolean;
  offered: boolean;
  copy: { folder: string; elsewhere: boolean; at: number | null };
  /** Repositories that wait for a new password after a leak. */
  renewing: string[];
  left: number;
}

export interface RecoveryRequest {
  recovery_key: string;
}

export interface ReleaseNotes {
  versions: VersionChanges[];
  /** False when an update's notes couldn't be read; true with no versions means nothing is listed. */
  read: boolean;
}

export interface RememberRequest {
  on: boolean;
}

export interface RemoteAccess {
  profile: "desktop" | "server";
  access: "window" | "computer" | "addresses" | "network";
  modes: string[];
  access_addresses: string[];
  https: "off" | "auto" | "files";
  https_allowed: boolean;
  https_cert: string;
  https_key: string;
  trusted_proxies: string[];
  allowed_hosts: string[];
  bind_override: string;
  /** Environment variables that win over these settings. */
  env: string[];
  running: RunningAccess;
  restart_needed: boolean;
  you_are_remote: boolean;
  you_are: string;
}

/** Take the files out of the snapshots. */
export interface RemovalPlan {
  method: "remove";
  repo: string;
  by: MatchBy;
  files: PickedFile[];
  holders: string[];
  content_sources: string[];
  /** The backups the user can tick; ``scope`` holds the ticked ones. */
  candidates: string[];
  versions: number;
  object_count: number;
  names: string[];
  scope: string[];
  matches: PlanMatch[];
  match_total: number;
  other_count: number;
  capped: boolean;
  /** Empty without Pro. */
  command: string;
}

/** What the plan frees. ``found`` False means nothing matched, and nothing else is sent. */
export interface RemoveDetail {
  found?: boolean;
  scope?: "folder" | "selection" | "filename";
  logical?: number;
  physical?: number;
  physical_newest?: number;
  freeable?: number;
  shared?: number;
  /** The same with the other way of matching. None when it can't be worked out. */
  alt_freeable?: number | null;
  files?: number;
  objects?: number;
  distinct_content?: number;
  sources?: string[];
  source_count?: number;
  versions?: number;
  chunk_count?: number;
  all_versions?: boolean;
  capped?: boolean;
  kept?: number;
  kept_files?: MatchedFile[];
  kept_count?: number;
}

export interface RemoveList {
  filename: string;
  /** CSV. */
  content: string;
  rows: number;
}

export interface RemovePlan {
  by: MatchBy;
  all_versions: boolean;
  file_count: number;
  object_count: number;
  name_count: number;
  item_count: number;
  logical: number;
  physical: number;
  /** Before a "largest N" limit, as are the other totals. */
  total_file_count: number;
  total_physical: number;
  total_logical: number;
  capped: boolean;
  sources_scope: string[];
  sources_matched: string[];
  everywhere: boolean;
  batches: number;
  preview: PlanFilePreview[];
  breakdown: PlanBreakdown;
  /** The commands; empty without Pro, as is ``dry_run``. */
  commit: string;
  dry_run: string;
  filename_match_total: number | null;
  filename_extra_count: number;
  filename_extra: MatchedFile[];
  filename_extra_capped: boolean;
  filename_extra_logical: number;
  filename_extra_physical: number;
  content_extra_count?: number;
  content_extra?: MatchedFile[];
  content_extra_capped?: boolean;
  content_extra_logical?: number;
  content_extra_physical?: number;
  /** Pass it to the job, which then removes exactly this list. None without Pro. */
  plan_token?: string | null;
  index_generation?: number | null;
}

/** Chunked folder/filter delete: removes the files matching the CURRENT view/filter (optionally scoped to a folder ``prefix``), biggest-files-first, via chunked remove-files. */
export interface RemovePlanRequest {
  repo: string;
  query?: string;
  words?: string;
  source?: string | null;
  ext?: string | null;
  ext_exclude?: string | null;
  deleted_only?: boolean;
  over_gb?: number;
  min_gb?: number;
  max_gb?: number;
  min_versions?: number;
  shared_min?: number;
  date_from?: string | null;
  date_to?: string | null;
  first_from?: string | null;
  prefix?: string | null;
  all_versions?: boolean;
  everywhere?: boolean;
  by?: string;
  cap?: number | null;
  parts?: Record<string, unknown>[] | null;
  extra_cap?: number | null;
}

export interface RemoveScript {
  filename: string;
  content: string;
  batches: number;
  items: number;
}

/** Snapshots that retention removed after a backup. */
export interface RemovedSnapshots {
  count: number;
  /** When they were taken, the newest first; at most 50. */
  taken: number[];
}

export interface Repo {
  id: string;
  name: string;
  short_name: string;
  kind: RepoKind;
  config_file: string;
  /** How it was added: "connected", "sample" and so on. */
  source: string;
  counts_as_backup: boolean;
  unique_id: string;
  storage: RepoStorage;
  /** Reached through a kopia server, which refuses the reads an index needs. */
  via_server: boolean;
  kopia_readonly: boolean;
  demo: boolean;
  sample: boolean;
  demo_badge?: boolean;
}

export interface RepoBackups {
  repo: string;
  choice: "kopialens" | "external";
  state: string;
  /** The app running the backups now: "kopialens", "kopiaui", "blinkdisk", "none" and so on. */
  engine: string;
  conflict: string;
  until_restart: boolean;
  pause: EnginePause;
  next: string | null;
  paused_sources: number;
  /** Goes up when a backup or maintenance task finishes, which is when a screen loads again. */
  done_seq: number;
  evidence: BackupEvidence;
  error: string | null;
  retry_at: number | null;
  connecting: boolean;
}

export interface RepoEditRequest {
  name?: string | null;
  short_name?: string | null;
  counts_as_backup?: boolean | null;
}

export interface RepoEncryption {
  repo: string;
  generation: number | null;
  encrypted: boolean;
  /** On disk it does not match the chosen level yet. */
  pending: boolean;
}

export interface RepoFreshness {
  repo: string;
  name: string;
  kind: RepoKind;
  via_server: boolean;
  /** The last run that succeeded. It changes when a new index is in use. */
  last_index: number | null;
  last_attempt: number | null;
  running: boolean;
  started: number | null;
  elapsed: number | null;
  error: string | null;
  error_at: number | null;
  /** While running. */
  progress?: WorkerProgress | null;
  last_check_ts?: number | null;
  /** Backblaze's own last scan. */
  last_scan?: number | null;
  /** Backblaze has newer data that is not indexed yet. */
  pending?: boolean;
  waiting_for_scan?: boolean;
  computer?: string;
}

export interface RepoIndexBackups {
  repo: string;
  versions: KeptIndex[];
  copying: boolean;
  /** The copy folder's last result. */
  copy: Record<string, unknown> | null;
}

export type RepoKind = "backblaze" | "kopia";

export interface RepoRemovePreview {
  repo: string;
  name: string;
  paths: string[];
  bytes: number;
  files: DataFile[];
  config_file: string | null;
  managed_config: boolean;
  /** Deleted only when the user asks for the connection file to go too. */
  config_files: DataFile[];
  kopia_repository_untouched: true;
}

export interface RepoRemoved {
  ok: boolean;
  repo: string;
  removed: string[];
  failed: FailedFile[];
  state_cleaned: unknown;
  config_deleted: string;
  generations: Record<string, unknown>;
}

export interface RepoRequest {
  repo?: string | null;
}

/** A repository that is already here is refused with 409, ``duplicate_of`` and ``duplicate_name``; a shared connection file with 409 and ``shared_with``. */
export interface RepoSaved {
  ok: boolean;
  repo: Repo;
}

/** As last read from kopia, so it can be shown while the repository is offline. */
export interface RepoStorage {
  type: string;
  kind: "local" | "network" | "cloud" | "server" | "unknown";
  /** kopia's own fields for this storage type, with every credential replaced by "***". */
  config: Record<string, unknown>;
  capacity: StorageCapacity;
  /** 0 when never read. */
  captured_at: number;
}

export interface RepoWriteMode {
  /** None: the repository follows the app-wide mode. */
  override: WriteMode | null;
  mode: WriteMode;
  kopia_readonly: boolean;
}

export interface RepositoryContents {
  repo: string;
  snapshots: number;
  sources: number;
  hosts: number;
  newest: string;
  estimate: IndexEstimate | null;
}

export interface RepositoryFacts {
  /** The index's own state. */
  duckdb_health: HealthNote[];
  index: IndexCounts;
  retention_check: RetentionCheck;
  unique_id?: string;
  storage_type?: string | null;
  storage_path?: string | null;
  capacity?: number | null;
  available?: number | null;
  content?: ContentStats;
  maintenance?: MaintenanceFacts;
  details?: RepositoryFormat;
  /** [time, bytes] samples, at most one an hour. */
  growth?: number[][];
  growth_7d?: number;
  /** The last check of the whole repository that KopiaLens ran. `percent`: how many of the files it read. */
  last_check?: { at: number; percent: number; is_good: boolean; job: string } | null;
}

export interface RepositoryFormat {
  config_file: string;
  description: string;
  connected_as: string;
  read_only: boolean;
  scripts: boolean;
  encryption: string;
  hash: string;
  splitter: string;
  ecc: string;
  format_version: number | null;
  index_version: number | null;
  max_pack_size: number | null;
  epochs: boolean;
  /** None for a repository reached through a kopia server. */
  limits?: SpeedLimits | null;
  /** The other app on this computer that uses the same connection file. */
  shared_with?: string | null;
}

export interface RepositoryStats {
  repo: string;
  /** kopia's own answer, or its text when that could not be read. */
  repository_status: Record<string, unknown> | string;
  content_stats: string;
  cache_info: string;
  maintenance: Record<string, unknown> | string;
  parsed: RepositoryFacts;
  health: HealthNote[];
  audit_size: number;
  blob_stats: string | null;
  computed_at: number;
  /** Newer facts are being read. */
  refreshing: boolean;
}

export interface ResetPasswordRequest {
  recovery_key: string;
  new: string;
}

export interface ResetRequest {
  confirm?: boolean;
  keep_copy?: boolean;
}

export interface ResolveBody {
  repo: string;
  target: string;
  changes?: Changes;
  impact?: boolean;
}

export interface RestartAnswer {
  ok: boolean;
  reason?: "no-tray";
  how?: "container";
}

export interface RestoreBody {
  repo: string;
  name: string;
  mode?: string;
  confirmed?: boolean;
}

export interface RestoreCheck {
  state: "running" | "done" | "stopped" | "failed";
  listed: number;
  error: string;
  plan: RestorePlan | null;
}

export interface RestoreCheckStart {
  check_id: string;
}

export interface RestoreItem {
  source: string;
  full_path: string;
  snapshot_id?: string | null;
  content_id?: string | null;
  version?: boolean;
}

export interface RestoreItemPlan {
  name: string;
  /** "d" for a folder, "f" for a file. */
  type: string;
  size: number;
  files: number;
  mtime: string;
  snapshot_id: string | null;
  snap_time: string;
  /** What the restore job is given. */
  source_id: string;
  /** With Pro. */
  obj?: string;
  /** No snapshot holds this version any more, so its modified time is lost. */
  expired?: boolean;
  source: string;
  full_path: string;
  target: string;
  target_exists: boolean;
  new?: number;
  identical?: number;
  different?: number;
  /** None: not checked, because the listing stopped at its cap. */
  extra?: number | null;
  listed?: number;
  /** Names this computer can't create. */
  bad_names?: number;
  different_paths?: string[];
  extra_paths?: string[];
  bad_paths?: string[];
  /** Folders that can't be read from the backup, each with everything in it. */
  unreadable?: number;
  unreadable_paths?: string[];
  capped?: boolean;
  archive?: true;
}

export interface RestorePlan {
  repo: string;
  target_mode: "folder" | "original" | "beside";
  items: RestoreItemPlan[];
  totals: RestoreTotals;
  full_check: boolean;
}

export interface RestoreTotals {
  files: number;
  size: number;
  new: number;
  identical: number;
  different: number;
  extra: number;
  bad_names: number;
  capped: boolean;
  extra_unchecked: boolean;
  unreadable?: number;
}

export interface RestoredSetting {
  id: string;
  group: string;
  kind: "setting" | "file" | "repo-added" | "repo-removed" | "repo-field";
  label: string;
  now: unknown;
  /** Secrets are sent as "(hidden)". */
  backup: unknown;
  risky: boolean;
  repo?: string;
  repo_name?: string;
}

export interface RetentionChange {
  source: string;
  total: number;
  kept_before: number;
  kept_after: number;
}

/** KopiaLens's copy of kopia's retention rules, compared with kopia's own answer. */
export interface RetentionCheck {
  status: "none" | "ok" | "failed" | "mismatch";
  checked: number;
  mismatches: number;
  failed: number;
  at: string | null;
  detail: string[];
}

export interface RetentionPolicy {
  latest?: number;
  hourly?: number;
  daily?: number;
  weekly?: number;
  monthly?: number;
  annual?: number;
}

export interface RuleExample {
  path: string;
  size: number;
}

export interface RuleList {
  id: string;
  rules: string[];
}

export interface RuleMatch {
  path: string;
  size: number | null;
  is_dir: boolean;
}

export type RuleOrigin = "own" | "inherited" | "global" | "none";

export interface RulePreview {
  target: string;
  pattern: string;
  /** "index" for a new rule, "disk" for one already in use. */
  mode: string;
  scope: string[];
  source: string | null;
  items: RuleMatch[];
  total: number;
  bytes: number;
  capped: boolean;
  note: string;
  dirs?: number;
  error?: string | null;
  provider?: "everything" | "scan" | null;
}

export interface RulePrice {
  pattern: string;
  files: number;
  bytes: number;
  dirs: number;
  /** Biggest first. */
  examples: RuleExample[];
  total_examples: number;
  capped: boolean;
  error: string | null;
  /** A "!" rule, which brings files back. */
  negated: boolean;
}

export interface RulePrices {
  target: string;
  scope: PriceScope;
  results: RulePrice[];
  breakdown: SourcePrice[];
  slow_path?: boolean;
}

export interface RuleSpec {
  shape: "exact" | "name" | "extension" | "similar";
  level: number;
  where: string;
  leaf: string | null;
}

export interface RuleVariant {
  label: string;
  spec: RuleSpec;
  target: string;
  patterns: string[];
  more_targets: number;
  already_excluded: boolean;
}

export interface RuleVariants {
  repo: string;
  path: string;
  variants: RuleVariant[];
}

/** How this server was started. Changes apply after a restart. */
export interface RunningAccess {
  bind?: string;
  mode?: string;
  https?: boolean;
  cert?: string | null;
  proxies?: string[];
  cert_info: Certificate | null;
}

/** A kopia server found running on this repository. */
export interface RunningKopia {
  app: string;
  label: string;
  pid: number;
  config: string;
  same_file: boolean;
}

export interface SampleData {
  state: "idle" | "building" | "done" | "error";
  started?: number;
  step?: string;
  repo?: string;
  name?: string;
  error?: string;
}

export interface SaveBody {
  repo: string;
  target: string;
  changes: Changes;
  price?: boolean;
  confirmed?: boolean;
}

export interface ScannerState {
  found: boolean;
}

export interface ScriptsChange {
  enable_actions: boolean;
  restarted: boolean;
  /** Other apps that use the connection file and need a restart. */
  restart_apps: string[];
}

export interface ScriptsRequest {
  repo: string;
  enable: boolean;
}

export interface SearchFile {
  source: string;
  full_path: string;
  name: string;
  ext: string | null;
  /** This and ``physical`` are the newest version's. */
  size: number | null;
  physical: number | null;
  exclusive: number | null;
  versions: number;
  first_seen: string | null;
  last_seen: string | null;
  in_latest: boolean;
  /** Paths holding the same content, this one included. */
  copies: number;
  sources: number;
  /** Only when sorted by it: the nightly value, None for a file outside the ranked list. */
  stored_all_versions?: number | null;
  frees_all_versions?: number | null;
  on_disk?: boolean;
  /** Only in a search across all repositories. */
  repo?: string;
}

/** A folder in the list that mixes files and folders. */
export interface SearchFolder {
  kind: "folder";
  full_path: string;
  name: string;
  /** Stands for the files directly in the folder, not everything under it. */
  loose: boolean;
  size: number;
  /** None until worked out for the rows on screen, as are the other values that can be None. */
  physical: number | null;
  files: number;
  deleted_files: number;
  first_seen: string | null;
  last_seen: string | null;
  sources: number;
  /** None when several sources hold it. */
  source: string | null;
  stored_all_versions: number | null;
  frees_all_versions: number | null;
  /** When the identical copies elsewhere go too. */
  frees_with_copies?: number | null;
  versions: number | null;
}

/** A filter that stands in a search text, such as `size:>1gb`, and where. */
export interface TypedFilter {
  name: "ext" | "size" | "versions" | "copies" | "is" | "name" | "seen" | "first";
  not: boolean;
  from: number;
  to: number;
  /** What stands behind the colon. */
  text: string;
  /** The ends of a range: bytes, a count, or a day. */
  least: number | string | null;
  most: number | string | null;
}

/** What was understood of a search text. */
export interface TypedSearch {
  filters: TypedFilter[];
  /** What looks like a filter and couldn't be read. It was looked for as text. */
  unread: string[];
}

export interface SearchPage {
  results: SearchFile[];
  total: number;
  offset: number;
  limit: number;
  ranked: RankedSort | null;
  typed: TypedSearch | null;
}

/** The space several files take together. */
export interface SelectionSpace {
  found: boolean;
  files?: number;
  distinct_content?: number;
  sources?: string[];
  source_count?: number;
  versions?: number;
  chunk_count?: number;
  logical?: number;
  physical?: number;
  freeable?: number;
  shared?: number;
  all_versions?: boolean;
}

/** The settings plus what "Automatic" comes to on this computer. */
export interface ServedKopiaLensSettings {
  columns: unknown[];
  last_panel: string;
  window: Record<string, unknown>;
  tables?: Record<string, unknown>;
  time_format: "auto" | "relative" | "absolute";
  number_style: "system" | "en-US" | "de-DE" | "fr-FR" | "en-IN";
  byte_units: "decimal" | "binary";
  date_style: "system" | "dmy" | "mdy" | "iso";
  clock: string | number;
  theme: string;
  density: "comfortable" | "normal" | "compact" | "dense" | "custom";
  density_pct: number;
  density_space: number;
  font: "inter" | "geist" | "plex" | "system" | "own";
  font_name: string;
  own_themes: unknown[];
  theme_changes: unknown[];
  sort_arrows: "sorted" | "all";
  file_icons: "material" | "filled" | "outline" | "fluent" | "emoji";
  table_align: "auto" | "left" | "center" | "right";
  light_theme: string;
  dark_theme: string;
  logo: string;
  tray_icon: string;
  show_pro_badge: boolean;
  show_beta_badge: boolean;
  repo_labels: "short" | "full";
  retention_chips: "kopiaui" | "uniform" | "custom";
  retention_chip_color: string;
  ui: "classic" | "new";
  page_address: boolean;
  dashboard_page_size: string | number;
  tab_order: string[];
  repo_order?: string[];
  page_size: string | number;
  docs_view: "popup" | "side";
  panel_layout: "classic" | "tabbed";
  policy_layout: "tabs" | "scroll";
  policy_leave: "ask" | "keep";
  policy_folded?: string[];
  task_view: string;
  header_search_only: boolean;
  hide_overdue: boolean;
  ask_snapshot_now: boolean;
  snapshot_progress: "panel" | "button";
  repo_status: "auto" | "one" | "top";
  repo_chip_click: "card" | "switch";
  churn_days: string | number;
  churn_depth: number;
  churn_view: "folder" | "source" | "ext";
  churn_default: boolean;
  group_depth: number;
  group_min_depth: number | string;
  group_loose: boolean;
  group_depth_mode: "deepest" | "nested" | "own";
  delete_top_n: number;
  tree_mode: "full" | "changed" | "reclaimable" | "all";
  tree_view: "list" | "tree";
  tree_dedupe: boolean;
  tree_up_row: boolean;
  search_sort: string;
  search_dir: "asc" | "desc";
  search_dedupe: boolean;
  search_kind: "files" | "folders" | "both";
  search_dedupe_by: "path" | "content";
  search_words: "any" | "together";
  recent_backup: string | number;
  snap_source?: string;
  snap_source_by_repo: Record<string, string>;
  tree_source_by_repo: Record<string, string>;
  owner_filter_by_repo: Record<string, string>;
  sim_policy_by_repo: Record<string, unknown>;
  bz_tree_drive?: string;
  bz_churn_depth?: number;
  bz_churn_collapse?: boolean;
  bz_queue_depth?: number;
  bz_queue_collapse?: boolean;
  bz_sessions_layout?: "stacked" | "beside";
  index_mode: "daily" | "changes" | "interval" | "off";
  index_time: string;
  index_interval: number;
  index_worker_timeout: number;
  index_first_timeout: number;
  index_retry_delay: number;
  index_max_retries: number;
  index_wait_unreachable: number;
  index_stall_timeout: number;
  index_keep_versions: number;
  index_backup_dir: string;
  quit_indexing: "finish" | "stop";
  reindex_after_delete_delay: number;
  folder_prewarm_budget: number;
  rank_count: number;
  light_interval: number;
  light_mode: "in_use" | "always" | "off";
  dashboard_mode: "nightly" | "interval";
  dashboard_interval: number;
  dashboard_refresh: number;
  startup_delay: number;
  store_idle_close: number;
  duckdb_memory: string;
  duckdb_threads: number;
  log_cleanup_days: number;
  task_history_days: number;
  task_routine_seconds: number;
  task_routine_hours: number;
  task_hide_routine: boolean;
  audit_hide_routine: boolean;
  audit_groups: string[];
  engine_takeback: "auto" | "wait";
  notify_webhook: Record<string, unknown>;
  notifications: "all" | "warnings" | "off";
  debug_log: boolean;
  kopia_path: string;
  kopia_config_location: string;
  kopia_timeout: number;
  es_path: string;
  disk_lookup: "everything" | "auto" | "scan" | "off";
  disk_scan_budget: number;
  disk_scan_threads: number;
  disk_scan_background: boolean;
  disk_count_drives: boolean;
  disk_ignore_search: boolean;
  disk_follow_links: boolean;
  disk_sizes_minutes: number;
  disk_show_local: boolean;
  drive_gone_hours: number;
  disk_paths: Record<string, unknown>[];
  folder_picker: "auto" | "native" | "browser";
  mount_dir: string;
  mount_host_path: string;
  excluded_tolerance: number;
  remove_plan_cap: number;
  update_check: boolean;
  usage_stats: boolean;
  update_channel: "stable" | "beta";
  experimental: boolean;
  exp_notes: boolean;
  control_api: boolean;
  port: number;
  control_port: number;
  tray_click: "window" | "menu";
  tray_double_click: "window" | "none";
  desktop_signin: boolean;
  write_mode?: WriteMode;
  encryption_level: "off" | "index" | "full";
  encryption: boolean;
  auth_enabled: boolean;
  session_days: number;
  bind_host: string;
  allowed_hosts: string[];
  base_path: string;
  access?: string;
  access_addresses?: string[];
  https?: string;
  https_cert?: string;
  https_key?: string;
  trusted_proxies?: string[];
  onboarded?: boolean;
  setup_skipped?: boolean;
  setup_step?: string;
  setup_rerun?: boolean;
  kopia_user?: string;
  /** An account exists and sign-in is on. */
  auth_protected: boolean;
  memory_auto: string;
  threads_auto: number;
  threads_worker: number;
  cpu_count: number;
  [name: string]: unknown;
}

export interface ServedSettings {
  last_repo: string;
  recent: string;
  listing_backend: "subprocess" | "server";
  kopialens: ServedKopiaLensSettings;
  backblaze: BackblazeSettings;
  [name: string]: unknown;
}

export interface SessionBody {
  session?: string;
}

export interface SetAsideFolder {
  path: string;
  bytes: number;
}

export interface SetReclaimRequest {
  repo: string;
  snapshot_ids: string[];
  refresh?: boolean;
}

export interface Settings {
  last_repo: string;
  recent: string;
  listing_backend: "subprocess" | "server";
  kopialens: KopiaLensSettings;
  backblaze: BackblazeSettings;
  [name: string]: unknown;
}

export interface SettingsImport {
  token: string;
  version: string;
  exported_at: number | null;
  groups: string[];
  plan: SettingsRestorePlan;
}

export interface SettingsRestorePlan {
  items: RestoredSetting[];
  risky: string[];
}

export interface SettingsRestored {
  restored: string[];
  /** The backup made just before. */
  safety: string | null;
  restart_needed: boolean;
}

export type Setup = SetupOpen | SetupClosed;

export interface SetupBegun {
  ok: boolean;
  needed: boolean;
}

/** What setup may say before the setup code was entered. */
export interface SetupClosed {
  setup_unlocked: false;
  needed: boolean;
  first_run: FirstRun;
  profile: "desktop" | "server";
  ingress: boolean;
  docker: boolean;
  setup_skipped: boolean;
}

export interface SetupOpen {
  setup_unlocked: true;
  needed: boolean;
  first_run: FirstRun;
  profile: "desktop" | "server";
  ingress: boolean;
  docker: boolean;
  setup_skipped: boolean;
  rerun: boolean;
  resume_step: "" | "connect" | "protect" | "start" | "summary";
  kopia_user: "" | "yes" | "no";
  protection_chosen: boolean;
  has_account: boolean;
  encryption_level: "off" | "index" | "full";
  kopia: KopiaProgram;
  index_mode: "daily" | "changes" | "interval" | "off";
  index_time: string;
  index_time_set: boolean;
  allowed_hosts: string[];
  repos: Repo[];
}

export interface SetupRequest {
  password: string;
  remember?: boolean;
  level?: string;
}

export interface SharedFile {
  source: string;
  full_path: string;
  bytes: number;
}

export interface SimRequest {
  repo: string;
  source?: string | null;
  refresh?: boolean;
  cached_only?: boolean;
  policy?: RetentionPolicy;
}

/** Six counts, by kopia's names for them. */
export interface RetentionCounts { latest: number; hourly: number; daily: number; weekly: number; monthly: number; annual: number }
/** The policy each count comes from; "(global)" for Global. */
export type RetentionOrigins = Record<keyof RetentionCounts, string>;

export interface RetentionEffectRequest {
  repo: string;
  /** Only retention fields. */
  writes: { target: string; fields: Record<string, unknown> }[];
  /** Also name the snapshots that go. */
  list?: boolean;
}

/** What changes of policies do to the snapshots there are. Only sources whose counts change are listed. */
export interface RetentionEffectAnswer {
  rows: { source: string; total: number; kept_before: number; kept_after: number; delete: number; reclaim: number; pins: number; before: RetentionCounts; after: RetentionCounts }[];
  /** The true total: what several sources share is counted once. */
  combined_reclaim: number;
  /** The newest first. */
  snapshots: { id: string; source: string; start_time: string; frees: number | null; description: string }[] | null;
  /** False when there are too many to name all of them. */
  is_whole: boolean;
}

export interface SimulatedSnapshot {
  id: string;
  start_time: string;
  kept: boolean;
  /** Whether the retention in force keeps it. */
  kept_now: boolean;
  reasons: string[];
  frees: number | null;
  pins: string[];
  description: string;
}

export interface SimulatedSource {
  source: string;
  in_force: RetentionCounts;
  from: RetentionOrigins;
  policy: RetentionCounts;
  keep_now: number;
  total_snapshots: number;
  keep_snapshots: number;
  delete_snapshots: number;
  reclaim: number;
  reclaim_gb: number;
  pins: number;
}

export type Simulation = SourceSimulation | AllSourcesSimulation | NoSavedSimulation;

export interface SkippedRepo {
  repo: string;
  reason: string;
}

export interface Snapshot {
  id: string;
  source: string;
  start_time: string;
  end_time: string;
  logical: number;
  files: number;
  dirs: number;
  pins: string[] | null;
  /** kopia's reasons for keeping it, such as "daily-1". */
  retention: string[];
  description: string;
  /** Why its backup didn't come to its end, in kopia's word. */
  stopped?: string | null;
  /** With Pro. */
  root?: string | null;
  /** Equal for identical snapshots. */
  same: string | null;
  physical: number | null;
  accum: number | null;
  churn: number | null;
  reclaimable: number | null;
}

export interface SnapshotCrumb {
  name: string;
  path: string;
}

export interface SnapshotDeleteCommands {
  executed: false;
  count: number;
  commands: string;
}

export interface SnapshotDeletePreview {
  files: ReclaimedFile[];
  precise: boolean;
  exact: boolean;
}

export interface SnapshotDeleteRequest {
  repo: string;
  snapshot_ids: string[];
}

export interface SnapshotDiff {
  command: string;
  output?: string;
  /** The biggest first. Each sum: files and bytes. */
  rows?: { items: { path: string; what: "added" | "removed" | "changed"; before: number | null; after: number | null }[]; count: number; added: FilesAndBytes; removed: FilesAndBytes; changed: FilesAndBytes };
}

export interface SnapshotEntry {
  name: string;
  /** kopia's: "d" for a folder, "f" for a file, "s" for a link. */
  type: string;
  size: number;
  /** None for a file. */
  files: number | null;
  mtime: string;
  full_path: string;
}

export interface SnapshotFolder {
  source: string;
  snapshot_id: string;
  start_time: string;
  path: string;
  crumbs: SnapshotCrumb[];
  entries: SnapshotEntry[];
}

export interface Snapshots {
  /** "*ALL*" for every source. */
  source: string;
  snapshots: Snapshot[];
  analyzed: boolean;
  /** False: the space figures belong to the previous index run. */
  analysis_fresh: boolean;
  analyzing: boolean;
  all_sources?: boolean;
}

/** Snapshots a delete had replaced or taken away, and that kopia lists again. Only the Rust server sends these. */
export interface SnapshotsBack {
  id: string;
  repo: string;
  kind: "files-back" | "snapshots-back";
  snapshots: string[];
}

export interface SnapshotsReclaim {
  reclaim: number;
  reclaim_gb: number;
  delete_snapshots: number;
  kept_snapshots?: number;
  sources: string[];
  /** False across several sources: an upper bound. */
  exact: boolean;
  /** Sources that would have no backup left that came to its end, and how many stopped ones stay. */
  bare?: { source: string; stopped: number }[];
}

export interface SourceFacts {
  source: string;
  snapshots: number;
  pinned: number;
  has_policy: boolean;
}

export interface SourceImpact {
  source: string;
  files: number;
  bytes: number;
}

export interface SourcePause {
  repo: string;
  source: string;
  hours?: number;
}

export interface SourcePauseState {
  on: boolean;
  until: number | null;
  since?: number | null;
}

export interface SourcePolicyEntry {
  source: string;
  root: string;
  defined: boolean;
  has_own_rules: boolean;
  rule_count: number;
  effective_origin: RuleOrigin;
  effective_origin_target: string | null;
  effective_rule_count: number;
  /** Its own rules replace the global ones. */
  global_shadowed: boolean;
  no_parent_ignore: boolean;
  no_parent_dot_files: boolean;
  summarized: PolicySummary | null;
}

export interface SourcePrice {
  source: string;
  /** The folder the rules start from, when it is inside the source. */
  anchor: string | null;
  layer: string | null;
  /** By rule. */
  results: Record<string, PriceTotals>;
}

export interface SourceRequest {
  repo: string;
  source: string;
}

export interface SourceSimulation {
  source: string;
  snapshots: SimulatedSnapshot[];
  frees_ready: boolean;
  /** What was tried on top of what is in force. */
  policy: RetentionCounts;
  in_force: RetentionCounts;
  from: RetentionOrigins;
  keep_now: number;
  total_snapshots: number;
  keep_snapshots: number;
  delete_snapshots: number;
  reclaim: number;
  reclaim_gb: number;
  /** Bytes that stay because another source uses them. */
  pinned_by_other_sources: number;
  pinned_by_other_sources_gb: number;
  delete_ids: string[];
  reasons: Record<string, unknown>;
  note: string | null;
}

export interface Sources {
  sources: string[];
}

/** Bytes a second, None without a limit. */
export interface SpeedLimits {
  upload: number | null;
  download: number | null;
}

export interface SplitRequest {
  current: string;
  encryption_password: string;
}

export interface StartRequest {
  repos?: string[];
}

export interface Started {
  started: boolean;
}

export interface StopRequest {
  id: number;
}

export type StorageBreakdown = FoundBreakdown | NotFound;

export interface StorageCapacity {
  capacity?: number | null;
  available?: number | null;
}

export interface StorageKey {
  key: string;
  label: string;
}

/** The figures the last index run worked out. */
export interface StoredRulePrices {
  repo: string;
  target: string;
  stored: boolean;
  ts: number | null;
  results: RulePrice[];
  scope?: PriceScope;
  breakdown?: SourcePrice[];
  detail?: string;
}

export type TableLayouts = Record<string, unknown>;

export interface TakeConnectionRequest {
  mode?: string;
  password?: string;
}

export interface TargetsBody {
  repo: string;
  path: string;
  source?: string | null;
  is_folder?: boolean;
  shape?: string;
  level?: number;
  where?: string;
  leaf?: string | null;
  price?: boolean;
  refresh?: boolean;
  suggest?: boolean;
}

export interface TaskCancel {
  id: string;
}

export interface TaskDetail {
  id: string;
  repo: string;
  origin: "kopialens" | "engine";
  kind: string;
  description: string;
  source: string;
  status: string;
  start: number | null;
  end: number | null;
  error: string;
  progress: string;
  counters: Record<string, Counter>;
  done?: number | null;
  total?: number | null;
  in_line?: number;
  storage_silent_since?: number;
  log_path?: string;
  removed?: RemovedSnapshots;
  lines: string[];
  cursor: number;
  job_id?: string;
  commands?: string;
  /** kopia's own full log exists (ask with ``log=kopia``). */
  kopia_log?: boolean;
  skipped_earlier?: boolean;
}

export interface TaskStop {
  ok: boolean;
  state?: JobState;
  how?: "event" | "terminated" | "flagged";
}

export interface Tasks {
  tasks: ListedTask[];
  running: number;
  history_days: number;
  routine_seconds: number;
}

export interface TextBody {
  text?: string;
}

export interface TogetherShare {
  files: number;
  physical: number;
  frees: number;
}

export interface Tree {
  children: TreeRow[];
  mode: "full" | "changed" | "reclaimable" | "all" | "flat";
}

/** A child of the open folder. Which fields come depends on the view (see ``Tree.mode``). */
export interface TreeRow {
  path: string;
  /** The full path in the flat view. */
  name: string;
  type: "file" | "folder";
  size: number | null;
  /** None for a folder in the "full" view, where it is not worked out. */
  physical: number | null;
  files: number;
  modified: string;
  /** Not in the "full", flat and "reclaimable" views. None for a folder. */
  versions?: number | null;
  last_seen?: string;
  /** Flat view only. */
  source?: string;
  /** "full" and flat views, with Pro. */
  content_id?: string | null;
}

export interface UnmountRequest {
  pid: number;
}

export interface UnmountedAll {
  unmounted: number;
}

export interface UnremovedFile {
  path: string;
  error: string;
}

export interface UpdateCheck {
  ok: boolean;
  update: UpdateStatus;
}

export interface UpdateInstall {
  state: string;
  pct: number | null;
  error: string | null;
  at: number;
}

export interface UpdateLicence {
  /** The last major version the licence covers. */
  covers_through: number;
  latest_covered: string | null;
}

export interface UpdateStatus {
  version: string;
  beta: boolean;
  channel: "stable" | "beta";
  checks_enabled: boolean;
  stats_enabled: boolean;
  available: boolean;
  /** The user doesn't want to be reminded of this version. */
  skipped: boolean;
  latest: string | null;
  latest_beta: boolean;
  url: string | null;
  notice: string | null;
  checked_at: number | null;
  /** Set when the new version is past what the licence covers. */
  licence: UpdateLicence | null;
  can_install: boolean;
  install: UpdateInstall | null;
}

export interface UpgradeRun {
  from: number;
  to: number;
  name: string;
  seconds: number;
  report: Record<string, unknown>;
}

export interface UpgradeStep {
  from: number;
  to: number;
  name: string;
}

export interface UploadProgress {
  hashedBytes: number | null;
  cachedBytes: number | null;
  estimatedBytes: number | null;
  hashedFiles: number | null;
  cachedFiles: number | null;
  directory: string | null;
}

export interface UsagePreview {
  sends: boolean;
  payload: Record<string, unknown> | null;
}

export interface UserFolder {
  id: "documents" | "pictures" | "desktop" | "music" | "videos" | "saves" | "downloads" | "apps";
  path: string;
}

export interface UsernameRequest {
  username: string;
}

export interface VariantsBody {
  repo: string;
  path: string;
  source?: string | null;
  is_folder?: boolean;
}

export interface VersionChanges {
  version: string;
  /** YYYY-MM-DD, or null for a version without a release date. */
  date: string | null;
  /** Markdown. */
  text: string;
}

export interface VersionRow {
  source: string;
  full_path: string;
}

export interface VersionsRequest {
  repo: string;
  rows: VersionRow[];
}

/** The index worker's own report, a few seconds old at most. */
export interface WorkerProgress {
  repo: string;
  stage: string;
  started: number;
  stage_started?: number;
  updated?: number;
  pid: number;
  trigger?: string;
  full?: boolean;
  indexed?: number;
  total?: number;
  targets?: number | null;
  current_source?: string | null;
  error?: string | null;
  phase?: string | null;
  sync?: IndexSync | null;
  seed?: IndexSeed | null;
  pct?: number | null;
  estimate?: IndexEstimate | null;
}

export type WriteMode = "read_only" | "restores" | "non_destructive" | "full";

export interface WriteModes {
  modes: WriteMode[];
  labels: Record<string, string>;
  global: WriteMode;
  repos: Record<string, RepoWriteMode>;
  password: boolean;
  jobs: Record<string, WriteMode | null>;
  routes: Record<string, WriteMode | "by kind" | null>;
}

export interface app__api__account__CreateRequest {
  username?: string;
  password: string;
  code?: string;
}

export interface app__api__account__PasswordRequest {
  current: string;
  new: string;
}

export interface app__api__appconfig__PauseRequest {
  hours?: number;
}

export interface app__api__deleteplan__PlanBody {
  repo: string;
  files: PlanFile[];
  method?: string;
  by?: string;
  sources?: string[] | null;
  copies?: boolean;
  list_cap?: number | null;
}

export interface app__api__encryption__UnlockRequest {
  password: string;
}

export interface app__api__engine__DescriptionRequest {
  repo: string;
  snapshot_id: string;
  description?: string;
  password?: string | null;
}

export interface app__api__engine__PauseRequest {
  repo?: string | null;
  hours?: number;
}

export interface app__api__help__SkipRequest {
  version: string;
}

export interface app__api__onboarding__SkipRequest {
  step?: string;
  code?: string;
}

export interface RestorePlanBody {
  repo: string;
  items: RestoreItem[];
  target_mode?: string;
  target?: string;
  options?: Record<string, unknown>;
  preview?: boolean;
  paths_shown?: number;
}

export interface app__api__setup__CreateRequest {
  provider: string;
  fields?: Record<string, unknown>;
  password?: string;
  name?: string;
  short_name?: string;
  counts_as_backup?: boolean;
  allow_duplicate?: boolean;
  config_location?: string;
  config_folder?: string;
  options?: Record<string, unknown>;
}

export interface app__api__setup__UnlockRequest {
  password?: string;
}

export interface app__api__stats__DescriptionRequest {
  repo: string;
  description: string;
}

export interface app__api__stats__PasswordRequest {
  repo: string;
  current: string;
  new: string;
}

export interface app__api__tokens__CreateRequest {
  name: string;
  mode?: string;
  days?: number;
  password?: string | null;
}

/** Files and bytes. */
export type FilesAndBytes = [files: number, bytes: number];

/** What a file is to the backups; a folder is told by those of its files. */
export type FileState = "backed" | "changed" | "new" | "left_out" | "missed" | "nowhere" | "repository";

/** A repository that isn't compared, and why: it has no index yet, its index or rules can't be read, or it lies on the drive that is asked about. */
export interface NotCompared {
  repo: string;
  name: string | null;
  part: "index" | "rules" | "drive";
  why: string | null;
}

export type FolderSetting = "full" | "latest" | "skip";
export type LatestGroup = "temp" | "caches" | "dev" | "system";

export interface KeptDriveSnapshots {
  hourly: number;
  daily: number;
  weekly: number;
  monthly: number;
  yearly: number;
}

export interface DriveOptions {
  /** 0: only when somebody starts one. */
  every_hours: number;
  keep: KeptDriveSnapshots;
  /** Groups of folders that keep only their newest files. */
  groups: LatestGroup[];
  /** Fingerprints that backups have of files are taken over. */
  prints: boolean;
  /** Every file is read for a fingerprint of its own. */
  read_files: boolean;
  everything: boolean;
}

export interface DriveList {
  /** What Everything knows stands in for it until the drive itself was read. */
  for_now: boolean;
  at: number | null;
  /** When it was brought up to date last. */
  fresh: number;
  files: number;
  folders: number;
  bytes: number;
  unreadable: number;
  way: DriveSnapshot["way"] | null;
  snapshots: number;
  first: number | null;
  record_bytes: number;
  /** The newest snapshot, when the drive held so much less than before that something may be wrong. */
  doubted: number | null;
}

export interface ListedDrive {
  id: string;
  path: string;
  on: boolean;
  /** Not chosen yet, though the others are. */
  is_new: boolean;
  folders: { path: string; keep: FolderSetting }[];
  /** Reading its files for fingerprints is put off. */
  paused: boolean;
  list: DriveList | null;
  kind: "ssd" | "hdd" | "network" | "unknown" | null;
  used: number | null;
  total: number | null;
  here: boolean;
  place: boolean | null;
  /** KopiaLens's own data lies on it. */
  holds_data: boolean | null;
  error: string | null;
  tried: number | null;
  read: { at: number; files: number | null; bytes: number | null; failed: number | null; error: string | null; stopped: boolean } | null;
  taken: { at: number; files: number | null; of_files: number | null; error: string | null } | null;
  next: number | null;
  /** It was always connected and isn't any more: when it was there last. */
  gone: number | null;
}

export interface DriveWork {
  id: number;
  drive: string;
  what: "list" | "take" | "read" | "check";
  state: "waiting" | "running" | "done" | "failed" | "stopped";
  seconds: number;
  files?: number;
  folders?: number;
  bytes?: number;
  /** Files of the list before, as a measure of how far it is. */
  before?: number;
  of_files?: number;
  of_bytes?: number;
}

/** Another computer that sends the lists of its drives. */
export interface OtherComputer {
  id: string;
  name: string;
  /** Its name in the backups. */
  host: string;
  here: boolean;
  joined: boolean;
  heard: number | null;
  system: "win32" | "darwin" | "linux" | null;
  version: string | null;
  /** Its version doesn't fit this one. */
  is_old: boolean;
  /** Its KopiaLens encrypts its data and waits for its password. */
  locked: boolean;
  drives: ListedDrive[];
  work: DriveWork[];
}

export interface DrivesState {
  set_up: boolean;
  available: boolean;
  locked: boolean;
  options: DriveOptions;
  defaults: DriveOptions;
  drives: ListedDrive[];
  computers: OtherComputer[];
  work: DriveWork[];
  now: number;
  /** The second copy of KopiaLens's own data. */
  copy: {
    dir: string;
    /** A folder on another disk. `null`: there is none. */
    suggested: string | null;
    /** It lies on the disk it is to stand in for. */
    same_disk: boolean;
    /** What is in it can't be read without the password. */
    locked: boolean;
  };
  has_everything: boolean;
}

/** What isn't said stays as it is. */
export interface DrivesSetup {
  every_hours?: number;
  keep?: KeptDriveSnapshots;
  groups?: LatestGroup[];
  prints?: boolean;
  read_files?: boolean;
  everything?: boolean;
  drives?: { id: string; on: boolean; folders?: { path: string; keep: FolderSetting }[] }[];
}

export interface DriveSnapshot {
  number: number;
  at: number;
  way: "everything" | "folders" | "journal" | "sent";
  files: number;
  folders: number;
  bytes: number;
  unreadable: number;
  is_doubted: boolean;
  /** Older than what can be looked at without Pro. */
  needs_pro: boolean;
}

export interface DriveSnapshots {
  drive: string;
  path: string;
  /** The newest first. */
  snapshots: DriveSnapshot[];
}

export interface DriveFolderThen {
  drive: string;
  path: string;
  /** 0: the newest list. */
  snapshot: number;
  files: number;
  bytes: number;
  count: number;
  /** Not for folders that keep only their newest files: of those the sum is known. */
  names_kept: boolean;
  items: { name: string; is_dir: boolean; files: number; bytes: number; changed: number; names_kept: boolean; state: number }[];
}

export interface DriveChanges {
  came: FilesAndBytes;
  went: FilesAndBytes;
  changed: FilesAndBytes;
  /** By how much folders grew or shrank of which an earlier day has only the sum. */
  unnamed: [files: number, bytes: number];
}

export interface DriveDifferences {
  drive: string;
  path: string;
  from: number;
  to: number;
  count: number;
  sum: DriveChanges;
  /** Whether the folder was there on the first of the two days, and on the second. */
  was: boolean;
  is: boolean;
  items: {
    name: string; is_dir: boolean; sum: DriveChanges; was: boolean; is: boolean; names_kept: boolean;
    /** It holds a kopia repository that wasn't gone into on both days, so nobody knows. */
    is_unknown?: boolean;
    before?: { bytes: number; changed: number } | null; after?: { bytes: number; changed: number } | null;
  }[];
}

/** What each drive comes to beside the backups, by its id. A drive is left out until its figures were made once. */
export interface DriveSums {
  set_up: boolean;
  drives: Record<string, {
    /** The time of the list they were made from. */
    at: number;
    states: Partial<Record<"backed" | "changed" | "new" | "left_out" | "missed" | "nowhere" | "repository", FilesAndBytes>>;
    /** In no newest snapshot, but with Backblaze, and with neither. */
    backblaze: FilesAndBytes;
    nowhere: FilesAndBytes;
    /** Missed ones that somebody said are fine. */
    aside?: FilesAndBytes;
    /** Backblaze backs up this computer. */
    has_backblaze: boolean;
  }>;
  refreshing: boolean;
}

export interface LostWithDrive {
  drive: string;
  path: string;
  snapshot: number;
  count: number;
  sums: LostSums;
  items: { name: string; is_dir: boolean; changed?: number; sums: LostSums }[];
  without: NotCompared[];
}

export interface LostSums {
  all: FilesAndBytes;
  kopia: FilesAndBytes;
  /** Only there. */
  backblaze: FilesAndBytes;
  nowhere: FilesAndBytes;
}

/** What would come back of each drive, from any snapshot. */
export interface LostWithDrives {
  set_up: boolean;
  drives: Record<string, LostSums & { at: number; has_backblaze: boolean }>;
  refreshing: boolean;
}

export interface LostFiles {
  /** The biggest ones. */
  files: { path: string; bytes: number; changed: number }[];
  count: number;
  bytes: number;
}

interface RecoverySums extends LostSums {
  /** Kopia has them as well, but as they were before their last change. */
  newer: FilesAndBytes;
}

interface RecoveryFigures {
  sums: RecoverySums;
  /** What comes from each repository, in the order they are needed. `newest` in seconds since 1970. */
  repos: { repo: string; files: number; bytes: number; restores: number; newest: number }[];
  /** They come back as they were before their last change. */
  outdated: FilesAndBytes;
  /** Only older snapshots have these. */
  older: FilesAndBytes;
  /** Those of them that no restore brings, since they would have to come one by one. */
  left: FilesAndBytes;
  /** What all restores write, also files that are gone from the drive since. */
  brings: FilesAndBytes;
  /** What to tick on Backblaze's website, the biggest first. */
  order: { path: string; is_dir: boolean; files: number; bytes: number }[];
  order_count: number;
}

export interface RecoveryPreview extends RecoveryFigures {
  without: NotCompared[];
}

/** A recovery that was started. It stays until somebody removes it. */
export interface RecoveryPlan extends RecoveryFigures {
  id: string;
  drive: string;
  /** The top of the drive, and the folder of it that is restored, with "/" between the names. */
  top: string;
  way: string;
  /** The drive's list it goes by, and when that was made. */
  snapshot: number;
  at: number;
  made: number;
  target: string;
  is_trial: boolean;
  state: "running" | "stopped" | "failed" | "done";
  error: string | null;
  /** The restore that runs. */
  job: string | null;
  now: { to: string; files: number; bytes: number; repo: string } | null;
  /** Restores that are through, of how many, and what they brought. */
  done: number;
  pieces: number;
  restored: FilesAndBytes;
  to_restore: FilesAndBytes;
  /** Files and folders kopia couldn't bring back, in all restores so far. */
  not_restored: number;
  /** Restores that didn't bring everything, while the others went on. `said`: kopia's words, where nothing of it came. */
  aside: { to: string; repo: string; files: number; missing: number; why: "gone" | "partly" | "unreadable" | "full" | "in_use" | "denied" | "name" | "other"; said: string; job: string | null }[];
  /** Somebody said that everything from Backblaze is there. */
  has_arrived: boolean;
  check: number | null;
  checking: DriveWork | null;
  checked: { at: number; result: NonNullable<RestoredCheck["result"]> } | null;
  finished: number | null;
  is_here: boolean;
}

export interface RecoveryStart {
  drive: string;
  path?: string;
  /** 0 or left out: the newest list. */
  snapshot?: number;
  target: string;
  /** One folder, to see that it works. */
  trial?: boolean;
}

export interface RecoveryStep {
  do: "restore" | "again" | "stop" | "target" | "arrived" | "not_arrived" | "check" | "finish" | "forget";
  target?: string;
}

export interface OnlyBackedUp {
  path: string;
  at: number;
  repos: { repo: string; files: number; bytes: number; count: number; items: { name: string; is_dir: boolean; files: number; bytes: number }[] }[];
  without: NotCompared[];
}

export interface BackblazeSums {
  backed_up: FilesAndBytes;
  left_out: FilesAndBytes;
  not_there: FilesAndBytes;
}

export interface BesideBackblaze {
  path: string;
  at: number;
  count: number;
  sums: BackblazeSums;
  items: { name: string; is_dir: boolean; changed?: number; sums: BackblazeSums }[];
}

/** `null`: no list covers it. */
export interface Presence {
  paths: ({ there: boolean; is_dir?: boolean; bytes?: number; changed?: number; at: number } | null)[];
}

export interface RestoredCheckRequest {
  path: string;
  restored: string;
  drive?: string;
  snapshot?: number | null;
}

interface SomeFiles {
  files: number;
  some: string[];
}

export interface RestoredCheck extends DriveWork {
  result: {
    error?: string;
    stopped?: boolean;
    same?: number;
    different?: SomeFiles;
    missing?: SomeFiles;
    /** As large as before, but without a fingerprint to compare with. */
    unproven?: SomeFiles;
    unreadable?: SomeFiles;
    extra?: number;
    /** Files in folders that keep only their newest names. */
    not_kept?: number;
  } | null;
}

/** A restored folder that was backed up again, beside the one it came from, in each repository that holds both. */
export interface RestoredByBackup {
  path: string;
  restored: string;
  repos: {
    repo: string;
    name: string | null;
    /** When the restored folder was backed up. */
    at: number;
    same: number;
    /** As an earlier snapshot had them. */
    older: SomeFiles;
    different: SomeFiles;
    missing: SomeFiles;
    extra: number;
  }[];
}

/** Why something isn't backed up. Without any source it is in no backup at all. */
/** What keeps files out of every backup: a rule, a limit of the policy, nothing that is known, or that no backup covers them. */
export interface ExcludedReason {
  kind: "rule" | "too_large" | "cache" | "missed" | "nowhere";
  rule: string | null;
  files: number;
  bytes: number;
}

/** The biggest reasons of a folder, how many there are, and how many of them are rules. */
export interface ExcludedReasons {
  count: number;
  rules: number;
  top: ExcludedReason[];
}

/** Files that aren't in a backup as they are now, over all drives, the biggest first. */
export interface UnsavedFiles {
  files: { path: string; bytes: number; changed: number; drive: string; computer: string | null }[];
  count: number;
  bytes: number;
}

/** Folders whose last backup lacks files that no rule leaves out. */
export interface MissingFolders {
  groups: {
    drive: string;
    computer: string | null;
    repo: string;
    source: string;
    /** The folder on its drive. */
    path: string;
    files: number;
    bytes: number;
    /** Those that somebody said are fine; not among the others. */
    aside: FilesAndBytes;
    /** Null: Backblaze isn't used on that computer. */
    backblaze: FilesAndBytes | null;
    /** Only what is certain. */
    why: { kind: "stopped"; by: string; start: string; end: string; files: number; last: string | null } | { kind: "removed" | "skipped"; start: string; files: number } | null;
    /** The last backup that came to its end. */
    last: string | null;
  }[];
}

export interface MissingFiles {
  /** The biggest ones. */
  files: { path: string; bytes: number; changed: number; drive: string; computer: string | null; repo: string; source: string; backblaze: boolean | null }[];
  count: number;
  bytes: number;
}

export interface MissingAside {
  aside: boolean;
  /** No paths: all that the folder's backup lacks now. */
  items: { drive: string; repo: string; source: string; paths: string[] }[];
}

export interface IncludePlanRequest {
  path: string;
  repo: string;
  drive?: string;
  /** The rules and limits that aren't to keep it out any more. */
  rules: string[];
  limits: string[];
  /** Nothing outside of the folder may change. */
  only_here: boolean;
}

/** What to change in the policies, and what that adds. Each sum: files and bytes. */
export type IncludePlan = { source: null; writes: [] } | {
  source: string;
  left_out_by: WhyNotBackedUp["repos"][number]["sources"][number]["why"];
  writes: { target: string; add: string[]; remove: string[]; fields: Record<string, unknown>; /** The policy whose rules it gets as its own. */ copies: string | null }[];
  added: FilesAndBytes;
  /** On the same drive, outside of the folder. */
  elsewhere: FilesAndBytes;
  /** Kept out by rules of folders inside it. */
  stays: FilesAndBytes;
  /** What else keeps that out, three at most. */
  stays_for: { kind: "rule" | "too_large" | "cache"; rule: string | null }[];
  /** Other sources that follow the changed policies. */
  others: number;
};

export interface ReasonsOfFolder {
  path: string;
  /** `repos`: where the rule stands. */
  reasons: (ExcludedReason & { example: string; repos: WhyNotBackedUp["repos"] })[];
  rest: { count: number; files: number; bytes: number };
  without: NotCompared[];
}

export interface WhyNotBackedUp {
  path: string;
  repos: {
    repo: string;
    name: string | null;
    sources: { source: string; why: { rule: string; kind: string; owner: string; anchor: string; name: string | null; path: string | null; via?: string } | null }[];
  }[];
  without: NotCompared[];
}

/** This computer as the helper of another KopiaLens. */
export interface HelperHere {
  joined: boolean;
  address?: string;
  /** What this computer is called there. */
  name?: string;
  since?: number;
  running?: boolean;
  /** When the two last spoke, and what went wrong if they couldn't. */
  at?: number | null;
  error?: string | null;
  /** The lists wait for this KopiaLens's password. */
  locked?: boolean;
}

export interface Helpers {
  computers: OtherComputer[];
  /** A code that is still good. */
  code: { until: number } | null;
  this: HelperHere;
}

export interface HelperCode {
  code: string;
  until: number;
  /** Other computers can open this KopiaLens at all. */
  reachable: boolean;
  https: boolean;
  /** Where the other computers of the network find it, where the server can tell. */
  address: string | null;
}

export interface CopyOfAll {
  at: number | null;
  computer: string | null;
  app_version: string | null;
  repos: { id: string; name: string | null; has_index: boolean }[];
  drives: number;
  has_keys: boolean;
  has_account: boolean;
  /** How the repositories are reached, with their passwords. */
  has_connections: boolean;
  /** How many repositories a recovery key connects again. */
  by_key: number;
  is_ours: boolean;
  /** Only a new install may. */
  may_take_over: boolean;
}

export interface CopyTakenOver {
  indexes: number;
  drives: number;
  restored: string[];
  /** The repositories are connected again as soon as the copy is unlocked. */
  has_connections: boolean;
  restart_needed: boolean;
  is_opened: boolean;
  connected: string[];
  not_connected: { repo: string; error: string }[];
}
