import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { hostQuery } from "@/data/host";
import { type Mount, mountsQuery, openMount, unmount, unmountAll } from "@/data/mounts";
import { folderOf } from "@/data/owners";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notifyFailure } from "@/ui/notice";
import { List, ListRow, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";

/** The mounted snapshots, with a way to open and to end each. */
export function MountList() {
  const { t } = useTranslation("mounts");
  const { data: mounts = [], refetch } = useQuery(mountsQuery);
  const { data: canOpen = false } = useQuery({ ...hostQuery, select: (h) => h.can_open });
  const label = useRepoLabel();
  const nameOf = ({ source, snapshot_id: id }: Mount) => (source ? folderOf(source) : t("snapshot", { id: id.slice(0, 8) }));
  const endAll = async () => {
    const yes = await ask({
      title: t("all.ask", { count: mounts.length }), confirm: t("all.confirm", { count: mounts.length }),
      facts: mounts.map((m) => [m.shown || m.mountpoint, [nameOf(m), m.snap_time && format.moment(m.snap_time)].filter(Boolean).join(" · ")] as const),
    });
    if (yes) await unmountAll().catch(notifyFailure);
  };
  return (
    <div className="rounded border border-bd bg-surface p-3" data-testid="mount-list">
      <Section title={t("title")} count={mounts.length}
        actions={<><Button look="quiet" className="h-6" onClick={() => void refetch()}>{t("refresh")}</Button>{mounts.length > 1 && <Button look="danger" className="h-6" onClick={() => void endAll()}>{t("all.button")}</Button>}</>}>
        {!mounts.length && <Note>{t("none")}</Note>}
        {mounts.length > 0 && (
          <List>
            {mounts.map((m) => (
              <ListRow key={m.pid} className="phone:flex-wrap">
                <span translate="no" className="min-w-12 max-w-96 shrink-0 font-mono font-medium break-all phone:shrink">{m.shown || m.mountpoint}</span>
                <span className="min-w-0 flex-1 break-all" translate="no"><span className="font-mono">{nameOf(m)}</span>{m.path && m.path !== folderOf(m.source ?? "") && <span className="text-muted"> · {m.path}</span>}</span>
                {m.snap_time && <Note className="shrink-0">{t("from", { when: format.moment(m.snap_time) })}</Note>}
                <Note className="shrink-0">{label(m.repo)}</Note>
                {canOpen && <Button look="quiet" className="h-5.5" onClick={() => void openMount(m.pid).catch(notifyFailure)}>{t("open")}</Button>}
                <Button look="danger-line" className="h-5.5" onClick={() => void unmount(m.pid).catch(notifyFailure)}>{t("unmount")}</Button>
              </ListRow>
            ))}
          </List>
        )}
      </Section>
    </div>
  );
}
