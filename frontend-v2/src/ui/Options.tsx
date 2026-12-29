import { Radio } from "@base-ui/react/radio";
import { RadioGroup } from "@base-ui/react/radio-group";
import type { Icon } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { cn } from "./cn";

export interface Option<T extends string> {
  id: T;
  name: string;
  about?: string | undefined;
  icon?: Icon;
  /** Beside the name. */
  mark?: ReactNode;
  more?: ReactNode;
}

const COLUMNS = { two: "@xl:grid-cols-2", three: "@lg:grid-cols-3" };

/** A few choices as cards, one of them taken, where each needs a sentence. They follow the width of the `@container` around them. */
export function Options<T extends string>({ value, label, choices, columns = "two", className, onChoose }: {
  value: T | null; label: string; choices: readonly Option<T>[]; columns?: keyof typeof COLUMNS; className?: string; onChoose: (id: T) => void;
}) {
  return (
    <RadioGroup value={value} onValueChange={(next) => onChoose(next as T)} aria-label={label} className={cn("grid gap-2", COLUMNS[columns], className)}>
      {choices.map(({ id, name, about, icon: Icon, mark, more }) => (
        <Radio.Root key={id} value={id} data-testid={`option-${id}`}
          className={cn("cursor-pointer rounded-md border border-bd px-3 py-2 text-left hover:bg-hover data-checked:border-fg data-checked:bg-sel data-checked:shadow-[inset_0_0_0_1px_var(--fg)]", Icon && "flex items-start gap-2.5")}>
          {Icon && <Icon size={17} className="mt-0.5 shrink-0 text-muted" />}
          <span className="block min-w-0">
            <span className="block text-sm font-medium">{name}{mark && <>{" "}<span className="inline-block align-middle">{mark}</span></>}</span>
            {about && <span className="block text-xs wrap-anywhere text-muted">{about}</span>}
            {more}
          </span>
        </Radio.Root>
      ))}
    </RadioGroup>
  );
}
