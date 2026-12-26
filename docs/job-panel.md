# Job panel

Every action that changes something, and every dry run, runs as a [job](glossary.md#job). The job panel opens when a job starts. It shows the job's progress and kopia's output, and what the job did when it ends.

![Screenshot: the job panel after a delete](images/job-panel.png)

## While a job runs

The panel shows what the job is (a dry run is marked **dry run**), how long it has run, and its progress where kopia reports one.

- Deletes and merges in one repository run one after another. The next one waits for the one before it, and for indexing, then starts by itself. The panel says what it waits for and, from the second one on, its place in line. It removes exactly what its preview showed.
- A pin or a new description starts at once, also when deletes are waiting. It waits only while a delete is running, usually a second or two.
- Maintenance runs beside all of them. With **Safety: None** it runs alone: it waits for the others and for a running backup, and they all wait for it.
- **Stop** stops the job. KopiaLens ends kopia straight away. Work that kopia finished before the stop stays done, so a delete stopped part-way may already have changed some snapshots. A job that is still waiting is taken out of the line, and nothing has changed. A restore removes the files it hadn't finished writing.
- Jobs that are still waiting when KopiaLens closes are canceled.
- **Run in background** closes the panel. The job keeps running, and a chip in the top bar shows it. Select the chip to open the panel again.

## Output

**Output** shows kopia's own messages as the job runs. **Clean** hides lines that only report timing. **Raw** shows everything. Use the arrow to make the output bigger or smaller.

- **Copy command** copies the kopia commands the job ran.
- **Open folder** opens the job's folder, for example a restore's destination. It shows where KopiaLens can open a file manager.

## When a job ends

The panel shows the result:

- After a delete: **Freed**, and the repository's size now. The space comes back after maintenance, so the panel offers **Run maintenance…** ([Maintenance](maintenance.md)).
- **1 snapshot was already gone**: retention or another app removed it since you picked it. The others were deleted.
- **1 snapshot was kept, because no newer copy of it is left**: you removed old copies of snapshots that had come back ([When deleted files come back](delete-files.md#when-deleted-files-come-back)), and one of them was the only copy by then.
- **Nothing was removed**: what the job was to remove isn't in the backups any more, because they changed since the preview. Preview it again to see what's there now.
- After **Exclude & delete**: the rules saved to each policy, then the delete. If a rule couldn't be added, the delete didn't run, and the panel says so. If kopia stored something different from what was written, the panel tells you to check the Policies tab.

A finished job stays in the [Tasks](tasks.md) tab and in **Logs → Activity**. Its full log is kept in the data folder, under `logs/jobs` ([Logs](logs.md)).

## Related

- [Tasks](tasks.md)
- [Logs](logs.md)
- [Glossary: dry run](glossary.md#dry-run)
