# Excluded

The Excluded tab compares what is on your disks with what your backups hold. It shows the folders and files that no backup covers and why, so you can find what you forgot to back up.

![Screenshot: the Excluded tab listing a drive's folders](images/excluded.png)

## Set it up once

The first time you open the tab, it asks which drives to list. Everything is filled in with what suits most people, so you can select **Start** straight away. Nothing is read before you do.

KopiaLens then lists the files on those drives and keeps the lists up to date by itself. Each list is also a snapshot of what was on the drive that day. [Lists of your drives](disk-scanning.md#lists-of-your-drives) explains every choice on the page. To change something later, select **Drives and schedule**.

**Not now** opens the tab without lists. It then reads the disk as chosen in **Settings → Disk scanning** and only compares folder sizes ([Folders without a list](#folders-without-a-list)).

## What it compares

KopiaLens compares file by file with the latest snapshots of every kopia repository. A file in two repositories counts once. The sample data doesn't count, and neither does a file that only an old snapshot holds.

- It lists the disks of the computer running KopiaLens. On Windows, that's the local fixed drives. On Linux, macOS and in Docker, it's the mounted folders a user could back up. System folders such as `/proc` are left out.
- It also lists the places you add in **Settings → Disk scanning** ([Check other places](disk-scanning.md#check-other-places)), and the drives of other computers that joined this KopiaLens ([Add another computer](disk-scanning.md#add-another-computer)).
- Backblaze Personal Backup doesn't count, but the **Also in BZ** column shows what it holds of each folder. It only shows when Backblaze's data comes from this computer.
- A repository that isn't indexed yet is named above the table. Its backups don't count until it is.

## Browse

The tab opens on **Locations**, with one row per drive, mounted folder or added place. Double-click a folder to open it, or use the path above the table to go back. **↑** goes up one level.

The buttons at the top filter the list:

- **Not backed up**: folders and files that aren't fully backed up.
- **Backed up**: folders and files that are, fully or in part.
- **All**.

**Scan now** lists the open drive again, or all of them on **Locations**. On Windows and macOS, opening the tab also brings the list up to date, because the system can tell what changed. That runs behind the page and makes no snapshot.

## A drive on an earlier day

Each scan of a drive is also a snapshot of what was on it, so you can look back. Open a drive or a folder, then choose a day in the list that says **Now**, or go back one snapshot at a time with the arrows beside it. On **Locations**, right-click a drive and select **Earlier days**.

| Column | What it means |
|---|---|
| **Name** | The folder or file that was there |
| **Now** | What became of it: **the same**, **changed**, or **gone** |
| **Since then** | How much is new, changed, and deleted in it since that day |
| **Size**, **Files**, **Modified** | As they were on that day |

- **Only what changed** leaves out everything that is the same, and adds what has come since.
- **Compare two dates…**, at the end of the list, compares an earlier day with another one instead of with now.
- The **×** on the date returns to the comparison with your backups. Drive snapshots only hold names, sizes, and dates, so they can't say what was backed up that day.

The last 30 days are free, and so is the newest list of each drive, however old it is. Earlier days need **Pro** ([Free and Pro](licensing.md)).

Folders kept as **Latest only**, such as caches, have no file names for earlier days. They show their size and number of files, and by how much these grew or shrank. [Lists of your drives](disk-scanning.md#lists-of-your-drives) explains how long snapshots are kept and how to keep the full history of a folder.

This shows which files there were. It can't bring them back: for that, restore them from a backup ([Restore](restore.md)).

## What it shows

| Column | What it means |
|---|---|
| **Name** | The folder or file |
| **Status** | See the table below. Select it to see why something isn't backed up |
| **Total** | Its size on disk |
| **Backed Up**, **Excluded** | How much of it is backed up and how much isn't |
| **% Excl** | The share that isn't backed up |
| **Files**, **Backed Files**, **Excl Files** | The same, counted in files |
| **Last backed** | When a snapshot last held it |
| **Repo** | The repository that holds it |
| **Also in BZ** | How much of it Backblaze holds |
| **Modified** | When it last changed on disk |
| **Scanned** | On **Locations**: when KopiaLens last read this drive |

| Status | What it means |
|---|---|
| **backed up** | The latest snapshot holds it as it is now |
| **changed since** | A snapshot holds it, but it changed after that. The next one takes the new version |
| **new (not yet)** | It came after the last backup of its folder, so the next one takes it |
| **NOT backed up** | A rule leaves it out, or no repository backs up its folder |
| **missing** | It is older than the last backup of its folder, isn't in it, and no rule leaves it out ([Missing files](#missing-files)) |
| **partial** | Only part of the folder is backed up |
| **kopia repository** | The folder holds backups itself, so it isn't counted as missing |
| **only in the cloud** | The file isn't on this disk, for example with OneDrive. KopiaLens never downloads it |
| **couldn't be read** | KopiaLens isn't allowed to open the folder |

### See why something isn't backed up

Select the **Status** of a folder or file, such as **partial**, or right-click the row and select **See why it isn't backed up**. A small window lists what keeps it out of your backups, the biggest first:

- A rule, with its files, its size, and the policy or ignore file it stands in. **Open policy** leads to it.
- A limit of the policy: the file is too large, or its folder is marked as a cache.
- No repository backs it up.
- It is missing from the last backup, though no rule leaves it out.

What is new or changed since the last backup stands at the end. A folder with many rules gets a box to find one.

Open a file, or select **Details**, to see the answer for each repository.

## Missing files

A file is missing when it should be in the last backup of its folder and isn't. **Files missing** on the [Dashboard](dashboard.md) and **Look through them** on the [Tools](tools.md) tab list them all.

**By folder** shows each folder with its missing files, their size, how much of it Backblaze has, and the reason:

| Reason | What it means |
|---|---|
| **stopped** | The last backup was stopped before it finished, so it holds only a part |
| **removed** | Files were taken out of the backups after the last backup ran |
| **skipped** | The last backup couldn't read some files, for example because another program had them open |

Without a reason, KopiaLens only knows that no rule leaves the files out. They may have been moved there later with their old date, or a rule that left them out is gone since.

Open a folder to see its files. **All files** shows one list, the biggest first. Select files or folders, then choose what happens to them:

- **Back up now…** starts a backup of the folder. It also takes what is new or changed in there.
- **Leave out for good…** writes an exclusion rule. Use it for files you removed from your backups on purpose, because the next backup takes them again otherwise.
- **Fine as is** stops listing exactly these files. Later backups don't bring them back, but other files that go missing in the folder still show. To see them again, select the count of files marked as fine.
- **Show in Excluded** opens the folder in the tab.

## Back something up after all

Right-click a folder or file and select **Back this up…**, or use the same button in the window above. What it offers depends on the reason:

- **Rules leave it out:** tick the rules that shouldn't count. **Only in this folder** keeps them working everywhere else, and **Wherever the rule applies** takes them out. The window shows how much that adds, how much room there is, and when the next backup runs. **Save rules** waits for that backup, and **Save and back up now** starts one. Rules in an ignore file can only be changed in that file. If the folder follows the rules of a folder above it, it gets rules of its own: a copy without the ones you ticked. Later changes to the rules above no longer reach it, and the window says so.
- **No repository backs it up:** choose the repository, then select **Back up now**. It follows the schedule and retention of the policies that are there. **More choices…** opens [New backup](new-snapshot.md) with the folder filled in.
- **It is only new or changed:** the next backup takes it. **Back up now** starts one.

KopiaLens backs up your policies before it changes them.

## What you can do

Right-click a row:

- **Open** a folder, or see its **Details**.
- **Back this up…** gets it into a backup ([Back something up after all](#back-something-up-after-all)).
- **Exclude…** writes an exclusion rule for something you never want backed up ([Exclude](exclude.md)).
- **What if it fails?**, on a drive, shows what would come back from your backups ([Drive recovery](drive-recovery.md)).
- **Policy…** opens the policy that rules this folder in the open repository, in a popup ([Policies](policies.md#edit-a-policy-from-other-screens)).
- **Copy**: the name, the path, or the whole row ([Tables](tables.md#copy-from-a-table)).

For the drives of another computer, only **Open**, **Details** and **Copy** are offered.

## Folders without a list

Where a drive has no list, KopiaLens reads the folder you open and compares sizes instead of files. **Read the disk with** in **Settings → Disk scanning** says how. A folder counts as backed up when only a small share of it is excluded, which you set with **Excluded-folder tolerance**. **new (not yet)** is a guess there, by the date of the latest snapshot. With the KopiaLens scanner, a subfolder that takes too long shows **Not counted**: right-click it and select **Count size**.

## Limits

- On Windows, network drives and removable drives aren't listed as drives. Add a network share as a place instead.
- If you change a rule in KopiaUI or another program, it can take a minute until the tab knows it.

## Related

- [Disk scanning](disk-scanning.md)
- [Check your backups](guide-check-backups.md)
- [Policies](policies.md)
