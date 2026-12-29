import { CaretDown, CaretUp, Warning } from "@phosphor-icons/react";
import { type CSSProperties, type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { Note, Segments } from "@/ui/parts";
import { useKeptLayout } from "@/ui/table/layouts";
import { Whole } from "@/ui/Whole";
import { type BackedUpFolder, type FolderAt, type FolderSort, foldersOf, sortedBy } from "../facts/folders";
import type { BackupPlace } from "../facts/places";
import type { CardProps } from "./cards";

/** Rows that show before the rest is asked for. */
const FIRST = 8;
/** With more repositories than this, a column for each has no room. */
const COLUMNS = 6;

type Which = "all" | "late" | "only";

/** When one repository last got the folder. It leads to the snapshots there. */
function At({ place, at, name, now, inColumns }: { place: BackupPlace; at: FolderAt | undefined; name: string; now: number; inColumns: boolean }) {
  const { t } = useTranslation("overview");
  if (!at) return inColumns ? <span aria-hidden className="hidden text-faint @2xl:block">–</span> : null;
  const { row, last, isLate } = at;
  const missed = isLate && row.missed_at ? t("folderList.missed", { when: format.moment(row.missed_at) }) : null;
  return (
    <button type="button" onClick={() => openTab(place.id, "snapshots", { source: row.source })} data-testid={`folder-at-${place.id}`}
      title={[last !== null && t("folderList.at", { repo: place.name, when: format.moment(last / 1000) }), missed].filter(Boolean).join(". ")}
      className={cn("tap inline-flex items-center gap-1 rounded text-left whitespace-nowrap hover:underline", isLate && "font-medium text-warn")}>
      {isLate && <Warning size={12} className="shrink-0" />}
      <span className={cn("text-muted", inColumns && "@2xl:hidden")} translate="no">{name}</span>{last === null ? t("folderList.never") : format.ago(last / 1000, now)}
    </button>
  );
}

function Row({ of, places, labels, now, inColumns }: { of: BackedUpFolder; places: readonly BackupPlace[]; labels: readonly string[]; now: number; inColumns: boolean }) {
  const { t } = useTranslation("overview");
  const next = of.next === null ? null : format.ago(of.next / 1000, now);
  return (
    <li data-testid="folder-row" className={cn("flex flex-wrap items-center gap-x-3 gap-y-0.5 border-b border-bd-soft py-1.5 text-xs last:border-b-0", inColumns && "@2xl:grid @2xl:grid-cols-(--columns)")}>
      <span className={cn("min-w-0 basis-full text-sm", inColumns && "@2xl:text-xs")}>
        <span translate="no" className="font-medium"><Whole>{of.folder}</Whole></span>{of.owner && <span className="text-muted" translate="no"> ({of.owner})</span>}
      </span>
      <span className={cn("tabular-nums", inColumns && "@2xl:text-right")}>{of.size !== null && format.size(of.size)}</span>
      {places.map((p, i) => <At key={p.id} place={p} at={of.at.get(p.id)} name={labels[i] ?? ""} now={now} inColumns={inColumns} />)}
      <span className={cn("text-muted", inColumns && "@2xl:text-right")}>{next !== null && <><span className={cn(inColumns && "@2xl:hidden")}>{t("folderList.nextIs")} </span>{next}</>}</span>
    </li>
  );
}

/** A column's title. A click sorts by it, the next one the other way round, and the third puts the list back as it comes. */
function Title({ by, sort, onSort, end, first, children, ...rest }: { by: string; sort: FolderSort | null; onSort: (sort: FolderSort | null) => void; end?: boolean; /** Which way it sorts at first. */ first: "up" | "down"; title?: string; translate?: "no"; children: ReactNode }) {
  const isOn = sort?.by === by;
  const Arrow = sort?.descending ? CaretDown : CaretUp;
  const next = () => (!isOn ? { by, descending: first === "down" } : sort.descending === (first === "down") ? { by, descending: !sort.descending } : null);
  return (
    <button type="button" {...rest} data-testid={`folders-by-${by}`} aria-pressed={isOn} onClick={() => onSort(next())} className={cn("flex min-w-0 items-center gap-0.5 hover:text-fg", end && "justify-end", isOn && "font-medium text-fg")}>
      <span className="truncate">{children}</span>{isOn && <Arrow size={9} weight="fill" className="shrink-0" />}
    </button>
  );
}

/** Every folder of every repository in one list: when it was last backed up, where, and when it is next. */
export function Folders({ places, known, now }: CardProps) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const [which, setWhich] = useState<Which>("all");
  const [showsAll, setShowsAll] = useState(false);
  const [kept, keep] = useKeptLayout<{ version: 1; sort: FolderSort }>("overview-folders");
  const sort = kept?.sort ?? null;
  const onSort = (next: FolderSort | null) => keep(() => next && { version: 1, sort: next });
  const holders = places.filter((p) => p.sources?.length);
  const all = foldersOf(holders, now, known);
  const of = { all, late: all.filter((f) => f.isLate), only: all.filter((f) => f.isOnly) };
  const kinds = (["all", "late", "only"] as const).filter((id) => id === "all" || of[id].length > 0);
  const shown = sortedBy(of[kinds.includes(which) ? which : "all"], sort);
  if (!all.length) return <Note className={cn("py-1", places.some((p) => p.isLoading) && "kl-late")}>{t(places.some((p) => p.isLoading) ? "folderList.reading" : "folderList.none")}</Note>;
  const inColumns = holders.length <= COLUMNS;
  const labels = holders.map((p) => label(p.id));
  return (
    <div className="@container space-y-1.5">
      {kinds.length > 1 && <Segments label={t("folderList.which")} value={kinds.includes(which) ? which : "all"} onChoose={setWhich} data-testid="folders-which" choices={kinds.map((id) => ({ id, label: t(`folderList.${id}`, { count: of[id].length }), tip: id === "only" ? t("folderList.onlyTip") : undefined }))} />}
      <div style={{ "--columns": `minmax(0, 1fr) 5.5rem repeat(${holders.length}, 6.75rem) 6rem` } as CSSProperties}>
        {inColumns && (
          <div className="kl-cols hidden gap-x-3 border-b border-bd pb-1 text-(length:--fs-xs) text-muted @2xl:grid @2xl:grid-cols-(--columns)">
            <Title by="folder" first="up" sort={sort} onSort={onSort}>{t("folderList.folder")}</Title>
            <Title by="size" first="down" sort={sort} onSort={onSort} end title={t("folderList.sizeTip")}>{t("folderList.size")}</Title>
            {holders.map((p, i) => <Title key={p.id} by={p.id} first="down" sort={sort} onSort={onSort} title={p.name} translate="no">{labels[i]}</Title>)}
            <Title by="next" first="up" sort={sort} onSort={onSort} end>{t("folderList.next")}</Title>
          </div>
        )}
        <ul className={cn(showsAll && "max-h-[60vh] overflow-auto")}>
          {(showsAll ? shown : shown.slice(0, FIRST)).map((f) => <Row key={f.source} of={f} places={holders} labels={labels} now={now} inColumns={inColumns} />)}
        </ul>
      </div>
      {shown.length > FIRST && <button type="button" data-testid="folders-more" onClick={() => setShowsAll(!showsAll)} className="tap text-xs text-muted underline underline-offset-2 hover:text-fg">{showsAll ? t("folderList.fewer") : t("folderList.showAll", { count: shown.length })}</button>}
    </div>
  );
}
