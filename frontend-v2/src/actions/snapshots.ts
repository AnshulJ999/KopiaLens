import { api } from "@/api/client";
import { letGo } from "@/data/picks";
import { reloadSnapshots, type Snapshot } from "@/data/snapshots";
import * as format from "@/format/format";
import { startJob } from "@/panels/job/job";
import { i18next } from "@/text/i18n";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";

/** A snapshot that something can be done to. */
export interface PickedSnapshot extends Snapshot {
  repo: string;
  /** Its source, as the screens write it. */
  sourceName: string;
}

const t = i18next.getFixedT(null, "snapshots");
const PIN = "do-not-delete";
const NAMED = 4;

/** Every pin these snapshots have. */
export const pinsOf = (rows: readonly PickedSnapshot[]): string[] => [...new Set(rows.flatMap((r) => r.pins ?? []))].toSorted();

function listed(rows: readonly PickedSnapshot[]): string {
  const first = rows.slice(0, NAMED).map((r) => `${r.sourceName} · ${format.moment(r.start_time)}`).join("; ");
  return rows.length > NAMED ? t("andMore", { first, count: rows.length - NAMED }) : first;
}

async function changePins(repo: string, params: Record<string, unknown>, label: string): Promise<void> {
  if (await startJob("snapshot_pin", repo, params, label)) letGo(repo);
}

/** Retention never removes a pinned snapshot. */
export async function pinSnapshots(rows: readonly PickedSnapshot[]): Promise<void> {
  const [first] = rows;
  if (!first) return;
  const count = rows.length;
  const answer = await ask({
    title: t("pin.ask", { count }), facts: [[t("facts.snapshots"), listed(rows)]], input: { label: t("pin.name"), value: PIN }, note: t("pin.note"), confirm: t("pin.confirm", { count }),
  });
  if (!answer) return;
  await changePins(first.repo, { snapshot_ids: rows.map((r) => r.id), remove: false, pin_name: answer.value.trim() || PIN }, t("pin.job", { count }));
}

export async function unpinSnapshots(rows: readonly PickedSnapshot[], pin: string): Promise<void> {
  const [first] = rows;
  if (!first) return;
  const count = rows.length;
  const answer = await ask({
    title: t("unpin.ask", { count }),
    facts: [[t("facts.snapshots"), listed(rows)], [t("facts.pin"), pin], [t("facts.pinnedNow"), String(rows.filter((r) => r.pins?.includes(pin)).length)]],
    note: t("unpin.note"), confirm: t("unpin.confirm", { count }), danger: true,
  });
  if (!answer) return;
  await changePins(first.repo, { snapshot_ids: rows.map((r) => r.id), remove: true, pin_name: pin }, t("unpin.job", { count }));
}

export async function renamePin(rows: readonly PickedSnapshot[], pin: string): Promise<void> {
  const pinned = rows.filter((r) => r.pins?.includes(pin));
  const [first] = pinned;
  if (!first) return;
  const answer = await ask({ title: t("rename.ask", { pin }), facts: [[t("rename.with"), String(pinned.length)]], input: { label: t("rename.name"), value: pin }, confirm: t("rename.confirm") });
  const name = answer?.value.trim();
  if (!name || name === pin) return;
  await changePins(first.repo, { snapshot_ids: pinned.map((r) => r.id), pin_name: name, rename_from: pin }, t("rename.job", { count: pinned.length }));
}

/** kopia needs the repository's password for this; it is asked for only when kopia doesn't have it saved. */
export async function describeSnapshot({ repo, id, sourceName, start_time, description }: PickedSnapshot): Promise<void> {
  const answer = await ask({
    title: t("describe.title"), facts: [[t("facts.folder"), sourceName], [t("facts.snapshot"), format.moment(start_time)]],
    input: { label: t("describe.label"), placeholder: t("describe.hint"), value: description }, confirm: t("describe.confirm"),
  });
  if (!answer) return;
  const send = (password: string | null) => api.post("/api/engine/snapshot-description", { repo, snapshot_id: id, description: answer.value, password });
  try {
    const { need_password: needsPassword } = await send(null);
    if (needsPassword) {
      const given = await ask({ title: t("describe.password"), body: t("describe.passwordNote"), input: { label: t("describe.password"), type: "password" }, confirm: t("describe.confirm") });
      if (!given?.value) return;
      await send(given.value);
    }
    notify(t("describe.saved"));
    void reloadSnapshots(repo);
  } catch (error) {
    notifyFailure(error);
  }
}
