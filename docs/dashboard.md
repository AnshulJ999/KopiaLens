# Dashboard

The Dashboard answers one question first: is everything backed up? It covers every repository you connected, and Backblaze, whichever one is open.

## The line at the top

- **All backups are up to date**: every folder was backed up on time, and every repository could be read.
- **2 things need you**: something is wrong. Each problem has its own line, with a button that leads to the fix.
- **No new problems**: there are only problems you dismissed. Select **dismissed** to see them.
- **First backup running**: a new repository's first backup, with how far it is.
- **Your backups aren't all indexed yet**: KopiaLens is still reading a repository for the first time, so it can't say yet whether every folder is on time.

KopiaLens tells you when:

- a folder wasn't backed up on time (more than two hours late)
- a repository can't be reached, for example because its drive isn't connected. **Details** shows what kopia said
- a drive that is always connected has been gone for a day. **See what comes back…** opens [Drive recovery](drive-recovery.md) for it. You can choose another time, or never ([Drives that are gone](disk-scanning.md#drives-that-are-gone))
- backups stopped, or a backup, delete, or other task failed
- the index couldn't be updated
- Backblaze hasn't finished a backup for more than 7 days
- a repository had no full maintenance for more than 7 days
- a drive with a repository has less than 5% free, or fills up within two weeks at the present pace

A backup that was stopped before it finished doesn't count as done: the folder is late until a backup finishes.

**Files missing**, in the line below the title, lists the files that should be in the last backup of their folder and aren't ([Missing files](excluded.md#missing-files)).

To dismiss a problem, select its **×**. It stays away, on every device, until something new happens: the folder is late again after a backup, or another task fails.

## The cards

| Card | What it shows |
|---|---|
| **Where your backups go** | Each repository and Backblaze: how it is doing, what it holds, and how much room is left. Each mark is a day, coloured when something was backed up |
| **Your drives** | How much of each drive is in the latest snapshots of a repository, only in Backblaze, or in no backup. Most of the last part is usually what your own rules leave out. Select a drive to see it in [Excluded](excluded.md). **What if a drive fails?** opens [Drive recovery](drive-recovery.md) |
| **All folders** | Every folder that is backed up, with its size, its last backup in each repository, and when the next one is due. Late folders come first. Select a column's title to sort by it, and a third time for the usual order. **In one repository only** lists folders with no second copy |
| **Today** | When backups ran today, and what is still planned |
| **Lately** | The last backups, and how much new data they added |
| **Maintenance and index** | When kopia last tidied each repository, when it does so next, and when KopiaLens last read it |
| **Files at risk** | **Missing** files should be in the last backup and aren't. Files you marked as fine don't count. **New** and **Changed** ones are waiting for the next backup. Select a figure to list the files |
| **Ready to restore** | When KopiaLens last checked each repository, its last full maintenance, and whether your [recovery key](recovery-key.md) opens it. Select an entry to do something about it. Checks that ran outside KopiaLens aren't known here |
| **Growth in 7 days** | How much each repository grew, and roughly when its drive is full. Known after KopiaLens has measured for a week |
| **Disk space** | How full the drives with your repositories are |

**Your drives** and **Files at risk** need the lists of your drives ([Set it up once](excluded.md#set-it-up-once)). Their figures are worked out in the background and can be up to half an hour behind.

Select a repository or a folder to open it.

To move, widen, hide, or add cards, select **Arrange**. Drag a card, or use its buttons. **Back to the default** undoes all of it. Arranging the Dashboard needs **Pro** ([Free and Pro](licensing.md)).

### With Backblaze alone

If you have no kopia repository, the Dashboard shows four cards:

| Card | What it shows |
|---|---|
| **Where your backups go** | How Backblaze is doing, and how much it holds |
| **Your drives** | How much of each drive is in Backblaze, and how much is in no backup |
| **Backed up lately** | How many files Backblaze backed up on each of the last days, and their size |
| **Most new files in 30 days** | The folders most of the new files came from |

The other cards come with your first repository.

## After a first setup

**Getting started** lists what comes next: the first backup, trying to get a file back, and keeping a second copy somewhere else. KopiaLens ticks what is done. **Hide this** removes the list.

## Open another page first

To open KopiaLens on another page, set **Settings → General → Open KopiaLens on**.

## Related

- [Sources](sources.md): one repository's folders, and what each one costs in space.
- [Check your backups](guide-check-backups.md)
- [New backup](new-snapshot.md)
