import { Progress } from "@base-ui/react/progress";
import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import type { ComponentProps, ReactNode } from "react";
import { cn } from "./cn";

/** Facts, one per line: what it is on the left, its value on the right. */
export const Facts = ({ rows, className }: { rows: readonly (readonly [name: string, value: ReactNode])[]; className?: string }) => (
  <dl className={cn("overflow-hidden rounded-md border border-bd text-xs", className)}>
    {rows.map(([name, value]) => (
      <div key={name} className="flex gap-3 border-b border-bd px-2.5 py-1.5 last:border-b-0 odd:bg-surface2">
        <dt className="w-32 shrink-0 text-muted phone:w-24">{name}</dt><dd className="min-w-0 flex-1 break-words tabular-nums">{value}</dd>
      </div>
    ))}
  </dl>
);

/** A note explains a number. */
export const Note = ({ className, ...rest }: ComponentProps<"p">) => <p {...rest} className={cn("text-(length:--fs-xs) leading-normal text-muted", className)} />;

/** A callout changes a decision. Nothing else gets a coloured box. */
export const Callout = ({ danger, className, ...rest }: ComponentProps<"div"> & { danger?: boolean }) => (
  <div {...rest} className={cn("rounded-md border px-2.5 py-1.5 text-xs",
    danger ? "border-danger-bd bg-danger-bg font-medium text-danger" : "border-warn-bd bg-warn-bg text-warn", className)} />
);

/** A field with its name above it. */
export const Field = ({ label, className, children }: { label: ReactNode; className?: string; children: ReactNode }) => (
  <label className={cn("flex flex-col gap-1 text-xs text-muted", className)}>{label}{children}</label>
);
export const Input = ({ className, ...rest }: ComponentProps<"input">) => (
  <input autoComplete="off" {...rest} className={cn("h-[2.125rem] w-full rounded-md border border-bd bg-surface2 px-2 text-(length:--fs-md) text-fg phone:h-10 phone:text-base", className)} />
);
export const Check = ({ children, className, ...rest }: ComponentProps<"input">) => (
  <label className={cn("flex items-center gap-2 text-xs touch:min-h-11", className)}><input type="checkbox" autoComplete="off" {...rest} />{children}</label>
);

/** How far something is: `value` from 0 to 100, or null while nobody can say. */
export const Bar = ({ value, label }: { value: number | null; label: string }) => (
  <Progress.Root value={value} aria-label={label}>
    <Progress.Track className="h-1.5 overflow-hidden rounded-full bg-bd">
      <Progress.Indicator className={cn("h-full rounded-full bg-fg", value === null ? "kl-busy w-[30%]" : "transition-[width] duration-500 ease-out")} />
    </Progress.Track>
  </Progress.Root>
);

/** A few choices side by side, one of them on. */
export function Segments<T extends string>({ value, choices, onChoose, label }: {
  value: T; choices: readonly { id: T; label: string }[]; onChoose: (id: T) => void; label: string;
}) {
  return (
    <RadioGroup value={value} onValueChange={onChoose} aria-label={label} className="inline-flex overflow-hidden rounded-md border border-bd">
      {choices.map((c) => (
        <Radio.Root key={c.id} value={c.id} className="cursor-pointer px-2.5 py-0.5 text-(length:--fs-xs) text-muted -outline-offset-2 hover:bg-hover data-checked:bg-sel data-checked:font-medium data-checked:text-fg touch:py-2.5">{c.label}</Radio.Root>
      ))}
    </RadioGroup>
  );
}
