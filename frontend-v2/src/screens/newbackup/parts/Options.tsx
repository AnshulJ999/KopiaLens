import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import type { ReactNode } from "react";
import { cn } from "@/ui/cn";

/** A few choices as cards, one of them taken, where each needs a sentence. */
export function Options<T extends string>({ value, label, choices, onChoose }: {
  value: T; label: string; choices: readonly { id: T; name: string; about: string; more?: ReactNode }[]; onChoose: (id: T) => void;
}) {
  return (
    <RadioGroup value={value} onValueChange={(next) => onChoose(next as T)} aria-label={label} className="grid gap-2 @xl:grid-cols-2">
      {choices.map((c) => (
        <Radio.Root key={c.id} value={c.id} data-testid={`option-${c.id}`}
          className={cn("cursor-pointer rounded-md border border-bd px-3 py-2 text-left hover:bg-hover data-checked:border-fg data-checked:bg-sel data-checked:shadow-[inset_0_0_0_1px_var(--fg)]")}>
          <span className="block text-sm font-medium">{c.name}</span>
          <span className="block text-xs text-muted">{c.about}</span>
          {c.more}
        </Radio.Root>
      ))}
    </RadioGroup>
  );
}
