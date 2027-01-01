import { use } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "./cn";
import { LoadingReason, useStillLoading } from "./stillLoading";

/** Said in place of what is still on its way, once that takes longer than a moment, and why it might once it takes long. */
export function Loading({ className }: { className?: string }) {
  const { t } = useTranslation("common");
  const reason = use(LoadingReason);
  useStillLoading();
  return <output className={cn("kl-late mt-16 block text-center text-sm text-muted", className)}>{t("loading")}<span className="kl-long mt-1 block text-xs">{reason || t("loadingLong")}</span></output>;
}
