import { create } from "zustand";
import { openTab } from "@/address/view";
import { countAll, draftsNow } from "@/panels/policy/drafts";
import { i18next } from "@/text/i18n";
import { notifyWarning } from "@/ui/notice";

/** "Edit several" as another screen fills it in: which policies, and what to set in them. */
export interface SeveralStart {
  picked: readonly string[];
  values: Readonly<Record<string, unknown>>;
}
/** By repository, until the page has taken it over. */
export const useSeveralStart = create<Readonly<Record<string, SeveralStart | undefined>>>()(() => ({}));

export function editSeveral(repo: string, picked: readonly string[], values: SeveralStart["values"]): void {
  if (countAll(draftsNow(repo))) notifyWarning(i18next.t("policy:several.saveFirst"));
  else useSeveralStart.setState({ [repo]: { picked, values } });
  openTab(repo, "policies");
}
export const forgetSeveral = (repo: string): void => useSeveralStart.setState({ [repo]: undefined });
