import { useQuery } from "@tanstack/react-query";
import { Lexer, type Token, type Tokens } from "marked";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { changesQuery } from "@/data/help";
import * as format from "@/format/format";
import { Callout, Note } from "@/ui/parts";

const nested = (token: Token): Token[] => ("tokens" in token && token.tokens) || [];

/** The text comes from outside the app, so only these few kinds are drawn; anything else stays plain text. */
const Words = ({ of }: { of: Token[] }): ReactNode => of.map((token, i) => {
  switch (token.type) {
    case "strong": return <strong key={i} className="font-semibold"><Words of={nested(token)} /></strong>;
    case "em": return <em key={i}><Words of={nested(token)} /></em>;
    case "codespan": return <code key={i} className="rounded bg-surface2 px-1 font-mono text-[0.92em] break-words">{(token as Tokens.Codespan).text}</code>;
    case "link": {
      const { href } = token as Tokens.Link;
      return /^https?:/.test(href) ? <a key={i} href={href} target="_blank" rel="noopener noreferrer" className="text-link underline underline-offset-2"><Words of={nested(token)} /></a> : <Words key={i} of={nested(token)} />;
    }
    case "text": case "escape": return nested(token).length ? <Words key={i} of={nested(token)} /> : (token as Tokens.Text).text;
    case "paragraph": return <p key={i}><Words of={nested(token)} /></p>;
    case "list": return <List key={i} of={token as Tokens.List} />;
    case "table": return <Table key={i} of={token as Tokens.Table} />;
    case "space": case "br": return " ";
    default: return token.raw;
  }
});
const List = ({ of }: { of: Tokens.List }) => (
  <ul className="list-disc space-y-1 pl-5 marker:text-muted">{of.items.map((item, i) => <li key={i}><Words of={item.tokens} /></li>)}</ul>
);

/** A row with only its first cell filled is the heading of those below it. */
const Table = ({ of: { header, rows } }: { of: Tokens.Table }) => (
  <div className="overflow-x-auto">
    <table className="w-full text-left text-xs">
      <thead><tr className="border-b border-bd">{header.map((cell, i) => <th key={i} className="py-1.5 pr-4 font-medium text-muted"><Words of={cell.tokens} /></th>)}</tr></thead>
      <tbody>{rows.map((row, i) => (
        <tr key={i} className="border-b border-bd-soft align-top last:border-0">
          {row.slice(1).some((cell) => cell.text) ? row.map((cell, n) => <td key={n} className="py-1.5 pr-4"><Words of={cell.tokens} /></td>)
            : <th colSpan={row.length} className="pt-3 pb-1 font-semibold"><Words of={row[0]?.tokens ?? []} /></th>}
        </tr>
      ))}</tbody>
    </table>
  </div>
);

/** "Added", "Changed", "Fixed", each with its lines. What is important stands out. */
function Version({ text }: { text: string }) {
  const parts: { title: string; tokens: Token[] }[] = [{ title: "", tokens: [] }];
  for (const token of Lexer.lex(text)) {
    if (token.type === "heading") parts.push({ title: (token as Tokens.Heading).text, tokens: [] });
    else parts.at(-1)?.tokens.push(token);
  }
  return parts.filter(({ tokens }) => tokens.some((token) => token.type !== "space")).map(({ title, tokens }) => (
    <div key={title} className="space-y-1.5">
      {title && <h4 className="font-semibold">{title}</h4>}
      {title.toLowerCase() === "important" ? <Callout className="[&_ul]:pl-4"><Words of={tokens} /></Callout> : <div className="space-y-1.5 leading-relaxed"><Words of={tokens} /></div>}
    </div>
  ));
}

/** What changed, version by version, newest first. */
export function Changes({ of }: { of: "installed" | "update" }) {
  const { t } = useTranslation(["update", "common"]);
  const { data, isError } = useQuery(changesQuery(of));
  if (!data && !isError) return <Note aria-live="polite">{t("common:loading")}</Note>;
  const versions = data?.versions ?? [];
  if (!versions.length) return <Note>{t(data?.read ? "update:nothingNew" : "update:noNotes")}</Note>;
  return (
    <div className="space-y-4" data-testid="changes">
      {versions.map(({ version, date, text }) => (
        <section key={version} className="space-y-3">
          {versions.length > 1 && <h3 className="flex items-baseline gap-2 border-b border-bd-soft pb-1"><span className="font-semibold">{version}</span>{date && <span className="text-xs text-muted">{format.day(Date.parse(date) / 1000)}</span>}</h3>}
          <Version text={text} />
        </section>
      ))}
    </div>
  );
}
