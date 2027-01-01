import { useQuery } from "@tanstack/react-query";
import { useDeferredValue, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import type { Volumes } from "@/data/backblaze";
import { Button } from "@/ui/Button";
import { Choice } from "@/ui/Choice";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Input, Note } from "@/ui/parts";

const KINDS = ["folder", "editable_endswith", "editable_contains"] as const;
type Kind = (typeof KINDS)[number];

function GenerateRule({ repo, first, onClose }: { repo: string; first: { kind: Kind; value: string }; onClose: () => void }) {
  const { t } = useTranslation(["backblaze", "common"]);
  const [kind, setKind] = useState<Kind>(first.kind);
  const [value, setValue] = useState(first.value);
  const asked = useDeferredValue(value);
  const { data, error } = useQuery({
    queryKey: repoKey("backblaze", repo, "rule", kind, asked),
    queryFn: ({ signal }) => api.post("/api/backblaze/exclusions/generate", { kind, value: asked }, { signal }),
    placeholderData: (before) => before,
    staleTime: Infinity,
  });
  const problem = error?.message ?? data?.error;
  const snippet = data?.snippet;
  return (
    <Panel id="bz-rule" size="medium" title={t("rule.title")} onClose={onClose}>
      <div className="space-y-3 p-4">
        <Note>{t("rule.note")}</Note>
        <div className="flex items-center gap-2 phone:flex-col phone:items-stretch">
          <span className="text-[0.6875rem] text-muted uppercase">{t("rule.kind")}</span>
          <Choice label={t("rule.kind")} value={kind} choices={KINDS.map((id) => ({ id, label: t(`rule.kinds.${id}`) }))} onChoose={setKind} className="min-w-44" />
          <Input aria-label={t("rule.value")} value={value} onChange={(e) => setValue(e.target.value)} className="font-mono text-xs" />
        </div>
        {problem && <p role="alert" className="text-xs text-danger">{problem}</p>}
        {snippet && !problem && (
          <div>
            <p className="mb-1 text-[0.6875rem] text-muted">{t("rule.snippet")}</p>
            <div className="flex items-center gap-2">
              <pre translate="no" data-field="snippet" className="min-w-0 flex-1 rounded-md bg-surface2 p-2 font-mono text-xs break-all whitespace-pre-wrap">{snippet}</pre>
              <Button onClick={() => copyText(snippet)}>{t("common:copy")}</Button>
            </div>
          </div>
        )}
        {data?.how && <Note>{data.how}</Note>}
      </div>
    </Panel>
  );
}

const open = (repo: string, kind: Kind, value: string): void => showPanel((close) => <GenerateRule repo={repo} first={{ kind, value }} onClose={close} />);

/** A rule for one folder. Backblaze's own folder rules leave the drive out on Windows, and hold whole paths on a Mac. */
export function ruleForFolder(repo: string, { sep }: Volumes, folder: string): void {
  let path = sep === "\\" && folder[1] === ":" ? folder.slice(2) : folder;
  while (path.endsWith(sep)) path = path.slice(0, -1);
  open(repo, "folder", path + sep);
}
/** A rule for every folder with this name. */
export const ruleForName = (repo: string, { sep }: Volumes, name: string): void => open(repo, sep === "/" ? "editable_contains" : "folder", sep + name + sep);
/** A rule for every file whose path ends with this name. */
export const ruleForFile = (repo: string, name: string): void => open(repo, "editable_endswith", name);
