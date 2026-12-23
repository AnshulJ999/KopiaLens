import { type ComponentProps, useState } from "react";
import { cn } from "./cn";

/** What a tab or a list inside a page or panel opens. Another `id` starts anew and settles in; the first one is just there. */
export function Settling({ id, className, ...rest }: Omit<ComponentProps<"div">, "id"> & { id: string }) {
  const [shown, setShown] = useState({ id, moved: false });
  if (shown.id !== id) setShown({ id, moved: true });
  return <div key={id} {...rest} className={cn(className, shown.moved && "kl-settle")} />;
}
