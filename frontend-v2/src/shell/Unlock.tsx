import { Dialog } from "@base-ui/react/dialog";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appUrl } from "@/boot";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { useTrouble } from "@/data/notices";
import { Button } from "@/ui/Button";
import { Check, Field, Input } from "@/ui/parts";

interface Encryption { enabled?: boolean; unlocked?: boolean; remembered?: boolean }
interface Account { unlocks_encryption?: boolean; sign_in_on?: boolean; username?: string }

const encryptionQuery = queryOptions({
  queryKey: appKey("encryption"),
  queryFn: ({ signal }) => api.get("/api/encryption/status", { signal }) as Promise<Encryption>,
});
const accountQuery = queryOptions({
  queryKey: appKey("account"),
  queryFn: ({ signal }) => api.get("/api/account", { signal }) as Promise<Account>,
});

const LINK = "tap text-link hover:underline";
const focus = (field: HTMLInputElement | null) => field?.focus();

function UnlockBox({ remembered }: { remembered: boolean }) {
  const { t } = useTranslation("unlock");
  const { data: account } = useQuery(accountQuery);
  const [byKey, setByKey] = useState(false);
  const [secret, setSecret] = useState("");
  const [always, setAlways] = useState(false);
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const shared = !!account?.unlocks_encryption;
  const who = account?.sign_in_on ? account.username : "";

  const unlock = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    const given = byKey ? secret.trim() : secret;
    if (!given) return setProblem(t(byKey ? "needKey" : "needPassword"));
    setBusy(true);
    setProblem("");
    try {
      if (byKey) await api.post("/api/encryption/unlock-recovery", { recovery_key: given });
      else await api.post("/api/encryption/unlock", { password: given });
      if (always) await api.post("/api/encryption/remember", { on: true }).catch(() => { /* it asks again after a restart */ });
      useTrouble.setState({ locked: false });
      await queryClient.invalidateQueries();
    } catch (error) {
      const message = (error as Error).message;
      setProblem(byKey && message === "Wrong password." ? t("wrongKey") : message);
      setBusy(false);
    }
  };
  const signOut = () => api.post("/api/auth/logout").catch(() => { /* the sign-in page is next either way */ }).then(() => { location.href = appUrl("/login"); });

  return (
    <Dialog.Root open disablePointerDismissal onOpenChange={() => { /* nothing behind it has data until it is unlocked */ }}>
      <Dialog.Portal>
        <Dialog.Backdrop className="fixed inset-0 z-[55] bg-black/50" />
        <Dialog.Viewport className="fixed inset-0 z-[55] flex items-center justify-center p-4">
          <Dialog.Popup data-testid="unlock" className="kl-panel w-[22rem] max-w-full rounded-lg border border-bd bg-surface p-6 text-sm shadow-xl outline-none">
            <form onSubmit={(e) => void unlock(e)} className="flex flex-col gap-3">
              <Dialog.Title className="text-[0.9375rem] font-semibold">{t(byKey ? "titleKey" : "title")}</Dialog.Title>
              <Dialog.Description className="text-xs text-muted">
                {byKey ? t("introKey") : [...(who ? [t("signedInAs", { name: who })] : []), t(shared ? "introShared" : "intro")].join(" ")}
              </Dialog.Description>
              <Field key={String(byKey)} label={t(byKey ? "recoveryKey" : shared ? "password" : "encryptionPassword")}>
                <Input ref={focus} value={secret} onChange={(e) => setSecret(e.target.value)} type={byKey ? "text" : "password"} autoComplete={byKey ? "off" : "current-password"} spellCheck={false} className={byKey ? "font-mono" : ""} />
              </Field>
              {!remembered && <Check checked={always} onChange={(e) => setAlways(e.target.checked)}>{t("always")}</Check>}
              {problem && <p role="alert" className="text-xs text-danger">{problem}</p>}
              <Button type="submit" look="primary" disabled={busy}>{t(busy ? "unlocking" : "unlock")}</Button>
              <div className="flex justify-between gap-3 text-xs">
                <button type="button" className={LINK} onClick={() => { setByKey(!byKey); setSecret(""); setProblem(""); }}>{t(byKey ? "usePassword" : "useKey")}</button>
                {who && <button type="button" className={LINK} onClick={() => void signOut()}>{t("signOut")}</button>}
              </div>
            </form>
          </Dialog.Popup>
        </Dialog.Viewport>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** One box for a locked index, whichever request ran into it. */
export function Unlock() {
  const { data } = useQuery(encryptionQuery);
  const met = useTrouble((s) => s.locked);
  return (met || (data?.enabled && !data.unlocked)) && <UnlockBox remembered={data?.remembered ?? true} />;
}
