# Tools

The Tools tab puts KopiaLens's bigger tools in one place. Each card shows a figure from your own backups and opens the tool. You can reach most of them from other places too, so nothing is only here.

| Tool | What it does |
|---|---|
| **Drive recovery** | Shows what would come back if a drive failed today, and restores it when one has ([Drive recovery](drive-recovery.md)). The bars show how much of each drive is in kopia, only in Backblaze, or in no backup. Select a bar to open that drive |
| **Missing files** | Lists the files that should be in the last backup of their folder and aren't ([Missing files](excluded.md#missing-files)) |
| **Drive history** | Shows what was on a drive on an earlier day ([A drive on an earlier day](excluded.md#a-drive-on-an-earlier-day)) |
| **Check a restore** | Compares restored files with the originals (below) |
| **Old versions that free the most** | Lists the files whose old versions take the most space ([Search](search.md)) |
| **Try a retention** | Shows what a retention would keep and free, before you use it ([Simulate](simulate.md)) |
| **Verify backups** | Has kopia read your backups to make sure they are readable ([Checking backups](backups.md#checking-backups)) |
| **Compare with Backblaze** | Shows what Backblaze has of each folder (below). It only shows when Backblaze Personal Backup runs on this computer |
| **New backup** | Starts backing up a folder ([New backup](new-snapshot.md)) |

**Drive recovery**, **Missing files**, **Drive history**, **Check a restore**, and **Compare with Backblaze** need the lists of your drives ([Set it up once](excluded.md#set-it-up-once)).

In Backblaze's view, the tab shows the tools that work without a repository: **Drive recovery**, **Compare with Backblaze**, **Drive history**, and **Check a restore**.

## Check a restore

After a restore, this compares every restored file with the original. The original can be gone, because KopiaLens goes by the last scan of its folder.

1. Select **Choose a folder…** on the card.
2. Under **Folder it came from**, enter the original folder.
3. Under **Restored folder**, enter the folder with the restored files.
4. Select **Compare**.

| Result | What it means |
|---|---|
| **The same** | The file is there with the same contents |
| **Different** | The contents differ from the last scan. A backup from before the last change does that too |
| **Missing** | The file was in the original folder and isn't in the restored one |
| **Extra** | The original folder didn't have this file when it was scanned |
| **Compared by size only** | KopiaLens has no fingerprint of this file yet, so it could only compare the size |
| **Couldn't be read** | Another program may be using the file, or KopiaLens isn't allowed to read it |

[Fingerprints](disk-scanning.md#fingerprints) explains how KopiaLens knows the contents of a file.

## Compare with Backblaze

This compares the last scan of a drive with Backblaze's own list of files, by name.

| Column | What it means |
|---|---|
| **In Backblaze** | Backblaze has backed these files up |
| **Not there** | Backblaze doesn't know these files. A file you just made is not there yet |
| **Left out** | One of Backblaze's exclusions leaves these out |
| **Files not there** | How many files Backblaze doesn't know |

Open a folder to see its files. Right-click a row and select **Show in Excluded** to see what your repositories have of it.

## Related

- [Drive recovery](drive-recovery.md)
- [Excluded](excluded.md)
- [Check your backups](guide-check-backups.md)
