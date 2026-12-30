import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import type { DriveFacts } from "../facts/drives";
import type { CardProps } from "./cards";
import { showUnsaved } from "@/panels/excluded/Unsaved";
import { NoDrives, openDrive } from "./Drives";

const KINDS = ["missing", "fresh", "changed"] as const;

function Kind({ kind, drives, home }: { kind: (typeof KINDS)[number]; drives: readonly DriveFacts[]; home: string }) {
  const { t } = useTranslation(["overview", "files"]);
  const some = drives.filter((d) => d[kind][0] > 0);
  const files = some.reduce((sum, d) => sum + d[kind][0], 0);
  const bytes = some.reduce((sum, d) => sum + d[kind][1], 0);
  return (
    <li data-testid={`risk-${kind}`} className="flex flex-wrap items-baseline gap-x-3 border-b border-bd-soft py-1.5 text-xs last:border-b-0">
      <span className="min-w-0 flex-1">
        <span className={cn("block text-sm font-medium", kind === "missing" && files > 0 && "text-danger")}>{t(`overview:risk.${kind}`)}</span>
        <span className="block text-muted">{t(`overview:risk.${kind}About`)}</span>
      </span>
      <span className="flex max-w-40 flex-wrap gap-x-1.5 empty:hidden phone:order-last phone:max-w-none phone:basis-full" translate="no">
        {some.map((d) => (
          <button key={d.id} type="button" onClick={() => openDrive(home, d)} className="text-muted underline-offset-2 hover:text-fg hover:underline touch:min-h-11 touch:min-w-11 touch:text-left"
            title={[d.name, d.computer, t("files:count", { count: d[kind][0], shown: format.count(d[kind][0]) }), format.size(d[kind][1])].filter(Boolean).join(" · ")}>{d.name}</button>
        ))}
      </span>
      <span className="shrink-0 text-right tabular-nums @md:w-24">
        {files ? <button type="button" data-testid={`risk-list-${kind}`} title={t("overview:risk.list")} onClick={() => showUnsaved(home, kind)} className="tap underline underline-offset-2 hover:text-link">{t("files:count", { count: files, shown: format.count(files) })}</button> : t("files:count", { count: 0, shown: "0" })}
      </span>
      <b className="w-16 shrink-0 text-right font-medium tabular-nums">{files ? format.size(bytes) : "–"}</b>
    </li>
  );
}

/** Files whose newest state no repository has. */
export function Risk({ drives: of, home }: CardProps) {
  if (!of.drives.length || home === null) return <NoDrives of={of} home={home} />;
  return <ul>{KINDS.map((kind) => <Kind key={kind} kind={kind} drives={of.drives} home={home} />)}</ul>;
}
