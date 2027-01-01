import { useEffect, useState } from "react";

/** A value once it has stayed the same for a moment, so quick clicks in a row ask the server once. */
export function useSettled<T>(value: T, wait = 250): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(setSettled, wait, value);
    return () => clearTimeout(timer);
  }, [value, wait]);
  return settled;
}
