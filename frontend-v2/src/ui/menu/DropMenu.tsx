import { Menu } from "@base-ui/react/menu";
import type { ReactElement } from "react";
import { MENU_POPUP, MenuEntries, type MenuEntry } from "./entries";

/** A button that opens a list. */
export const DropMenu = ({ button, entries, align = "start" }: { button: ReactElement; entries: readonly MenuEntry[]; align?: "start" | "end" }) => (
  <Menu.Root>
    <Menu.Trigger render={button} />
    <Menu.Portal>
      <Menu.Positioner side="bottom" align={align} sideOffset={4} collisionPadding={8} className="z-50">
        <Menu.Popup className={MENU_POPUP}><MenuEntries entries={entries} /></Menu.Popup>
      </Menu.Positioner>
    </Menu.Portal>
  </Menu.Root>
);
