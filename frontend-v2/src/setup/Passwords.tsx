import { DownloadSimple } from "@phosphor-icons/react";
import { Trans, useTranslation } from "react-i18next";
import type { Repo } from "@/data/app";
import { storageName, whereOf } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { download } from "@/ui/download";
import { useSetup } from "./state";

/** Which passwords there are to keep now, and a file that says what each is for. The passwords aren't in it. */
export function PasswordsToKeep({ repo }: { repo: Repo }) {
  const { t } = useTranslation("setup");
  const { protection, form } = useSetup();
  const hasApp = protection === "account";
  const hasIndex = hasApp && form.level !== "off" && !form.same;
  const save = () => {
    const type = repo.storage?.type ?? "";
    const parts = [
      t("keep.file.top", { where: [storageName(type), whereOf(type, repo.storage?.config)].filter(Boolean).join(", "), day: format.day(Date.now() / 1000) }),
      t("keep.file.repository"), ...(hasApp ? [t("keep.file.app", { user: form.username.trim() })] : []), ...(hasIndex ? [t("keep.file.index")] : []),
      t("keep.file.back"), t("keep.file.end"),
    ];
    download("kopialens-reminder.txt", parts.join("\n\n") + "\n");
  };
  return (
    <div data-testid="setup-passwords" className="flex flex-wrap items-center gap-2 rounded-md border border-bd bg-surface2 px-3 py-2 text-xs">
      <span className="min-w-60 flex-1"><Trans t={t} i18nKey={hasIndex ? "keep.three" : hasApp ? "keep.two" : "keep.one"} components={{ b: <b className="font-semibold" /> }} /></span>
      <Button icon={DownloadSimple} title={t("keep.saveTip")} data-testid="setup-reminder" onClick={save}>{t("keep.save")}</Button>
    </div>
  );
}
