import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { setupQuery } from "@/data/app";
import { showAddRepository } from "@/panels/repository/open";
import { dismissSetup, resumeSetup } from "@/setup/state";
import { Banner } from "@/ui/Banner";
import { Button } from "@/ui/Button";
import { notifyFailure } from "@/ui/notice";
import { SettingsButton, ThemeButton, TimesButton } from "./HeaderButtons";
import { Logo } from "./Logo";

/** Setup was skipped or left for later: what is missing, and the way back to it. */
export function SetupBanner({ none = false }: { none?: boolean }) {
  const { t } = useTranslation(["banners", "common"]);
  const { data } = useQuery(setupQuery);
  if (!data?.setup_skipped) return null;
  return (
    <Banner data-testid="setup-banner" title={t(none ? "banners:setup.none" : "banners:setup.title")}>
      <Button look="primary" onClick={() => void resumeSetup().catch(notifyFailure)}>{t("banners:setup.finish")}</Button>
      {!none && <Button look="quiet" onClick={() => void dismissSetup().catch(notifyFailure)}>{t("common:dismiss")}</Button>}
    </Banner>
  );
}

/** The whole app while nothing is connected. */
export function NoRepository() {
  const { t } = useTranslation("shell");
  return (
    <>
      <header className="kl-head-bar flex h-14 shrink-0 items-center gap-3 border-b border-bd bg-chrome px-4">
        <Logo /><span className="flex-1 text-xs text-muted">{t("noRepos.name")}</span><TimesButton /><ThemeButton /><SettingsButton />
      </header>
      <main className="space-y-3 p-4">
        <SetupBanner none />
        <div data-testid="no-repos" className="rounded-md border border-dashed border-bd bg-surface px-4 py-10 text-center text-sm text-muted">
          <p>{t("noRepos.title")}</p><button type="button" className="tap mt-1 text-fg underline underline-offset-2" onClick={showAddRepository}>{t("noRepos.connect")}</button>
        </div>
      </main>
    </>
  );
}
