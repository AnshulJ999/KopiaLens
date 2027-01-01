import { fieldsQuery, overviewQuery, policyQuery, resolvedQuery } from "@/data/policies";
import { useTabQuery } from "@/data/tabQuery";
import { useSettled } from "@/look/settled";
import { changesOf, type Draft, NO_DRAFT, setField, useCreated, useDrafts } from "./drafts";
import { type Field, valueAt } from "./values";

/** One policy as it is being edited: what the server has, the changes on top, and what they would come to. */
export function useEditing(repo: string, target: string, go: (target: string) => void) {
  const { data: overview, error: listError } = useTabQuery(overviewQuery(repo));
  const { data: detail, error: detailError } = useTabQuery(policyQuery(repo, target));
  const { data: meta } = useTabQuery(fieldsQuery(repo));
  const draft: Draft = useDrafts(repo)[target] ?? NO_DRAFT;
  const now = changesOf(draft);
  const [of, settled] = JSON.parse(useSettled(JSON.stringify([target, now]), 300)) as [string, typeof now];
  // What has just been typed waits a moment. Another policy doesn't: the changes to the one before are not its own.
  const asked = of === target ? settled : now;
  const { data: resolved, error } = useTabQuery(resolvedQuery(repo, target, asked));
  const created = useCreated(repo);
  const row = overview?.sources.find((s) => s.source === target);
  const other = overview?.others.find((o) => o.target === target);
  return {
    repo, target, go, draft, detail, resolved, meta, overview, row,
    isNew: !row && !other && created.includes(target),
    isDefined: target === "global" ? !!overview?.global.defined : row ? row.defined : !!other,
    failed: (error ?? detailError ?? listError)?.message ?? "",
    fieldsOf: (section: Field["section"], group?: string): Field[] => meta?.fields.filter((f) => f.section === section && (group === undefined || (f.group ?? "") === group)) ?? [],
    optionsOf: (field: Field): readonly string[] => (field.options === "compressors" ? meta?.compressors : field.options === "splitters" ? meta?.splitters : undefined) ?? [],
    setField: (path: string, value: unknown) => setField(repo, target, path, value, valueAt(resolved?.defined, path)),
  };
}
export type Editing = ReturnType<typeof useEditing>;
