import { useState } from "react";
import type { Place } from "@/address/places";
import { cn } from "@/ui/cn";
import { Screen } from "./Screen";
import { TabOpen } from "./tabOpen";

/**
 * How many tabs stay ready behind the open one. Building a large table again is what makes a return
 * slow on a weak computer; keeping every tab would make each window resize and update slow instead.
 */
const KEPT_READY = 2;

const nameOf = ({ repo, tab }: Place) => `${repo}/${tab}`;

/** Shows the open tab and keeps the ones used just before it, with their scroll and selection. */
export function TabHost({ open }: { open: Place }) {
  const [recent, setRecent] = useState<Place[]>([open]);
  let shown = recent;
  if (nameOf(recent[0] as Place) !== nameOf(open)) {
    shown = [open, ...recent.filter((p) => nameOf(p) !== nameOf(open))].slice(0, KEPT_READY + 1);
    setRecent(shown);
  }
  // In a fixed order: moving an element in the page would reset its scroll.
  const inOrder = shown.toSorted((a, b) => nameOf(a).localeCompare(nameOf(b)));
  return (
    <div className="relative h-full">
      {inOrder.map((place) => {
        const isOpen = nameOf(place) === nameOf(open);
        return (
          <div
            key={nameOf(place)}
            aria-hidden={!isOpen}
            inert={!isOpen}
            // The browser keeps what it drew but does no work for it until it shows again.
            className={cn("absolute inset-0", !isOpen && "invisible [content-visibility:hidden]")}
          >
            <TabOpen value={isOpen}><Screen place={place} /></TabOpen>
          </div>
        );
      })}
    </div>
  );
}
