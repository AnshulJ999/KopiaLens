import { type Permissions, stateOf } from "@/actions/action";
import * as format from "@/format/format";
import { say } from "@/text/text";
import { cellText } from "../cells";
import type { Cell, Tone } from "../columns";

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
    return (status ? span(status.label, `kl-status kl-${status.tone}`, status.tip) : "") + buttons.join("");
  }
  const value = cell.value(row);
  const text = cellText(cell, row);
  if (value === null || value === undefined || typeof value === "symbol") return span(text, "kl-none");
  switch (cell.kind) {
    case "time": {
      const { shown, other } = format.time(value as string | number, cell.fresh, cell.as);
      const mark = cell.mark?.(row);
      return span(shown, "", [other, cell.tip?.(row)].filter(Boolean).join("\n")) + (mark ? ` ${span(mark.label, TONE[mark.tone], mark.tip)}` : "");
    }
    case "pills":
      return (value as readonly { label: string; tone: Tone; tip?: string }[]).map((p) => span(p.label, TONE[p.tone], p.tip)).join("");
    case "bar":
      return `<span class="kl-share"><i style="width:${Math.min(100, Math.max(0, value as number))}%"></i></span>${escape(text)}`;
    case "path": {
      // The start gives way and the last part stays, since that is what tells two paths apart.
      const at = Math.max(text.lastIndexOf("\\"), text.lastIndexOf("/"));
      const [start, end] = at > 0 && at < text.length - 1 ? [text.slice(0, at), text.slice(at)] : [text, ""];
      return `<span class="kl-path" translate="no" title="${escape(text)}"><span${start.length > SHORT ? " class=\"kl-gives\"" : ""}>${escape(start)}</span><b>${escape(end)}</b></span>`;
    }
    case "name":
      return `<span translate="no" title="${escape(text)}">${escape(text)}</span>`;
    case "link":
      return `<button type="button" class="kl-link" tabindex="-1" data-action="open">${escape(text)}</button>`;
    default:
      return escape(text);
  }
}
