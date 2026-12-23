import type { ErrorComponentProps } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { ApiError } from "@/api/client";

export function Starting() {
  const { t } = useTranslation("shell");
  return <output className="grid h-full place-items-center text-sm text-muted">{t("starting")}</output>;
}

/** The app itself couldn't load: say why, with a way to try again. */
export function CantStart({ error }: ErrorComponentProps) {
  const { t } = useTranslation(["shell", "common"]);
  if (error instanceof ApiError && error.shown) return <Starting />;
  const unreachable = error instanceof ApiError && error.unreachable;
  const reason = error instanceof Error ? error.message : String(error);
  return (
    <div role="alert" className="grid h-full place-items-center p-4">
      <div className="max-w-md rounded-lg border border-bd bg-surface p-6">
        <h1 className="text-lg font-semibold">{t("cantStart.title")}</h1>
        <p className="mt-1 text-sm break-words text-muted">{unreachable ? t("cantStart.unreachable") : reason}</p>
        <button type="button" className="mt-4 h-(--ctl-h) rounded-md bg-primary px-3 text-sm text-primary-fg" onClick={() => location.reload()}>
          {t("common:retry")}
        </button>
      </div>
    </div>
  );
}
