import { Popover } from "@base-ui/react/popover";
import { Question } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useDesign } from "@/look/design";
import { cn } from "./cn";

/** "?" beside something that needs a word of explanation: on hover, on a click and on a tap. */
export function Help({ children, className }: { children: ReactNode; className?: string }) {
  const { t } = useTranslation("common");
  const plain = useDesign<"circle" | "icon">("help", "circle") === "icon";
  return (
    <Popover.Root>
      <Popover.Trigger openOnHover delay={250} aria-label={t("help")} className={cn("tap grid shrink-0 place-items-center rounded-full text-muted hover:text-fg",
        plain ? "size-5" : "size-[0.9375rem] border border-bd bg-surface text-[0.625rem] leading-none font-semibold hover:border-fg", className)}>
        {plain ? <Question size={16} /> : "?"}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" sideOffset={6} collisionPadding={8} className="z-[70]">
          <Popover.Popup className="kl-pop max-w-72 rounded-lg border border-bd bg-surface px-3 py-2 text-xs leading-relaxed shadow-lg outline-none">{children}</Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
