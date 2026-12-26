import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useWhyNew } from "@/data/firstIndex";
import { useWhyOff } from "@/data/permissions";
import { openNewBackup, useNewBackupName } from "@/screens/newbackup/open";
import { Button } from "@/ui/Button";

/** What these tabs show comes from the index. */
export const NEEDS_INDEX: ReadonlySet<string> = new Set(["sources", "tree", "search", "churn", "excluded"]);

/** A tab of a repository that is still new says what it waits for, or how to begin. Everything else is as it was. */
export function OnceBackedUp({ repo, children }: { repo: string; children: ReactNode }) {
  const { t } = useTranslation(["shell", "newbackup"]);
  const why = useWhyNew(repo);
  const newBackup = useNewBackupName();
  const off = useWhyOff(repo, "non_destructive");
  if (!why) return children;
  return (
    <div data-testid="nothing-yet" className="mx-auto mt-16 max-w-md px-4 text-center text-sm">
      <p className="font-medium">{t(`shell:nothingYet.${why}`)}</p>
      <p className="mt-1 text-muted">{t(why === "index" ? "shell:nothingYet.indexNote" : "shell:nothingYet.note")}</p>
      {why === "empty" && <Button look="primary" className="mt-3" data-testid="new-snapshot" disabled={off !== null} title={off ?? undefined} onClick={() => openNewBackup(repo)}>{t(newBackup)}</Button>}
    </div>
  );
}
