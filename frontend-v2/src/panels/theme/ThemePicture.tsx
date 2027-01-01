import type { Picture } from "@/look/paint";
import { cn } from "@/ui/cn";

const Line = ({ colour, className }: { colour: string; className: string }) => <span className={cn("h-[3px] rounded-full", className)} style={{ background: colour }} />;

/** KopiaLens in small: its header with the main button, the tabs, and a table with a selected row. */
function Page({ of }: { of: Picture }) {
  return (
    <span className="flex h-full min-w-0 flex-1 flex-col" style={{ background: of.page }}>
      <span className="flex h-3 items-center gap-1 px-1.5" style={{ background: of.header }}>
        <Line colour={of.text} className="w-4" /><span className="ml-auto h-1.5 w-3.5 rounded-[2px]" style={{ background: of.button }} />
      </span>
      <span className="flex h-2.5 items-center gap-1 border-b px-1.5" style={{ background: of.strip, borderColor: of.line }}>
        {of.isLined ? <span className="flex h-full w-4 items-end"><Line colour={of.tab} className="h-[2px] w-full" /></span> : <span className="h-1.5 w-4 rounded-[2px]" style={{ background: of.tab }} />}
        <Line colour={of.text} className="w-3" /><Line colour={of.text} className="w-3" />
      </span>
      <span className="m-1.5 flex flex-1 flex-col overflow-hidden rounded-[2px] border" style={{ background: of.card, borderColor: of.line }}>
        <span className="h-2" style={{ background: of.cols }} />
        {[false, true, false].map((isMarked, i) => (
          <span key={String(i)} className="flex flex-1 items-center border-b px-1 last:border-b-0" style={{ borderColor: of.line, ...(isMarked && { background: of.mark }) }}><Line colour={of.text} className={i % 2 ? "w-1/2" : "w-2/3"} /></span>
        ))}
      </span>
    </span>
  );
}

/** What a theme looks like. Two of them stand side by side. */
export const ThemePicture = ({ of }: { of: readonly Picture[] }) => (
  <span aria-hidden className="flex h-16 overflow-hidden rounded border border-bd">{of.map((one, i) => <Page key={String(i)} of={one} />)}</span>
);
