import { CaretRight, MagnifyingGlass, Prohibit } from "@phosphor-icons/react";
import { useMemo, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { useVolumes, type Volumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { ruleForFolder } from "@/panels/backblaze/GenerateRule";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { Input, Note } from "@/ui/parts";
import type { TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { TableBox } from "@/ui/table/TableBox";
import { ViewError } from "@/ui/ViewError";
import { Figures, filesText, Heading, Page, statePill } from "./parts";
import { showInSearch } from "./places";
import { type Exclusions as Answer, exclusionsQuery, type NamedFolder, namedQuery } from "./queries";

type Rule = Answer["impact"][number];
const isFolderRule = ({ rule }: Rule) => rule.startsWith("folder:");

const rules: TableSpec<Rule> = {
  id: "bz-impact", rowId: (r) => r.rule, sort: { column: "bytes", descending: true }, select: "one", empty: "backblaze:empty", actions: [],
  columns: [
    { id: "rule", title: "backblaze:columns.rule", tip: "backblaze:tips.rule", card: "title", grows: true, min: 18, max: 200, cell: { kind: "name", value: (r) => r.rule, folder: isFolderRule, bare: (r) => !isFolderRule(r) } },
    { id: "files", title: "backblaze:columns.files", tip: "backblaze:tips.ruleFiles", card: "note", cardText: (r) => filesText(r.files), min: 7.5, cell: { kind: "count", value: (r) => r.files } },
    { id: "bytes", title: "backblaze:columns.size", tip: "backblaze:tips.ruleSize", card: "value", min: 8, cell: { kind: "size", value: (r) => r.bytes } },
  ],
};

const namedTable = (repo: string, v: Volumes): TableSpec<NamedFolder> => ({
  id: "bz-named", rowId: (r) => r.folder, sort: { column: "backed_bytes", descending: true }, select: "one", empty: "backblaze:named.none",
  actions: [
    { id: "bz-rule-folder", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleFolder" }), run: ([row]) => { if (row) ruleForFolder(repo, v, row.folder); } },
    { id: "show-in-search", icon: MagnifyingGlass, label: () => ({ key: "backblaze:actions.showInSearch" }), run: ([row]) => { if (row) showInSearch(repo, row.folder); } },
  ],
  columns: [
    { id: "folder", title: "backblaze:columns.folder", card: "title", grows: true, min: 18, max: 200, cell: { kind: "name", value: (r) => r.folder, folder: () => true } },
    { id: "status", title: "backblaze:columns.status", card: "note", cell: { kind: "pills", value: (r) => [statePill(r.status)] }, sort: { by: "value", key: (r) => r.status } },
    { id: "backed_files", title: "backblaze:columns.backedFilesShort", cell: { kind: "count", value: (r) => r.backed_files } },
    { id: "excluded_files", title: "backblaze:columns.exclFiles", cell: { kind: "count", value: (r) => r.excluded_files } },
    { id: "backed_bytes", title: "backblaze:columns.backedSizeShort", card: "value", cell: { kind: "size", value: (r) => r.backed_bytes } },
  ],
});

/** Finds folders with the same name of which some are backed up and some are not. */
function NamingGaps({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const [typed, setTyped] = useState("");
  const [asked, setAsked] = useState("");
  const { data, error, isFetching } = useTabQuery(namedQuery(repo, asked));
  const spec = useMemo(() => namedTable(repo, volumes), [repo, volumes]);
  return (
    <div className="shrink-0 rounded border border-bd bg-surface px-2.5 py-1.5">
      <form className="flex items-center gap-x-2.5 gap-y-1.5 phone:flex-wrap" onSubmit={(e) => { e.preventDefault(); setAsked(typed.trim()); }}>
        <h2 className="shrink-0 text-sm font-medium phone:order-first">{t("named.title")}</h2>
        <Input aria-label={t("named.field")} placeholder={t("named.field")} value={typed} onChange={(e) => setTyped(e.target.value)} className="h-(--ctl-h) max-w-60 min-w-32 text-(length:--fs-sm) phone:max-w-none phone:flex-1 phone:basis-52" />
        <Button type="submit" look="primary" disabled={isFetching}>{t("named.find")}</Button>
        <Note className="min-w-0 flex-1 truncate phone:hidden">{t("named.short")}</Note>
        <span className="phone:order-first phone:mr-auto"><Help><Trans t={t} i18nKey="named.note" components={{ code: <code className="font-mono" /> }} /></Help></span>
      </form>
      {error && <p role="alert" className="mt-2 text-xs text-danger">{error.message}</p>}
      {data && asked && <div className={cn("mt-2 transition-opacity", isFetching && "opacity-50")}><TableBox rows={data.rows.length} least={7} most={30}><Table spec={spec} rows={data.rows} may={may} /></TableBox></div>}
    </div>
  );
}

function DormantRules({ folders }: { folders: readonly string[] }) {
  const { t } = useTranslation("backblaze");
  if (!folders.length) return null;
  return (
    <details data-testid="bz-dormant" className="group shrink-0 rounded border border-bd-soft text-xs">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 p-2 hover:bg-hover">
        <CaretRight size={12} className="shrink-0 text-muted transition-transform group-open:rotate-90" />
        <span className="font-medium">{t("dormant.title", { n: format.count(folders.length) })}</span><span className="text-muted">{t("dormant.note")}</span>
      </summary>
      <ul translate="no" className="max-h-80 overflow-auto border-t border-bd-soft py-1 font-mono">
        {folders.map((f) => <li key={f} className="px-3 py-0.5 break-all odd:bg-surface2">{f}</li>)}
      </ul>
    </details>
  );
}

export function Exclusions({ repo }: { repo: string }) {
  const { t } = useTranslation("backblaze");
  const may = usePermissions(repo);
  const { data, error, refetch } = useTabQuery(exclusionsQuery(repo));
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : null;
  const { layers, impact, dormant_folders: dormant } = data;
  const figures = [
    { id: "folders", name: t("exclusions.folders"), value: format.count(layers.folders.length) },
    { id: "extensions", name: t("exclusions.extensions"), value: format.count(layers.extensions.length) },
    { id: "editable", name: t("exclusions.editable"), value: format.count(layers.editable_count) },
    { id: "mandatory", name: t("exclusions.mandatory"), value: format.count(layers.mandatory_count) },
  ];
  return (
    <Page className="@container">
      <Figures of={figures} className="grid-cols-2 @min-[40rem]:grid-cols-4" />
      <NamingGaps repo={repo} />
      <Heading title={t("exclusions.impact")} note={t("exclusions.impactNote")} />
      <TableBox rows={impact.length} least={14}><Table spec={rules} rows={impact} may={may} /></TableBox>
      <DormantRules folders={dormant} />
    </Page>
  );
}
