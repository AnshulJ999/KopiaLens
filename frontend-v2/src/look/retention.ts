import type { CSSProperties } from "react";
import { usePref } from "@/state/prefs";
import type { Pill } from "@/ui/table/columns";

/** How retention rules are coloured (Settings > Appearance): by their type, all alike, or in the user's own colour. */
export type RetentionChips = "kopiaui" | "uniform" | "custom";

const TYPES = ["latest", "daily", "weekly", "monthly", "annual"] as const;
const OWN = "#2563eb";

/** `style` carries the user's own colour, and goes on an element around the pills. */
export function useRetentionChips(): { chips: RetentionChips; style: CSSProperties | undefined } {
  const chosen = usePref("retention_chips");
  const saved = usePref("retention_chip_color");
  const chips = chosen === "uniform" || chosen === "custom" ? chosen : "kopiaui";
  if (chips !== "custom") return { chips, style: undefined };
  const colour = typeof saved === "string" && /^#[0-9a-f]{6}$/i.test(saved) ? saved : OWN;
  const [red = 0, green = 0, blue = 0] = [1, 3, 5].map((i) => Number.parseInt(colour.slice(i, i + 2), 16));
  const isLight = 0.299 * red + 0.587 * green + 0.114 * blue > 150;
  return { chips, style: { "--rt-own": colour, "--rt-own-fg": isLight ? "#111" : "#fff" } as CSSProperties };
}

/** One of kopia's reasons for keeping a snapshot, such as "daily-1". */
export function retentionPill(rule: string, chips: RetentionChips): Pill {
  if (chips === "uniform") return { label: rule, tone: "accent" };
  return { label: rule, tone: "neutral", badge: chips === "custom" ? "own" : TYPES.find((type) => rule.startsWith(`${type}-`)) ?? "other" };
}
export const pinPill = (name: string): Pill => ({ label: name, tone: "warn" });
