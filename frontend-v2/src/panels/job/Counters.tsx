import { useTranslation } from "react-i18next";
import type { JobStatus } from "@/data/jobs";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";

const ORDER: Record<string, number> = { error: 0, warning: 1, notice: 2 };

/** Every counter kopia reports: errors and warnings first, zeros greyed. */
export function Counters({ of: counters, className }: { of: JobStatus["counters"]; className?: string }) {
  const { t } = useTranslation("jobs");
  const rows = Object.entries(counters ?? {}).flatMap(([name, c]) => (c ? [{
    name, zero: !c.value, level: c.value ? c.level ?? "" : "", shown: c.units === "bytes" ? format.size(c.value ?? 0) : format.count(c.value ?? 0),
  }] : [])).toSorted((a, b) => (ORDER[a.level] ?? 3) - (ORDER[b.level] ?? 3) || Number(a.zero) - Number(b.zero) || a.name.localeCompare(b.name));
  if (!rows.length) return null;
  return (
    <div className={cn("overflow-hidden", className)}>
      <table className="w-full text-xs" data-testid="job-counters">
        <thead><tr className="text-left text-muted"><th className="px-4 py-1.5 font-medium">{t("counter")}</th><th className="px-4 py-1.5 text-right font-medium">{t("value")}</th></tr></thead>
        <tbody>
          {rows.map(({ name, zero, level, shown }) => (
            <tr key={name} className={cn("border-t border-bd-soft", zero && "text-faint", level === "error" && "font-medium text-danger", level === "warning" && "font-medium text-warn")}>
              <td className="px-4 py-1">{name}</td><td className="px-4 py-1 text-right tabular-nums">{shown}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
