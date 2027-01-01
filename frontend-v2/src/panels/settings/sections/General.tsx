import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { hostQuery } from "@/data/host";
import { stylesFrom } from "@/format/styles";
import { Select } from "../controls";
import { Row, Setting } from "../Row";
import { saveSetting, useValue } from "../values";

/** How numbers, dates and times look when they follow the system. */
function samples() {
  const { numbers, dates, isoDates, hour12 } = stylesFrom({});
  const now = new Date();
  const iso = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map((n) => String(n).padStart(2, "0")).join("-");
  const day = (language: string | undefined) => now.toLocaleDateString(language, { day: "numeric", month: "short", year: "numeric" });
  return {
    number: (1234567.8).toLocaleString(numbers), date: isoDates ? iso : day(dates), clock: now.toLocaleTimeString(dates, { hour: "numeric", minute: "2-digit", hour12 }),
    iso, dmy: day("en-GB"), mdy: day("en-US"),
  };
}

/** What a click on Snapshot now does; two settings that make three choices. */
function SnapshotNow() {
  const { t } = useTranslation("settings");
  const { value: asks } = useValue("ask_snapshot_now");
  const { value: shows } = useValue("snapshot_progress");
  const now = asks === false ? (shows === "button" ? "button" : "window") : "ask";
  const choose = async (next: string) => {
    if (next !== "ask") await saveSetting("snapshot_progress", next === "button" ? "button" : "panel", true);
    await saveSetting("ask_snapshot_now", next === "ask");
  };
  return (
    <Select value={now} aria-label={t("labels.ask_snapshot_now")} data-testid="set-snapshot-now" onChange={(e) => void choose(e.target.value)}>
      {(["ask", "window", "button"] as const).map((id) => <option key={id} value={id}>{t(`snapshotNow.${id}`)}</option>)}
    </Select>
  );
}

export function General() {
  const { t } = useTranslation("settings");
  const { data: host } = useQuery(hostQuery);
  const { value: headerOnly } = useValue("header_search_only");
  const s = samples();
  const system = (sample: string) => ({ system: t("systemIs", { sample }) });
  return (
    <>
      <Row name="number_style"><Setting name="number_style" names={system(s.number)} className="w-56" /></Row>
      <Row name="byte_units"><Setting name="byte_units" className="w-56 phone:w-auto" /></Row>
      <Row name="date_style"><Setting name="date_style" names={{ ...system(s.date), dmy: s.dmy, mdy: s.mdy, iso: s.iso }} className="w-56" /></Row>
      <Row name="clock" also={["time_format"]}><span className="flex flex-wrap gap-2"><Setting name="clock" names={system(s.clock)} /><Setting name="time_format" /></span></Row>
      <Row name="header_search_only">
        <Select value={headerOnly ? "one" : "two"} aria-label={t("labels.header_search_only")} onChange={(e) => void saveSetting("header_search_only", e.target.value === "one")} className="w-56">
          <option value="two">{t("searchBoxes.two")}</option><option value="one">{t("searchBoxes.one")}</option>
        </Select>
      </Row>
      <Row name="search_dedupe_by"><Setting name="search_dedupe_by" className="w-56" /></Row>
      <Row name="ask_snapshot_now" also={["snapshot_progress"]}><SnapshotNow /></Row>
      <Row name="start_page"><Setting name="start_page" className="w-56" /></Row>
      <Row name="page_address" />
      {host?.native_picker_possible && <Row name="folder_picker" />}
      {host && host.os !== "windows" && !host.docker && <Row name="mount_dir"><Setting name="mount_dir" placeholder={host.mount?.dir || undefined} className="font-mono" /></Row>}
      {host?.docker && <Row name="mount_host_path" note={t("mountHost", { folder: host.mount?.dir || "/mounts" })}><Setting name="mount_host_path" placeholder="/mnt/kopialens" className="font-mono" /></Row>}
    </>
  );
}
