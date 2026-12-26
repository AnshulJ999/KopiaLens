# New backup

**New backup…** starts backing up folders of this computer. You pick the folders, see what can stay out, and choose when they run and how long backups are kept. Open it from the Dashboard or from **Sources**.

Making a backup needs the **Non-destructive** permission or higher ([Permissions](settings.md#permissions)).

## 1. What to back up

Select a suggestion, such as **My files** or **My whole user folder**, or add any folder: type its path, or select **Browse…**. The path is on the computer running KopiaLens. In Docker, it's the path inside the container.

You can pick several folders. Kopia keeps a separate backup of each. A suggestion replaces the one you picked before and keeps the folders you added yourself.

## 2. What to leave out

KopiaLens looks through the folders and lists what most people leave out, with its size: temporary files, caches, developer packages, log files, and virtual machine disks. What comes back by itself is ticked. The rest is up to you.

- To see what a list matches, select the arrow at its end.
- To leave out something else, type a rule, such as `*.iso` or `/Movies/Old/`, or paste the full path of a file or folder inside the folders you picked.
- If KopiaLens can't look into a folder, it still offers the lists, without sizes. **Try again** looks once more.

The rules go into the policy these folders already follow, usually the Global policy. If other backups follow the same policy, the summary says how many, and KopiaLens asks before it changes them. A folder with an exclusion list of its own would stop following the shared one, so KopiaLens doesn't make one.

## 3. When, and how long to keep it

In a repository with a schedule, new folders follow it. Pick another schedule, and only these folders get it. **How long to keep backups** works the same way.

**More settings** has a description for the first backup, an exact estimate by kopia, and the policy editor.

## Start it

The summary shows the size, where the backup goes, and warnings: the repository is on the drive you're backing up, or there may be too little room.

- **Back up now** saves your choices and starts the backup. The first one copies everything and can take hours. Later ones only copy what changed.
- **Save only** saves without starting a backup yourself. The app that runs the backups may start a new folder at once, because kopia treats a folder without a backup as a missed one. KopiaLens says so before you confirm.
- **Start over** clears what you chose. The arrow at the top goes back and keeps it.

## Who runs later backups

Later backups are taken by the app that runs this repository's backups: KopiaLens, or another app such as KopiaUI ([Who runs backups](backups.md#who-runs-backups)). A folder set to **Only when I start it** is never backed up on a schedule.

## Related

- [Start backing up from scratch](guide-start-from-scratch.md)
- [Backups](backups.md)
- [Policies](policies.md)
