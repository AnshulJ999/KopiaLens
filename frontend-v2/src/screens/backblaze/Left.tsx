import { useTranslation } from "react-i18next";
import type { BackblazeLeft } from "@/api/shapes";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { List, ListRow } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import { leftQuery } from "./queries";

/** The start of a day, as a time. */
const dayOf = (day: string): string => format.day(new Date(`${day}T12:00:00`).getTime() / 1000);

/** The folders files left the backup from on a day. */
function Folders({ repo, day, onClose }: { repo: string; day: string; onClose: () => void }) {
  const { t } = useTranslation(["backblaze", "files", "overview"]);
  const { data, error } = useTabQuery(leftQuery(repo, day));
  return (
    <Panel id="bz-left" size="large" title={t("backblaze:left.title", { day: dayOf(day) })} onClose={onClose}
      subtitle={data && t("backblaze:left.where", { files: t("files:count", { count: data.files, shown: format.count(data.files) }), count: data.count })}>
      <div className="space-y-2 p-4">
        {error ? <Note role="alert" className="text-danger">{t("backblaze:left.failed", { reason: error.message })}</Note> : !data && <Note className="kl-late">{t("overview:looking")}</Note>}
        {data && data.count > data.folders.length && <Note>{t("backblaze:left.first")}</Note>}
        {data && <List whole>{data.folders.map(({ folder, files }) => <ListRow key={folder}><span translate="no" className="min-w-0 flex-1 break-all">{folder}</span><span className="shrink-0 text-muted tabular-nums">{t("files:count", { count: files, shown: format.count(files) })}</span></ListRow>)}</List>}
      </div>
    </Panel>
  );
}

/** A day on which very many files left the backup: quiet where they only moved, and with a way to see them where they didn't. */
export function Left({ repo, of: { day, files, is_moved: isMoved, is_about: isAbout } }: { repo: string; of: BackblazeLeft }) {
  const { t } = useTranslation("backblaze");
  const values = { n: format.count(files), day: dayOf(day) };
  return (
    <div data-testid="bz-left" className={cn("flex shrink-0 flex-wrap items-center gap-3 rounded border px-3 py-2.5 text-sm", isMoved ? "border-bd bg-surface" : "border-warn-bd bg-warn-bg")}>
      <p className="min-w-60 flex-1"><b className="font-medium">{t(isMoved ? "left.moved" : isAbout ? "left.about" : "left.gone", values)}</b> {t(isMoved ? "left.movedNote" : "left.goneNote")}</p>
      {!isMoved && <Button data-testid="bz-show-left" onClick={() => showPanel((close) => <Folders repo={repo} day={day} onClose={close} />)}>{t("left.show")}</Button>}
    </div>
  );
}
