import { i18next } from "@/text/i18n";
import { notify } from "@/ui/notice";

export const sayReset = ({ done, restart }: { done: number; restart: boolean }): void => {
  if (done) notify(i18next.t(restart ? "settings:reset.doneRestart" : "settings:reset.done", { count: done }));
};
