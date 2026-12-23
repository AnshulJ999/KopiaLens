import type { Icon } from "@phosphor-icons/react";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";

/** `primary` is the one thing a screen is there for; `danger` deletes and says how much; `quiet` is on the side. */
export type ButtonLook = "normal" | "primary" | "danger" | "danger-line" | "quiet";

const LOOKS: Record<ButtonLook, string> = {
  normal: "border-bd bg-surface hover:bg-hover",
  primary: "border-primary bg-primary font-medium text-primary-fg",
  danger: "border-danger-solid bg-danger-solid font-medium text-white",
  "danger-line": "border-danger-bd bg-surface text-danger hover:bg-hover",
  quiet: "border-transparent text-muted hover:bg-hover hover:text-fg",
};

interface Props extends ComponentProps<"button"> {
  look?: ButtonLook;
  icon?: Icon;
}

export const Button = ({ look = "normal", icon: Icon, className, children, ...rest }: Props) => (
  <button type="button" {...rest}
    className={cn("tap inline-flex h-(--ctl-h) shrink-0 items-center justify-center gap-1.5 rounded-md border px-2.5 text-(length:--fs-sm) whitespace-nowrap transition-colors disabled:cursor-default disabled:opacity-45", LOOKS[look], className)}>
    {Icon && <Icon size={15} />}{children}
  </button>
);

/** A button that is only an icon; `label` is its name and its tooltip. */
export const IconButton = ({ icon: Icon, label, look = "quiet", className, size = 16, ...rest }: Omit<Props, "icon" | "children"> & { icon: Icon; label: string; size?: number }): ReactNode => (
  <Button look={look} title={label} aria-label={label} {...rest} className={cn("w-(--ctl-h) px-0", className)}><Icon size={size} /></Button>
);
