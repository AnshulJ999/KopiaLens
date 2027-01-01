import { i18next } from "@/text/i18n";
import { notify, notifyFailure } from "./notice";

/** Browsers offer the clipboard only on this computer or over HTTPS; elsewhere the old way still works. */
async function write(text: string): Promise<void> {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  area.style.opacity = "0";
  // Inside an open dialog, which otherwise takes the focus back before the copy.
  (document.querySelector("[role=dialog], [role=alertdialog]") ?? document.body).append(area);
  area.select();
  const copied = document.execCommand("copy");
  area.remove();
  if (!copied) throw new Error(i18next.t("common:cantCopy"));
}

export const copyText = (text: string): void => void write(text).then(() => notify(i18next.t("common:copied")), notifyFailure);
