import { CaretDoubleLeft, CaretDoubleRight, CaretDown, CaretLeft, CaretRight } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { Button, IconButton } from "@/ui/Button";
import { DropMenu } from "@/ui/menu/DropMenu";

interface Props {
  page: number;
  pages: number;
  onPage: (page: number) => void;
  size: string;
  sizes: readonly { id: string; label: string }[];
  onSize: (size: string) => void;
}

const SMALL = "h-6 px-1.5 text-(length:--fs-xs)";

/** Pages of a list that comes from the server a page at a time. */
export function Pager({ page, pages, onPage, size, sizes, onSize }: Props) {
  const { t } = useTranslation("table");
  const to = (label: string, icon: typeof CaretLeft, target: number) => (
    <IconButton icon={icon} size={12} look="normal" label={label} disabled={target < 1 || target > pages || target === page} onClick={() => onPage(target)} className="h-6 w-6" />
  );
  return (
    <span className="flex shrink-0 items-center gap-1.5">
      <span className="phone:hidden">{t("perPage")}</span>
      <DropMenu align="end" entries={sizes.map(({ id, label }) => ({ id, label, checked: id === size, run: () => onSize(id) }))}
        button={<Button className={SMALL} aria-label={t("perPage")}>{sizes.find((s) => s.id === size)?.label ?? size}<CaretDown size={10} /></Button>} />
      {pages > 1 && (
        <span className="flex items-center gap-1">
          {to(t("pages.firstTip"), CaretDoubleLeft, 1)}
          {to(t("pages.prevTip"), CaretLeft, page - 1)}
          <span className="px-1 whitespace-nowrap tabular-nums">{t("pageOf", { page: format.count(page), pages: format.count(pages) })}</span>
          {to(t("pages.nextTip"), CaretRight, page + 1)}
          {to(t("pages.lastTip"), CaretDoubleRight, pages)}
        </span>
      )}
    </span>
  );
}

/** The line above a table that says what it holds. */
export const TableLine = ({ children, beside, end }: { children: ReactNode; beside?: ReactNode; end?: ReactNode }) => (
  <div className="flex min-h-6 shrink-0 items-center gap-2 px-0.5 text-(length:--fs-xs) text-muted">
    <span className="flex min-w-0 flex-1 items-center gap-2.5"><span className="min-w-0 truncate font-semibold text-fg empty:hidden" data-testid="table-line">{children}</span>{beside}</span>{end}
  </div>
);
