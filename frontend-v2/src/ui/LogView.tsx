import { useLayoutEffect, useRef } from "react";
import { cn } from "./cn";

const TIMED = /^(\d\d:\d\d:\d\d) (.*)$/s;
const AT_THE_END = 24;

/** Counts of nothing ("0 errors", "errors=0") are taken out first, so only a real problem is coloured. */
const isProblem = (line: string): boolean =>
  /\b(error|warn|unable|failed|cannot|abort|timed out|traceback)/i.test(line.replace(/\b(0|no)\s+(failed|failures|errors?|warnings?)\b|\b(errors?|warnings?|failed)\s*[=:]\s*0\b/gi, ""));

/** One line: its time, if it has one, and its words. With `details`, what comes after a tab is kopia's small print. */
function Line({ line, details }: { line: string; details: boolean }) {
  const [, time = "", text = line] = TIMED.exec(line) ?? [];
  const at = details ? text.indexOf("\t") : -1;
  const said = at < 0 ? text : text.slice(0, at);
  return (
    <div>
      {time && <span className="text-term-dim">{time} </span>}
      <span className={cn(isProblem(said) && "text-warn")}>{said}{at >= 0 && <span className="text-term-dim"> {text.slice(at + 1)}</span>}</span>
    </div>
  );
}

/** Output as it arrives. It follows the newest line until the user scrolls up, and again once they are back at the end. */
export function LogView({ lines, empty, details = false, className }: { lines: readonly string[]; empty: string; details?: boolean; className?: string }) {
  const box = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    if (following.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  });
  return (
    <div
      ref={box}
      role="log"
      translate="no"
      onScroll={({ currentTarget: el }) => { following.current = el.scrollHeight - el.scrollTop - el.clientHeight < AT_THE_END; }}
      className={cn("overflow-auto rounded-md border border-bd bg-term px-2.5 py-2 font-mono text-(length:--fs-xs) leading-relaxed break-all whitespace-pre-wrap text-term-fg", className)}
    >
      {lines.length === 0 && <span className="text-term-dim">{empty}</span>}
      {lines.map((line, i) => (
        // Lines are only ever added at the end.
        // oxlint-disable-next-line react/no-array-index-key
        <Line key={i} line={line} details={details} />
      ))}
    </div>
  );
}
