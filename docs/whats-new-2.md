# What's new in KopiaLens 2.0

Everything you can notice after updating from 1.1.2. For the short version, see the [release notes](https://github.com/AnshulJ999/KopiaLens/releases/tag/v2.0.0).

The engine is new and written in Rust, and the interface is new too. Repositories, settings, accounts, and licences carry over, and nothing has to be indexed again.

## Dashboard

- A new first page for all your repositories and Backblaze together. Its first line says whether everything is backed up.
- Problems are listed with a button that leads to the fix: late folders, repositories that can't be reached, failed tasks, no full maintenance for a week, a drive that is nearly full, and Backblaze without a finished backup for a week. You can dismiss each one until something new happens.
- Cards show where your backups go, your drives, all folders, today's and recent backups, maintenance, files at risk, what is ready to restore, growth, and disk space.
- Cards can be moved, widened, hidden, and added (Pro).
- The table that used to be the Dashboard is now the **Sources** tab.

## Your drives and Excluded

- KopiaLens can keep a list of every file on the drives you choose: name, size, and dates, never the content. Nothing is read before you select **Start**.
- With a list, Excluded compares file by file with the latest snapshots of every repository. A file in two repositories counts once.
- Select a status to see why something isn't backed up: the rule and the policy it stands in, a limit, a stopped backup, or no backup at all.
- **Back this up…** changes the rule or starts a backup, and shows first how much that adds.
- **Missing files** lists what should be in the last backup of its folder and isn't, with the likely reason.
- Every scan is a snapshot of what was on the drive. Open an earlier day, or compare two dates. The last 30 days are free, and older ones need Pro.
- Each folder can keep its full history, only its latest list, or no list.
- A drive that is always connected and has been gone for a day is reported.
- Other computers can send the lists of their drives to a KopiaLens on a server, in Docker, or in Home Assistant.
- Folders of a kopia repository show as one line, and files that are only in the cloud are marked and never downloaded.

## Tools and drive recovery

- A new **Tools** tab puts the bigger tools in one place.
- **Drive recovery** shows what would come back if a drive failed: from kopia, only from Backblaze, or not at all.
- Try it with one folder: KopiaLens restores it and compares every file with the original.
- Restore a whole drive with one plan, from several repositories. It survives a restart, lists what it couldn't restore and why, and checks every file at the end (Pro).
- **Check a restore** compares restored files with the originals, even if the originals are gone.
- **Compare with Backblaze** shows which files of a drive Backblaze doesn't have.

## Recovery key and copies

- One optional recovery key gives back the password of every repository it covers, resets your KopiaLens sign-in, and unlocks its encrypted data.
- **Check my key** tells you what the key you wrote down opens.
- You can open the locked passwords without KopiaLens, with the open `age` format.
- Recovery keys from 1.x keep working for KopiaLens until you make a new one.
- The copy of the index in another folder now holds everything KopiaLens needs: settings, accounts, key files, lists of drives, and how your repositories are reached. Passwords are only in it if they're locked.
- A new install can go on from such a copy.

## Backups

- **New backup** suggests folders, shows how much junk can stay out, and lets you choose when it runs and how long backups are kept.
- A running backup shows how far it is and roughly how long it still takes.
- A backup that was stopped is marked as stopped, and no longer counts as done.
- If the storage stops answering during a backup, KopiaLens says since when, and notifies you after 5 minutes.
- When another app stops running a repository's backups, KopiaLens takes over again and tells you.
- After a backup, its task lists the old snapshots that retention removed.
- Speed limits for uploads and downloads, for each repository.
- Snapshot scripts can be allowed in Docker and on servers, by whoever starts KopiaLens.
- **Pause all** is greyed out, with the reason, where KopiaLens runs no backups.

## Restoring

- A restore goes on past files that can't be restored, and lists them with the reason afterwards.
- It ends at once when the disk is full or the target drive is gone.
- After a restore that was stopped or broke off, half-written files are removed, so restoring again brings them back whole.
- **Keep existing** says how many files it kept that differ from the snapshot.

## Deleting and maintenance

- Deletes, prunes, and merges wait for each other and for indexing, show their place in line, and start by themselves. They remove exactly what the preview showed.
- Deleting several snapshots goes on when one of them is already gone.
- If a backup that ran during a delete brings old snapshots back, KopiaLens tells you and offers to delete them again.
- The delete window names folders that would lose their last finished backup.
- Maintenance without kopia's safety wait no longer runs beside KopiaLens's own backups.
- While another app runs maintenance on this computer, KopiaLens says who and since when.
- Maintenance warnings go by full maintenance, whoever started it.

## Retention and Simulate

- Simulate starts from the retention in force, says which policy each number comes from, and updates while you type.
- Apply the result to one folder or to the policy it follows, and see every snapshot that would go first.
- Try a number on all sources at once.
- Save your own sets of numbers.

## Search

- Several words in any order, exact text in quotes, `-` to leave something out, and `OR`.
- Typed filters: `ext:`, `size:`, `versions:`, `is:deleted`, `name:`, `seen:`, `first:`, and `copies:`.
- Saved searches.
- Sorting by stored or reclaimable space covers every file, not only the top 10,000.
- Filters apply to folders too: a folder counts only the files that match.
- Date filters go by your own clock, and include the last day.

## Snapshots, Tree, and panels

- Churn and reclaimable space are always there. **Analyze** is gone, because nothing has to be worked out in advance.
- **Compare 2 snapshots** shows a table of new, changed, and deleted files, with their sizes before and after.
- A folder's **Reclaimable** says separately what more would come back with identical copies elsewhere.
- Tabs keep their place when you come back.

## Repositories

- Change a repository's password. If the change is cut off, KopiaLens puts the old one back by itself.
- When you create a repository, KopiaLens suggests a folder on another drive and warns you if it's on the same one as your files.
- Open a repository in a window of its own (`Ctrl+N` in the desktop app).
- A read-only repository stays read-only for scripts too.

## Indexing

- Much faster: on a repository with 5.5 million files and folders, a nightly run went from about 15 minutes to under 20 seconds.
- The index takes about a quarter of the space it did.
- KopiaLens can look for new backups when you open it, and index them within seconds.
- **Index all repositories** updates them one after another.
- If KopiaLens can't read a repository's saved password, it says why indexing is slow, and speeds up once you type it.
- Indexing keeps the dates of files whose first snapshots have expired, also when it starts from scratch.

## Speed and memory

- Most pages open at once. 78 everyday questions to the app took 179 seconds in 1.1.2 and take under 2 seconds now.
- A few minutes after the last click, KopiaLens holds about 80 MB, where 1.x kept up to 1 GB until a restart.
- Downloads are about half the size.
- KopiaLens starts kopia only when something has changed, so backup drives stay quieter.

## Look, tables, and phones

- A layout of its own for phones, with a bar at the bottom and rows as cards. Larger areas to tap on tablets.
- KopiaLens can go on a phone's home screen.
- Teal is the new light theme. If you used Daylight or never chose a theme, KopiaLens opens in Teal once; pick Daylight again to keep it. Other themes stay as you chose them, except Slate and Sky Blue, which became colours of Kopia Blue.
- Kopia Blue, Lilac, and Parchment use more of their own colour, and the main button in Lens is calmer.
- Settings shows each theme as a small picture, and contrast has three steps.
- Sources can be switched between **Simple** and **Advanced**. Each keeps its own columns, order, and widths.
- **Customize** changes the main colour and the contrast of any theme. Pro adds where the colour goes, single colours, corners, and saving, sharing, and importing your own themes.
- Use any font installed on your computer.
- Tables work with the keyboard, and rows can be copied into a spreadsheet.
- Dates and times can be written the way you prefer, for all tables or one column.
- Choose the page KopiaLens opens on.
- The address names the open repository and tab, so Back and bookmarks work.

## Backblaze Personal Backup

- KopiaLens is complete without a kopia repository: a Dashboard of its own, lists of your drives, and a **Tools** tab that shows what Backblaze would bring back if a drive failed.
- **Health** tells files that only moved from files that are really gone, and shows which folders they left.
- The first index shows which drive it is on and how far it is.
- Upload sizes in **Sessions** are right. Before, KopiaLens read the wrong field, and counted files that were removed.
- KopiaLens keeps out of Backblaze's way while it reads its files.
- Since version 10.0.3, Backblaze's lists no longer name the files it leaves out. For drives with a list of their own, KopiaLens fills them in, each with the rule that leaves it out.
- Search has the new words, quotes, and `ext:`, `size:`, and `name:` filters.
- The drive filter works on a Mac's data.
- Each computer's Backblaze data has an index of its own, so switching between them no longer starts from scratch.

## Setup, help, and settings

- Setup asks whether you've used kopia before, and has its own way for people who are new to it.
- **What's new** opens once after an update, and shows what an update brings before you install it.
- Tasks say when a job was interrupted by a crash or a power cut.
- The audit log includes changed settings, accounts, and pauses.
- **Email support** in **Report a problem** is there for everyone.
- Sample data is downloaded when you ask for it (10.8 MB).
- Data from a newer version opens, with a notice.

## Fixed

- Signing in no longer loops after you turn HTTPS off.
- A wrong password could delete the connection it was meant for.
- Times from the index were wrong outside UTC.
- Restoring into a folder that exists brought nothing back with **Keep existing**.
- Files could be missing from answers in small repositories.
- A folder whose backups were resumed got none for up to four hours.
- Verify could miss damage, because kopia read from its cache on your computer. KopiaLens now reads from the repository itself.
- Simulate could promise too much space right after a backup.
- A repository's growth could read "+0 B in 7 days".
- **These addresses** couldn't be chosen in remote access.
- Opening KopiaLens by a name it doesn't know now says where to add that name.
- Encrypting the index no longer needs the internet the first time.
- Lowering the encryption level during an index run could lock that index.
- A policy saved while KopiaLens started its backups wasn't used until hours later.
- Reviewing a policy with a `!` rule could slow the whole app for minutes, and show a wrong number.
- A script that asked to delete files from an empty list of backups deleted them from all of them.
- Repositories without compression showed "Packed 0 B".
- Backups stopped when kopia came from Scoop or Chocolatey.
- On a Mac with a locked Keychain, `klens login` said that the token was saved.
- Diagnostics hid version numbers as if they were IP addresses.

## Gone

- Settings that no longer do anything, such as the memory limit, processor threads, and ranked files.
- The **Analyze** button in Snapshots.
