import { Dialog } from "@base-ui/react/dialog";
import { ArrowLeft, X } from "@phosphor-icons/react";
import { createContext, use, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { IconButton } from "@/ui/Button";
import { testId } from "@/ui/testids";
import { isOnNotice, useLayer } from "./layers";
import { PANEL_WIDTH, type PanelProps } from "./frame";

const Close = createContext<() => void>(() => { /* outside a panel there is nothing to close */ });

/** For a panel's own buttons: closes it the way its close button does. */
export const useClosePanel = (): (() => void) => use(Close);

/** The frame of every panel (see PanelProps). It stays until its closing motion has finished, then calls onClose. */
export function Panel({ id, size, title, subtitle, onBack, onClose, mayClose, tools, closeButton = true, children, footer }: PanelProps) {
  const { t } = useTranslation("common");
  const [open, setOpen] = useState(true);
  const popup = useRef<HTMLDivElement>(null);
  const { isTop } = useLayer(open);
  const close = async () => {
    if (!mayClose || await mayClose()) setOpen(false);
  };
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next, { event }) => { if (!next && isTop() && !isOnNotice(event)) void close(); }}
      onOpenChangeComplete={(now) => { if (!now) onClose(); }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="kl-dim fixed inset-0 z-50 bg-black/45" />
        <Dialog.Viewport className="fixed inset-0 z-50 flex items-center justify-center p-6 phone:p-0">
          <Dialog.Popup
            ref={popup}
            data-testid={testId.panel(id)}
            // Its first field, or the panel itself, rather than its close button.
            initialFocus={(by) => (by !== "touch" && popup.current?.querySelector<HTMLElement>("input:not([type=checkbox], [type=radio]), textarea")) || popup.current}
            style={{ "--panel": `${PANEL_WIDTH[size]}rem` } as React.CSSProperties}
            className="kl-panel @container flex max-h-[85vh] w-full max-w-(--panel) flex-col overflow-hidden rounded-lg border border-bd bg-surface text-sm shadow-xl outline-none phone:h-full phone:max-h-none phone:max-w-none phone:rounded-none phone:border-0"
          >
            <Close value={() => void close()}>
              <header className="flex shrink-0 items-center gap-2 border-b border-bd py-2.5 pr-2.5 pl-4 phone:pl-3">
                {onBack && <IconButton icon={ArrowLeft} label={t("back")} onClick={onBack} />}
                <div className="min-w-0 flex-1">
                  <Dialog.Title className="flex min-w-0 items-center gap-2 text-[0.9375rem] leading-snug font-semibold">{title}</Dialog.Title>
                  {subtitle && <Dialog.Description render={<div />} className="truncate text-xs text-muted">{subtitle}</Dialog.Description>}
                </div>
                {tools}
                {closeButton && <IconButton icon={X} label={t("close")} data-testid="panel-close" onClick={() => void close()} />}
              </header>
              <div className="min-h-0 flex-1 overflow-auto">{children}</div>
              {footer && (
                <footer className="flex shrink-0 items-center gap-2 border-t border-bd bg-surface2 px-4 py-2.5 touch:gap-3 phone:pb-[max(0.625rem,env(safe-area-inset-bottom))]">
                  {footer.start}<span className="flex-1" />{footer.end}
                </footer>
              )}
            </Close>
          </Dialog.Popup>
        </Dialog.Viewport>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
