import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import type { Checked } from "./data";

/** The way back to the page of all tools, what is open, and what can be done with it. */
export function ToolHead({ repo, title, mark, about, tools }: { repo: string; title: ReactNode; mark?: ReactNode; about?: ReactNode; tools?: ReactNode }) {
  const { t } = useTranslation("tools");
  return (
    <header className="flex shrink-0 flex-wrap items-end gap-x-4 gap-y-2">
      <div className="min-w-60 flex-1">
        <nav className="text-xs text-muted"><button type="button" data-testid="tools-back" className="tap hover:text-fg hover:underline" onClick={() => openTab(repo, "tools", {})}>{t("title")}</button> ›</nav>
        <h1 className="mt-0.5 flex flex-wrap items-center gap-2 text-base font-semibold wrap-anywhere">{title}{mark}</h1>
        {about && <p className="mt-0.5 text-xs text-muted">{about}</p>}
      </div>
      {tools && <div className="flex flex-wrap items-center gap-2">{tools}</div>}
    </header>
  );
}

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

const SOME = ["different", "missing", "unproven", "unreadable"] as const;

function CheckLists({ of, onClose }: { of: Checked; onClose: () => void }) {
  const { t } = useTranslation("tools");
  return (
    <Panel id="check-lists" size="large" title={t("check.lists")} onClose={onClose} footer={{ end: <CloseButton /> }}>
      <div className="space-y-4 p-4">
        {SOME.map((kind) => {
          const found = of[kind];
          return found?.files ? (
            <Section key={kind} title={t(`check.${kind}`)} count={found.files > found.some.length ? t("check.first", { count: found.some.length, shown: format.count(found.files) }) : format.count(found.files)}>
              <Note>{t(`check.explain.${kind}`)}</Note>
              <List className="max-h-72">{found.some.map((path) => <ListRow key={path}><span translate="no" className="font-mono break-all">{path}</span></ListRow>)}</List>
            </Section>
          ) : null;
        })}
      </div>
    </Panel>
  );
}

/** What came of comparing a restored folder. `expected`: files that no backup had, which are among the missing ones. `outdated`: files that changed after their last backup, which are among the different ones. */
export function CheckResult({ of, expected = 0, outdated = 0 }: { of: Checked; expected?: number; outdated?: number }) {
  const { t } = useTranslation("tools");
  if (of.error) return <p role="alert" className="text-xs text-danger">{of.error}</p>;
  if (of.stopped) return <Note>{t("check.stopped")}</Note>;
  const files = (kind: (typeof SOME)[number]) => of[kind]?.files ?? 0;
  const lost = Math.max(0, files("missing") - expected);
  const other = Math.max(0, files("different") - outdated);
  const old = Math.min(outdated, files("different"));
  const isFine = !other && !files("unreadable") && !lost;
  const hasLists = SOME.some((kind) => files(kind) > 0);
  return (
    <div data-testid="check-result" className="@container space-y-2">
      <Cards>
        <Card field="same" look={isFine ? "ok" : "plain"} name={t("check.same")} value={format.count((of.same ?? 0) + files("unproven"))} below={files("unproven") ? t("check.bySize", { count: files("unproven"), shown: format.count(files("unproven")) }) : undefined} />
        <Card field="different" look={other ? "warn" : "plain"} name={t("check.different")} value={format.count(files("different"))} below={old ? t("check.outdated", { count: old, shown: format.count(old) }) : undefined} />
        <Card field="missing" look={lost ? "danger" : "plain"} name={t("check.missing")} value={format.count(files("missing"))} below={expected ? t("check.expected", { count: Math.min(expected, files("missing")), shown: format.count(Math.min(expected, files("missing"))) }) : undefined} />
        <Card field="extra" name={t("check.extra")} tip={t("check.extraTip")} value={format.count(of.extra ?? 0)} />
      </Cards>
      {hasLists && <Button data-testid="check-show" onClick={() => showPanel((close) => <CheckLists of={of} onClose={close} />)}>{t("check.show")}</Button>}
      {!!of.not_kept && <Note>{t("check.notKept", { count: of.not_kept, shown: format.count(of.not_kept) })}</Note>}
    </div>
  );
}

/** A figure with its name, on a page. */
export const Figure = ({ name, value, below, tone, id }: { name: string; value: string; below?: string | undefined; tone?: "ok" | "danger" | undefined; id: string }) => (
  <div data-testid={`figure-${id}`} className="kl-card min-w-0 rounded-lg border border-bd bg-surface px-3.5 py-2.5">
    <dt className="truncate text-xs text-muted">{name}</dt>
    <dd className={cn("text-lg font-semibold tabular-nums", tone === "ok" && "text-ok", tone === "danger" && "text-danger")}>{value}</dd>
    {below && <dd className="truncate text-xs text-muted tabular-nums">{below}</dd>}
  </div>
);
