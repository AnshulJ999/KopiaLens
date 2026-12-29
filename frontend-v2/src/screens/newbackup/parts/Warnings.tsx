import { Trans, useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { keptStatsQuery as statsQuery } from "@/data/stats";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { Callout } from "@/ui/parts";
import { placesQuery } from "../facts";
import { driveOf } from "../plan";
import type { Plan } from "../usePlan";

const NO_DRIVES: readonly { path: string }[] = [];

/** The backups go to the drive they are made of. `canChoose`: another place can still be picked. */
export function SameDrive({ drive, canChoose }: { drive: string; canChoose?: boolean }) {
  const { t } = useTranslation("newbackup");
  const bold = { b: <b className="font-semibold" /> };
  return (
    <Callout data-testid="same-drive">
      {/^[A-Z]:$/.test(drive) ? <Trans t={t} i18nKey="warn.sameDrive" values={{ drive }} components={bold} /> : <Trans t={t} i18nKey="warn.sameDisk" components={bold} />}
      {canChoose && ` ${t("warn.another")}`}
    </Callout>
  );
}

/** How much room there is where a repository lies; null where nobody can say. */
export const useRoom = (repo: string): number | null => useTabQuery({ ...statsQuery(repo), select: (s) => s.parsed?.available ?? null }).data ?? null;

/** What could make this backup worth little: it goes to the drive it comes from, or there may be too little room. */
export function Warnings({ plan, canChoose }: { plan: Plan; canChoose?: boolean }) {
  const { t } = useTranslation("newbackup");
  const { repo, folders, figures: { left } } = plan;
  const { data: to = "" } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.storage?.config?.path ?? "" });
  const { data: drives = NO_DRIVES } = useTabQuery({ ...placesQuery(repo), select: (p) => p.drives });
  const free = useRoom(repo);
  const drive = to && driveOf(to, drives);
  // What is backed up here already only adds what changed since, however big it is.
  const isTight = folders.some((f) => !f.snapshots) && left !== null && free !== null && left > free;
  return (
    <>
      {drive && folders.some((f) => driveOf(f.path, drives) === drive) && <SameDrive drive={drive} canChoose={!!canChoose} />}
      {isTight && <Callout data-testid="too-tight">{t("warn.tight", { need: format.size(left), free: format.size(free) })}</Callout>}
    </>
  );
}
