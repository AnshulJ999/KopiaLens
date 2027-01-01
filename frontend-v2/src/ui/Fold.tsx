import { type ReactNode, useState } from "react";

/** Opens and closes over a moment. What is folded away is taken off the page. A plain `<details>` moves the same way. */
export function Fold({ open, children }: { open: boolean; children: ReactNode }) {
  const [kept, setKept] = useState(open);
  if (open && !kept) setKept(true);
  return (
    <div className="kl-fold" data-open={open || undefined} onTransitionEnd={(e) => { if (e.target === e.currentTarget && !open) setKept(false); }}>
      <div inert={!open}>{kept && children}</div>
    </div>
  );
}
