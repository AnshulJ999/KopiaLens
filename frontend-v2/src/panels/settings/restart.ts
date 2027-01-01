import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { jobsQuery } from "@/data/jobs";
import { i18next } from "@/text/i18n";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const isUp = () => api.get("/health").then(() => true, () => false);

/** Waits for KopiaLens to go away and come back, then loads the page again. */
async function reloadWhenBack(): Promise<void> {
  const start = Date.now();
  while (Date.now() - start < 15_000 && await isUp()) await wait(1000);
  while (Date.now() - start < 120_000) {
    if (await isUp()) return location.reload();
    await wait(1500);
  }
  notifyWarning(i18next.t("settings:restarting.slow"));
}

/** Restarts without asking, for where that was just agreed to. False: something else has to do it. */
export async function restartNow(): Promise<boolean> {
  const { ok } = await api.post("/api/app/restart") as { ok: boolean };
  if (!ok) return false;
  notify(i18next.t("settings:restarting.now"));
  void reloadWhenBack();
  return true;
}

/** Asks first, saying what a restart means on this kind of install. */
export async function restartKopiaLens(how: "desktop" | "addon" | "container" | ""): Promise<void> {
  if (!how) return;
  const running = (queryClient.getQueryData(jobsQuery.queryKey) ?? []).filter((j) => j.state === "running").length;
  const agreed = await ask({
    title: i18next.t("settings:restarting.title"), body: `${i18next.t(`settings:restarting.how.${how}`)} ${i18next.t("settings:restarting.reconnects")}`, confirm: i18next.t("settings:restarting.confirm"),
    ...(running > 0 && { callout: i18next.t("settings:restarting.jobs", { count: running }), danger: true }),
  });
  if (!agreed) return;
  await restartNow().then((ok) => { if (!ok) notifyWarning(i18next.t("settings:restarting.byService")); }, notifyFailure);
}
