# Sources

**Sources** lists every [source](glossary.md#source) in the repository, which is a folder that kopia backs up, with what each one holds and what it costs in space. Start here to see where the repository's space goes. For all your repositories at a glance, see the [Dashboard](dashboard.md).

![Screenshot: the source table, with the strip above it](images/dashboard.png)

## Simple and Advanced

The switch above the table changes how much it shows:

- **Simple** answers the everyday questions: how big a folder is, how many snapshots it has, when it was last backed up, and when the next backup runs.
- **Advanced** shows every column, also those about space.

Each of the two keeps its own columns, order, widths, and sorting. Arrange both as you like and switch between them. **Reset layout**, in the menu of any column header, puts back only the one you are in.

KopiaLens starts with **Simple** if you made your first repository in it, and with **Advanced** if you already had one.

## What it shows

One row per source. Above the table, **Repository holds** shows the space the whole repository takes, with data that several sources share counted once. **Simple** shows a part of these columns.

| Column | What it means |
|---|---|
| **Source** | The folder kopia backs up |
| **Owner** | The user and computer that back it up, as `user@computer`. Hidden while every folder has the same owner |
| **Size** | The latest snapshot's size when it was made, as on disk ([logical](glossary.md#logical)). Files you remove from it later stay counted |
| **Files** | Files in the latest snapshot |
| **Physical** | The space the latest snapshot takes in the repository ([physical](glossary.md#physical)) |
| **Snaps** | How many snapshots of this folder the repository holds |
| **Files (all)** | Every file in any snapshot of this folder |
| **Physical (all)** | The space every snapshot of this folder takes together ([physical (all)](glossary.md#physical-all)) |
| **Last snapshot** | When the newest snapshot was taken. A coloured time with a dotted line means that this backup [was stopped](#a-backup-that-was-stopped) |
| **Next snapshot** | When the schedule takes the next one. **overdue** means the scheduled time has passed and no backup has finished |
| **Actions** | **Snapshot now** and **Policy**. While a backup runs, its progress shows here instead |

These columns show where the space goes:

| Column | What it means |
|---|---|
| **Accum** | The space all versions take, divided by the space of the latest snapshot ([accum](glossary.md#accum)) |
| **Dedup** | The sizes of all snapshots added up, divided by the space they take |
| **% of repo** | This source's share of the space the repository takes |
| **Reclaimable** | The space that deleting every snapshot of this source gives back ([reclaimable](glossary.md#reclaimable)) |
| **Pins** | Snapshots with a [pin](glossary.md#pin), which retention never removes |

To show or hide a column, right-click any column header ([Tables](tables.md)).

The space columns come from the last [index run](glossary.md#index-run). [How KopiaLens counts space](space.md) explains why they differ.

## What you can do

- **See a source's snapshots:** double-click its row. The [Snapshots](snapshots.md) tab opens on that source.
- **Take a snapshot now:** select **Snapshot now** on the row. By default KopiaLens asks first and lets you add a description. To start straight away, change **Snapshot now** in **Settings → General**. The progress then shows in a window or in the row, as you choose.
- **Open the source's policy:** select **Policy** on the row. The [policy editor](policies.md#edit-a-policy-from-other-screens) opens in a popup.
- **More actions:** right-click a row for **Show in Tree**, **Simulate this source**, **Copy**, and **Delete this source…**.
- **Back up a new folder:** select **New backup…** above the table ([New backup](new-snapshot.md)).
- **Choose who runs backups:** select the **Backups:** button. It names who runs this repository's backups now ([Backups](backups.md#who-runs-backups)).
- **Read new snapshots:** select the refresh button next to **Repository holds**. KopiaLens reads kopia's snapshot list again and recomputes the numbers. It doesn't rebuild the index.
- **Export:** the **…** menu has **Export CSV** and **Show command** (the kopia command behind the table).
- **Many sources:** the **…** menu has **Rows per page** and **Table layout…** ([Tables](tables.md)).

## A backup that was stopped

A backup that is stopped or breaks off keeps the files it had read until then, so it holds only a part of the folder. Its time in **Last snapshot** is coloured and has a dotted line. Select the time to see when it stopped and when a backup of this folder last finished.

- **Snapshot now** backs the folder up again.
- **Dismiss** takes the mark away, until another backup of the folder is stopped. To get the mark back, right-click the row and select **Why the last backup is marked**.

## Whose backups to show

When the repository holds backups from more than one computer, a filter appears above the table: **All computers**, **This computer**, or one `user@computer`. The choice is kept per repository and also applies to the Snapshots tab.

## Related

- [Dashboard](dashboard.md)
- [How KopiaLens counts space](space.md)
- [Backups](backups.md)
- [Deleting snapshots and sources](delete-snapshots.md)
