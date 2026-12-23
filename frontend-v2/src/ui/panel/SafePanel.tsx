import { type ReactNode, Suspense } from "react";
import { useTranslation } from "react-i18next";
import { Contained } from "@/ui/Contained";
import { ViewError } from "@/ui/ViewError";
import { Panel } from "./Panel";

function Fault({ error, onRetry, onClose }: { error: Error; onRetry: () => void; onClose: () => void }) {
  const { t } = useTranslation("common");
  return <Panel id="fault" size="small" title={t("fault.title")} onClose={onClose}><div className="px-4 pb-8"><ViewError title={t("fault.window")} error={error} onRetry={onRetry} /></div></Panel>;
}

/** Around a panel: it may still have to be fetched, and a fault in it leaves the page behind as it was. */
export function SafePanel({ at, onClose, children }: { at?: string; onClose: () => void; children: ReactNode }) {
  return <Contained at={at} renderFault={(error, retry) => <Fault error={error} onRetry={retry} onClose={onClose} />}><Suspense>{children}</Suspense></Contained>;
}
