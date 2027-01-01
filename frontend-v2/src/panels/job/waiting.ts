import { say } from "@/text/text";

/** Whoever is first only waits; from the second one on, the place in line says something. */
export const placeText = (place: number): string => (place > 1 ? say({ key: "jobs:queue.place", values: { place } }) : "");

/** A job that waits for its turn, in one short piece. */
export const waitingText = (place: number): string => (place > 1 ? say({ key: "jobs:queue.waitingAt", values: { place } }) : say({ key: "jobs:queue.waiting" }));
