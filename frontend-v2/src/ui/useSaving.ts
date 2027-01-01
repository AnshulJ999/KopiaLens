import { useState } from "react";

/** For a control that saves by itself: shows what was just chosen while it is being saved, then what is true. */
export function useSaving<T>(value: T, save: (next: T) => Promise<unknown>): { shown: T; busy: boolean; choose: (next: T) => void } {
  const [wanted, setWanted] = useState<{ to: T } | null>(null);
  const choose = (to: T) => {
    setWanted({ to });
    void save(to).catch(() => { /* whoever saves says why it failed */ }).finally(() => setWanted(null));
  };
  return { shown: wanted ? wanted.to : value, busy: wanted !== null, choose };
}
