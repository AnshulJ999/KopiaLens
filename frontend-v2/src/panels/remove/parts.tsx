import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { ListRow, Pill } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";

export type Fact = readonly [name: string, value: string];

interface PathProps {
  repo: string;
  path: string;
  source?: string | undefined;
  /** All the backups that have it, where that is known. */
  sources?: readonly string[] | undefined;
  size?: string | undefined;
  /** Why it goes too although it wasn't picked. */
  mark?: string | undefined;
  deleted?: boolean;
}

/** Which retention rules keep a snapshot. A long list is cut, with all of it in the tooltip. */
export function KeptFor({ rules }: { rules: readonly string[] }) {
  const { t } = useTranslation("remove");
  const text = t("keptFor", { rules: rules.join(", ") });
  return <span title={text} className="kl-pill kl-warn min-w-0"><span className="block truncate">{text}</span></span>;
}

/** A file in the list of what a delete takes: its path, which backups have it, and its size. */
export function PathRow({ repo, path, source, sources = [], size, mark, deleted }: PathProps) {
  const { t } = useTranslation("remove");
  const name = useSourceName(repo);
  return (
    <ListRow className="phone:flex-wrap">
      <span translate="no" className="min-w-0 flex-1 font-mono break-all phone:basis-full">{path}</span>
      {mark && <Pill tone="warn">{mark}</Pill>}
      {deleted && <Pill tip={t("deletedTip")}>{t("deleted")}</Pill>}
      {source !== undefined && <Note className="shrink-0" ><span title={(sources.length ? sources : [source]).map(name).join("\n")} translate="no">{name(source)}{sources.length > 1 && ` +${sources.length - 1}`}</span></Note>}
      {size !== undefined && <span className="w-18 shrink-0 text-right text-muted tabular-nums">{size}</span>}
    </ListRow>
  );
}

/** A row with a name, a count of files and a size. */
export const CountRow = ({ name, tip, files, physical, mono = true }: { name: string; tip?: string; files: number; physical: number; mono?: boolean }) => {
  const { t } = useTranslation("files");
  return (
    <ListRow title={tip}>
      <span translate="no" className={cn("min-w-0 flex-1 break-all", mono && "font-mono")}>{name}</span>
      <Note className="shrink-0">{t("count", { count: files, shown: format.count(files) })}</Note><span className="w-18 shrink-0 text-right text-muted tabular-nums">{format.size(physical)}</span>
    </ListRow>
  );
};
