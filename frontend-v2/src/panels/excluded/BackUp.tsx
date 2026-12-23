import { queryOptions, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appKey } from "@/data/areas";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { Loading } from "@/ui/Loading";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";

const commandsQuery = (path: string) => queryOptions({
  queryKey: appKey("include-commands", path),
  queryFn: async ({ signal }) => (await api.get("/api/excluded/include-cmds", { query: { path }, signal })).commands,
});

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function BackUp({ path, onClose }: { path: string; onClose: () => void }) {
  const { t } = useTranslation(["excluded", "common"]);
  const { data = [], error, isPending } = useQuery(commandsQuery(path));
  return (
    <Panel id="back-up" size="medium" title={t("excluded:backUp.title")} subtitle={<span translate="no" className="font-mono">{path}</span>} onClose={onClose} footer={{ end: <CloseButton /> }}>
      <div className="space-y-3 p-4">
        <Note>{t("excluded:backUp.note")}</Note>
        {isPending && <Loading />}
        {error && <p role="alert" className="text-xs text-danger">{error.message}</p>}
        {data.map(({ repo, name, command }) => (
          <Section key={repo} title={name} actions={<Button look="quiet" className="h-5.5" onClick={() => copyText(command)}>{t("common:copyCommand")}</Button>}>
            <pre translate="no" className="rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-(length:--fs-xs) leading-relaxed break-all whitespace-pre-wrap text-term-fg">{command}</pre>
          </Section>
        ))}
      </div>
    </Panel>
  );
}

/** The kopia command that backs a folder or file up, for each repository it could go to. */
export const showBackUp = (path: string): void => showPanel((close) => <BackUp path={path} onClose={close} />);
