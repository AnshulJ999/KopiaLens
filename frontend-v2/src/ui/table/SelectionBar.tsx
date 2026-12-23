import { CaretDown } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { type Action, type Permissions, stateOf } from "@/actions/action";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { useLeaving } from "@/ui/leaving";
import { entriesOf } from "@/ui/menu/ActionMenu";
import { DropMenu } from "@/ui/menu/DropMenu";
import { testId } from "@/ui/testids";

interface Props<Row> {
  rows: readonly Row[];
  /** The table's own actions: the ones with a short name stand here, the red ones together behind "Delete". */
  actions: readonly (Action<Row> | null)[];
  may: Permissions;
  onClear: () => void;
}

/** What can be done to the picked rows. It floats over the end of the table, so picking a row moves nothing. */
export function SelectionBar<Row>({ rows: picked, actions, may, onClear }: Props<Row>) {
  const { t } = useTranslation("common");
  const { shown: rows, leaving, gone } = useLeaving(picked.length ? picked : null);
  if (!rows) return null;
  const offered = actions.filter((a): a is Action<Row> => !!a && (!!a.short || !!a.danger));
  const deletes = entriesOf(offered.filter((a) => a.danger), rows, may);
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-5 z-10 flex justify-center">
    <div role="toolbar" aria-label={t("selected", { count: rows.length })} data-testid={leaving ? undefined : "selection-bar"} inert={leaving} data-from="below" data-leaving={leaving || undefined}
      onTransitionEnd={(e) => { if (leaving && e.target === e.currentTarget) gone(); }}
      className="kl-arrive pointer-events-auto flex max-w-full items-center gap-1 rounded-md border border-[color-mix(in_srgb,var(--link)_35%,var(--bd))] bg-[color-mix(in_srgb,var(--link)_10%,var(--surface))] py-1 pr-1.5 pl-3 shadow-xl">
      <b className="mr-1 text-(length:--fs-sm) font-semibold whitespace-nowrap">{t("selected", { count: rows.length })}</b>
      {offered.filter((a) => !a.danger).map((a) => {
        const state = stateOf(a, rows, may);
        return state.shown && a.short && (
          <Button key={a.id} look="quiet" disabled={state.reason !== null} title={state.reason ?? undefined} data-testid={`bar-${testId.action(a.id)}`} onClick={() => void a.run(rows)}>{say(a.short)}</Button>
        );
      })}
      {deletes.length > 0 && <DropMenu entries={deletes} align="end" button={<Button look="danger-line" data-testid="bar-delete">{t("delete")}<CaretDown size={12} /></Button>} />}
      <Button look="quiet" title={t("clearTip")} onClick={onClear}>{t("clear")}</Button>
    </div>
    </div>
  );
}
