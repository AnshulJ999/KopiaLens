import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { Note } from "@/ui/parts";
import type { CardProps } from "./cards";

/** What each repository takes of its disk. */
export function Space({ places }: CardProps) {
  const { t } = useTranslation("overview");
  const known = places.filter((p) => p.disk && p.held !== null);
  if (!known.length) return <Note>{t("space.none")}</Note>;
  return (
    <div className="space-y-3">
      {known.map(({ id, name, held, disk }) => {
        if (!disk || held === null) return null;
        const other = Math.max(0, disk.size - disk.free - held);
        const parts = [{ key: "backups", bytes: held, look: "bg-fg/65" }, { key: "other", bytes: other, look: "bg-fg/20" }, { key: "free", bytes: disk.free, look: "bg-bd-soft" }] as const;
        return (
          <div key={id} className="space-y-1">
            <p className="flex justify-between gap-2 text-xs"><span className="truncate font-medium" translate="no">{name}</span><span className="shrink-0 text-muted tabular-nums">{format.size(disk.size)}</span></p>
            <div aria-hidden className="flex h-2 gap-px overflow-hidden rounded-full">{parts.map((p) => <span key={p.key} style={{ width: `${p.bytes / disk.size * 100}%` }} className={p.look} />)}</div>
            <p className="flex flex-wrap gap-x-4 text-(length:--fs-xs) text-muted tabular-nums">
              {parts.map((p) => <span key={p.key} className="flex items-center gap-1.5"><span className={`size-2 rounded-[2px] ${p.look}`} />{t(`space.${p.key}`, { size: format.size(p.bytes) })}</span>)}
            </p>
          </div>
        );
      })}
    </div>
  );
}
