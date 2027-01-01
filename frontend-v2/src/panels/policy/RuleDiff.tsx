import { create } from "zustand";
import { useTranslation } from "react-i18next";
import { recall, remember } from "@/state/browser";
import { cn } from "@/ui/cn";
import { List, ListRow } from "@/ui/panel/parts";
import { Segments } from "@/ui/parts";

type Kind = "add" | "remove" | "moved" | "same";
interface Line { rule: string; kind: Kind; at?: number }
type Mode = "changes" | "full";

const useMode = create<{ mode: Mode }>()(() => ({ mode: recall("kl-diffmode", "changes") }));
const choose = (mode: Mode) => { useMode.setState({ mode }); remember("kl-diffmode", mode); };

/** "Changes" lists what was added and removed; "full" is the list as kopia keeps it. With "!" rules the order counts, so moved ones show. */
function linesOf(before: readonly string[], after: readonly string[], mode: Mode): Line[] {
  const [had, has] = [new Set(before), new Set(after)];
  const removed = before.filter((r) => !has.has(r));
  const moved = new Set<string>();
  if ([...before, ...after].some((r) => r.startsWith("!"))) {
    const kept = before.filter((r) => has.has(r));
    after.filter((r) => had.has(r)).forEach((r, i) => { if (kept[i] !== r) moved.add(r); });
  }
  const gone = removed.map((rule): Line => ({ rule, kind: "remove" }));
  if (mode === "full") return [...after.map((rule, i): Line => ({ rule, at: i + 1, kind: !had.has(rule) ? "add" : moved.has(rule) ? "moved" : "same" })), ...gone];
  return [...after.filter((r) => !had.has(r)).map((rule): Line => ({ rule, kind: "add" })), ...gone, ...[...moved].map((rule): Line => ({ rule, kind: "moved" }))];
}

const MARK: Record<Kind, string> = { add: "+", remove: "−", moved: "↕", same: "" };
const TONE: Record<Kind, string> = { add: "text-ok", remove: "text-danger line-through", moved: "text-warn", same: "" };

/** A policy's rules before and after a change. */
export function RuleDiff({ label, before, after }: { label: string; before: readonly string[]; after: readonly string[] }) {
  const { t } = useTranslation("policy");
  const mode = useMode((s) => s.mode);
  const lines = linesOf(before, after, mode);
  const added = after.filter((r) => !before.includes(r)).length;
  const removed = before.filter((r) => !after.includes(r)).length;
  return (
    <div className="rounded-md border border-bd bg-surface2 p-2" data-testid="rule-diff">
      <div className="mb-1 flex items-center gap-2 text-xs">
        <span className="font-medium break-all" translate="no">{label}</span><span className="text-(length:--fs-xs) text-muted">{t("diff.counts", { added, removed, count: after.length })}</span><span className="flex-1" />
        <Segments label={t("diff.show")} value={mode} onChoose={choose} choices={[{ id: "changes", label: t("diff.changes"), tip: t("diff.changesTip") }, { id: "full", label: t("diff.full"), tip: t("diff.fullTip") }]} />
      </div>
      <List className="max-h-45 font-mono">
        {lines.map(({ rule, kind, at }) => (
          <ListRow key={`${kind}|${rule}|${at ?? ""}`} className={TONE[kind]} title={kind === "moved" ? t("diff.moved") : undefined}>
            {mode === "full" && <span className="w-9 shrink-0 text-right text-faint no-underline">{at}</span>}<span className="w-4 shrink-0 no-underline">{MARK[kind]}</span><span translate="no" className={cn("min-w-0 flex-1 break-all")}>{rule}</span>
          </ListRow>
        ))}
        {!lines.length && <ListRow className="font-sans text-muted">{t("diff.none")}</ListRow>}
      </List>
    </div>
  );
}
