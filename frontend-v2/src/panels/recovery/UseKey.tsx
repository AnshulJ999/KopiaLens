import { useMutation } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { findPassword } from "@/data/recovery";
import { showChangePassword } from "@/panels/repository/ChangePassword";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { List, ListRow } from "@/ui/panel/parts";
import { Field, Input, Note } from "@/ui/parts";

export interface ForPassword {
  repo?: string | undefined;
  /** Where the repository lies, while KopiaLens isn't connected to it. */
  folder?: string | undefined;
  name?: string | undefined;
  /** It isn't in a folder, so what KopiaLens doesn't know itself is only in the saved file. */
  isRemote?: boolean | undefined;
  onFound: (password: string) => void;
}

const Cancel = () => {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("cancel")}</Button>;
};

/** A downloaded file from the storage isn't text, and is sent as base64. */
async function read(file: File): Promise<string> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const text = new TextDecoder().decode(bytes);
  return text.startsWith("age-encryption.org/") ? btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join("")) : text;
}

/** Gets a repository's password back with the recovery key, the file that was saved with it, or both. */
function UseKey({ repo, folder, name, isRemote, onFound, onClose }: ForPassword & { onClose: () => void }) {
  const { t } = useTranslation("recovery");
  const [key, setKey] = useState("");
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [shown, setShown] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const find = useMutation({ mutationFn: () => findPassword({ key: key.trim(), file: file?.text ?? "", ...(repo && { repo }), ...(folder && { folder }) }) });
  const found = find.data?.found ?? [];
  const take = (password: string) => { onFound(password); onClose(); };
  const only = found.length === 1 ? found[0] : undefined;
  const hasKeyInside = !!file && file.text.includes("KopiaLens recovery key");
  return (
    <Panel id="recovery-use" size="question" title={name ? t("find.titleFor", { name }) : t("find.title")} onClose={onClose}
      footer={{
        start: only && repo && <Button onClick={() => { onClose(); showChangePassword(repo, only.password); }}>{t("find.new")}</Button>,
        end: <><Cancel />{only ? <Button look="primary" data-testid="recovery-take" onClick={() => take(only.password)}>{t("find.take")}</Button>
          : !found.length && <Button look="primary" type="submit" form="recovery-use" data-testid="recovery-find" disabled={find.isPending || (!key.trim() && !file)}>{t(find.isPending ? "find.busy" : "find.go")}</Button>}</>,
      }}>
      <form id="recovery-use" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (!find.isPending && !found.length) find.mutate(); }}>
        {!found.length && (
          <>
            <Field label={t("form.key")}><Input value={key} spellCheck={false} data-testid="recovery-typed" onChange={(e) => { setKey(e.target.value); find.reset(); }} className="font-mono" /></Field>
            <div className="flex flex-wrap items-center gap-2">
              <Button onClick={() => picker.current?.click()}>{t("find.file")}</Button>
              <input ref={picker} type="file" hidden data-testid="recovery-file" onChange={(e) => { const chosen = e.target.files?.[0]; if (chosen) void read(chosen).then((text) => { setFile({ name: chosen.name, text }); find.reset(); }); }} />
              {file && <Note className="min-w-0 flex-1 break-words">{t("find.chosen", { file: file.name })}{hasKeyInside && ` ${t("find.chosenKey")}`}</Note>}
            </div>
            {isRemote && !file && <Note>{t("find.cloud")}</Note>}
          </>
        )}
        {found.length > 0 && (
          <>
            <List whole>
              {found.map((f, i) => (
                <ListRow key={f.password + String(i)} className="flex-wrap py-2 text-xs">
                  <span className="min-w-28 flex-1 text-muted">{f.name ? t("find.passwordOf", { name: f.name }) : t("find.password")}</span>
                  <span className="max-w-full font-mono break-all" translate="no" data-testid="recovery-found">{shown ? f.password : "••••••••••••"}</span>
                  <Button className="h-6" onClick={() => setShown(!shown)}>{t(shown ? "find.hide" : "find.show")}</Button>
                  <Button className="h-6" onClick={() => copyText(f.password)}>{t("save.copy")}</Button>
                  {found.length > 1 && <Button className="h-6" onClick={() => take(f.password)}>{t("find.take")}</Button>}
                </ListRow>
              ))}
            </List>
            {found.some((f) => !f.is_proven) && <Note className="text-warn">{t("find.unproven")}</Note>}
            {repo && <Note>{t("find.same")}</Note>}
          </>
        )}
        {find.error && <p role="alert" className="text-xs break-words text-danger">{find.error.message}</p>}
      </form>
    </Panel>
  );
}

/** Stands under every field that asks for a repository's password. */
export function UseKeyLink(props: ForPassword) {
  const { t } = useTranslation("recovery");
  return <button type="button" className="tap self-start text-xs text-link underline underline-offset-2" data-testid="use-recovery-key" onClick={() => showPanel((close) => <UseKey {...props} onClose={close} />)}>{t("use")}</button>;
}
