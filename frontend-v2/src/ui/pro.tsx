import { Popover } from "@base-ui/react/popover";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { create } from "zustand";
import { queryClient } from "@/data/client";
import { appQuery } from "@/data/app";
import { licenceQuery, usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { Button } from "./Button";

interface Asked { feature: string; from: Element | null }
const useAsked = create<{ asked: Asked | null }>()(() => ({ asked: null }));

/** Says what Pro would give, beside the button that was clicked. */
export function showPro(feature: string): void {
  const { activeElement } = document;
  useAsked.setState({ asked: { feature, from: activeElement === document.body ? null : activeElement } });
}

/** True when this licence has the feature, or the repository is sample data. Otherwise says what Pro would give. `repo` is empty for what belongs to the whole app. */
export function proAllows(feature: string, repo: string): boolean {
  const locked = queryClient.getQueryData(licenceQuery.queryKey)?.locked?.includes(feature);
  if (!locked || queryClient.getQueryData(appQuery.queryKey)?.repos.find((r) => r.id === repo)?.demo) return true;
  showPro(feature);
  return false;
}

const MARK = "inline-block shrink-0 rounded-[5px] border border-accent-bd bg-accent-bg px-[5px] py-px text-[0.59375rem] leading-[1.3] font-bold tracking-[.05em] text-accent in-[.bg-danger-solid]:border-white/40 in-[.bg-danger-solid]:bg-white/20 in-[.bg-danger-solid]:text-white in-[.bg-primary]:border-current in-[.bg-primary]:bg-transparent in-[.bg-primary]:text-current";

/** The mark of something Pro on a button or menu entry. */
export function ProTag() {
  const { t } = useTranslation("common");
  const { data: hint } = useQuery({ ...licenceQuery, select: (l) => !!l.demo_hint || !!l.demo });
  return <span title={hint ? t("pro.demoTip") : undefined} className={MARK}>PRO</span>;
}

/** The mark, where this licence doesn't include the feature. */
export function ProMark({ feature, repo }: { feature: string | undefined; repo: string }) {
  const { markedFeatures } = usePermissions(repo);
  return feature && markedFeatures.has(feature) ? <ProTag /> : null;
}

const CENTRE = { getBoundingClientRect: () => new DOMRect(window.innerWidth / 2, 120, 0, 0) };

/** What Pro would give, opened by `proAllows`. `onEnter`: the way to enter a licence. */
export function ProNotice({ onEnter }: { onEnter: () => void }) {
  const { t } = useTranslation("common");
  const asked = useAsked((s) => s.asked);
  const { data: licence } = useQuery(licenceQuery);
  const ended = licence?.state === "expired" ? licence.expires : undefined;
  const close = () => useAsked.setState({ asked: null });
  return (
    <Popover.Root open={asked !== null} onOpenChange={(open) => { if (!open) close(); }}>
      <Popover.Portal>
        <Popover.Positioner anchor={asked?.from ?? CENTRE} side="top" align="end" sideOffset={8} collisionPadding={16} className="z-[70]">
          <Popover.Popup data-testid="pro-notice" className="kl-pop w-[18.75rem] rounded-lg border border-bd bg-surface p-3.5 text-(length:--fs-sm) shadow-xl outline-none">
            <Popover.Title className="flex items-center gap-2 font-semibold"><ProTag />{ended ? t("pro.ended", { when: format.day(ended) }) : t("pro.title")}</Popover.Title>
            <p className="mt-1.5 leading-relaxed text-muted">{t("pro.line", { what: (asked && licence?.features?.[asked.feature]) || t("pro.needed") })}</p>
            <div className="mt-3 flex justify-end gap-2">
              <Button look="quiet" onClick={() => { close(); onEnter(); }}>{t("pro.enter")}</Button>
              <Button look="primary" onClick={() => { close(); window.open(licence?.pricing_url, "_blank", "noopener"); }}>{t(ended ? "pro.renew" : "pro.plans")}</Button>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
