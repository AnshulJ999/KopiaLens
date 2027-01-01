import { ArrowUp } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { IconButton } from "./Button";
import { cn } from "./cn";
import { FitParts } from "./fit/FitParts";
import { type Fit, useFit } from "./fit/useFit";
import { DropMenu } from "./menu/DropMenu";

export interface Crumb {
  id: string;
  label: string;
}

const BETWEEN = 14;
const SHORT = 5; // letters, such as a drive: never cut
const CRUMB = "max-w-full shrink-0 truncate rounded-sm hover:underline touch:py-2.5";

/** Which steps show: the first, and as many of the last ones as there is room for. */
function visible({ room, widths }: Fit, crumbs: readonly Crumb[]): number {
  const width = (at: number) => (widths[`crumb:${at}`] ?? 0) + BETWEEN;
  const left = room - (widths.up ?? 0) - 6;
  const all = crumbs.reduce((sum, _, i) => sum + width(i), 0);
  if (!room || all <= left) return crumbs.length - 1;
  let used = width(0) + (widths.middle ?? 0) + BETWEEN;
  let last = 0;
  for (let i = crumbs.length - 1; i > 0; i--) {
    used += width(i);
    if (used > left && last > 0) break;
    last++;
  }
  return last;
}

/** The way from the top to where the user is. A long one hides its middle behind "…", and never takes a second row. */
export function Breadcrumbs({ crumbs, onOpen }: { crumbs: readonly Crumb[]; onOpen: (id: string) => void }) {
  const { t } = useTranslation("common");
  const [fit, row] = useFit();
  const [first, ...rest] = crumbs;
  const last = visible(fit, crumbs);
  const hidden = rest.slice(0, rest.length - last);
  const shown = rest.slice(rest.length - last);
  const above = crumbs.at(-2);
  const crumb = ({ id, label }: Crumb, className?: string) => {
    const isHere = id === crumbs.at(-1)?.id;
    return <button key={id} type="button" aria-current={isHere ? "page" : undefined} title={label} onClick={() => onOpen(id)} className={cn(CRUMB, isHere ? "font-medium" : "text-muted", className)}>{label}</button>;
  };
  const between = <span aria-hidden className="shrink-0 text-faint">›</span>;
  const up = <IconButton icon={ArrowUp} look="normal" label={t("up")} disabled={!above} data-testid="up" onClick={() => above && onOpen(above.id)} />;
  return (
    <nav ref={row} aria-label={t("path")} translate="no" data-testid="crumbs" className="relative flex min-w-0 items-center gap-1.5 overflow-hidden text-sm">
      {up}
      {/* The top gives way only when it and the open folder alone don't fit. */}
      {first && crumb(first, !shown.length ? "min-w-0 shrink" : first.label.length > SHORT ? "min-w-12 shrink" : "")}
      {hidden.length > 0 && <>{between}<DropMenu entries={hidden.map(({ id, label }) => ({ id, label, run: () => onOpen(id) }))} button={<button type="button" aria-label={t("hiddenFolders")} className="shrink-0 rounded-sm px-1 text-muted hover:bg-hover">…</button>} /></>}
      {shown.map((c, i) => <span key={c.id} className={cn("flex items-center gap-1.5", i === shown.length - 1 ? "min-w-0" : "shrink-0")}>{between}{crumb(c, i === shown.length - 1 ? "shrink" : "")}</span>)}
      <FitParts>
        <span data-fit="up">{up}</span>
        {crumbs.map((c, i) => <span key={c.id} data-fit={`crumb:${i}`} className={i === crumbs.length - 1 ? "font-medium" : ""}>{c.label}</span>)}
        <span data-fit="middle" className="px-1">…</span>
      </FitParts>
    </nav>
  );
}
