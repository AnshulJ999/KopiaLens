import { Dialog } from "@base-ui/react/dialog";
import { type KeyboardEvent, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { isOnNotice, useLayer } from "@/ui/panel/layers";
import { Callout, Check, Facts, Field, Input, Note } from "@/ui/parts";
import { type Asked, useAsked } from "./confirm";

// The keypress that opened the question is still going on for this long.
const SETTLED = 500;

function Confirm({ question: q, at, id, resolve }: Asked) {
  const { t } = useTranslation("common");
  const popup = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(true);
  const { isTop } = useLayer(open);
  const [value, setValue] = useState(q.input?.value ?? "");
  const [typed, setTyped] = useState("");
  const [dontAsk, setDontAsk] = useState(false);
  const mayConfirm = !q.typed || typed.trim().toLowerCase() === q.typed;
  const answer = (yes: boolean) => {
    if (yes && !mayConfirm) return;
    resolve(yes ? { value, dontAsk } : null);
    setOpen(false);
  };
  // Enter confirms something that can be undone, and only as a press of its own: not a held key, and
  // not the press that opened the question.
  const onEnter = (e: KeyboardEvent) => {
    if (e.key !== "Enter") return;
    const on = (e.target as HTMLElement).dataset.answer;
    if (e.target instanceof HTMLButtonElement && on !== "yes") return;
    e.preventDefault();
    if (!q.danger && !e.repeat && Date.now() - at > SETTLED) answer(true);
  };
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next, { event }) => { if (!next && isTop() && !isOnNotice(event)) answer(false); }}
      onOpenChangeComplete={(now) => { if (!now) useAsked.setState((s) => (s.asked?.id === id ? { asked: null } : s)); }}
    >
      <Dialog.Portal>
        <Dialog.Backdrop className="kl-dim fixed inset-0 z-[60] bg-black/40" />
        <Dialog.Viewport className="fixed inset-0 z-[60] flex items-center justify-center p-4">
          <Dialog.Popup
            ref={popup}
            role={q.danger ? "alertdialog" : "dialog"}
            data-testid="confirm"
            onKeyDown={onEnter}
            initialFocus={(by) => (by === "touch" ? true
              : popup.current?.querySelector<HTMLElement>(`input:not([type=checkbox]), [data-answer=${q.danger ? "no" : "yes"}]`) ?? true)}
            className="kl-panel flex max-h-[85vh] w-[34rem] max-w-full flex-col overflow-hidden rounded-lg border border-bd bg-surface text-(length:--fs-md) shadow-xl outline-none"
          >
            <div className="min-h-0 space-y-3 overflow-auto p-4">
              <Dialog.Title className="text-[0.9375rem] leading-snug font-semibold">{q.title}</Dialog.Title>
              {q.body && <Dialog.Description>{q.body}</Dialog.Description>}
              {q.facts && <Facts rows={q.facts} />}
              {q.callout && <Callout danger={!!q.calloutDanger}>{q.callout}</Callout>}
              {q.input && (
                <Field quiet label={q.input.label}>
                  <Input value={value} onChange={(e) => setValue(e.target.value)} type={q.input.type ?? "text"} min={q.input.min} placeholder={q.input.placeholder} />
                </Field>
              )}
              {q.typed && (
                <Field quiet label={<span><Trans t={t} i18nKey="typeToConfirm" values={{ word: q.typed }} components={{ b: <b className="text-fg" /> }} /></span>}>
                  <Input value={typed} onChange={(e) => setTyped(e.target.value)} spellCheck={false} data-testid="confirm-typed" />
                </Field>
              )}
              {q.note && <Note>{q.note}</Note>}
            </div>
            <footer className="flex shrink-0 flex-wrap items-center gap-2 border-t border-bd bg-surface2 px-4 py-2.5 touch:gap-3">
              {q.offerDontAsk && <Check checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} className="text-muted">{t("dontAsk")}</Check>}
              {q.command && <Button look="quiet" onClick={() => copyText(q.command ?? "")}>{t("copyCommand")}</Button>}
              <span className="flex-1" />
              <Button data-answer="no" onClick={() => answer(false)}>{t("cancel")}</Button>
              <Button look={q.danger ? "danger" : "primary"} data-answer="yes" data-testid="confirm-yes" disabled={!mayConfirm} onClick={() => answer(true)}>{q.confirm}</Button>
            </footer>
          </Dialog.Popup>
        </Dialog.Viewport>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Shows the question `ask()` asked, above everything else. */
export function ConfirmHost() {
  const asked = useAsked((s) => s.asked);
  return asked && <Confirm key={asked.id} {...asked} />;
}
