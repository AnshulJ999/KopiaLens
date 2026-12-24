/** What a user changed about a board of cards. Only that is kept, so a new default reaches everyone else. */
export interface BoardLayout {
  version: 1;
  /** Ids of cards in the order they were put into. */
  order?: readonly string[];
  /** Cards that were hidden, or added although they are hidden at first. */
  shown?: Readonly<Record<string, boolean>>;
  /** Cards that were made wide or narrow. */
  wide?: Readonly<Record<string, boolean>>;
}

/** How a card comes: where in the list, whether it is there at first, and whether it takes the whole width. */
export interface CardDefault {
  id: string;
  shown: boolean;
  wide: boolean;
}

/** The cards as they stand for this user. One that is new since they were arranged goes behind the one it follows by default. */
export function arranged(cards: readonly CardDefault[], layout: BoardLayout | null): CardDefault[] {
  const ids = (layout?.order ?? []).filter((id) => cards.some((c) => c.id === id));
  for (const [i, { id }] of cards.entries()) {
    if (ids.includes(id)) continue;
    const before = cards.slice(0, i).findLast((c) => ids.includes(c.id));
    ids.splice(before ? ids.indexOf(before.id) + 1 : 0, 0, id);
  }
  return ids.flatMap((id) => {
    const card = cards.find((c) => c.id === id);
    return card ? [{ id, shown: layout?.shown?.[id] ?? card.shown, wide: layout?.wide?.[id] ?? card.wide }] : [];
  });
}

/** The order after `id` was dropped on `onto`: it lands where that one stood. */
export function moved(order: readonly string[], id: string, onto: string): string[] {
  const to = order.indexOf(onto);
  return id === onto || to < 0 ? [...order] : order.filter((x) => x !== id).toSpliced(to, 0, id);
}

/** The order after `id` went one place among the cards that show: `by` is -1 or 1. */
export function stepped(cards: readonly CardDefault[], id: string, by: -1 | 1): string[] {
  const seen = cards.filter((c) => c.shown).map((c) => c.id);
  const other = seen[seen.indexOf(id) + by];
  const order = cards.map((c) => c.id);
  return other ? moved(order, id, other) : order;
}
