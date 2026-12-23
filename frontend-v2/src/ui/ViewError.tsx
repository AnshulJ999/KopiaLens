import { useTranslation } from "react-i18next";
import { ApiError } from "@/api/client";

/** A view that couldn't load says so in its own place, with the reason and a way to try again. */
export function ViewError({ title, error, onRetry }: { title: string; error: Error; onRetry: () => void }) {
  const { t } = useTranslation(["common", "shell"]);
  // The unlock box or the notice at the top already says it.
  if (error instanceof ApiError && error.shown) return null;
  const unreachable = error instanceof ApiError && error.unreachable;
  return (
    <div role="alert" className="mx-auto mt-16 max-w-md text-center">
      <p className="text-sm font-medium">{title}</p>
      <p className="mt-1 text-sm break-words text-muted">{unreachable ? t("shell:cantStart.unreachable") : error.message}</p>
      <button type="button" onClick={onRetry} className="mt-3 h-(--ctl-h) rounded-md border border-bd bg-surface px-3 text-sm hover:bg-hover">{t("common:retry")}</button>
    </div>
  );
}
