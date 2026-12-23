import { Menu } from "@base-ui/react/menu";
import { CaretRight, Check } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { say } from "@/text/text";
import type { Column, SavedLayout } from "./columns";

const POPUP = "kl-pop min-w-48 rounded-lg border border-bd bg-surface py-1 text-(length:--fs-md) shadow-lg outline-none max-h-(--available-height) overflow-auto";
const ITEM = "flex cursor-default items-center gap-2 px-3 py-1.5 outline-none select-none data-highlighted:bg-hover data-popup-open:bg-hover touch:py-2.5";

/** A value without the entries that fell back to their default, so a saved layout stays small. */
const without = <T,>(all: Record<string, T> | undefined, column: string): Record<string, T> =>
  Object.fromEntries(Object.entries(all ?? {}).filter(([id]) => id !== column));

function Submenu({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Menu.SubmenuRoot>
      <Menu.SubmenuTrigger openOnHover delay={150} className={ITEM}>
        <span className="flex-1">{label}</span><CaretRight size={12} className="text-muted" />
      </Menu.SubmenuTrigger>
      <Menu.Portal>
        <Menu.Positioner className="z-50" collisionPadding={8}><Menu.Popup className={POPUP}>{children}</Menu.Popup></Menu.Positioner>
      </Menu.Portal>
    </Menu.SubmenuRoot>
  );
}

function Choices<T extends string>({ value, choices, onChoose }: { value: T; choices: readonly { id: T; label: string }[]; onChoose: (id: T) => void }) {
  return (
    <Menu.RadioGroup value={value} onValueChange={(id: T) => onChoose(id)}>
      {choices.map(({ id, label }) => (
        <Menu.RadioItem key={id} value={id} closeOnClick className={ITEM}>
          <span className="grid w-4 place-items-center"><Menu.RadioItemIndicator><Check size={14} /></Menu.RadioItemIndicator></span>{label}
        </Menu.RadioItem>
      ))}
    </Menu.RadioGroup>
  );
}

interface Props<Row> {
  at: { x: number; y: number } | null;
  column: Column<Row> | undefined;
  columns: readonly Column<Row>[];
  layout: SavedLayout;
  onChange: (change: Partial<SavedLayout>) => void;
  onReset: () => void;
  onClose: () => void;
}

/** What the user can change about a column and its table: right-click on a column's title. */
export function ColumnMenu<Row>({ at, column, columns, layout, onChange, onReset, onClose }: Props<Row>) {
  const { t } = useTranslation("table");
  if (!column) return null;
  const { id } = column;
  const pinned = layout.pinned ?? [];
  const isPinned = pinned.includes(id);
  const isShown = (c: Column<Row>) => (c.optional ? !!layout.shown?.includes(c.id) : !layout.hidden?.includes(c.id));
  const show = (c: Column<Row>, on: boolean) => {
    const list = c.optional ? "shown" : "hidden";
    const others = (layout[list] ?? []).filter((name) => name !== c.id);
    onChange({ [list]: on === !!c.optional ? [...others, c.id] : others });
  };
  const anchor = at && { getBoundingClientRect: () => new DOMRect(at.x, at.y, 0, 0) };
  const line = <Menu.Separator className="my-1 h-px bg-bd-soft" />;
  return (
    <Menu.Root open={at !== null} onOpenChange={(open) => { if (!open) onClose(); }}>
      <Menu.Portal>
        <Menu.Positioner anchor={anchor} side="bottom" align="start" collisionPadding={8} className="z-50">
          <Menu.Popup className={POPUP}>
            <Submenu label={t("align")}>
              <Choices
                value={layout.align?.[id] ?? "default"}
                choices={(["default", "start", "center", "end"] as const).map((a) => ({ id: a, label: t(`aligns.${a}`) }))}
                onChoose={(a) => onChange({ align: a === "default" ? without(layout.align, id) : { ...layout.align, [id]: a } })}
              />
            </Submenu>
            {column.cell.kind === "time" && (
              <Submenu label={t("times")}>
                <Choices
                  value={layout.times?.[id] ?? "default"}
                  choices={(["default", "relative", "absolute", "both"] as const).map((a) => ({ id: a, label: t(`timesAs.${a}`) }))}
                  onChoose={(a) => onChange({ times: a === "default" ? without(layout.times, id) : { ...layout.times, [id]: a } })}
                />
              </Submenu>
            )}
            <Menu.Item className={ITEM} onClick={() => onChange({ widths: without(layout.widths, id) })}>{t("sizeToFit")}</Menu.Item>
            <Menu.Item className={ITEM} onClick={() => onChange({ widths: {} })}>{t("sizeAllToFit")}</Menu.Item>
            <Menu.Item className={ITEM} onClick={() => onChange({ pinned: isPinned ? pinned.filter((p) => p !== id) : [...pinned, id] })}>
              {isPinned ? t("unpin") : t("pin")}
            </Menu.Item>
            {line}
            <Submenu label={t("columns")}>
              {columns.map((c) => (
                <Menu.CheckboxItem key={c.id} checked={isShown(c)} closeOnClick={false} onCheckedChange={(on) => show(c, on)} className={ITEM}>
                  <span className="grid w-4 place-items-center"><Menu.CheckboxItemIndicator><Check size={14} /></Menu.CheckboxItemIndicator></span>{say({ key: c.title })}
                </Menu.CheckboxItem>
              ))}
            </Submenu>
            <Menu.Item className={ITEM} onClick={onReset}>{t("resetLayout")}</Menu.Item>
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
