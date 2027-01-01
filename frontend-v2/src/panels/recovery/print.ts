import { i18next } from "@/text/i18n";

const escaped = (text: string): string => text.replace(/[&<>]/g, (c) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : "&gt;"));

/** A page with the key and what it opens, for the printer. No password is on it. */
export function printKey(key: string, { names, hasApp, day }: { names: readonly string[]; hasApp: boolean; day: string }): void {
  const t = i18next.getFixedT(null, "recovery");
  const opens = [...(hasApp ? [t("print.app")] : []), ...names].map((n) => `<li>${escaped(n)}</li>`).join("");
  const frame = document.createElement("iframe");
  frame.setAttribute("aria-hidden", "true");
  frame.style.cssText = "position:fixed;width:0;height:0;border:0";
  frame.srcdoc = `<!doctype html><title>${escaped(t("print.title"))}</title><style>body{font:14px/1.5 system-ui,sans-serif;margin:48px;color:#000}h1{font-size:20px}b{display:block;font:600 22px/1.8 ui-monospace,Consolas,monospace;border:1px solid #000;padding:14px;text-align:center}</style>
<h1>${escaped(t("print.title"))}</h1><p>${escaped(t("print.made", { day }))}</p><b>${escaped(key)}</b><p>${escaped(t("print.opens"))}</p><ul>${opens}</ul><p>${escaped(t("print.how"))} ${escaped(t("print.cloud"))}</p><p>${escaped(t("print.safe"))}</p>`;
  frame.onload = () => {
    const page = frame.contentWindow;
    if (!page) return;
    page.onafterprint = () => frame.remove();
    page.focus();
    page.print();
  };
  document.body.append(frame);
}
