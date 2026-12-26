# Logs

The Logs tab shows what KopiaLens did: the changes it made, the jobs it ran, every index run, and its own log. Use it to check what happened and when, or to find the cause of a problem.

![Screenshot: the Audit log](images/logs.png)

## The five logs

| Log | What it holds |
|---|---|
| **Audit** | Every action KopiaLens ran or prepared, in every repository: deletes, restores, pins, policy changes, mounts and more. Changed settings, account changes and pauses are there too; how KopiaLens looks isn't, such as the theme. Each row has the time, what happened, the repository, a summary and who did it; an action that ended with an error says Failed, and one that KopiaLens didn't live to see the end of says Interrupted. Filter chips pick what shows: **Changes** (on by default), **Snapshots** you started, **Previews** (dry runs and read-only checks) and **Failed**; with none selected, everything shows. Housekeeping KopiaLens does by itself, like starting its engine or the nightly policy backup, isn't recorded. The audit log is never cleared |
| **Activity** | Past jobs: deletes, restores, dry runs and the rest, with their state, progress and how long they took. Kept on disk, so the history survives a restart |
| **Indexing** | Every index run: when it finished, what or who started it, the result, how long it took, and the time per stage. Runs that timed out or were stopped appear too |
| **App log** | What the app did and what went wrong, newest first. Pick a level: **Everything**, **Info and above**, **Warnings and errors** or **Errors only**. With the debug log on, you can also switch to **Debug log** |
| **Notices** | The messages this window showed, newest first. Cleared when the page reloads |

The list at the top shows **All repos** or one repository. Select **Refresh** to read the logs again. Double-click an entry to see it in full, or a job to see its output.

## Where the files are

The logs live in the KopiaLens data folder, under `logs`:

- `logs/app`: the app log and the debug log, with older copies.
- `logs/indexing`: one log per repository's index runs.
- `logs/jobs`: one log per job, dry run and mount.
- `logs/kopia`: kopia's own logs for the kopia commands KopiaLens runs, kept apart from your usual kopia logs. kopia clears old ones itself.

Old job logs are removed after 90 days by default. The newest 100 are always kept. Change it in **Settings → Advanced → Log cleanup**.

To turn on the debug log, use **Settings → Advanced → Debug log**. It writes detailed diagnostics beside the normal log. Leave it off unless you're looking for a problem.

To send logs with a problem report, use **Create diagnostics bundle…** in the Help menu ([Getting help](getting-help.md#diagnostics-bundle)).

## Related

- [Tasks](tasks.md)
- [Indexing](indexing.md)
- [Getting help](getting-help.md)
