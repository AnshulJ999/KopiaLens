import { ArrowClockwise, CaretRight, CheckCircle, Info, Warning, X } from "@phosphor-icons/react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMaintenanceNow } from "@/actions/maintenanceNow";
import { limitsInWords } from "@/actions/speedLimits";
import { api } from "@/api/client";
import { appQuery } from "@/data/app";
import { checkName, checksOf, useDismissed } from "@/data/dismissed";
import { jobsQuery } from "@/data/jobs";
import { useWhyOff } from "@/data/permissions";
import { useRefresh } from "@/data/refresh";
import { readStatsAgain, type RepositoryStats, statsQuery } from "@/data/stats";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { showCommand } from "@/panels/command/CommandPanel";
import { startJob } from "@/panels/job/job";
import { showMaintenance } from "@/panels/maintenance/Maintenance";
import { showChangePassword } from "@/panels/repository/ChangePassword";
import { showSpeedLimits } from "@/panels/repository/SpeedLimits";
import { showVerify } from "@/panels/verify/Verify";
import { useNow } from "@/look/now";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { notify, notifyFailure } from "@/ui/notice";
import { Facts, Note } from "@/ui/parts";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { WorthPruning } from "./WorthPruning";

type Parsed = RepositoryStats["parsed"];
type Check = RepositoryStats["health"][number];

const BOX = "rounded border border-bd bg-surface p-3";
const SMALL = "h-6";
const when = (time: string | number) => format.time(time, true).shown;

const LOOK = { warn: [Warning, "border-warn-bd bg-warn-bg text-warn"], ok: [CheckCircle, "border-ok-bd bg-ok-bg text-ok"], info: [Info, "border-bd-soft bg-surface2 text-muted"] } as const;

/** What is wrong with the repository. A dismissed check comes back once it is about something new. */
function Health({ repo, stats }: { repo: string; stats: RepositoryStats }) {
  const { t } = useTranslation(["repository", "overview", "common"]);
  const { isLoading, isDismissed, names, dismiss, bringBack } = useDismissed();
  const [showsGone, setShowsGone] = useState(false);
  const lastFull = stats.parsed.maintenance?.last_full ?? null;
  const nameOf = (check: Check) => checkName(repo, check, lastFull);
  const gone = isLoading ? [] : stats.health.filter((c) => isDismissed(nameOf(c)));
  const open = stats.health.filter((c) => !gone.includes(c));
  const warnings = open.filter((c) => c.status === "warn").length;
  // One that was put right meanwhile is news when it happens again.
  const over = checksOf(repo, names).filter((name) => !gone.some((c) => nameOf(c) === name)).join("\n");
  useEffect(() => { if (!isLoading && over) bringBack(over.split("\n")); }, [isLoading, over, bringBack]);
  const line = (check: Check, isGone: boolean) => {
    const { id, status, title, detail, fix_command: fix } = check;
    const [Icon, look] = LOOK[isGone ? "info" : status];
    return (
      <li key={id} data-testid={`check-${id}`} className={cn("flex items-start gap-2 rounded border p-2 text-xs", look)}>
        <Icon size={15} className="mt-px shrink-0" />
        <div className="min-w-0 flex-1 break-words"><p className={cn("font-medium", !isGone && "text-fg")}>{title}</p><p className="text-muted">{detail}</p></div>
        {fix && !isGone && <Button className={SMALL} title={t("repository:health.fixTip", { command: fix })} onClick={() => copyText(fix)}>{t("repository:health.fix")}</Button>}
        {isGone ? <Button look="quiet" className={SMALL} onClick={() => bringBack([nameOf(check)])}>{t("overview:dismissed.back")}</Button>
          : <IconButton icon={X} size={14} label={t("common:dismiss")} className="-my-1" onClick={() => dismiss([nameOf(check)])} />}
      </li>
    );
  };
  return (
    <section className={BOX} data-testid="repository-health">
      <h2 className="mb-2 flex items-baseline gap-2 text-sm font-medium">{t("repository:health.title")}{warnings > 0 && <span className="text-(length:--fs-xs) font-normal text-muted">{t("repository:health.warnings", { count: warnings })}</span>}
        {gone.length > 0 && <button type="button" aria-expanded={showsGone} data-testid="show-dismissed" onClick={() => setShowsGone(!showsGone)} className="tap text-(length:--fs-xs) font-normal text-muted underline underline-offset-2 hover:text-fg">{t("overview:dismissed.count", { count: gone.length })}</button>}</h2>
      {!open.length && <p className={cn("flex items-center gap-1 text-xs", gone.length ? "text-muted" : "text-ok")}><CheckCircle size={14} />{t(gone.length ? "overview:dismissed.title" : "repository:health.fine")}</p>}
      <ul className="space-y-1.5 not-first:mt-1.5 empty:hidden">{open.map((c) => line(c, false))}{showsGone && gone.map((c) => line(c, true))}</ul>
    </section>
  );
}

const Box = ({ id, title, children }: { id: string; title: string; children: ReactNode }) => (
  <section className={BOX} data-field={id}><h2 className="mb-1 text-(length:--fs-xs) text-muted">{title}</h2><div className="space-y-0.5 text-xs break-words">{children}</div></section>
);
const Main = ({ children, tip }: { children: ReactNode; tip?: string | undefined }) => <p title={tip} className="text-sm font-medium">{children}</p>;

function Storage({ parsed: { storage_type: type, storage_path: path, capacity, available, unique_id: id } }: { parsed: Parsed }) {
  const { t } = useTranslation("repository");
  return (
    <Box id="storage" title={t("storage.title")}>
      <Main>{type || t("unknown")}</Main>
      {path && <p translate="no" className="text-muted">{path}</p>}
      {!!capacity && <p>{t("storage.free", { free: format.size(available ?? 0), all: format.size(capacity) })}</p>}
      {id && <p className="text-(length:--fs-xs) text-muted">{t("storage.id", { id })}</p>}
    </Box>
  );
}

function Content({ parsed: { content, growth_7d: growth } }: { parsed: Parsed }) {
  const { t } = useTranslation("repository");
  if (!content) return <Box id="content" title={t("content.title")}><Main>{t("unknown")}</Main></Box>;
  const { count, total_bytes: logical, packed_bytes: packed, compression_pct: saved } = content;
  return (
    <Box id="content" title={t("content.title")}>
      <Main>{t("content.count", { count, shown: format.count(count) })}</Main>
      <p className="text-muted">{t("content.logical", { size: format.size(logical) })}</p>
      <p>{saved === null ? t("content.packed", { size: format.size(packed) }) : t("content.packedSaved", { size: format.size(packed), percent: saved })}</p>
      {growth === undefined ? <p className="text-(length:--fs-xs) text-muted">{t("content.changeUnknown")}</p>
        : <p className={cn("text-(length:--fs-xs)", growth > 0 ? "text-muted" : "text-ok")}>{t("content.change", { size: `${growth >= 0 ? "+" : ""}${format.size(growth)}` })}</p>}
    </Box>
  );
}

function MaintenanceBox({ repo, parsed: { maintenance: m } }: { repo: string; parsed: Parsed }) {
  const { t } = useTranslation("repository");
  const now = useMaintenanceNow(repo);
  const clock = useNow(60_000);
  // A new repository has the year 1 there.
  const next = (time: string | null | undefined, isOn: boolean) => {
    const at = isOn && time ? format.toDate(time).getTime() : 0;
    return at <= 0 || !time ? null : at > clock ? when(time) : t("maintenance.due");
  };
  const [quick, full] = [next(m?.next_quick, m?.quick_enabled !== false), next(m?.next_full, m?.full_enabled !== false)];
  return (
    <Box id="maintenance" title={t("maintenance.title")}>
      {now && <p data-testid="maintenance-now" className="font-medium text-warn">{now}</p>}
      <p className="flex items-center gap-1">{m?.owner_match === false && <span title={t("maintenance.notUs")} className="text-warn"><Warning size={14} /></span>}{t("maintenance.owner", { owner: m?.owner || "?" })}</p>
      {m?.last_quick && <p>{t("maintenance.lastQuick", { when: when(m.last_quick) })}</p>}
      {m?.last_full && <p className={cn(m.last_full_success === false && "text-warn")}>{t(m.last_full_success === false ? "maintenance.lastFullFailed" : "maintenance.lastFull", { when: when(m.last_full) })}</p>}
      {m?.last_run && !m.last_quick && !m.last_full && <p>{t("maintenance.lastRun", { when: when(m.last_run) })}</p>}
      {quick && <p className="text-(length:--fs-xs) text-muted">{t("maintenance.nextQuick", { when: quick })}</p>}
      {(full ?? m?.full_enabled === false) && <p className="text-(length:--fs-xs) text-muted">{full ? t("maintenance.nextFull", { when: full }) : t("maintenance.fullOff")}</p>}
      <Button className={cn(SMALL, "mt-1.5")} data-testid="open-maintenance" onClick={() => showMaintenance(repo)}>{t("maintenance.run")}</Button>
    </Box>
  );
}

function IndexBox({ parsed, auditSize }: { parsed: Parsed; auditSize: number }) {
  const { t } = useTranslation("repository");
  return (
    <Box id="index" title={t("index.title")}>
      {/* The health list has only what is wrong with the index, so a healthy one is read from its own list. */}
      {parsed.duckdb_health.map(({ id, title, detail, tip, paths, versions }) => (
        <div key={id}><Main tip={tip}>{title.replace(/^Index(?: database)?:? /, "")}</Main><p className="text-(length:--fs-xs) text-muted">{paths === undefined ? detail : t("index.holds", { paths: format.count(paths), versions: format.count(versions ?? 0) })}</p></div>
      ))}
      <p className="text-(length:--fs-xs) text-muted">{t("index.audit", { size: format.size(auditSize) })}</p>
    </Box>
  );
}

async function editDescription(repo: string, now: string, t: (key: "describe.title" | "describe.label" | "describe.hint" | "describe.save" | "describe.saved") => string): Promise<string | null> {
  const answer = await ask({ title: t("describe.title"), input: { label: t("describe.label"), value: now, placeholder: t("describe.hint") }, confirm: t("describe.save") });
  if (!answer) return null;
  const { description } = await api.post("/api/stats/description", { repo, description: answer.value });
  notify(t("describe.saved"));
  return description;
}

function Details({ repo, demo, details: d }: { repo: string; demo: boolean; details: NonNullable<Parsed["details"]> }) {
  const { t } = useTranslation(["repository", "sources"]);
  const client = useQueryClient();
  const off = useWhyOff(repo, "non_destructive");
  const noPassword = useWhyOff(repo, "full");
  const { limits } = d;
  const edit = async () => {
    try {
      const description = await editDescription(repo, d.description, (key) => t(`repository:${key}`));
      if (description !== null) client.setQueryData(statsQuery(repo).queryKey, (s) => s && { ...s, parsed: { ...s.parsed, details: { ...d, description } } });
    } catch (error) {
      notifyFailure(error);
    }
  };
  const none = "—";
  return (
    <section className={BOX} data-testid="repo-details">
      <div className="mb-2 flex flex-wrap items-center gap-2">
        <h2 className="flex-1 text-sm font-medium phone:basis-full">{t("repository:details.title")}</h2>
        <Button className={SMALL} onClick={() => void showCommand(repo, "repository")}>{t("sources:command.open")}</Button>
        {!demo && <Button className={SMALL} data-testid="open-verify" onClick={() => showVerify(repo)}>{t("repository:details.verify")}</Button>}
        {!demo && limits && <Button className={SMALL} data-testid="open-password" disabled={noPassword !== null} title={noPassword ?? undefined} onClick={() => showChangePassword(repo)}>{t("repository:password.open")}</Button>}
      </div>
      <Facts rows={[
        [t("repository:details.description"), <span key="description" className="flex items-center gap-2"><span className="min-w-0">{d.description || none}</span>{!demo && <Button look="quiet" className="-my-1 h-5.5" disabled={off !== null} title={off ?? undefined} onClick={() => void edit()}>{t("repository:details.edit")}</Button>}</span>],
        [t("repository:details.file"), <span key="file" translate="no" className="font-mono">{d.config_file || none}</span>],
        [t("repository:details.as"), d.read_only ? t("repository:details.readOnly", { who: d.connected_as }) : d.connected_as || none],
        [t("repository:details.scripts"), t(d.scripts ? "repository:details.scriptsOn" : "repository:details.scriptsOff")],
        ...(limits && !demo ? [[t("repository:limits.title"), <span key="limits" className="flex items-center gap-2"><span className="min-w-0">{limitsInWords(limits)}</span><Button look="quiet" className="-my-1 h-5.5" data-testid="open-limits" disabled={off !== null} title={off ?? undefined} onClick={() => showSpeedLimits(repo, limits, d.shared_with ?? null)}>{t("repository:details.edit")}</Button></span>] as const] : []),
        [t("repository:details.encryption"), d.encryption || none], [t("repository:details.hash"), d.hash || none], [t("repository:details.splitter"), d.splitter || none],
        [t("repository:details.ecc"), d.ecc || t("repository:off")],
        [t("repository:details.format"), t("repository:details.formatIndex", { version: d.format_version ?? "?", index: d.index_version ?? "?" })],
        [t("repository:details.pack"), format.size(d.max_pack_size ?? 0)], [t("repository:details.epochs"), t(d.epochs ? "repository:on" : "repository:off")],
      ]} />
    </section>
  );
}

const text = (value: unknown): string => (typeof value === "string" ? value : JSON.stringify(value, null, 2));
const RAW = "max-h-72 overflow-auto rounded bg-surface2 p-2 font-mono text-(length:--fs-xs) whitespace-pre-wrap";

function Raw({ repo, stats }: { repo: string; stats: RepositoryStats }) {
  const { t } = useTranslation("repository");
  const { data: running = false } = useTabQuery({ ...jobsQuery, select: (all) => all.some((j) => j.kind === "blob_stats" && j.repo === repo && j.state === "running") });
  const run = async () => {
    if (await ask({ title: t("blobs.ask"), note: t("blobs.note"), confirm: t("blobs.run") })) await startJob("blob_stats", repo, {}, t("blobs.job"));
  };
  return (
    <details className={cn(BOX, "group")} data-testid="repository-raw">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 text-sm font-medium"><CaretRight size={12} className="shrink-0 text-muted transition-transform group-open:rotate-90" />{t("raw.title")}</summary>
      <div className="mt-3 grid gap-3 @min-[60rem]:grid-cols-2">
        {([["status", stats.repository_status], ["content", stats.content_stats], ["maintenance", stats.maintenance], ["cache", stats.cache_info]] as const).map(([id, value]) => (
          <div key={id} className="min-w-0 rounded border border-bd-soft p-2"><h3 className="mb-1 text-xs text-muted">{t(`raw.${id}`)}</h3><pre translate="no" className={RAW}>{text(value)}</pre></div>
        ))}
        <div className="min-w-0 rounded border border-bd-soft p-2">
          <div className="mb-1 flex flex-wrap items-center gap-2"><h3 className="text-xs text-muted">{t("raw.blobs")}</h3><Button className="h-6" disabled={running} onClick={() => void run()}>{t(running ? "blobs.running" : "blobs.open")}</Button><Note>{t("blobs.slow")}</Note></div>
          {stats.blob_stats && <pre translate="no" className={RAW}>{stats.blob_stats}</pre>}
        </div>
      </div>
    </details>
  );
}

/** Said only when the nightly check of the retention rules failed or found a difference. */
function useRetentionIssue({ status, checked, mismatches, failed, at, detail }: Parsed["retention_check"]): string {
  const { t } = useTranslation("repository");
  const said = status === "failed" ? t("retention.failed", { failed, count: checked }) : status === "mismatch" ? t("retention.mismatch", { mismatches, count: checked }) : "";
  return said && [said, at, ...detail.slice(0, 3)].filter(Boolean).join(" · ");
}

function Loaded({ repo, stats }: { repo: string; stats: RepositoryStats }) {
  const { data: demo = false } = useTabQuery({ ...appQuery, select: (s) => !!s.repos.find((r) => r.id === repo)?.demo });
  const { parsed } = stats;
  const issue = useRetentionIssue(parsed.retention_check);
  return (
    <>
      {issue && <p data-testid="retention-issue" className="text-xs text-warn">{issue}</p>}
      <Health repo={repo} stats={stats} />
      <div className="grid gap-3 @min-[44rem]:grid-cols-2 @min-[72rem]:grid-cols-4">
        <Storage parsed={parsed} /><Content parsed={parsed} /><MaintenanceBox repo={repo} parsed={parsed} /><IndexBox parsed={parsed} auditSize={stats.audit_size} />
      </div>
      {parsed.details && <Details repo={repo} demo={demo} details={parsed.details} />}
      <WorthPruning repo={repo} />
      <Raw repo={repo} stats={stats} />
    </>
  );
}

/** Facts about the open repository: its health, storage, maintenance and settings. */
export function Repository({ repo }: { repo: string }) {
  const { t } = useTranslation(["repository", "shell"]);
  const client = useQueryClient();
  const query = statsQuery(repo);
  const { data, error, refetch } = useTabQuery(query);
  const again = useMutation({ mutationFn: () => readStatsAgain(repo), onSuccess: (fresh) => client.setQueryData(query.queryKey, fresh), onError: notifyFailure });
  useRefresh(async () => client.setQueryData(query.queryKey, await readStatsAgain(repo)));
  if (!data) return error ? <ViewError title={t("repository:failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;
  const updated = t("repository:updated", { when: when(data.computed_at) });
  const items: ToolItem[] = [
    { id: "title", node: <h1 className="shrink-0 text-sm font-medium">{t("shell:tabs.repository")}</h1> },
    { id: "help", node: <Help docs="repository">{t("repository:help")}</Help> },
    { id: "refresh", button: t("repository:refresh"), icon: ArrowClockwise, tip: t("repository:refreshTip"), busy: again.isPending, testId: "repository-refresh", run: () => again.mutate() },
    { id: "updated", info: updated, text: updated, leaves: 1 },
  ];
  return (
    <section className="@container flex h-full flex-col gap-3 overflow-auto">
      <Toolbar items={items} label={t("shell:tabs.repository")} />
      <Loaded repo={repo} stats={data} />
    </section>
  );
}
