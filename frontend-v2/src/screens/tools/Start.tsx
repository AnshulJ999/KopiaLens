import { CheckCircle, ClockCounterClockwise, FileDashed, FolderPlus, type Icon, Lifebuoy, Scales, Scissors, ShieldCheck, Stack } from "@phosphor-icons/react";
import { useQueries } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { useKopiaRepo } from "@/data/app";
import { allDrives, drivesStateQuery, type ListedDrive } from "@/data/drives";
import { useRepoLabel } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useNow } from "@/look/now";
import { showUnsaved } from "@/panels/excluded/Unsaved";
import { showVerify } from "@/panels/verify/Verify";
import { openEarlier } from "@/screens/excluded/days";
import { openNewBackup } from "@/screens/newbackup/open";
import { type Drives, missingOf, useDrives } from "@/screens/overview/facts/drives";
import { usePlaces, ms } from "@/screens/overview/facts/places";
import { oldVersionsQuery } from "@/screens/search/data";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { Note } from "@/ui/parts";
import { ProMark } from "@/ui/pro";
import { useKeptLayout } from "@/ui/table/layouts";
import { LAST_CHECK } from "./CheckRestore";
import { besideQuery, driveName, expectedOf, isBusy, isWhole, type LastCheck, lastCheckOf, lostSumsQuery, openTool, percentOf, recoveriesQuery, withList } from "./data";

/** The id Backblaze has among the repositories. */
const BACKBLAZE = "bz";
const CARD = "kl-card flex min-w-0 flex-col rounded-lg border border-bd bg-surface";

function Name({ icon: Sign, big, children, mark }: { icon: Icon; big?: boolean; children: ReactNode; mark?: ReactNode }) {
  return (
    <div className="flex items-center gap-2">
      <Sign size={big ? 20 : 18} className="shrink-0 text-muted" /><h2 className={cn("min-w-0 flex-1 font-semibold", big ? "text-[0.9375rem]" : "text-sm")}>{children}</h2>{mark}
    </div>
  );
}

/** A tool with one figure of the user's own. */
function Small({ id, icon, name, figure, below, button, off, onClick }: { id: string; icon: Icon; name: string; figure: string; below?: string | undefined; button: string; off?: string | undefined; onClick: () => void }) {
  return (
    <section data-testid={`tool-${id}`} className={cn(CARD, "px-3.5 py-3")}>
      <Name icon={icon}>{name}</Name>
      <p className="mt-2.5 truncate text-lg font-semibold tabular-nums">{figure}</p>
      <p className="min-h-4 truncate text-xs text-muted" title={below}>{below}</p>
      <div className="mt-auto pt-3"><Button disabled={off !== undefined} title={off} onClick={onClick}>{button}</Button></div>
    </section>
  );
}

const PARTS = [["kopia", "bg-ok-solid"], ["backblaze", "bg-backblaze"], ["nowhere", "bg-faint"]] as const;

/** What would come back of every drive, and the plans that are under way. */
function RecoveryCard({ repo, hasKopia }: { repo: string; hasKopia: boolean }) {
  const { t } = useTranslation(["tools", "overview", "excluded"]);
  const { data: state } = useTabQuery(drivesStateQuery);
  const { data: sums } = useTabQuery({ ...lostSumsQuery, enabled: !!state?.set_up });
  const { data: plans = [] } = useTabQuery(recoveriesQuery);
  const drives = state ? withList(allDrives(state)).flatMap((d) => { const of = sums?.drives[d.id]; return of ? [{ d, of }] : []; }) : [];
  // The drive with the most in its backups is the one that would be missed most
  const [first] = drives.toSorted((a, b) => b.of.kopia[1] + b.of.backblaze[1] - a.of.kopia[1] - a.of.backblaze[1]);
  const open = plans.filter((p) => p.finished === null);
  const hasBackblaze = drives.some(({ of }) => of.has_backblaze);
  const isUnset = state && !state.set_up;
  return (
    <section data-testid="tool-recovery" className={cn(CARD, "px-4.5 py-4")}>
      <Name big icon={Lifebuoy} mark={hasKopia && <ProMark feature="recover" repo={repo} />}>{t("tools:recovery.name")}</Name>
      <div className="@container mt-3 flex-1">
        <div className="grid h-full gap-x-6 gap-y-4 @lg:grid-cols-[13rem_minmax(0,1fr)]">
          <div className="flex flex-col">
            {first && <><p className="text-2xl font-semibold tabular-nums">{format.size(first.of.nowhere[1])}</p><p className="text-xs text-muted">{t("tools:recovery.goneIf", { drive: driveName(first.d.path) })}</p></>}
            <p className="mt-2.5 text-xs leading-relaxed text-muted">{t(hasKopia ? "tools:recovery.about" : "tools:recovery.aboutAlone")}</p>
            {open.map((p) => (
              <button key={p.id} type="button" data-testid="recovery-open" className="mt-2 text-left text-xs font-medium touch:mt-0 touch:min-h-11 underline underline-offset-2 hover:text-link" onClick={() => openTool(repo, "recovery", { plan: p.id })}>
                {t(p.is_trial ? "tools:recovery.openTrial" : "tools:recovery.openPlan", { drive: driveName(p.top) })}{isBusy(p) && ` · ${percentOf(p)}%`}
              </button>
            ))}
            <div className="mt-auto pt-3.5">
              {isUnset ? <Button look="primary" onClick={() => openTab(repo, "excluded", { page: "setup" })}>{t("overview:driveList.setUp")}</Button>
                : <Button look="primary" data-testid="open-recovery" disabled={!first} onClick={() => first && openTool(repo, "recovery", { drive: first.d.id })}>{t("tools:recovery.open")}</Button>}
            </div>
          </div>
          <div className="min-w-0">
            {isUnset && <Note>{t("tools:recovery.unset")}</Note>}
            {!isUnset && !drives.length && <Note className="kl-late" aria-live="polite">{t(state && !state.available ? "overview:driveList.unavailable" : "overview:driveList.reading")}</Note>}
            <ul className="flex flex-col">
              {drives.map(({ d, of }) => {
                const on = state?.computers.find((c) => c.drives.some((x) => x.id === d.id))?.name;
                return (
                  <li key={d.id}>
                    <button type="button" data-testid={`recover-${driveName(d.path)}`} title={t("tools:recovery.openDrive", { drive: driveName(d.path) })} onClick={() => openTool(repo, "recovery", { drive: d.id })}
                      className="flex w-full items-center gap-2.5 rounded-sm px-1 py-[3px] touch:min-h-11 text-left text-xs hover:bg-hover">
                      <span className="w-9 shrink-0 truncate font-medium" translate="no" title={on}>{driveName(d.path)}</span>
                      <span aria-hidden className="flex h-2 min-w-0 flex-1 gap-px overflow-hidden rounded-full bg-bd-soft/60">
                        {PARTS.map(([part, look]) => of[part][1] > 0 && <span key={part} className={look} style={{ width: `${of[part][1] / of.all[1] * 100}%` }} />)}
                      </span>
                      <span className="w-18 shrink-0 text-right text-muted tabular-nums">{of.nowhere[0] ? format.size(of.nowhere[1]) : "–"}</span>
                    </button>
                  </li>
                );
              })}
            </ul>
            {drives.length > 0 && (
              <p className="mt-1.5 flex flex-wrap gap-x-3.5 px-1 text-(length:--fs-xs) text-muted">
                {PARTS.filter(([part]) => (part === "backblaze" ? hasBackblaze : part !== "kopia" || hasKopia)).map(([part, look]) => <span key={part} className="flex items-center gap-1.5"><span className={cn("size-2 rounded-[2px]", look)} />{t(part === "backblaze" && !hasKopia ? "tools:recovery.key.fromBackblaze" : `tools:recovery.key.${part}`)}</span>)}
              </p>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}

/** What should be in the last backups and isn't, by drive. */
function MissingCard({ repo, drives }: { repo: string; drives: Drives }) {
  const { t } = useTranslation(["tools", "files", "overview"]);
  const [files, bytes] = missingOf(drives);
  const some = drives.drives.filter((d) => d.missing[0] > 0).toSorted((a, b) => b.missing[1] - a.missing[1]);
  return (
    <section data-testid="tool-missing" className={cn(CARD, "px-4.5 py-4")}>
      <Name big icon={FileDashed}>{t("tools:missing.name")}</Name>
      {drives.drives.length > 0 ? (
        <>
          <p className="mt-3 text-2xl font-semibold tabular-nums">{files ? format.size(bytes) : t("tools:missing.none")}</p>
          <p className="text-xs text-muted">{t(files ? "tools:missing.about" : "tools:missing.fine", { files: t("files:count", { count: files, shown: format.count(files) }) })}</p>
          <ul className="mt-2.5 text-xs">
            {some.slice(0, 4).map((d) => <li key={d.id} className="flex border-b border-bd-soft py-1.5"><span className="flex-1" translate="no">{d.name}{d.computer !== null && ` · ${d.computer}`}</span><span className="tabular-nums">{format.size(d.missing[1])}</span></li>)}
          </ul>
        </>
      ) : <Note className="kl-late mt-3">{t(drives.is === "unset" ? "overview:driveList.unset" : drives.is === "unavailable" ? "overview:driveList.unavailable" : "overview:driveList.reading")}</Note>}
      <div className="mt-auto pt-3.5"><Button data-testid="open-missing" disabled={!files} onClick={() => showUnsaved(repo, "missing")}>{t("tools:missing.open")}</Button></div>
    </section>
  );
}

/** What Backblaze hasn't got of each drive, for its own view of the tools. */
function CompareCard({ repo, drives, isUnset }: { repo: string; drives: readonly ListedDrive[]; isUnset: boolean }) {
  const { t } = useTranslation(["tools", "files", "overview"]);
  const asked = useQueries({ queries: drives.map((d) => besideQuery(repo, d.path)) });
  // A total of some of the drives would look like the whole
  const isReady = asked.length > 0 && asked.every((q) => !q.isPending);
  const known = drives.flatMap((d, i) => { const sums = asked[i]?.data?.sums.not_there; return sums ? [{ d, files: sums[0], bytes: sums[1] }] : []; });
  const [files, bytes] = known.reduce(([n, size], k) => [n + k.files, size + k.bytes], [0, 0]);
  const some = known.filter((k) => k.files > 0).toSorted((a, b) => b.bytes - a.bytes);
  return (
    <section data-testid="tool-backblaze" className={cn(CARD, "px-4.5 py-4")}>
      <Name big icon={Scales}>{t("tools:backblaze.name")}</Name>
      {isReady && known.length ? (
        <>
          <p className="mt-3 text-2xl font-semibold tabular-nums">{files ? format.size(bytes) : t("tools:backblaze.allThere")}</p>
          <p className="text-xs text-muted">{t(files ? "tools:backblaze.notThere" : "tools:backblaze.allThereNote", { files: t("files:count", { count: files, shown: format.count(files) }) })}</p>
          <ul className="mt-2.5 text-xs">{some.slice(0, 4).map(({ d, bytes: size }) => <li key={d.id} className="flex border-b border-bd-soft py-1.5"><span className="flex-1" translate="no">{driveName(d.path)}</span><span className="tabular-nums">{format.size(size)}</span></li>)}</ul>
        </>
      ) : <Note className="kl-late mt-3">{t(isUnset ? "tools:needsDrives" : "overview:driveList.reading")}</Note>}
      <div className="mt-auto pt-3.5"><Button data-testid="open-compare" disabled={isUnset} title={isUnset ? t("tools:needsDrives") : undefined} onClick={() => openTool(repo, "backblaze")}>{t("tools:open")}</Button></div>
    </section>
  );
}

const MINUTE = 60_000;

/** The tools that are about drives and restored files, which everybody can use. */
function useDriveTools(repo: string): { tools: ReactNode; listed: readonly ListedDrive[]; isUnset: boolean } {
  const { t } = useTranslation(["tools", "files"]);
  const now = useNow(MINUTE);
  const { data: state } = useTabQuery(drivesStateQuery);
  const [ownCheck] = useKeptLayout<LastCheck>(LAST_CHECK);
  const { data: plans = [] } = useTabQuery(recoveriesQuery);
  // A recovery checks what it restored as well
  const ofPlans = plans.flatMap((p) => (p.checked && isWhole(p.checked.result) ? [lastCheckOf(p.checked.at, p.checked.result, expectedOf(p), p.outdated[0])] : []));
  const [lastCheck] = [...(ownCheck ? [ownCheck] : []), ...ofPlans].toSorted((a, b) => b.at - a.at);
  const listed = state ? withList(state.drives) : [];
  const since = listed.reduce<number | null>((first, { list }) => (list?.first && (first === null || list.first < first) ? list.first : first), null);
  const isUnset = !!state && !state.set_up;
  const unset = isUnset ? t("tools:needsDrives") : undefined;
  const tools = (
    <>
      <Small id="history" icon={ClockCounterClockwise} name={t("tools:history.name")} button={t("tools:open")} off={unset} onClick={() => { const [d] = listed; if (d) void openEarlier(repo, d.path, ""); }}
        figure={state ? t("tools:history.drives", { count: listed.length }) : "…"} below={since ? t("tools:history.since", { when: format.day(since) }) : undefined} />
      <Small id="check" icon={CheckCircle} name={t("tools:check.name")} button={t("tools:check.open")} off={unset} onClick={() => openTool(repo, "check")}
        figure={lastCheck ? format.ago(lastCheck.at, now) : t("tools:notUsed")} below={lastCheck ? t(lastCheck.wrong ? "tools:check.wasWrong" : "tools:check.wasFine", { count: lastCheck.wrong || lastCheck.same, shown: format.count(lastCheck.wrong || lastCheck.same) }) : t("tools:check.about")} />
    </>
  );
  return { tools, listed, isUnset };
}

function Frame({ about, children }: { about: string; children: ReactNode }) {
  const { t } = useTranslation("tools");
  return (
    <div className="h-full overflow-auto" data-testid="tools">
      <div className="@container mx-auto max-w-[110rem] space-y-3 pb-4">
        <div className="flex min-h-(--ctl-h) items-center gap-2"><h1 className="text-sm font-semibold">{t("title")}</h1><p className="min-w-0 flex-1 truncate text-xs text-muted">{about}</p><Help docs="tools">{t("help")}</Help></div>
        {children}
      </div>
    </div>
  );
}

/** The tools in Backblaze's view: those that don't need a kopia repository. */
function BackblazeStart({ repo }: { repo: string }) {
  const { t } = useTranslation("tools");
  const hasKopia = useKopiaRepo(repo) !== null;
  const { tools, listed, isUnset } = useDriveTools(repo);
  return (
    <Frame about={t("aboutBackblaze")}>
      <div className="grid gap-3 @4xl:grid-cols-[1.45fr_1fr]"><RecoveryCard repo={repo} hasKopia={hasKopia} /><CompareCard repo={repo} drives={listed} isUnset={isUnset} /></div>
      <div className="grid gap-3 @lg:grid-cols-2 @4xl:grid-cols-4">{tools}</div>
    </Frame>
  );
}

/** All tools, each with a figure of the user's own and a way in. Nothing here is the only way to anything. */
export const Start = ({ repo }: { repo: string }) => (repo === BACKBLAZE ? <BackblazeStart repo={repo} /> : <KopiaStart repo={repo} />);

function KopiaStart({ repo }: { repo: string }) {
  const { t } = useTranslation(["tools", "files"]);
  const now = useNow(MINUTE);
  const label = useRepoLabel()(repo);
  const place = usePlaces(now)?.find((p) => p.id === repo);
  const drives = useDrives();
  const { tools } = useDriveTools(repo);
  const { data: old } = useTabQuery(oldVersionsQuery(repo));
  const snapshots = place?.sources?.reduce((sum, s) => sum + s.snaps, 0);
  const verified = ms(place?.check?.at);
  const theirs = drives.drives.reduce((sum, d) => sum + d.backblaze[1], 0);
  const waiting = "…";
  const frees = old?.rows.reduce((sum, r) => sum + r.frees, 0) ?? 0;
  return (
    <Frame about={t("tools:about")}>
      <div className="grid gap-3 @4xl:grid-cols-[1.45fr_1fr]"><RecoveryCard repo={repo} hasKopia /><MissingCard repo={repo} drives={drives} /></div>
      <div className="grid gap-3 @lg:grid-cols-2 @4xl:grid-cols-4">
          {tools}
          <Small id="versions" icon={Stack} name={t("tools:versions.name")} button={t("tools:open")} onClick={() => openTab(repo, "search", { view: "old" })}
            figure={old ? format.size(frees) : waiting} below={old && t("tools:versions.frees", { count: old.rows.length })} />
          <Small id="retention" icon={Scissors} name={t("tools:retention.name")} button={t("tools:retention.open")} onClick={() => openTab(repo, "snapshots", { view: "simulate" })}
            figure={snapshots === undefined ? waiting : t("tools:retention.snapshots", { count: snapshots, shown: format.count(snapshots) })} below={t("tools:inRepo", { repo: label })} />
          <Small id="verify" icon={ShieldCheck} name={t("tools:verify.name")} button={t("tools:verify.open")} onClick={() => showVerify(repo)}
            figure={place?.check === undefined ? waiting : verified === null ? t("tools:verify.never") : format.ago(verified / 1000, now)}
            below={place?.check === undefined ? undefined : t(place.check?.is_good === false ? "tools:verify.bad" : verified === null ? "tools:verify.about" : "tools:verify.last", { repo: label })} />
          {drives.hasBackblaze && <Small id="backblaze" icon={Scales} name={t("tools:backblaze.name")} button={t("tools:open")} onClick={() => openTool(repo, "backblaze")} figure={format.size(theirs)} below={t("tools:backblaze.only")} />}
          {place && !place.demo && <Small id="new-backup" icon={FolderPlus} name={t("tools:newBackup.name")} button={t("tools:newBackup.open")} onClick={() => openNewBackup(repo)}
            figure={place.sources ? t("tools:newBackup.folders", { count: place.sources.length }) : waiting} below={t("tools:newBackup.in", { repo: label })} />}
      </div>
    </Frame>
  );
}
