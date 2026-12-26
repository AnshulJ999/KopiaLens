# Dashboard

The Dashboard answers one question first: is everything backed up? It covers every repository you connected, and Backblaze, whichever one is open.

## The line at the top

- **All backups are up to date**: every folder was backed up on time, and every repository could be read.
- **2 things need you**: something is wrong. Each problem has its own line, with a button that leads to the fix.
- **No new problems**: there are only problems you dismissed. Select **dismissed** to see them.
- **First backup running**: a new repository's first backup, with how far it is.

KopiaLens tells you when:

- a folder wasn't backed up on time (more than two hours late)
- a repository can't be reached, for example because its drive isn't connected. **Details** shows what kopia said
- backups stopped, or a backup, delete, or other task failed
- the index couldn't be updated
- Backblaze hasn't finished a backup for more than 7 days

To dismiss a problem, select its **×**. It stays away, on every device, until something new happens: the folder is late again after a backup, or another task fails.

## The cards

| Card | What it shows |
|---|---|
| **All folders** | Every folder that is backed up, with its last backup in each repository and when the next one is due. Late folders come first. **In one repository only** lists folders with no second copy |
| **Where your backups go** | Each repository and Backblaze: how it is doing, what it holds, and how much room is left. Each mark is a day, coloured when something was backed up |
| **Today** | When backups ran today, and what is still planned |
| **Lately** | The last backups, and how much new data they added |
| **Maintenance and index** | When kopia last tidied each repository, when it does so next, and when KopiaLens last read it |
| **Growth in 7 days** | How much each repository grew, and roughly when its drive is full. Known after KopiaLens has measured for a week |
| **Disk space** | How full the drives with your repositories are |

Select a repository or a folder to open it.

To move, widen, hide, or add cards, select **Arrange**. Drag a card, or use its buttons. **Back to the default** undoes all of it.

## After a first setup

**Getting started** lists what comes next: the first backup, trying to get a file back, and keeping a second copy somewhere else. KopiaLens ticks what is done. **Hide this** removes the list.

## Open another page first

To open KopiaLens on another page, set **Settings → General → Open KopiaLens on**.

## Related

- [Sources](sources.md): one repository's folders, and what each one costs in space.
- [Check your backups](guide-check-backups.md)
- [New backup](new-snapshot.md)
