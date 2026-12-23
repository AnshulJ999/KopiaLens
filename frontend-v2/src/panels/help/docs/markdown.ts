import { Marked } from "marked";
import { appUrl } from "@/boot";
import { headingId } from "./pages";

const safe = (text: string): string => text.replace(/[&<>"']/g, (c) => `&#${String(c.charCodeAt(0))};`);

const PAGE = /^([\w.-]+)\.md(?:#(.*))?$/;
const SECTION = /^#(.*)$/;

/**
 * A documentation page as HTML. A link to another page or heading carries `data-page` and
 * `data-section`, which the reader follows itself. A screenshot that isn't there yet is a box with its
 * name, and `x-dark.png` stands in for `x.png` in a dark theme.
 */
export function toHtml(markdown: string, { files, dark }: { files: readonly string[]; dark: boolean }): string {
  const marked = new Marked({
    gfm: true,
    renderer: {
      heading({ tokens, depth, text }) {
        return `<h${String(depth)} id="doc-${headingId(text)}">${this.parser.parseInline(tokens)}</h${String(depth)}>`;
      },
      link({ href, title, tokens }) {
        const words = this.parser.parseInline(tokens);
        const tip = title ? ` title="${safe(title)}"` : "";
        const [, page, inPage = ""] = PAGE.exec(href) ?? [];
        if (page) return `<a href="#" data-page="${safe(page)}" data-section="${safe(inPage)}"${tip}>${words}</a>`;
        const section = SECTION.exec(href)?.[1];
        if (section !== undefined) return `<a href="#" data-section="${safe(section)}"${tip}>${words}</a>`;
        return `<a href="${safe(href)}" target="_blank" rel="noopener"${tip}>${words}</a>`;
      },
      image({ href, text }) {
        if (/^https?:/.test(href)) return `<img src="${safe(href)}" alt="${safe(text)}">`;
        if (!files.includes(href)) return `<span class="kl-doc-missing">${safe(text)}</span>`;
        const inDark = href.replace(/(\.\w+)$/, "-dark$1");
        const file = dark && files.includes(inDark) ? inDark : href;
        return `<img src="${appUrl("/api/help/docs/file")}?path=${encodeURIComponent(file)}" alt="${safe(text)}">`;
      },
    },
  });
  return marked.parse(markdown, { async: false });
}
