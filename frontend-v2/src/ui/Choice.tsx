import { CaretDown } from "@phosphor-icons/react";
import { Button } from "./Button";
import { cn } from "./cn";
import { DropMenu } from "./menu/DropMenu";

/** One of a few, in a form: shows the one that is chosen and opens the list. */
export function Choice<T extends string>({ label, value, choices, onChoose, className }: {
  label: string; value: T; choices: readonly { id: T; label: string }[]; onChoose: (id: T) => void; className?: string;
}) {
  return (
    <DropMenu
      entries={choices.map(({ id, label: name }) => ({ id, label: name, checked: id === value, run: () => onChoose(id) }))}
      button={(
        <Button aria-label={label} className={cn("h-[2.125rem] justify-between bg-surface2 phone:h-10", className)}>
          <span className="truncate">{choices.find((c) => c.id === value)?.label ?? value}</span><CaretDown size={12} className="text-muted" />
        </Button>
      )}
    />
  );
}
