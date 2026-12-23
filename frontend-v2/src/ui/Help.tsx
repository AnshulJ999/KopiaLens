import { Popover } from "@base-ui/react/popover";
import { Question } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { useDesign } from "@/look/design";
import { showDocs } from "@/panels/help/openDocs";
import { cn } from "./cn";

/** The look of every "?", chosen in one place. */
function useMark() {
  const plain = useDesign<"circle" | "icon">("help", "circle") === "icon";
  return { plain, look: cn("tap grid shrink-0 place-items-center rounded-full text-muted hover:text-fg", plain ? "size-5" : "size-[0.9375rem] border border-bd bg-surface text-[0.625rem] leading-none font-semibold hover:border-fg") };
}

/** "?" that opens a page of the documentation. */
export function HelpButton({ label, onClick }: { label: string; onClick: () => void }) {
  const { plain, look } = useMark();
  return <button type="button" title={label} aria-label={label} onClick={onClick} className={look}>{plain ? <Question size={16} /> : "?"}</button>;
}

const canHover = (): boolean => matchMedia("(hover: hover)").matches;

/**
 * "?" beside something that needs a word of explanation: on hover, on a click and on a tap. With `docs`,
 * the page of the documentation about it ("search", or a part of it, "search#sorting"), a click opens
 * that page; where nothing hovers, the explanation leads to it.
 */
export function Help({ children, docs, className }: { children: ReactNode; docs?: string | undefined; className?: string }) {
  const { t } = useTranslation(["common", "help"]);
  const { plain, look } = useMark();
  const [open, setOpen] = useState(false);
  const read = () => {
    setOpen(false);
    const [page, section] = docs?.split("#") ?? [];
    showDocs(page, section);
  };
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger openOnHover delay={250} aria-label={t("common:help")} data-docs={docs} className={cn(look, className)}
        onClick={(e) => {
          if (!docs || !canHover()) return;
          // Told of the click, the pop-up would count as opened by it and no longer show on hover.
          e.preventBaseUIHandler();
          read();
        }}>
        {plain ? <Question size={16} /> : "?"}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" sideOffset={6} collisionPadding={8} className="z-[70]">
          <Popover.Popup className="kl-pop max-w-72 rounded-lg border border-bd bg-surface px-3 py-2 text-xs leading-relaxed shadow-lg outline-none">{children}{docs && <button type="button" className="tap mt-1 block text-link underline underline-offset-2" onClick={read}>{t("help:readMore")}</button>}</Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
