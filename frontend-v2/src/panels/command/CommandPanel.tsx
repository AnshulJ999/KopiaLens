import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";

function CopyAndClose({ text }: { text: string }) {
  const { t } = useTranslation("common");
  const close = useClosePanel();
  return (
    <>
      <Button onClick={close}>{t("close")}</Button>
      <Button look="primary" onClick={() => { copyText(text); close(); }}>{t("copy")}</Button>
    </>
  );
}

function CommandPanel({ commands, onClose }: { commands: string[]; onClose: () => void }) {
  const { t } = useTranslation("sources");
  const text = commands.join("\n");
  return (
    <Panel id="command" size="medium" title={t("command.title")} onClose={onClose} footer={{ end: <CopyAndClose text={text} /> }}>
      <pre translate="no" className="m-4 rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap text-term-fg">{text}</pre>
    </Panel>
  );
}

/** The kopia command that shows the same as a screen does. */
export async function showCommand(repo: string, what: string, target = ""): Promise<void> {
  try {
    const { commands = [] } = await api.get("/api/cli/equivalent", { query: { repo, what, target } }) as { commands?: string[] };
    showPanel((close) => <CommandPanel commands={commands} onClose={close} />);
  } catch (error) {
    notifyFailure(error);
  }
}
