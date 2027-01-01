import { type Permissions, stateOf } from "@/actions/action";
import * as format from "@/format/format";
import { separatorOf } from "@/format/paths";
import { say } from "@/text/text";
import { cellText } from "../cells";
import { type Branch, type Cell, FAILED, type Pill, type PlainRow, type Tone } from "../columns";
import { itemIconMarkup } from "@/ui/icons/fileIcon";

/** Every text from the outside passes through here before it becomes markup. */
export const escape = (text: string): string =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const span = (text: string, className: string, title?: string): string =>
  `<span class="${className}"${title ? ` title="${escape(title)}"` : ""}>${escape(text)}</span>`;

const TONE: Record<Tone, string> = {
  neutral: "kl-pill", ok: "kl-pill kl-ok", warn: "kl-pill kl-warn", danger: "kl-pill kl-danger", accent: "kl-pill kl-accent",
};

/** The start of a path up to this long is never cut: "C:", "/home". */
const SHORT = 5;

const AROUND = 2 * Math.PI * 6; // the circle's line, in its own units
const TURN = 1800; // ms: long enough that a row drawn again every few seconds never seems to jump

/** Fills as the work goes on and breathes meanwhile; turns when there is no telling how far it is. */
function circle(progress: number | null): string {
  const phase = `animation-delay:-${Date.now() % TURN}ms`;
  const line = progress === null ? `stroke-dasharray="10 ${(AROUND - 10).toFixed(1)}"` : `stroke-dasharray="${((AROUND * progress) / 100).toFixed(1)} ${AROUND.toFixed(1)}"`;
  return `<svg class="kl-circle${progress === null ? " kl-turns" : ""}" style="${phase}" viewBox="0 0 16 16" aria-hidden="true"><circle cx="8" cy="8" r="6"/><circle cx="8" cy="8" r="6" ${line}/></svg>`;
}

const pill = (p: Pill) => span(p.label, p.as ? `kl-as-${p.as}` : p.badge ? `kl-pill kl-rt kl-rt-${p.badge}` : TONE[p.tone], p.tip);
const DOWN = '<svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="M213.66,101.66l-80,80a8,8,0,0,1-11.32,0l-80-80A8,8,0,0,1,53.66,90.34L128,164.69l74.34-74.35a8,8,0,0,1,11.32,11.32Z"/></svg>';
/** A pill with an arrow in it, since a click on it opens something. */
const opening = (p: Pill) => (p.as ? pill(p) : pill(p).replace(/<\/span>$/, `${DOWN}</span>`));
const CARET = '<svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="M181.66,133.66l-80,80a8,8,0,0,1-11.32-11.32L164.69,128,90.34,53.66a8,8,0,0,1,11.32-11.32l80,80A8,8,0,0,1,181.66,133.66Z"/></svg>';

/** Opens and closes what is under a row; the rows without anything keep its room. */
const caret = (branch: Branch): string => (branch === null ? '<span class="kl-branch"></span>'
  : `<button type="button" class="kl-branch" tabindex="-1" data-action="branch" aria-expanded="${String(branch !== "closed")}">${branch === "loading" ? circle(null) : CARET}</button>`);

/** A row that is only a line of text. */
export const drawPlain = ({ text, icon, run }: PlainRow): string =>
  `<span class="kl-plain${run ? " kl-runs" : ""}">${icon === "up" ? '<svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="M205.66,117.66a8,8,0,0,1-11.32,0L136,59.31V216a8,8,0,0,1-16,0V59.31L61.66,117.66a8,8,0,0,1-11.32-11.32l72-72a8,8,0,0,1,11.32,0l72,72A8,8,0,0,1,205.66,117.66Z"/></svg>' : ""}${escape(text)}</span>`;

/** The start gives way and the last part stays, since that is what tells two paths apart. */
function drawPath(text: string): string {
  const at = text.lastIndexOf(separatorOf(text));
  const [start, end] = at > 0 && at < text.length - 1 ? [text.slice(0, at), text.slice(at)] : [text, ""];
  return `<span class="kl-path" translate="no" title="${escape(text)}"><span${start.length > SHORT ? " class=\"kl-gives\"" : ""}>${escape(start)}</span><b>${escape(end)}</b></span>`;
}

const CHECK = "M229.66,77.66l-128,128a8,8,0,0,1-11.32,0l-56-56a8,8,0,0,1,11.32-11.32L96,188.69,218.34,66.34a8,8,0,0,1,11.32,11.32Z";
const OUT = "M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm88,104a87.56,87.56,0,0,1-20.41,56.28L71.72,60.4A88,88,0,0,1,216,128ZM40,128A87.56,87.56,0,0,1,60.41,71.72L184.28,195.6A88,88,0,0,1,40,128Z";
/** In or left out, at a glance. */
const sign = (isIn: boolean): string =>
  `<span class="kl-sign kl-is-${isIn ? "ok" : "danger"}"><svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="${isIn ? CHECK : OUT}"/></svg></span>`;

const SIGNS = {
  clock: "M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm64-88a8,8,0,0,1-8,8H128a8,8,0,0,1-8-8V72a8,8,0,0,1,16,0v48h48A8,8,0,0,1,192,128Z",
  warning: "M236.8,188.09,149.35,36.22h0a24.76,24.76,0,0,0-42.7,0L19.2,188.09a23.51,23.51,0,0,0,0,23.72A24.35,24.35,0,0,0,40.55,224h174.9a24.35,24.35,0,0,0,21.33-12.19A23.51,23.51,0,0,0,236.8,188.09ZM222.93,203.8a8.5,8.5,0,0,1-7.48,4.2H40.55a8.5,8.5,0,0,1-7.48-4.2,7.59,7.59,0,0,1,0-7.72L120.52,44.21a8.75,8.75,0,0,1,15,0l87.45,151.87A7.59,7.59,0,0,1,222.93,203.8ZM120,144V104a8,8,0,0,1,16,0v40a8,8,0,0,1-16,0Zm20,36a12,12,0,1,1-12-12A12,12,0,0,1,140,180Z",
} as const;
/** What a time says besides itself, such as "overdue": the word, or a sign that has it as its name. */
function drawMark({ sign: name, label, tone, tip }: Pill): string {
  if (!name) return ` ${span(label, TONE[tone], tip)}`;
  const said = [label, tip].filter(Boolean).join(": ");
  return `<span class="kl-mark kl-${tone}" role="img" aria-label="${escape(label)}" title="${escape(said)}"><svg viewBox="0 0 256 256" fill="currentColor" aria-hidden="true"><path d="${SIGNS[name]}"/></svg></span>`;
}

/** A cell as markup, for engines whose cells are text. */
export function draw<Row>(cell: Cell<Row>, row: Row, may: Permissions): string {
  if (cell.kind === "actions") {
    const status = cell.status?.(row);
    const buttons = cell.actions.map((a) => {
      const state = stateOf(a, [row], may);
      if (!state.shown) return "";
      return `<button type="button" class="kl-row-button" tabindex="-1" data-action="${escape(a.id)}"`
        + `${state.reason === null ? "" : ` disabled title="${escape(state.reason)}"`}>${escape(say(a.label([row])))}</button>`;
    });
    if (!status) return buttons.join("");
    const said = `<span class="kl-status kl-${status.tone}"${status.tip ? ` title="${escape(status.tip)}"` : ""}>${status.progress === undefined ? "" : circle(status.progress)}${escape(status.label)}</span>`;
    return said + buttons.join("");
  }
  const value = cell.value(row);
  const text = cellText(cell, row);
  if (value === FAILED) return span(text, "kl-failed", say({ key: "format:failedTip" }));
  if (value === null || value === undefined || typeof value === "symbol") return span(text, "kl-none", ...(typeof value === "symbol" ? [say({ key: "format:notYetTip" })] : []));
  switch (cell.kind) {
    case "time": {
      if (cell.day) return escape(text);
      const { shown, other } = format.time(value as string | number, cell.fresh, cell.as);
      const mark = cell.mark?.(row);
      const flag = cell.flag?.(row);
      const tip = [other, flag?.tip, cell.tip?.(row)].filter(Boolean).join("\n");
      const time = flag?.open ? `<button type="button" class="kl-flag" tabindex="-1" data-action="flag" aria-haspopup="dialog" title="${escape(tip)}">${escape(shown)}</button>` : span(shown, flag ? "kl-flag" : "", tip);
      return time + (mark ? drawMark(mark) : "");
    }
    case "pills": {
      const more = cell.more?.(row);
      const opens = !!cell.open?.(row);
      const marks = (value as readonly Pill[]).map(opens ? opening : pill).join("") + (more ? span(more, "kl-more") : "");
      return opens && marks ? `<button type="button" class="kl-opens" tabindex="-1" data-action="opens" aria-haspopup="dialog">${marks}</button>` : marks;
    }
    case "bar":
      return `<span class="kl-share"><i style="width:${Math.min(100, Math.max(0, value as number))}%"></i></span>${escape(text)}`;
    case "path":
      return cell.mark ? `<span class="kl-name">${sign(cell.mark(row))}${drawPath(text)}</span>` : drawPath(text);
    case "name": {
      const level = cell.level?.(row) ?? 0;
      const note = cell.note?.(row);
      const mark = cell.pill?.(row);
      const branch = cell.branch?.(row);
      return `<span class="kl-name"${level ? ` style="--level:${level}"` : ""}>${branch === undefined ? "" : caret(branch)}${cell.bare?.(row) ? "" : itemIconMarkup(text, cell.folder(row))}`
        + `${text.lastIndexOf(separatorOf(text)) > 0 ? drawPath(text) : `<span class="kl-name-text" translate="no" title="${escape(text)}">${escape(text)}</span>`}${mark ? pill(mark) : ""}${note ? span(`· ${note}`, "kl-note") : ""}</span>`;
    }
    case "link":
      return `<button type="button" class="kl-link" tabindex="-1" data-action="link">${escape(text)}</button>`;
    default: {
      const tone = "tone" in cell ? cell.tone?.(row) : undefined;
      const tip = "tip" in cell ? cell.tip?.(row) : undefined;
      const strong = "strong" in cell && cell.strong;
      const before = "before" in cell ? cell.before?.(row).map(pill).join("") ?? "" : "";
      return before + (tone || tip || strong ? span(text, `${tone ? `kl-is-${tone}` : ""}${strong ? " kl-strong" : ""}`, tip ?? undefined) : escape(text));
    }
  }
}
