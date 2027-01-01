import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import { effectQuery, type RetentionEffect, type RetentionWrite } from "@/data/retention";
import * as format from "@/format/format";
import { useSettled } from "@/look/settled";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { List, ListRow } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";

const SHOWN = 8;
type Rows = RetentionEffect["rows"];

export const deletedIn = (rows: Rows): number => rows.reduce((sum, r) => sum + r.delete, 0);

/** The snapshots that go, the newest first. */
export function GoneList({ repo, effect, className }: { repo: string; effect: RetentionEffect; className?: string }) {
  const { t } = useTranslation("policy");
  const sourceName = useSourceName(repo);
  const { rows, snapshots, is_whole: isWhole } = effect;
  const several = rows.filter((r) => r.delete > 0).length > 1;
  return (
    <>
      <List className={cn("max-h-64", className)} data-testid="gone-snapshots">
        {(snapshots ?? []).map((s) => (
          <ListRow key={s.id}>
            <span className="w-40 shrink-0 tabular-nums">{format.moment(s.start_time)}</span>
            <span translate="no" className="min-w-0 flex-1 truncate text-muted" title={sourceName(s.source)}>{several ? sourceName(s.source) : s.description}</span>
            <span className="w-18 shrink-0 text-right text-muted tabular-nums">{s.frees === null ? "" : format.size(s.frees)}</span>
          </ListRow>
        ))}
      </List>
      {!isWhole && <Note>{t("effect.notAll", { count: snapshots?.length ?? 0 })}</Note>}
    </>
  );
}

function Which({ repo, writes, onClose }: { repo: string; writes: readonly RetentionWrite[]; onClose: () => void }) {
  const { t } = useTranslation("policy");
  const { data, error } = useQuery(effectQuery(repo, writes, true));
  return (
    <Panel id="gone" size="medium" title={t("effect.which")} onClose={onClose}>
      <div className="space-y-2 p-4">
        {error ? <p role="alert" className="text-xs text-danger">{error.message}</p> : data ? <GoneList repo={repo} effect={data} className="max-h-[60vh]" /> : <Note aria-live="polite">{t("effect.working")}</Note>}
        <Note>{t("effect.ownFigures")}</Note>
      </div>
    </Panel>
  );
}

/** What changes of retentions do to the snapshots there are: how many go in each folder, and what that frees. */
export function Effect({ repo, writes }: { repo: string; writes: readonly RetentionWrite[] }) {
  const { t } = useTranslation(["policy", "remove"]);
  const sourceName = useSourceName(repo);
  const settled = JSON.parse(useSettled(JSON.stringify(writes), 350)) as RetentionWrite[];
  const { data, error, isPlaceholderData } = useQuery({ ...effectQuery(repo, settled), enabled: settled.length > 0 });
  if (!writes.length) return null;
  if (error) return <p role="alert" className="text-xs text-danger">{error.message}</p>;
  if (!data) return <Note aria-live="polite">{t("policy:effect.working")}</Note>;
  const changed = data.rows.filter((r) => r.kept_after !== r.kept_before || r.delete > 0).toSorted((a, b) => b.delete - a.delete);
  const count = deletedIn(data.rows);
  return (
    <div data-testid="retention-effect" className={cn("space-y-1.5 text-xs", isPlaceholderData && "opacity-60")}>
      <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <b className={cn("font-medium", count > 0 && "text-danger")}>{count ? t("policy:effect.goes", { snapshots: t("remove:snapshots", { count }), folders: t("policy:effect.folders", { count: changed.filter((r) => r.delete > 0).length }) }) : t("policy:effect.none")}</b>
        {count > 0 && <span className="text-muted">{t("policy:effect.frees", { size: format.size(data.combined_reclaim) })}</span>}
        {count > 0 && <button type="button" className="tap text-muted underline underline-offset-2 hover:text-fg" onClick={() => showPanel((close) => <Which repo={repo} writes={settled} onClose={close} />)}>{t("policy:effect.show")}</button>}
      </p>
      {changed.length > 0 && (
        <ul className="space-y-0.5">
          {changed.slice(0, SHOWN).map((r) => <li key={r.source} className="flex items-center gap-2"><span translate="no" className="min-w-0 flex-1 truncate">{sourceName(r.source)}</span><span className="tabular-nums">{t("policy:impact.line", { before: r.kept_before, after: r.kept_after, all: t("remove:snapshots", { count: r.total }) })}</span></li>)}
          {changed.length > SHOWN && <li className="text-muted">{t("policy:effect.more", { count: changed.length - SHOWN })}</li>}
        </ul>
      )}
    </div>
  );
}
