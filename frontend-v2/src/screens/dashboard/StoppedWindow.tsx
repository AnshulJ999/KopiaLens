import { Popover } from "@base-ui/react/popover";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { create } from "zustand";
import { snapshotNow } from "@/actions/backups";
import { folderOf } from "@/data/owners";
import { useDismissed } from "@/data/dismissed";
import { useWhyOff } from "@/data/permissions";
import { Button } from "@/ui/Button";
import { notifyFailure } from "@/ui/notice";
import type { SourceRow } from "./rows";
import { stoppedLines, stoppedName } from "./stopped";

interface Asked { row: SourceRow; from: DOMRect }
const useAsked = create<{ asked: Asked | null }>()(() => ({ asked: null }));
const close = () => useAsked.setState({ asked: null });
/** Says beside a source why its last backup is marked. `from`: where the click was. */
export const showStopped = (row: SourceRow, from: DOMRect): void => useAsked.setState({ asked: { row, from } });

function Body({ row }: { row: SourceRow }) {
  const { t } = useTranslation(["dashboard", "common"]);
  const off = useWhyOff(row.repo, "non_destructive");
  const { dismiss, bringBack } = useDismissed();
  const name = stoppedName(row);
  const put = (run: typeof dismiss) => { if (name) run([name]); close(); };
  return (
    <>
      <div className="space-y-1 px-3.5 pt-2.5 pb-2.5">
        <Popover.Title className="text-sm font-medium">{t("dashboard:stopped.title")}</Popover.Title>
        <p translate="no" className="text-(length:--fs-xs) break-all text-muted">{folderOf(row.source)}</p>
        {stoppedLines(row).map((line) => <p key={line} className="text-xs">{line}</p>)}
      </div>
      <div className="flex items-center gap-2 border-t border-bd px-3.5 py-2">
        <Button data-testid="stopped-back-up" disabled={off !== null} title={off ?? undefined} onClick={() => { close(); void snapshotNow(row.repo, row.source, false).catch(notifyFailure); }}>{t("dashboard:actions.snapshotNow")}</Button>
        {row.isPutAside
          ? <Button look="quiet" className="ml-auto" data-testid="stopped-mark" onClick={() => put(bringBack)}>{t("dashboard:stopped.mark")}</Button>
          : <Button look="quiet" className="ml-auto" data-testid="stopped-dismiss" onClick={() => put(dismiss)}>{t("common:dismiss")}</Button>}
      </div>
    </>
  );
}

/** The window beside the time that was clicked. It goes when something else is clicked, or the table moves away under it. */
export function StoppedWindow() {
  const asked = useAsked((s) => s.asked);
  const from = asked?.from;
  useEffect(() => {
    if (!from) return;
    window.addEventListener("scroll", close, true);
    return () => window.removeEventListener("scroll", close, true);
  }, [from]);
  useEffect(() => close, []);
  return (
    <Popover.Root open={asked !== null} onOpenChange={(open) => { if (!open) close(); }}>
      <Popover.Portal>
        <Popover.Positioner anchor={from && { getBoundingClientRect: () => from }} side="bottom" align="start" sideOffset={5} collisionPadding={10} className="z-50">
          <Popover.Popup data-testid="stopped" className="kl-pop w-80 max-w-(--available-width) rounded-lg border border-bd bg-surface shadow-lg outline-none">
            {asked && <Body row={asked.row} />}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
