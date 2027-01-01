import { notifyFailure } from "@/ui/notice";

/** Starts the tour of the window. Most people see it once, so it is loaded when it is asked for. */
export const startTour = (): void => void import("./tour").then((tour) => tour.startTour()).catch(notifyFailure);
