import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { showDocs } from "@/panels/help/openDocs";
import { cn } from "@/ui/cn";
import { HelpButton } from "@/ui/Help";

/** One page of setup: its name, what it is about, and its buttons at the bottom. */
export function Page({ title, docs, lead, children, footer, gap = "space-y-4", ...rest }: {
  title: ReactNode;
  /** The page of the documentation that explains it, and the part of that page. */
  docs?: readonly [page: string, part: string, about: string];
  lead?: ReactNode; children?: ReactNode; footer: ReactNode; gap?: string; "data-testid"?: string;
}) {
  const { t } = useTranslation("setup");
  return (
    <div {...rest}>
      <div className={cn("p-5 phone:p-4", gap)}>
        <div>
          <h1 className="flex items-center gap-2 text-lg font-semibold">{title}{docs && <HelpButton label={t("docs", { about: docs[2] })} onClick={() => showDocs(docs[0], docs[1])} />}</h1>
          {lead && <p className="text-muted">{lead}</p>}
        </div>
        {children}
      </div>
      <div className="flex flex-wrap items-center gap-2 rounded-b-lg border-t border-bd bg-surface2 px-5 py-3 phone:px-4 *:last:ml-auto">{footer}</div>
    </div>
  );
}

/** A word with more to say when it is pointed at. */
export const Hint = ({ tip, children }: { tip: string; children: ReactNode }) => <span title={tip} className="cursor-help underline decoration-dotted underline-offset-2">{children}</span>;
export const Space = () => <span className="flex-1" />;
export const Problem = ({ of: error }: { of: Error | null | undefined }) => error && <p role="alert" className="text-xs break-words text-danger">{error.message}</p>;

/** One of a few answers, with a line about it. */
export const Answer = ({ on, name, title, mark, note, tip, onChoose }: { on: boolean; name: string; title: string; mark?: ReactNode; note: string; tip?: string; onChoose: () => void }) => (
  <label className={cn("flex cursor-pointer items-start gap-2 rounded-md border p-2.5", on ? "border-fg bg-sel" : "border-bd hover:bg-hover")}>
    <input type="radio" name={name} checked={on} onChange={onChoose} className="mt-0.5" />
    <span><b className="font-semibold">{tip ? <Hint tip={tip}>{title}</Hint> : title}</b>{mark}<span className="block text-xs text-muted">{note}</span></span>
  </label>
);
