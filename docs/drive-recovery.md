# Drive recovery

Drive recovery answers what would happen if a drive failed today: which files come back from your repositories, which ones only Backblaze has, and which would be gone. When a drive has failed, the same plan restores it step by step.

Open it from the [Tools](tools.md) tab, or right-click a drive in [Excluded](excluded.md) and select **What if it fails?**.

## Before a drive fails

KopiaLens has to know what is on a drive before it fails. It goes by the lists of your drives, so set them up first ([Set it up once](excluded.md#set-it-up-once)). Keep a copy of KopiaLens's own data on another disk too, in case the failed drive is the one KopiaLens is on ([A second copy](disk-scanning.md#a-second-copy)).

## See what would come back

The page is a rehearsal while the drive is there: nothing is restored. At the top are four figures:

| Figure | What it means |
|---|---|
| **On the drive** | Everything the last scan found |
| **From kopia** | At least one snapshot of any repository has it. KopiaLens restores this part |
| **Only in Backblaze** | No snapshot has it, but Backblaze does. You order this part on Backblaze's website |
| **Would be gone** | No backup has it |

**The plan** beside the table shows each step with its figures, such as how much room the new drive needs. The table shows the same for every folder, with the most lost files first. Double-click a folder to open it.

- To back up what would be gone, select a folder or file, then select **Back up what's missing…**.
- To see another drive, select **Another drive…**.
- To go by an earlier scan, choose a day in the list that says **As of now**. Days older than 30 days need **Pro**. The newest scan of each drive is always free.

A repository that is on this drive too doesn't count, because its backups would be gone with it. The plan names it. If you have a copy of that repository elsewhere, connect the copy first.

These figures count every snapshot, also old ones. The [Dashboard](dashboard.md) only counts the latest ones, so it can show more files in no backup.

With Backblaze alone, the page shows what Backblaze would bring back of each drive and what would be gone. Backblaze restores only through its own website, so the plan names what to order there. Trying it with one folder and restoring from kopia need a repository.

## Try it with one folder

A trial shows that a restore works before you need one. It restores one folder for real and compares every file with the original.

1. Select **Try it with one folder…**.
2. Choose the folder. KopiaLens suggests a small one.
3. Under **Put it in**, enter a place with enough room. KopiaLens makes a new folder there.
4. Select **Restore the folder**.
5. When the restore is done, select **Check now**.

Delete the restored folder yourself when you're done. The original stays as it is.

## After a drive failed

A drive that isn't connected stays in the list, with everything its last scan found.

1. Connect the new drive.
2. Open **Tools → Drive recovery** and choose the failed drive.
3. Select **Get D: back…**, with the letter of your drive.
4. Enter the new drive, or a folder on it, and select **Start restoring**.

The page then shows how far each step is. You can close KopiaLens at any time. The plan stays, and **Go on** continues it.

1. **Choose the new drive.** Its letter can be another one for now. When everything is back, give it the old letter in Windows' Disk Management, so that your backups go on with the same folders.
2. **Restore from kopia.** KopiaLens restores small folders first. Files that are already on the new drive stay as they are. If the new drive turns out to be too small, select **Stop**, then **Change…** and choose another one: KopiaLens begins there from the start.
3. **Order the rest from Backblaze.** Backblaze restores only through its own website. **Show the list…** names what to tick there. Put the files in the same folders on the new drive, then tick **It's all there**. Without Backblaze, this step is left out.
4. **Check every file.** KopiaLens compares the new drive with the last scan of the old one.
5. **See what is gone.** The list names each file that no backup had.

**Finish** closes the plan. **Remove the plan** takes it off the list and leaves the restored files where they are.

### When something can't be restored

- **A folder or file can't be read from its backup.** KopiaLens tries it twice, then goes on with the rest. The plan lists it with the reason, and **Try again** restores only what is on that list. Where an older version came back instead, that one stays.
- **The repository or the new drive can't be reached, or the new drive is full.** The plan stops and says why. When it works again, **Go on** continues with the same folder.

### Which version comes back

- When several snapshots have a file, KopiaLens takes the newest one.
- A file that changed after its last backup comes back as it was in that backup. The plan says how many there are, and the check at the end counts them apart from other differences.
- A folder that comes back whole can bring a few files you had deleted since. Where there would be many, KopiaLens takes only what is needed.
- When kopia and Backblaze both have a file, it comes from kopia. The plan tells you when Backblaze has a newer version, and the list for Backblaze names it.
- Files that only older snapshots have come last. If they are scattered over very many snapshots, the plan leaves them out and says so. Restore the ones you need from [Search](search.md).

## A drive you want to replace

To move a drive that still works to a new one, select **Restore all of it…**. It runs the same plan, from your backups and not from the old drive.

## What it needs

- Restoring needs the **Restores allowed** permission or higher, for every repository the plan uses ([Permissions](settings.md#permissions)).
- Looking at a plan and trying it with one folder are free. Restoring a whole drive, and a new plan that goes by a scan older than 30 days, need **Pro** ([Free and Pro](licensing.md)).
- A drive of another computer is restored with the KopiaLens on that computer.

## Related

- [Tools](tools.md)
- [Restore, download and mount](restore.md)
- [Check your backups](guide-check-backups.md)
