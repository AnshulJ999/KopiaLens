import { toast } from "sonner";
import { create } from "zustand";

type Kind = "ok" | "info" | "warn" | "error";
export interface Notice {
  at: number;
  message: string;
  kind: Kind;
}

const KEPT = 300;
const SAME_AGAIN = 5000;

/** Every notice of this session, newest first: Logs shows the ones that went by too fast. */
export const useNotices = create<{ notices: Notice[] }>()(() => ({ notices: [] }));

/** Something to click in a notice, such as the way to what it is about. */
interface Link { label: string; run: () => void }

function show(message: string, kind: Kind, link?: Link): void {
  const now = Date.now();
  useNotices.setState(({ notices }) => (notices[0]?.message === message && now - notices[0].at < SAME_AGAIN
    ? { notices } : { notices: [{ at: now, message, kind }, ...notices].slice(0, KEPT) }));
  const duration = kind === "ok" ? 5000 : 9000;
  ({ ok: toast.success, info: toast.info, warn: toast.warning, error: toast.error })[kind](message, { duration, ...(link && { action: { label: link.label, onClick: link.run } }) });
}

/** Says that something the user just did worked. */
export const notify = (message: string): void => show(message, "ok");
/** Neither good nor bad, but worth knowing now. */
export const notifyInfo = (message: string, link?: Link): void => show(message, "info", link);
export const notifyWarning = (message: string): void => show(message, "warn");

/** Something the user just did failed once. A problem that lasts belongs in a banner instead. */
export const notifyFailure = (error: unknown): void => show(error instanceof Error ? error.message : String(error), "error");
