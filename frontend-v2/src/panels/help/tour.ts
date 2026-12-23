import { driver } from "driver.js";
import "driver.js/dist/driver.css";
import { i18next } from "@/text/i18n";
import "./tour.css";

// Every stop, with where it points. The one without a place stands in the middle.
const STOPS = [
  { id: "repositories", at: ["[data-testid=repo-picker]"] },
  { id: "tabs", at: ["nav > div:has(> [data-testid^=tab-])", "nav:has(> [data-testid^=tab-])"] },
  { id: "search", at: ["label:has(> [name=kl-search])", "[data-testid=search-button]"] },
  { id: "panels", at: [] },
  { id: "backups", at: ["[data-testid=backups-chip]"] },
  { id: "help", at: ["[data-testid=help-button]", "[data-testid=sidebar-button]"] },
] as const;

const onScreen = (selector: string): Element | undefined =>
  [...document.querySelectorAll(selector)].find((el) => el.checkVisibility({ visibilityProperty: true }) && el.getBoundingClientRect().width > 0);

/** Shows the parts of the window one after another, leaving out what isn't on it now. */
export function startTour(): void {
  const t = i18next.getFixedT(null, "help");
  const steps = STOPS.flatMap(({ id, at }) => {
    const popover = { title: t(`tour.${id}.title`), description: t(`tour.${id}.text`) };
    if (!at.length) return [{ popover }];
    const element = at.map(onScreen).find(Boolean);
    return element ? [{ element, popover }] : [];
  });
  driver({
    steps, showProgress: true, popoverClass: "kl-tour",
    // The tour fills these two in itself.
    progressText: t("tour.progress", { now: "{{current}}", all: "{{total}}" }),
    nextBtnText: t("tour.next"), prevBtnText: t("tour.back"), doneBtnText: t("tour.done"),
    // Only the cross and Escape end it: a stray click shouldn't lose the tour.
    overlayClickBehavior: () => { /* nothing */ },
  }).drive();
}
