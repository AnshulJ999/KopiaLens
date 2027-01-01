import type { Repo } from "@/data/app";
import { shortNameNow } from "@/data/repoNames";
import { exportName } from "@/format/exportName";
import { i18next } from "@/text/i18n";
import { download } from "@/ui/download";
import type { MenuEntry } from "@/ui/menu/entries";
import { showPanel } from "@/ui/panel/open";
import type { TableSpec } from "./columns";
import { toCsv } from "./csv";
import { layoutNow } from "./layouts";
import { TableLayout } from "./TableLayout";

/** What every table offers in its toolbar's "…". */
export function tableEntries<Row>(spec: TableSpec<Row>, rows: readonly Row[], { name, repo, about = "", as = spec.id, label }: {
  name: string; repo: Repo | undefined;
  /** What the rows are of, for the file's name: a folder, a search. */
  about?: string;
  as?: string; label?: string;
}): { exportCsv: MenuEntry; layout: MenuEntry } {
  return {
    exportCsv: {
      id: "export-csv", label: label ?? i18next.t("table:exportCsv"), testId: "export-csv",
      run: () => download(exportName(as, { about, repo: repo ? shortNameNow(repo.id) : "" }), toCsv(spec, rows, layoutNow(spec.id)), "text/csv"),
    },
    layout: {
      id: "table-layout", label: i18next.t("table:layout.open"),
      run: () => showPanel((close) => <TableLayout table={spec.id} name={name} onClose={close} />),
    },
  };
}
