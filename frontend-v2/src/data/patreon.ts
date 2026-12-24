import { create } from "zustand";
import { api } from "@/api/client";
import { i18next } from "@/text/i18n";
import { notify, notifyWarning } from "@/ui/notice";
import { queryClient } from "./client";
import { licenceQuery } from "./permissions";

const WAIT = 2500;
const PATIENCE = 10 * 60_000;

/**
 * Signing in with Patreon happens in the browser, and this asks until it is done. It stands outside
 * Settings, which may well be closed by the time the user comes back.
 */
export const usePatreon = create<{ waiting: boolean }>()(() => ({ waiting: false }));
/** The sign-in that is waited for; another one, or giving up, ends it. */
let current = 0;

export function stopPatreon(): void {
  current += 1;
  usePatreon.setState({ waiting: false });
}

export async function startPatreon(): Promise<void> {
  current += 1;
  const mine = current;
  const isOver = () => mine !== current;
  const fail = (reason: string) => {
    if (isOver()) return;
    stopPatreon();
    notifyWarning(reason);
  };
  try {
    const { url, session } = await api.post("/api/licence/patreon/start") as { url: string; session: string };
    if (isOver()) return;
    window.open(url, "_blank", "noopener");
    usePatreon.setState({ waiting: true });
    const until = Date.now() + PATIENCE;
    while (Date.now() < until) {
      await new Promise((done) => setTimeout(done, WAIT));
      if (isOver()) return;
      const answer = await api.post("/api/licence/patreon/claim", { session } as never) as { pending?: boolean };
      if (!answer.pending) {
        queryClient.setQueryData(licenceQuery.queryKey, answer as never);
        stopPatreon();
        return notify(i18next.t("licence:active"));
      }
    }
    fail(i18next.t("licence:patreon.late"));
  } catch (error) {
    fail((error as Error).message);
  }
}
