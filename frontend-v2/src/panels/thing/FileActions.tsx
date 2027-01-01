import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { showDeleteFiles } from "@/panels/remove/DeleteFiles";
import { KeptFor } from "@/panels/remove/parts";
import type { MatchBy } from "@/panels/remove/useFilesDelete";
import { Button } from "@/ui/Button";
import { List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Note, Segments } from "@/ui/parts";
import { ProMark } from "@/ui/pro";
import { type FileAt, holdingQuery } from "./data";

/** Takes a file out of every snapshot, and leaves the snapshots. */
export function RemoveFile({ at }: { at: FileAt }) {
  const { t } = useTranslation("thing");
  const [by, setBy] = useState<MatchBy>("object-id");
  const [every, setEvery] = useState(false);
  return (
    <Section title={t("remove.title")} count={t("remove.keeps")}>
      <Note>{t("remove.note")}</Note>
      <div className="flex flex-wrap items-center gap-2">
        <Segments label={t("remove.by")} value={by} onChoose={setBy} choices={[{ id: "object-id", label: t("remove.content"), tip: t("remove.contentTip") }, { id: "filename", label: t("remove.name"), tip: t("remove.nameTip") }]} />
        <Segments label={t("remove.in")} value={every ? "every" : "these"} onChoose={(id) => setEvery(id === "every")} choices={[{ id: "these", label: t("remove.these") }, { id: "every", label: t("remove.every"), tip: t("remove.everyTip") }]} />
        <span className="flex-1" />
        <Button look="danger" onClick={() => showDeleteFiles(at.repo, [{ source: at.source, full_path: at.path }], { by, every })}>{t("remove.button")} <ProMark feature="remove" repo={at.repo} /></Button>
      </div>
    </Section>
  );
}

/** Deletes every snapshot that holds the file, with everything else in them. */
export function HoldingSnapshots({ at }: { at: FileAt }) {
  const { t } = useTranslation(["thing", "remove"]);
  const sourceName = useSourceName(at.repo);
  // Asked for on its own, so a failure only leaves this part out.
  const { data: { snapshots, unknown } = { snapshots: [], unknown: 0 } } = useQuery(holdingQuery(at));
  if (!snapshots.length) return unknown ? <Note>{t("holding.unknown", { count: unknown })}</Note> : null;
  const count = t("remove:snapshots", { count: snapshots.length });
  return (
    <Section title={t("holding.title")} count={t("holding.in", { snapshots: count, source: sourceName(at.source) })}>
      <Note>{t("holding.note")}{unknown > 0 && ` ${t("holding.unknown", { count: unknown })}`}</Note>
      <List>
        {snapshots.map((s) => (
          <ListRow key={s.id || s.start_time} title={s.command || undefined}>
            <span className="w-38 shrink-0 tabular-nums">{format.time(s.start_time).shown}</span><Note className="min-w-0 flex-1 truncate font-mono phone:hidden">{s.id}</Note>
            {s.pinned ? <Pill tone="warn">{t("remove:pinned")}</Pill> : s.retention.length > 0 && <KeptFor rules={s.retention} />}
          </ListRow>
        ))}
      </List>
      <div className="flex justify-end"><Button look="danger" onClick={() => showDeleteFiles(at.repo, [{ source: at.source, full_path: at.path }], { method: "snapshots" })}>{t("holding.button", { snapshots: count })} <ProMark feature="purge" repo={at.repo} /></Button></div>
    </Section>
  );
}
