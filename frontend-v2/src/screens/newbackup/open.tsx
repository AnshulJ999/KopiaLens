import { openTab } from "@/address/view";
import { designNow, useDesign } from "@/look/design";
import { NewSnapshot } from "@/panels/source/NewSnapshot";
import { showPanel } from "@/ui/panel/open";

/** Opens the page for a new backup, or the small window it takes the place of. */
export function openNewBackup(repo: string): void {
  if (designNow("newback", "on") === "on") openTab(repo, "new-backup");
  else showPanel((close) => <NewSnapshot repo={repo} onClose={close} />);
}

/** What the button that opens it says. */
export function useNewBackupName(): "newbackup:open.backup" | "newbackup:open.snapshot" {
  const isPage = useDesign("newback", "on") === "on";
  return useDesign("nbname", "backup") === "backup" && isPage ? "newbackup:open.backup" : "newbackup:open.snapshot";
}
