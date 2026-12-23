/**
 * Fixed names the browser tests and the comparison tool find things by. They don't change with the
 * wording, the language or the table engine.
 *
 *   data-testid="table-<table>"      the table, with data-column="<column>" on every cell and header
 *   data-row="<row id>"              every row, and every card of a phone's list
 *   data-testid="panel-<panel>"      a panel or dialog, with data-field="<name>" on every figure in it
 *   data-testid="action-<action>"    a button or menu entry built from an action
 *   data-testid="tab-<slug>"         a tab; "subtab-<name>" one inside a panel
 */
export const testId = {
  table: (table: string) => `table-${table}`,
  panel: (panel: string) => `panel-${panel}`,
  action: (action: string) => `action-${action}`,
  tab: (slug: string) => `tab-${slug}`,
};
