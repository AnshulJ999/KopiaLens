// Every route of the server, with its parameters, its body, and its answer. A new route is written here by hand, and
// `python packaging/api_routes.py` tells which ones the server has and this file lacks, or the other way round.
import type {
  About, AccessUpdate, Account, AccountChange, AllReposSearchPage, AllSourcesSimulation, AnalysisStart, AnalysisStatus, AnswerRequest, ApiTokens,
  AppLog, AppState, Approval, Approvals, AttachRequest, AuditLog, Autostart, AutostartRequest, BackblazeAddRequest, BackblazeAdded, BackblazeChurn,
  BackblazeCoverageDrives, BackblazeCoverageList, BackblazeExclusions, BackblazeFolder, BackblazeFolderGroups, BackblazeFolderRequest,
  BackblazeHealth, BackblazeKopiaCoverage, BackblazeLeftFrom, BackblazeNamingGaps, BackblazeNewRule, BackblazeOverview, BackblazePathStatus, BackblazeQueue,
  BackblazeRefresh, BackblazeSearchPage, BackblazeSessions, BackblazeSetup, BackblazeStats, BackblazeStatus, BackupBody, BackupComputers,
  BackupPlaces, BackupsDetail, BatchDetailRequest, BesideBackblaze, ChangePasswordRequest, ChoiceRequest, Churn, CodeRequest, ComputerFolders,
  ConfigBackup, ConfigBackups, ConnectRequest, ConnectionCheck, ConnectionMove, ConnectionMoved, ConnectionRestored, ContainerFolders, CopyOfAll,
  CopyTakenOver, CountRequest, Dashboard, DecideRequest, DeletePlan, DeleteStats, DescriptionChange, DescriptionSaved, DiagnosticsPreview, DiffBody,
  DiskLookup, DiskScanStart, DiskScanStop, Docs, DriveDifferences, DriveFolderThen, DriveSnapshots, DriveSums, DriveWork, DrivesSetup, DrivesState, EditRequest,
  EnabledRequest, EncryptionChange, EncryptionLevelStart, EncryptionReset, EncryptionResetPreview, EncryptionStatus, EngineAlerts, EnginePause,
  EngineSources, EngineStatus, ExcludedDrives, ExcludedList, ExclusionTargets, FeedbackRequest, FileDetail, FileVersions, FilesSpace, FirstIndexStart,
  FolderContents, FolderDetail, FolderDetailRequest, FolderGroups, FolderMeasure, FolderPolicy, FolderSummary, FolderValues, FolderValuesRequest,
  FolderVersionCounts, FolderVersions, FolderVersionsRequest, FoundConnections, Freshness, GroupsRequest, HelpInfo, HelperCode, HelperHere, Helpers,
  HoldersBody, Host, IdentityRequest, IgnoreFiles, ImportApply, IncludeCommands, IndexAllStart, IndexBackups, IndexLog, IndexNotices, IndexRuns,
  IndexStart, IndexStatus, IndexStop, JobList, JobStartRequest, JobStatus, JobStop, JobStopRequest, JoinRequest, KeyBody, KopiaClient, KopiaCommands,
  KopiaPathRequest, KopiaProgram, KopiaPrograms, LevelRequest, Licence, LimitsRequest, LimitsSaved, LostWithDrive, MeasureBody, MixedSearchPage,
  ModeRequest, MountOpenRequest, Mounts, MultiBody, MultiPolicyPlan, NameFixed, NewApiToken, NewMount, NewPolicyBackup, NewSnapshotCheck,
  NotificationProfiles, Ok, OnlyBackedUp, OpenBody, Opening, OtherComputer, PasswordChanged, PathHolders, PathOnDisk, PathRules, PatreonClaim,
  IncludePlan, IncludePlanRequest, LostFiles, LostWithDrives, RecoveryPlan, RecoveryPreview, RecoveryStart, RecoveryStep, MissingAside, MissingFiles, MissingFolders, UnsavedFiles, PatreonSignIn, Pause, PickedFolder, PlanRequest, PoliciesOverview, PolicyBackupFile, PolicyBackups, PolicyDetail, PolicyDiff, PolicyDraft,
  PolicyFields, PolicyRestore, PolicyRestoreCommand, PolicySave, Presence, PreviewBody, PriceBody, PriceRequest, ProbeRequest, ProfileName,
  ProfileRequest, Providers, PruneOutliers, PrunePlan, PrunePrice, PurgePlan, QueuedIndexes, ReadonlyRequest, ReconnectRequest, RecoveryAnswer,
  RecoveryChecked, RecoveryConfirmed, RecoveryFile, RecoveryFound, RecoveryNew, RecoveryNewRequest, RecoveryOff, RecoveryRenewed, RecoveryRenewRequest,
  RecoveryRequest, RecoveryState, ReleaseNotes, RememberRequest, RemoteAccess, RemoveDetail, RemoveList, RemovePlan, RemovePlanRequest, RemoveScript, RepoBackups,
  RepoEditRequest, RepoRemovePreview, RepoRemoved, RepoRequest, RepoSaved, RepositoryContents, RepositoryStats, ResetPasswordRequest, ResetRequest,
  ResolveBody, RestartAnswer, RestoreBody, RestoreCheck, RestoreCheckStart, RestorePlan, RestorePlanBody, RestoredCheck, RestoredCheckRequest,
  RestoredByBackup, RulePreview, RulePrices, RuleVariants, SampleData, SaveBody, ScriptsChange, ScriptsRequest, SearchPage, SelectionSpace, SessionBody,
  RetentionEffectAnswer, RetentionEffectRequest, SetReclaimRequest, Settings, SettingsImport, SettingsRestorePlan, SettingsRestored, Setup, SetupBegun, SetupRequest, SimRequest, Simulation,
  SnapshotDeleteCommands, SnapshotDeletePreview, SnapshotDeleteRequest, SnapshotDiff, SnapshotFolder, Snapshots, SnapshotsReclaim, SourceFacts,
  SourcePause, SourcePauseState, SourceRequest, Sources, SplitRequest, StartRequest, Started, StopRequest, StorageBreakdown, StoredRulePrices,
  TableLayouts, TakeConnectionRequest, TargetsBody, TaskCancel, TaskDetail, TaskStop, Tasks, TextBody, Tree, UnmountRequest, UnmountedAll,
  UpdateCheck, UsagePreview, UsernameRequest, VariantsBody, VersionsRequest, WhyNotBackedUp, WriteModes, ReasonsOfFolder, app__api__account__CreateRequest,
  app__api__account__PasswordRequest, app__api__appconfig__PauseRequest, app__api__deleteplan__PlanBody, app__api__encryption__UnlockRequest,
  app__api__engine__DescriptionRequest, app__api__engine__PauseRequest, app__api__help__SkipRequest, app__api__onboarding__SkipRequest,
  app__api__setup__CreateRequest, app__api__setup__UnlockRequest, app__api__stats__DescriptionRequest, app__api__stats__PasswordRequest,
  app__api__tokens__CreateRequest,
} from "./shapes";

export interface Routes {
  "/": { get: object };
  "/debug/memory": { get: object };
  "/health": { get: object };
  "/login": { get: { query: { next?: string } } };
  "/login/recover": { get: object };
  "/shell/open": { get: { query: { code?: string; next?: string } } };
  "/api/access": { get: { answer: RemoteAccess }; post: { body: AccessUpdate; answer: RemoteAccess } };
  "/api/account": { get: { answer: Account } };
  "/api/account/create": { post: { body: app__api__account__CreateRequest; answer: AccountChange } };
  "/api/account/enabled": { post: { body: EnabledRequest; answer: AccountChange } };
  "/api/account/encryption/join": { post: { body: JoinRequest; answer: AccountChange } };
  "/api/account/encryption/split": { post: { body: SplitRequest; answer: AccountChange } };
  "/api/account/password": { post: { body: app__api__account__PasswordRequest; answer: AccountChange } };
  "/api/account/sign-out-all": { post: { answer: AccountChange } };
  "/api/account/username": { post: { body: UsernameRequest; answer: AccountChange } };
  "/api/actions/batch-detail": { post: { body: BatchDetailRequest; answer: SelectionSpace } };
  "/api/actions/browse-folder": { post: { body: Record<string, unknown>; answer: PickedFolder } };
  "/api/actions/folders": { get: { query: { path?: string }; answer: ComputerFolders } };
  "/api/actions/mount-browse": { post: { body: UnmountRequest; answer: Opening } };
  "/api/actions/mount-open": { post: { body: MountOpenRequest; answer: NewMount } };
  "/api/actions/mounts": { get: { answer: Mounts } };
  "/api/actions/purge-plan": { get: { query: { repo: string; source?: string | null; full_path?: string | null }; answer: PurgePlan } };
  "/api/actions/remove-bat": { post: { body: RemovePlanRequest; answer: RemoveScript } };
  "/api/actions/remove-detail": { post: { body: RemovePlanRequest; answer: RemoveDetail } };
  "/api/actions/remove-list": { post: { body: RemovePlanRequest; answer: RemoveList } };
  "/api/actions/remove-plan": { post: { body: RemovePlanRequest; answer: RemovePlan } };
  "/api/actions/snapshot-delete": { post: { body: SnapshotDeleteRequest; answer: SnapshotDeleteCommands } };
  "/api/actions/unmount": { post: { body: UnmountRequest; answer: Ok } };
  "/api/actions/unmount-all": { post: { answer: UnmountedAll } };
  "/api/app/about": { get: { answer: About } };
  "/api/app/autostart": { get: { answer: Autostart }; post: { body: AutostartRequest; answer: Autostart } };
  "/api/app/host": { get: { answer: Host } };
  "/api/app/notices": { get: object };
  "/api/app/restart": { post: { answer: RestartAnswer } };
  "/api/app/web-check": { get: object };
  "/api/approvals": { get: { answer: Approvals } };
  "/api/approvals/{approval_id}": { get: { answer: Approval } };
  "/api/approvals/{approval_id}/approve": { post: { body: DecideRequest | null; answer: Approvals } };
  "/api/approvals/{approval_id}/deny": { post: { answer: Approvals } };
  "/api/audit": { get: { query: { limit?: number; groups?: string; hide_routine?: boolean; repo?: string }; answer: AuditLog } };
  "/api/auth/login": { post: object };
  "/api/auth/logout": { post: { answer: Ok } };
  "/api/auth/recover": { post: object };
  "/api/auth/reset": { post: object };
  "/api/backblaze/churn": { get: { query: { top?: number; depth?: number; collapse?: boolean }; answer: BackblazeChurn } };
  "/api/backblaze/excluded/drives": { get: { answer: BackblazeCoverageDrives } };
  "/api/backblaze/excluded/kopia-coverage": { get: { query: { prefix: string }; answer: BackblazeKopiaCoverage } };
  "/api/backblaze/excluded/list": { get: { query: { prefix: string }; answer: BackblazeCoverageList } };
  "/api/backblaze/exclusions": { get: { answer: BackblazeExclusions } };
  "/api/backblaze/exclusions/generate": { post: { body: Record<string, unknown>; answer: BackblazeNewRule } };
  "/api/backblaze/export": { get: { query: { q?: string; words?: string; drive?: string | null; ext?: string | null; ext_exclude?: string | null; status?: string; min_size?: number; sort?: string; direction?: string; filename?: string } } };
  "/api/backblaze/folder": { get: { query: { prefix: string }; answer: BackblazeFolder } };
  "/api/backblaze/group-by-folder": { get: { query: { q?: string; words?: string; drive?: string | null; ext?: string | null; ext_exclude?: string | null; depth?: number; status?: string; min_files?: number; top?: number; collapse?: boolean }; answer: BackblazeFolderGroups } };
  "/api/backblaze/health": { get: { answer: BackblazeHealth } };
  "/api/backblaze/left": { get: { query: { day: string }; answer: BackblazeLeftFrom } };
  "/api/backblaze/naming-gap": { get: { query: { q: string }; answer: BackblazeNamingGaps } };
  "/api/backblaze/overview": { get: { answer: BackblazeOverview } };
  "/api/backblaze/path-status": { get: { query: { path: string }; answer: BackblazePathStatus } };
  "/api/backblaze/queue": { get: { query: { depth?: number; collapse?: boolean }; answer: BackblazeQueue } };
  "/api/backblaze/refresh": { post: { query: { force?: boolean }; answer: BackblazeRefresh } };
  "/api/backblaze/search": { get: { query: { q?: string; words?: string; drive?: string | null; ext?: string | null; ext_exclude?: string | null; status?: string; min_size?: number; sort?: string; direction?: string; limit?: number; offset?: number }; answer: BackblazeSearchPage } };
  "/api/backblaze/sessions": { get: { query: { limit?: number }; answer: BackblazeSessions } };
  "/api/backblaze/stats": { get: { answer: BackblazeStats } };
  "/api/backblaze/status": { get: { answer: BackblazeStatus } };
  "/api/churn": { get: { query: { repo: string; days?: number; depth?: number; limit?: number; refresh?: boolean }; answer: Churn } };
  "/api/cli/equivalent": { get: { query: { repo: string; what: string; target?: string }; answer: KopiaCommands } };
  "/api/client": { get: { query: { repo: string }; answer: KopiaClient } };
  "/api/client/scripts": { post: { body: ScriptsRequest; answer: ScriptsChange } };
  "/api/config-backups": { get: { answer: ConfigBackups }; post: { answer: ConfigBackup } };
  "/api/config-backups/export": { get: { query: { groups?: string } } };
  "/api/config-backups/import": { post: { answer: SettingsImport } };
  "/api/config-backups/import/apply": { post: { body: ImportApply; answer: SettingsRestored } };
  "/api/config-backups/notices/{notice_id}/dismiss": { post: { answer: Ok } };
  "/api/config-backups/{backup_id}/preview": { get: { query: { groups?: string }; answer: SettingsRestorePlan } };
  "/api/config-backups/{backup_id}/restore": { post: { body: GroupsRequest; answer: SettingsRestored } };
  "/api/dashboard": { get: { query: { repo: string; refresh?: boolean }; answer: Dashboard } };
  "/api/delete/plan": { post: { body: app__api__deleteplan__PlanBody; answer: DeletePlan } };
  "/api/delete/stats": { post: { body: app__api__deleteplan__PlanBody; answer: DeleteStats } };
  "/api/diagnostics/download": { get: { query: { sections?: string; anonymise?: boolean; id?: string; days?: number } } };
  "/api/diagnostics/preview": { get: { query: { sections?: string; anonymise?: boolean; days?: number }; answer: DiagnosticsPreview } };
  "/api/disk-lookup": { get: { query: { refresh?: boolean }; answer: DiskLookup } };
  "/api/disk-lookup/computers": { get: { answer: BackupComputers } };
  "/api/disk-lookup/count": { post: { body: CountRequest; answer: DiskScanStart } };
  "/api/disk-lookup/left": { post: { answer: Ok } };
  "/api/disk-lookup/stop": { post: { body: StopRequest; answer: DiskScanStop } };
  "/api/drives": { get: { answer: DrivesState } };
  "/api/drives/beside-backblaze": { get: { query: { path: string }; answer: BesideBackblaze } };
  "/api/drives/browse": { get: { query: { drive: string; path?: string; snapshot?: number }; answer: DriveFolderThen } };
  "/api/drives/check": { get: { query: { id: number }; answer: RestoredCheck }; post: { body: RestoredCheckRequest; answer: { id: number } } };
  "/api/drives/differences": { get: { query: { drive: string; from: number; to?: number; path?: string }; answer: DriveDifferences } };
  "/api/drives/check-by-backup": { get: { query: { path: string; restored: string }; answer: RestoredByBackup } };
  "/api/drives/lost": { get: { query: { drive: string; path?: string; snapshot?: number }; answer: LostWithDrive } };
  "/api/drives/only-backed-up": { get: { query: { path: string; drive?: string }; answer: OnlyBackedUp } };
  "/api/drives/pause": { post: { body: { drive: string; paused: boolean }; answer: DrivesState } };
  "/api/drives/presence": { post: { body: { paths: string[] }; answer: Presence } };
  "/api/drives/scan": { post: { body: { drives?: string[]; whole?: boolean }; answer: { work: DriveWork[] } } };
  "/api/drives/setup": { post: { body: DrivesSetup; answer: DrivesState } };
  "/api/drives/snapshots": { get: { query: { drive: string }; answer: DriveSnapshots } };
  "/api/drives/stop": { post: { body: { id: number; computer?: string }; answer: { stopped: boolean } } };
  "/api/drives/sums": { get: { answer: DriveSums } };
  "/api/drives/files": { get: { query: { state: "new" | "changed"; drive?: string }; answer: UnsavedFiles } };
  "/api/drives/lost/sums": { get: { answer: LostWithDrives } };
  "/api/drives/lost/files": { get: { query: { drive: string; path?: string; snapshot?: number; what?: "nowhere" | "backblaze" }; answer: LostFiles } };
  "/api/recoveries": { get: { answer: { plans: RecoveryPlan[] } } };
  "/api/recoveries/plan": { get: { query: { drive: string; path?: string; snapshot?: number }; answer: RecoveryPreview } };
  "/api/recoveries/start": { post: { body: RecoveryStart; answer: RecoveryPlan } };
  "/api/recoveries/{plan}": { post: { body: RecoveryStep; answer: RecoveryPlan | { forgotten: true } } };
  "/api/drives/missing": { get: { answer: MissingFolders } };
  "/api/drives/missing/files": { get: { query: { drive?: string; repo?: string; source?: string; aside?: boolean }; answer: MissingFiles } };
  "/api/drives/missing/aside": { post: { body: MissingAside; answer: { files: number; bytes: number } } };
  "/api/drives/trust": { post: { body: { drive: string; snapshot: number }; answer: DrivesState } };
  "/api/encryption/change-password": { post: { body: ChangePasswordRequest; answer: EncryptionChange } };
  "/api/encryption/level": { post: { body: LevelRequest; answer: EncryptionLevelStart } };
  "/api/encryption/lock": { post: { answer: EncryptionChange } };
  "/api/encryption/remember": { post: { body: RememberRequest; answer: EncryptionChange } };
  "/api/encryption/reset": { post: { body: ResetRequest; answer: EncryptionReset } };
  "/api/encryption/reset-password": { post: { body: ResetPasswordRequest; answer: EncryptionChange } };
  "/api/encryption/reset-preview": { get: { answer: EncryptionResetPreview } };
  "/api/encryption/setup": { post: { body: SetupRequest; answer: EncryptionChange } };
  "/api/encryption/status": { get: { answer: EncryptionStatus } };
  "/api/encryption/unlock": { post: { body: app__api__encryption__UnlockRequest; answer: EncryptionChange } };
  "/api/encryption/unlock-recovery": { post: { body: RecoveryRequest; answer: EncryptionChange } };
  "/api/engine/alerts": { get: { query: { after?: number }; answer: EngineAlerts } };
  "/api/engine/cancel": { post: { body: SourceRequest; answer: Ok } };
  "/api/engine/choice": { post: { body: ChoiceRequest; answer: RepoBackups } };
  "/api/engine/identity": { post: { body: IdentityRequest; answer: NameFixed } };
  "/api/engine/pause": { post: { body: app__api__engine__PauseRequest; answer: EnginePause } };
  "/api/engine/repo": { get: { query: { repo: string }; answer: BackupsDetail } };
  "/api/engine/resume": { post: { body: RepoRequest; answer: EnginePause } };
  "/api/engine/snapshot": { post: { body: SourceRequest; answer: Ok } };
  "/api/engine/snapshot-description": { post: { body: app__api__engine__DescriptionRequest; answer: DescriptionChange } };
  "/api/engine/source-pause": { post: { body: SourcePause; answer: SourcePauseState } };
  "/api/engine/source-resume": { post: { body: SourcePause; answer: SourcePauseState } };
  "/api/engine/sources": { get: { query: { repo: string }; answer: EngineSources } };
  "/api/engine/status": { get: { answer: EngineStatus } };
  "/api/excluded/drives": { get: { answer: ExcludedDrives } };
  "/api/excluded/include-plan": { post: { body: IncludePlanRequest; answer: IncludePlan } };
  "/api/excluded/include-cmds": { get: { query: { path?: string }; answer: IncludeCommands } };
  "/api/excluded/list": { get: { query: { path?: string; drive?: string }; answer: ExcludedList } };
  "/api/excluded/why": { get: { query: { path: string; is_folder?: boolean; drive?: string }; answer: WhyNotBackedUp } };
  "/api/excluded/reasons": { get: { query: { path: string; drive?: string }; answer: ReasonsOfFolder } };
  "/api/folder/contents": { get: { query: { repo: string; prefix?: string; source?: string | null; limit?: number }; answer: FolderContents } };
  "/api/folder/detail": { post: { body: FolderDetailRequest; answer: FolderDetail } };
  "/api/folder/policy": { get: { query: { repo: string; source?: string; prefix?: string }; answer: FolderPolicy } };
  "/api/folder/summary": { get: { query: { repo: string; prefix?: string; source?: string | null }; answer: FolderSummary } };
  "/api/folder/versions": { get: { query: { repo: string; prefix?: string; source?: string | null }; answer: FolderVersions } };
  "/api/help/changes": { get: { query: { of?: "installed" | "update" }; answer: ReleaseNotes } };
  "/api/help/changes/seen": { post: { answer: Ok } };
  "/api/help/check-updates": { post: { answer: UpdateCheck } };
  "/api/help/docs": { get: { answer: Docs } };
  "/api/help/docs/file": { get: { query: { path: string } } };
  "/api/help/feedback": { post: { body: FeedbackRequest; answer: Ok } };
  "/api/help/info": { get: { answer: HelpInfo } };
  "/api/help/install-update": { post: { answer: Ok } };
  "/api/help/skip-update": { post: { body: app__api__help__SkipRequest; answer: UpdateCheck } };
  "/api/help/usage-preview": { get: { answer: UsagePreview } };
  "/api/helper/file": { post: object };
  "/api/helper/hello": { post: object };
  "/api/helper/join": { post: object };
  "/api/helper/leave": { post: object };
  "/api/helper/offer": { post: object };
  "/api/helper/record": { post: object };
  "/api/helper/record/file": { get: object };
  "/api/helpers": { get: { answer: Helpers } };
  "/api/helpers/code": { post: { answer: HelperCode } };
  "/api/helpers/edit": { post: { body: { id: string; name?: string; host?: string }; answer: { computers: OtherComputer[] } } };
  "/api/helpers/join": { post: { body: { address: string; code: string }; answer: HelperHere } };
  "/api/helpers/leave": { post: { answer: HelperHere } };
  "/api/helpers/remove": { post: { body: { id: string; lists?: boolean }; answer: { computers: OtherComputer[] } } };
  "/api/index/backups": { get: { answer: IndexBackups } };
  "/api/index/backups/copy": { post: { answer: Started } };
  "/api/index/backups/look": { get: { query: { dir: string }; answer: CopyOfAll } };
  "/api/index/backups/take-over": { post: { body: { dir: string; secret?: string }; answer: CopyTakenOver } };
  "/api/index/build": { post: { query: { repo: string; source?: string | null; full?: boolean }; answer: IndexStart } };
  "/api/index/build-all": { post: { answer: IndexAllStart } };
  "/api/index/freshness": { get: { answer: Freshness } };
  "/api/index/log": { get: { query: { repo: string; after?: number; limit?: number }; answer: IndexLog } };
  "/api/index/notices": { get: { answer: IndexNotices } };
  "/api/index/notices/{notice_id}/dismiss": { post: { answer: Ok } };
  "/api/index/pause": { get: { answer: Pause }; post: { body: app__api__appconfig__PauseRequest; answer: Pause } };
  "/api/index/pending": { get: { answer: QueuedIndexes } };
  "/api/index/pending/run": { post: { query: { repo: string }; answer: IndexStart } };
  "/api/index/resume": { post: { answer: Pause } };
  "/api/index/runs": { get: { query: { limit?: number }; answer: IndexRuns } };
  "/api/index/status": { get: { query: { repo: string }; answer: IndexStatus } };
  "/api/index/stop": { post: { query: { repo: string }; answer: IndexStop } };
  "/api/jobs/list": { get: { answer: JobList } };
  "/api/jobs/start": { post: { body: JobStartRequest; answer: JobStatus } };
  "/api/jobs/status": { get: { query: { job_id: string; after?: number }; answer: JobStatus } };
  "/api/jobs/stop": { post: { body: JobStopRequest; answer: JobStop } };
  "/api/licence": { get: { answer: Licence }; post: { body: TextBody; answer: Licence }; delete: { query: { id?: string }; answer: Licence } };
  "/api/licence/activate": { post: { body: KeyBody; answer: Licence } };
  "/api/licence/patreon/claim": { post: { body: SessionBody; answer: PatreonClaim } };
  "/api/licence/patreon/start": { post: { answer: PatreonSignIn } };
  "/api/licence/renew": { post: { answer: Licence } };
  "/api/logs/app": { get: { query: { limit?: number; file?: string; level?: string }; answer: AppLog } };
  "/api/newsnap/check": { get: { query: { repo: string; path: string }; answer: NewSnapshotCheck } };
  "/api/newsnap/measure": { post: { query: { repo?: string }; body: MeasureBody; answer: FolderMeasure } };
  "/api/newsnap/places": { get: { query: { repo?: string }; answer: BackupPlaces } };
  "/api/newsnap/source": { get: { query: { repo: string; source: string }; answer: SourceFacts } };
  "/api/notify/profile": { post: { body: ProfileRequest; answer: Ok } };
  "/api/notify/profile/delete": { post: { body: ProfileName; answer: Ok } };
  "/api/notify/profile/test": { post: { body: ProfileName; answer: Ok } };
  "/api/notify/profiles": { get: { query: { repo: string }; answer: NotificationProfiles } };
  "/api/notify/webhook/test": { post: { answer: Ok } };
  "/api/onboarding/answer": { post: { body: AnswerRequest; answer: Ok } };
  "/api/onboarding/begin": { post: { answer: SetupBegun } };
  "/api/onboarding/close": { post: { answer: Ok } };
  "/api/onboarding/dismiss": { post: { answer: Ok } };
  "/api/onboarding/finish": { post: { answer: Ok } };
  "/api/onboarding/restart": { post: { answer: Ok } };
  "/api/onboarding/resume": { post: { answer: Ok } };
  "/api/onboarding/setup-code": { post: { body: CodeRequest; answer: Ok } };
  "/api/onboarding/skip": { post: { body: app__api__onboarding__SkipRequest; answer: Ok } };
  "/api/onboarding/start-indexing": { post: { body: StartRequest; answer: FirstIndexStart } };
  "/api/onboarding/state": { get: { answer: Setup } };
  "/api/path/disk": { get: { query: { source: string; path: string }; answer: PathOnDisk } };
  "/api/policies/backup": { post: { body: BackupBody; answer: NewPolicyBackup } };
  "/api/policies/backup-file": { get: { query: { repo: string; name?: string }; answer: PolicyBackupFile } };
  "/api/policies/backups": { get: { query: { repo: string }; answer: PolicyBackups } };
  "/api/policies/detail": { get: { query: { repo: string; target?: string }; answer: PolicyDetail } };
  "/api/policies/diff": { post: { body: DiffBody; answer: PolicyDiff } };
  "/api/policies/exclusion-targets": { post: { body: TargetsBody; answer: ExclusionTargets } };
  "/api/policies/exclusion-variants": { post: { body: VariantsBody; answer: RuleVariants } };
  "/api/policies/ignore-files": { get: { query: { repo: string; target?: string }; answer: IgnoreFiles } };
  "/api/policies/meta": { get: { query: { repo: string }; answer: PolicyFields } };
  "/api/policies/multi-plan": { post: { body: MultiBody; answer: MultiPolicyPlan } };
  "/api/policies/overview": { get: { query: { repo: string }; answer: PoliciesOverview } };
  "/api/policies/path-status": { get: { query: { repo: string; source?: string; path?: string; is_folder?: boolean }; answer: PathRules } };
  "/api/policies/preview": { post: { body: PreviewBody; answer: RulePreview } };
  "/api/policies/price": { post: { body: PriceBody; answer: RulePrices } };
  "/api/policies/retention-effect": { post: { body: RetentionEffectRequest; answer: RetentionEffectAnswer } };
  "/api/policies/resolve": { post: { body: ResolveBody; answer: PolicyDraft } };
  "/api/policies/restore": { post: { body: RestoreBody; answer: PolicyRestore } };
  "/api/policies/restore-cmd": { get: { query: { repo: string; name?: string; mode?: string }; answer: PolicyRestoreCommand } };
  "/api/policies/save": { post: { body: SaveBody; answer: PolicySave } };
  "/api/policies/stored-prices": { get: { query: { repo: string; target?: string }; answer: StoredRulePrices } };
  "/api/prune/outliers": { get: { query: { repo: string; limit?: number }; answer: PruneOutliers } };
  "/api/prune/plan": { post: { body: PlanRequest; answer: PrunePlan } };
  "/api/prune/price": { post: { body: PriceRequest; answer: PrunePrice } };
  "/api/repos": { get: { answer: AppState } };
  "/api/repository/limits": { post: { body: LimitsRequest; answer: LimitsSaved } };
  "/api/recovery": { get: { answer: RecoveryState } };
  "/api/recovery/check": { post: { body: { key: string }; answer: RecoveryChecked } };
  "/api/recovery/confirm": { post: { body: { id: string; ending: string; has_file?: boolean; leaked?: boolean }; answer: RecoveryConfirmed } };
  "/api/recovery/file": { post: { body: { key: string }; answer: RecoveryFile } };
  "/api/recovery/new": { post: { body: RecoveryNewRequest; answer: RecoveryNew } };
  "/api/recovery/off": { post: { body: { password?: string; repo?: string }; answer: RecoveryOff } };
  "/api/recovery/renew": { post: { body: RecoveryRenewRequest; answer: RecoveryRenewed } };
  "/api/recovery/renew/end": { post: { answer: RecoveryAnswer } };
  "/api/recovery/repository": { post: { body: { repo: string; to?: "none" | "main"; allow?: boolean }; answer: RecoveryAnswer } };
  "/api/recovery/skip": { post: { answer: RecoveryAnswer } };
  "/api/recovery/use": { post: { body: { key?: string; file?: string; repo?: string; folder?: string }; answer: RecoveryFound } };
  "/api/repository/password": { post: { body: app__api__stats__PasswordRequest; answer: PasswordChanged } };
  "/api/restore/check": { post: { body: RestorePlanBody; answer: RestoreCheckStart } };
  "/api/restore/check/{id}": { get: { answer: RestoreCheck } };
  "/api/restore/check/{id}/stop": { post: { answer: Ok } };
  "/api/restore/download": { get: { query: { repo: string; source: string; full_path: string; snapshot_id?: string | null; content_id?: string | null; version?: boolean } } };
  "/api/restore/open": { post: { body: OpenBody; answer: Opening } };
  "/api/restore/plan": { post: { body: RestorePlanBody; answer: RestorePlan } };
  "/api/search": { get: { query: { repo: string; q?: string; words?: string; deleted_only?: boolean; largest?: boolean; over_gb?: number; source?: string | null; ext?: string | null; ext_exclude?: string | null; sort?: string; dir?: string; limit?: number; offset?: number; confirm_exists?: boolean; min_gb?: number; max_gb?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null; min_versions?: number; shared_min?: number; dedupe?: boolean; dedupe_by?: string }; answer: SearchPage } };
  "/api/search/all-repos": { get: { query: { q?: string; words?: string; deleted_only?: boolean; largest?: boolean; over_gb?: number; ext?: string | null; ext_exclude?: string | null; sort?: string; dir?: string; limit?: number; offset?: number; min_gb?: number; max_gb?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null; min_versions?: number; shared_min?: number; dedupe?: boolean; dedupe_by?: string }; answer: AllReposSearchPage } };
  "/api/search/breakdown": { get: { query: { repo: string; source?: string | null; full_path?: string | null }; answer: StorageBreakdown } };
  "/api/search/detail": { get: { query: { repo: string; source?: string | null; full_path?: string | null; others_cap?: number }; answer: FileDetail } };
  "/api/search/export": { get: { query: { repo: string; q?: string; words?: string; deleted_only?: boolean; largest?: boolean; over_gb?: number; source?: string | null; ext?: string | null; ext_exclude?: string | null; sort?: string; dir?: string; min_gb?: number; max_gb?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null; min_versions?: number; shared_min?: number; dedupe?: boolean; dedupe_by?: string; filename?: string } } };
  "/api/search/folder-values": { post: { body: FolderValuesRequest; answer: FolderValues } };
  "/api/search/folder-versions": { post: { body: FolderVersionsRequest; answer: FolderVersionCounts } };
  "/api/search/group-by-folder": { get: { query: { repo: string; depth?: number; q?: string; words?: string; source?: string | null; ext?: string | null; ext_exclude?: string | null; deleted_only?: boolean; over_gb?: number; file_min_gb?: number; file_max_gb?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null; min_versions?: number; shared_min?: number; min_gb?: number; min_files?: number; sort?: string; direction?: string; limit?: number; min_depth?: number; loose?: boolean; mode?: string }; answer: FolderGroups } };
  "/api/search/mixed": { get: { query: { repo: string; depth?: number; folder_min_gb?: number; folder_min_files?: number; min_depth?: number; q?: string; words?: string; deleted_only?: boolean; largest?: boolean; over_gb?: number; source?: string | null; ext?: string | null; ext_exclude?: string | null; sort?: string; dir?: string; limit?: number; offset?: number; min_gb?: number; max_gb?: number; date_from?: string | null; date_to?: string | null; first_from?: string | null; min_versions?: number; shared_min?: number; dedupe?: boolean; dedupe_by?: string; loose?: boolean; mode?: string }; answer: MixedSearchPage } };
  "/api/search/versions": { post: { body: VersionsRequest; answer: FilesSpace }; get: { query: { repo: string; source?: string | null; full_path?: string | null }; answer: FileVersions } };
  "/api/settings": { post: { body: Record<string, unknown>; answer: Settings } };
  "/api/settings/defaults": { get: { answer: Settings } };
  "/api/settings/table": { post: { body: Record<string, unknown>; answer: Ok } };
  "/api/settings/tables": { get: { answer: TableLayouts } };
  "/api/setup/attach": { post: { body: AttachRequest; answer: RepoSaved } };
  "/api/setup/backblaze": { get: { answer: BackblazeSetup }; post: { body: BackblazeAddRequest; answer: BackblazeAdded } };
  "/api/setup/backblaze/folder": { post: { body: BackblazeFolderRequest; answer: BackblazeSetup } };
  "/api/setup/connect": { post: { body: ConnectRequest; answer: RepoSaved } };
  "/api/setup/create": { post: { body: app__api__setup__CreateRequest; answer: RepoSaved } };
  "/api/setup/detect-configs": { get: { query: { folders?: boolean }; answer: FoundConnections } };
  "/api/setup/detect-folders": { get: { answer: ContainerFolders } };
  "/api/setup/kopia": { get: { answer: KopiaPrograms }; post: { body: KopiaPathRequest; answer: KopiaProgram } };
  "/api/setup/probe": { post: { body: ProbeRequest; answer: ConnectionCheck } };
  "/api/setup/providers": { get: { answer: Providers } };
  "/api/setup/repos/{repo}": { patch: { body: RepoEditRequest; answer: RepoSaved }; delete: { query: { confirm?: boolean; delete_config?: boolean }; answer: RepoRemoved } };
  "/api/setup/repos/{repo}/readonly": { post: { body: ReadonlyRequest; answer: RepoSaved } };
  "/api/setup/repos/{repo}/reconnect": { post: { body: ReconnectRequest; answer: ConnectionRestored } };
  "/api/setup/repos/{repo}/remove-preview": { get: { answer: RepoRemovePreview } };
  "/api/setup/repos/{repo}/summary": { get: { answer: RepositoryContents } };
  "/api/setup/repos/{repo}/take-connection": { get: { answer: ConnectionMove }; post: { body: TakeConnectionRequest; answer: ConnectionMoved } };
  "/api/setup/repos/{repo}/unlock": { post: { body: app__api__setup__UnlockRequest; answer: ConnectionRestored } };
  "/api/setup/sample": { get: { answer: SampleData }; post: { answer: SampleData } };
  "/api/shell/autostart": { post: { body: Record<string, unknown> } };
  "/api/shell/open-code": { post: object };
  "/api/shell/prefs": { post: { body: Record<string, unknown> } };
  "/api/shell/reset-code": { post: object };
  "/api/shell/state": { get: object };
  "/api/shell/update-progress": { post: { body: Record<string, unknown> } };
  "/api/simulate": { post: { body: SimRequest; answer: Simulation } };
  "/api/simulate/all": { post: { body: SimRequest; answer: AllSourcesSimulation } };
  "/api/snapshots": { get: { query: { repo: string; source?: string | null; source_index?: number | null }; answer: Snapshots } };
  "/api/snapshots/analyze": { post: { query: { repo: string; source?: string | null; reclaim?: boolean }; answer: AnalysisStart } };
  "/api/snapshots/analyze-all": { post: { query: { repo: string; reclaim?: boolean }; answer: AnalysisStart } };
  "/api/snapshots/analyze-status": { get: { query: { repo: string }; answer: AnalysisStatus } };
  "/api/snapshots/browse": { get: { query: { repo: string; source: string; snapshot_id: string; path?: string }; answer: SnapshotFolder } };
  "/api/snapshots/delete-preview": { get: { query: { repo: string; ids?: string; precise?: boolean; limit?: number }; answer: SnapshotDeletePreview } };
  "/api/snapshots/diff": { get: { query: { repo: string; id1?: string | null; id2?: string | null; run?: boolean; rows?: boolean }; answer: SnapshotDiff } };
  "/api/snapshots/set-reclaim": { post: { body: SetReclaimRequest; answer: SnapshotsReclaim } };
  "/api/sources": { get: { query: { repo: string; force?: boolean }; answer: Sources } };
  "/api/stats": { get: { query: { repo: string; refresh?: boolean; kept?: boolean }; answer: RepositoryStats } };
  "/api/stats/description": { post: { body: app__api__stats__DescriptionRequest; answer: DescriptionSaved } };
  "/api/tasks": { get: { query: { repo?: string; limit?: number }; answer: Tasks } };
  "/api/tasks/cancel": { post: { body: TaskCancel; answer: TaskStop } };
  "/api/tasks/detail": { get: { query: { id: string; after?: number; log?: string }; answer: TaskDetail } };
  "/api/tokens": { get: { answer: ApiTokens }; post: { body: app__api__tokens__CreateRequest; answer: NewApiToken } };
  "/api/tokens/{token_id}": { patch: { body: EditRequest; answer: ApiTokens }; delete: { answer: ApiTokens } };
  "/api/tree": { get: { query: { repo: string; source?: string | null; snapshot_id?: string | null; prefix?: string; mode?: string; dedupe?: boolean; deleted_only?: boolean; over_gb?: boolean; ext?: string | null; ext_exclude?: string | null; flat?: boolean; week?: string | null }; answer: Tree } };
  "/api/tree/holders": { post: { body: HoldersBody; answer: PathHolders } };
  "/api/validate": { get: { query: { repo: string; source?: string | null } } };
  "/api/write-mode": { get: { answer: WriteModes }; post: { body: ModeRequest; answer: WriteModes } };
}
