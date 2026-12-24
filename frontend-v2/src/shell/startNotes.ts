import { useEffect } from "react";
import { appQuery } from "@/data/app";
import { queryClient } from "@/data/client";
import { hostQuery } from "@/data/host";
import { openRepo, openTab } from "@/address/view";
import { waitingNow } from "@/panels/policy/drafts";
import { aboutQuery } from "@/panels/settings/data";
import { recall, remember, takeNote } from "@/state/browser";
import { i18next } from "@/text/i18n";
import { notify, notifyInfo, notifyWarning } from "@/ui/notice";

/** kopia's version, where KopiaLens knows it only halfway. Too old is said every time, the rest once per version. */
async function aboutKopia(): Promise<void> {
  const { kopia: { version, compat, minimum, tested } } = await queryClient.ensureQueryData(aboutQuery);
  if (!version) return;
  if (compat === "older") return notifyWarning(i18next.t("shell:start.kopiaTooOld", { version, minimum: minimum ?? "" }));
  if ((compat !== "behind" && compat !== "newer") || recall("kl-kopia-newer-seen", "") === version) return;
  remember("kl-kopia-newer-seen", version);
  notifyInfo(i18next.t(compat === "behind" ? "shell:start.kopiaOlder" : "shell:start.kopiaNewer", { version, tested }));
}

/** What there is to say once, when the app opens. */
export function useStartNotes(): void {
  useEffect(() => {
    const left = takeNote();
    if (left) notify(left);
    void queryClient.ensureQueryData(hostQuery).then((host) => { if (!host.data_persistent) notifyWarning(i18next.t("shell:start.noVolume")); }).catch(() => { /* the page says what is wrong */ });
    void aboutKopia().catch(() => { /* Settings, About shows it */ });
    void queryClient.ensureQueryData(appQuery).then(({ repos }) => {
      const [waiting] = waitingNow().filter(([repo]) => repos.some(({ id }) => id === repo));
      if (!waiting) return;
      const [repo, count] = waiting;
      notifyInfo(i18next.t("policy:keptForLater", { count }), { label: i18next.t("policy:openPolicies"), run: () => { openRepo(repo); openTab(repo, "policies"); } });
    }).catch(() => { /* the page says what is wrong */ });
  }, []);
}
