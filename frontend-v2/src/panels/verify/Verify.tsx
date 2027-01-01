import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { folderKey, sourcesQuery, useSourceName } from "@/data/owners";
import { keptStatsQuery as statsQuery } from "@/data/stats";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { Choice } from "@/ui/Choice";
import { ask } from "@/ui/confirm/confirm";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note, Segments } from "@/ui/parts";

const SHARES = ["0", "1", "5", "10", "100"] as const;
type Share = (typeof SHARES)[number];

// Above this, reading files back is a matter of hours. The folders alone take minutes.
const MANY_VERSIONS = 1_000_000;
const MUCH_DATA = 200e9;

interface Wanted { repo: string; every: boolean; source: string; share: Share; isLong: boolean }

function Buttons({ repo, every, source, share, isLong }: Wanted) {
  const { t } = useTranslation(["verify", "common"]);
  const close = useClosePanel();
  const sourceName = useSourceName(repo);
  const { data: name = repo } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.name });
  const run = async () => {
    const yes = await ask({
      title: t("verify:ask"), confirm: t("verify:confirm"), note: t("verify:readsOnly"), ...(isLong && { callout: t("verify:long") }),
      facts: [[t("verify:facts.repository"), name], [t("verify:facts.checks"), every ? t("verify:facts.every") : sourceName(source)], [t("verify:facts.files"), share === "0" ? t("verify:facts.noFiles") : t("verify:facts.share", { share })]],
    });
    if (yes && await startJob("snapshot_verify", repo, { sources: every ? [] : [source], percent: Number(share) }, every ? t("verify:job") : sourceName(source))) close();
  };
  return (
    <>
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" data-testid="verify-run" disabled={!every && !source} onClick={() => void run()}>{t("verify:confirm")}…</Button>
    </>
  );
}

function Verify({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation("verify");
  const [every, setEvery] = useState(true);
  const [source, setSource] = useState("");
  const [share, setShare] = useState<Share>("0");
  const sourceName = useSourceName(repo);
  const { data: sources = [] } = useQuery(sourcesQuery(repo));
  const { data: isBig = false } = useQuery({ ...statsQuery(repo), select: ({ parsed }) => share !== "0" && (parsed.index.file_versions > MANY_VERSIONS || (parsed.content?.total_bytes ?? 0) > MUCH_DATA) });
  const { data: isFolder = false } = useQuery({ ...statsQuery(repo), select: ({ parsed }) => parsed.storage_type === "filesystem" });
  const wanted: Wanted = { repo, every, source, share, isLong: isBig };
  return (
    <Panel id="verify" size="question" title={t("title")} help={t("help")} docs="backups#checking-backups" onClose={onClose} footer={{ end: <Buttons {...wanted} /> }}>
      <div className="space-y-3 p-4 text-xs">
        <Note>{t("what")}</Note>
        <Segments label={t("scope.label")} data-testid="verify-scope" value={every ? "every" : "one"} onChoose={(id) => setEvery(id === "every")} choices={[{ id: "every", label: t("scope.every") }, { id: "one", label: t("scope.one") }]} />
        {!every && (
          <Choice label={t("scope.source")} value={source} onChoose={setSource} className="w-full"
            choices={[{ id: "", label: t("scope.pick") }, ...sources.toSorted((a, b) => folderKey(a).localeCompare(folderKey(b))).map((s) => ({ id: s, label: sourceName(s) }))]} />
        )}
        <div className="flex items-center justify-between gap-3">{t("files.label")}<Choice label={t("files.label")} value={share} onChoose={setShare} choices={SHARES.map((id) => ({ id, label: t(`files.${id}`) }))} /></div>
        <Note>{t(share !== "0" ? "thorough" : isFolder ? "folders" : "quick")}</Note>
        {isBig && <Callout>{t("long")}</Callout>}
      </div>
    </Panel>
  );
}

/** Checks that what is backed up can be read back. */
export const showVerify = (repo: string): void => showPanel((close) => <Verify repo={repo} onClose={close} />);
