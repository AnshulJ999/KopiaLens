import { useState } from "react";

/**
 * Keeps the last thing shown while its element leaves. `null` means it should go: the element gets
 * `data-leaving`, and calls `gone` when its transition has ended.
 */
export function useLeaving<T>(value: T | null): { shown: T | null; leaving: boolean; gone: () => void } {
  const [kept, setKept] = useState(value);
  if (value !== null && value !== kept) setKept(value);
  return { shown: value ?? kept, leaving: value === null && kept !== null, gone: () => setKept(null) };
}
