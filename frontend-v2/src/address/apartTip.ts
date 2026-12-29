import { useTranslation } from "react-i18next";
import { inDesktopApp } from "@/boot";

const KEY = /Mac/.test(navigator.platform) ? "⌘" : "Ctrl";

/** Says that a repository can be opened beside this one (`openedApart`). */
export function useApartTip(): string {
  const { t } = useTranslation("shell");
  return t(inDesktopApp ? "status.apart" : "status.apartTab", { key: KEY });
}
