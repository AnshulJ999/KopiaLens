import { Menu } from "@base-ui/react/menu";
import { Copy } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { type Action, type Permissions, stateOf } from "@/actions/action";
import { say } from "@/text/text";
import { testId } from "@/ui/testids";
import { MENU_POPUP, MenuEntries, type MenuEntry } from "./entries";

/** The entries for some actions on these things: what applies to them, greyed where it can't run now. */
export const entriesOf = <Thing,>(actions: readonly (Action<Thing> | null)[], things: readonly Thing[], may: Permissions): MenuEntry[] =>
  actions.flatMap((action): MenuEntry[] => {
    if (!action) return ["line"];
    const state = stateOf(action, things, may);
    if (!state.shown) return [];
    const entry = { id: action.id, label: say(action.label(things)), icon: action.icon, off: state.reason, testId: testId.action(action.id) };
    const choices = typeof action.choices === "function" ? action.choices(things) : action.choices;
    if (!choices?.length) return [{ ...entry, danger: action.danger, pro: state.pro, run: () => void action.run(things) }];
    return [{ ...entry, more: choices.map(({ id, label }) => ({ id, label: say(label), run: () => void action.run(things, id) })) }];
  });

interface Props<Thing> {
  /** Where it opens, in the window; null while it is closed. */
  at: { x: number; y: number } | null;
  things: readonly Thing[];
  actions: readonly (Action<Thing> | null)[];
  may: Permissions;
  /** What of them can be copied: a list of its own behind "Copy", or the whole menu where there is nothing else to do. */
  copies?: MenuEntry[];
  /** Entries of the place it opens in, after the things' own. */
  after?: MenuEntry[];
  onClose: () => void;
}

/** The menu of one or more things, built from their actions: right-click, the menu key or "…". */
export function ActionMenu<Thing>({ at, things, actions, may, copies = [], after = [], onClose }: Props<Thing>) {
  const { t } = useTranslation("common");
  const own = entriesOf(actions, things, may);
  const copy: MenuEntry[] = !copies.length ? [] : own.some((e) => e !== "line") ? ["line", { id: "copy", label: t("copy"), icon: Copy, more: copies, testId: testId.action("copy") }] : [{ heading: t("copy") }, ...copies];
  const entries = [...own, ...copy, ...after];
  const anchor = at && { getBoundingClientRect: () => new DOMRect(at.x, at.y, 0, 0) };
  return (
    <Menu.Root open={at !== null && entries.some((e) => e !== "line")} onOpenChange={(open) => { if (!open) onClose(); }}>
      <Menu.Portal>
        <Menu.Positioner anchor={anchor} side="bottom" align="start" sideOffset={2} collisionPadding={8} className="z-50">
          <Menu.Popup className={MENU_POPUP}><MenuEntries entries={entries} /></Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}
