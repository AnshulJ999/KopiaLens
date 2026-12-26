import { Progress } from "@base-ui/react/progress";
import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import { Eye as EyeIcon, EyeSlash } from "@phosphor-icons/react";
import { type ComponentProps, type ReactNode, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "./cn";

/** Facts, one per line: what it is on the left, its value on the right. */
export const Facts = ({ rows, className }: { rows: readonly (readonly [name: string, value: ReactNode])[]; className?: string }) => (
  <dl className={cn("overflow-hidden rounded-md border border-bd text-xs", className)}>
    {rows.map(([name, value]) => (
      <div key={name} className="flex gap-3 border-b border-bd px-2.5 py-1.5 last:border-b-0 odd:bg-surface2">
        <dt className="w-32 shrink-0 break-words text-muted phone:w-24">{name}</dt><dd className="min-w-0 flex-1 break-words">{value}</dd>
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

/** A field with its name above it. `quiet`: the name only says what is asked for already. */
export const Field = ({ label, quiet, className, children }: { label: ReactNode; quiet?: boolean; className?: string; children: ReactNode }) => (
  <label className={cn("flex flex-col gap-1 text-xs", quiet ? "text-muted" : "font-medium", className)}>{label}{children}</label>
);
const INPUT = "h-[2.125rem] w-full rounded-md border border-bd bg-surface2 px-2 text-(length:--fs-md) text-fg phone:h-10 phone:text-base";
export const Input = ({ className, ...rest }: ComponentProps<"input">) => (
  rest.type === "password" ? <Secret {...rest} className={className} /> : <input autoComplete="off" {...rest} className={cn(INPUT, className)} />
);
/**
 * A password, with a button that shows it. The button is for the mouse: in a label its name would join
 * the field's. Browsers ignore "off" for passwords and fill in the one for signing in, with its name in
 * the text box before it; a password that isn't for signing in is therefore called a new one.
 */
function Secret({ className, ...rest }: ComponentProps<"input">) {
  const { t } = useTranslation("common");
  const [shown, setShown] = useState(false);
  const Eye = shown ? EyeSlash : EyeIcon;
  return (
    <span className="relative flex w-full">
      <input autoComplete="new-password" {...rest} type={shown ? "text" : "password"} spellCheck={false} className={cn(INPUT, "pr-8 font-normal", className)} />
      <button type="button" tabIndex={-1} aria-hidden title={t(shown ? "hidePassword" : "showPassword")} disabled={!!rest.disabled} onMouseDown={(e) => e.preventDefault()} onClick={() => setShown(!shown)}
        className="absolute inset-y-0 right-1 grid w-7 place-items-center rounded text-muted hover:text-fg touch:w-10"><Eye size={15} /></button>
    </span>
  );
}
export const TextArea = ({ className, ...rest }: ComponentProps<"textarea">) => (
  <textarea autoComplete="off" {...rest} className={cn("w-full resize-y rounded-md border border-bd bg-surface2 px-2 py-1.5 text-(length:--fs-md) font-normal text-fg phone:text-base", className)} />
);
/**
 * An input that passes on what was typed once the typing stops, with Enter, or when it is left. While
 * it has the focus it shows the text as it was typed, whatever was made of it: a comma at the end must
 * not vanish because someone thought about the next word.
 */
export function LateInput({ value, onCommit, onEnter, wait = 350, onKeyDown, ...rest }: Omit<ComponentProps<"input">, "value" | "onChange" | "onBlur"> & {
  value: string; onCommit: (text: string) => void; /** After Enter has passed on the text. */ onEnter?: () => void; wait?: number;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const [known, setKnown] = useState(value);
  const [isPassed, setIsPassed] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  if (value !== known) {
    setKnown(value);
    setIsPassed(false);
    // Something else changed it, so that is what holds now.
    if (!isPassed) setTyped(null);
  }
  const pass = (text: string) => {
    clearTimeout(timer.current);
    if (text === value) return;
    setIsPassed(true);
    onCommit(text);
  };
  return (
    <Input {...rest} value={typed ?? value}
      onBlur={() => {
        if (typed === null) return;
        pass(typed);
        setTyped(null);
      }}
      onKeyDown={(e) => {
        onKeyDown?.(e);
        if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
        if (typed !== null) pass(typed);
        onEnter?.();
      }}
      onChange={(e) => {
        const text = e.target.value;
        setTyped(text);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => pass(text), wait);
      }} />
  );
}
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

/** A control with its name above it. */
export const Named = ({ label, tip, children }: { label: string; tip?: string | undefined; children: ReactNode }) => (
  <div className="min-w-0"><p title={tip} className="mb-1 text-(length:--fs-xs) font-medium">{label}</p>{children}</div>
);

const CHIP = "tap inline-flex cursor-pointer items-center rounded-full border border-bd bg-surface px-2 py-px text-(length:--fs-xs) text-muted hover:bg-hover data-checked:border-fg data-checked:bg-sel data-checked:font-medium data-checked:text-fg data-disabled:cursor-default data-disabled:opacity-45 touch:py-1.5";
/** One of several, where there may be too many to stand in one row. */
export const Chips = ({ value, choices, onChoose, label }: { value: string; choices: readonly { id: string; label: string }[]; onChoose: (id: string) => void; label: string }) => (
  <RadioGroup value={value} onValueChange={(next) => onChoose(String(next))} aria-label={label} className="flex flex-wrap gap-1 touch:gap-2">
    {choices.map((c) => <Radio.Root key={c.id} value={c.id} className={CHIP}><span className="break-all">{c.label}</span></Radio.Root>)}
  </RadioGroup>
);

/** A few choices side by side, one of them on. `tall`: as high as the buttons beside it, or as a form's. */
export function Segments<T extends string>({ value, choices, onChoose, label, tall, ...rest }: {
  value: T; choices: readonly { id: T; label: ReactNode; tip?: string | undefined; off?: boolean }[]; onChoose: (id: T) => void; label: string; tall?: boolean | "form"; title?: string | undefined; "data-testid"?: string | undefined;
}) {
  return (
    <RadioGroup {...rest} value={value} onValueChange={onChoose} aria-label={label} className={cn("inline-flex overflow-hidden rounded-md border border-bd", tall ? "h-(--ctl-h) shrink-0 bg-surface" : "max-w-full flex-wrap", tall === "form" && "h-8 phone:h-10 [&>*]:text-(length:--fs-md)")}>
      {choices.map((c) => (
        <Radio.Root key={c.id} value={c.id} disabled={!!c.off} title={c.tip} className={cn("inline-flex cursor-pointer items-center gap-1 px-2.5 py-0.5 whitespace-nowrap -outline-offset-2 hover:bg-hover data-checked:bg-sel data-checked:font-medium data-checked:text-fg data-disabled:cursor-default data-disabled:opacity-45 touch:py-2.5",
          tall === true ? "text-xs" : "text-(length:--fs-xs) text-muted")}>{c.label}</Radio.Root>
      ))}
    </RadioGroup>
  );
}
