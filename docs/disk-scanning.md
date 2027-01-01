# Disk scanning

KopiaLens reads your disks to show what no backup covers, to preview exclusion rules and to size a folder before a new snapshot. This page explains the lists it keeps of your drives, how to add another computer or a network share, and how folders without a list are read.

## Lists of your drives

KopiaLens can keep a list of every file on the drives you choose: name, size and dates, never the content. The [Excluded](excluded.md) tab compares these lists with your backups, and rule previews and the New backup page use them too.

Set them up on the first page of the Excluded tab, or in **Settings → Disk scanning → Lists of your drives**. Nothing is read before you select **Start**.

### Which drives

Every local drive is ticked. Select **Folders** beside a drive to treat some of its folders differently:

| Choice | Newest snapshot | Older snapshots |
|---|---|---|
| **Full history** | Every file | Every file, as it was that day |
| **Latest only** | Every file | Only the folder's size and number of files, not the names |
| **Don't scan** | Nothing | Nothing |

The choice closest to a folder counts. When you change a folder to **Latest only** or **Don't scan**, KopiaLens asks first, because its earlier files are then dropped from the lists. Nothing on the disk changes.

**Let Everything help with the first list** shows your drives within seconds on Windows, if Everything is running. KopiaLens's own list takes its place as soon as it's ready.

### How often

KopiaLens lists the drives once a day by default. You can choose every 1, 6 or 12 hours, every 3 days, every week, or only when you start it. After the first time, it reads only the folders that changed, on Windows and macOS. Linux doesn't keep such a record, so the drive is read again each time.

Each scan makes a snapshot, and older ones are thinned out: 48 hourly, 7 daily, 4 weekly, 12 monthly and 3 yearly by default. The hourly ones reach back 48 hours, so they only matter if you scan more than once a day. An unchanged file is stored once, however many snapshots hold it. If a drive suddenly holds much less than before, KopiaLens tells you and keeps the earlier snapshots until you confirm it.

### Folders that change all the time

Temporary files, caches, developer packages and the system's own folder are kept as **Latest only**, so they don't fill the history. Untick a group to keep its full history.

### Kopia repositories

A folder with a kopia repository shows as one line with its size. KopiaLens doesn't go into it: a repository can have hundreds of thousands of folders, and going through them keeps a hard disk busy for a long time. The size comes from Everything, or from KopiaLens itself if the repository is connected. Otherwise it shows **Not counted**.

To list one all the same, select **Folders** beside its drive and choose **Latest only** or **Full history** for that folder.

### Fingerprints

A fingerprint is a short code worked out from a file's content. With it, KopiaLens can tell whether a restored file is exactly what it was.

- **Use the fingerprints of your backups** takes over the ones Backblaze keeps. This takes seconds and reads no files.
- **Also read every file** covers the rest, and finds files that went bad on the disk. The first time can take hours for a hard disk. After that, only new and changed files are read. You can pause it in the Excluded tab. Files that lie only in the cloud are never read.

### A second copy

The lists are part of KopiaLens's own data. If the disk that holds it fails, they're gone too, so the page offers a copy on another disk ([Copies of KopiaLens's data](indexing.md#copies-of-kopialenss-data)).

If a list is ever damaged, KopiaLens goes back to that copy and tells you. Without a copy it reads the drive again, and the drive's earlier snapshots are lost.

### Drives that are gone

When a drive that is always connected has been gone for a day, the Dashboard says so and you get a notification. If it has failed, [Drive recovery](drive-recovery.md) shows what comes back from your backups.

Only drives that were there on every day KopiaLens ran in the last two weeks count, or since you listed them, if that is at least three days. A drive you plug in now and then is never reported. **Settings → Disk scanning → Tell me when a drive is gone** changes the time, or turns this off.

### On a Mac

macOS keeps some folders, such as Documents of other apps, Mail and Photos, from programs without **Full Disk Access**. To list them too, open **System Settings → Privacy & Security → Full Disk Access** and turn it on for KopiaLens. Without it, those folders show **couldn't be read**, and the rest works. After an update of KopiaLens, macOS may ask for this again.

## Add another computer

A KopiaLens on a server, in Docker or in Home Assistant can't see the disks of your computers. Each computer can list its own drives and send the lists there:

1. On the server, open **Excluded → Drives and schedule** and select **Add a computer…**. It shows a code that is good for 15 minutes and for one computer.
2. On the other computer, open the KopiaLens desktop app, go to **Settings → Disk scanning → Join another KopiaLens**, and enter the address and the code it shows. Without the app, run `klens helper join <address> <code>`.
3. Its drives show up on the server. Choose there which ones to list, as for the server's own.

The computer sends only lists and fingerprints, and only what changed. It can't see your backups, and the server can't change anything on it. While the server is off, it goes on listing and sends the lists later.

- With the desktop app, turn on **Start at logon**, so that it runs whenever you are signed in. On Linux, `klens helper join` sets up a service of your account.
- The other computers have to reach the server ([Remote access](remote-access.md)).
- If the computer has another name in your backups, select **Edit** beside it and enter that name.
- The lists on that computer are always encrypted. If its KopiaLens uses [encryption](encryption.md), they open with it: when it asks for its password after a start, its lists wait until you unlock it. Otherwise the key is kept in the system's password store. On a Linux computer without one, the key is in a file that only your account can read, which protects less.

## Folders without a list

What follows is about drives and folders without a list. Choose how they're read in **Settings → Disk scanning → Read the disk with**:

| Choice | What it does |
|---|---|
| **Automatic** | Windows only. Uses Everything when it's running, otherwise the KopiaLens scanner |
| **Everything** (default on Windows) | Windows only. Everything is a free file index by voidtools. It answers at once and never reads the disk itself. KopiaLens includes Everything's command-line tool, so you only install Everything |
| **KopiaLens scanner** | KopiaLens's own scanner. It works on Windows, Linux, macOS, in Docker and in Home Assistant |
| **Off** (default on Linux and macOS) | KopiaLens doesn't read the disk. The Excluded tab and rule previews stay empty |

The KopiaLens scanner counts folders by reading the disk. It never changes, moves or deletes a file. A big drive stays busy while the scanner counts it, so the scanner is off until you choose it.

### What the KopiaLens scanner counts, and when

The scanner counts only what you ask for:

- When you open a folder in the Excluded tab, KopiaLens counts that folder. It counts for up to the **Scan time limit** (15 seconds by default) while you wait. A subfolder that needs longer shows **Not counted**.
- To count a folder or drive to the end, right-click it in the Excluded tab and select **Count size**. The count shows above the table with **Stop**.
- The drive list shows **Not counted** until you count a drive. Hold the pointer over **Not counted** to see the used space of that drive.
- When you leave the Excluded tab, KopiaLens stops the counts it started for you, unless **Keep counting after the time limit** is on. A **Count size** keeps going.

KopiaLens keeps each counted size until you count that folder again, or until KopiaLens restarts. **Keep counted sizes** changes that. The Excluded tab shows when the sizes were counted.

The scanner counts at most one folder at a time on each disk. It uses fewer threads on hard disks, USB drives and network shares. If a disk stops answering, KopiaLens stops the count.

Like kopia, the scanner doesn't follow links (symbolic links and junctions), so it counts what a snapshot holds. Everything counts the files behind a link, so its totals can be a little higher. To count what links point to, turn on **Follow links**.

On Linux and macOS, another disk can be mounted inside a folder. The scanner doesn't go into it, and the Excluded tab shows it as **other disk**. Open it to count it on its own.

The scanner never counts KopiaLens's own data folder or the folders where it mounts snapshots.

## Settings

| Setting | Default | What it does |
|---|---|---|
| **Lists of your drives** | Not set up | Opens the page described in [Lists of your drives](#lists-of-your-drives) |
| **Tell me when a drive is gone** | After 1 day | How long a drive that is always connected can be away before KopiaLens tells you ([Drives that are gone](#drives-that-are-gone)) |
| **Join another KopiaLens** | | Sends the lists of this computer's drives to another KopiaLens ([Add another computer](#add-another-computer)) |
| **Read the disk with** | Everything (Windows), Off (Linux and macOS) | For folders without a list. See the table above |
| **Scan time limit** | 15 seconds | How long a folder you open is counted while you wait |
| **Keep counting after the time limit** | Off | A folder you open is counted to the end, even after you leave it |
| **Count drives and places on their own** | Off | The Excluded tab counts each drive's total when it opens |
| **Look for ignore files when indexing** | Off | Each index run searches the backed-up folders of the computer running KopiaLens for ignore files, such as `.kopiaignore`. With Everything, this search always runs, because it costs nothing |
| **Follow links** | Off | Counts what links and junctions point to |
| **Scanner threads** | Automatic | How many folders the scanner reads at the same time. Automatic uses up to 8 on an SSD and 2 on a hard disk, a USB drive or a network share |
| **Keep counted sizes** | Until you recount | How long a counted size is used |
| **Everything (es.exe) path** | | Where `es.exe` is, if KopiaLens doesn't find it |
| **Excluded-folder tolerance** | 5% | For folders without a list: one counts as backed up in the Excluded tab when less than this share of it is excluded |
| **Show this computer's drives** | On | Lists the drives of the computer running KopiaLens in the Excluded tab. Turn it off on a server that only checks shared folders |

## Install Everything (Windows)

1. Select **Get Everything** in the Excluded tab or in **Settings → Disk scanning**. The voidtools download page opens.
2. Download and run the Everything installer.
3. Keep Everything running. It starts with Windows by default.
4. In KopiaLens, open the Excluded tab again.

## Check other places

The Excluded tab lists the drives of the computer running KopiaLens. You can add other places: a network share, a mounted folder, or a folder that Docker or Home Assistant gives to KopiaLens.

A KopiaLens server can check the files of other computers this way, if they share them. Where you can install KopiaLens on them, [adding the computer](#add-another-computer) is faster and needs no share.

To add a place:

1. Open **Settings → Disk scanning**.
2. Select **Add a place**.
3. In **Folder on this computer**, enter the folder as the computer running KopiaLens sees it, for example `/mnt/sam-pc/Users` or `\\nas\photos`.
4. If the backups hold the same files under another path, enter that path in **Backed up as**, for example `C:\Users`.
5. If only one computer's backups hold those files, enter its name in **On computer**, for example `sam-pc`. KopiaLens suggests the computer names it finds in your backups.
6. Select **Save**.

The place now shows in the Excluded tab beside the drives, and under **Drives and schedule**, where you can give it a list. Inside it, KopiaLens compares each folder with the path in **Backed up as**, so a share of `C:\Users` on `sam-pc` is checked against that computer's backups of `C:\Users`.

**Exclude…** and **Policy…** in the Excluded tab use the backed-up path, so a rule you add there applies to the backups of that folder.

### In Docker

Mount the share into the container, then add the folder inside the container as a place. For example, mount the share at `/shares/sam-pc` and enter `/shares/sam-pc` in **Folder on this computer**. Docker Desktop on Windows and macOS reads folders from the computer slowly, so a count there takes longer than on Linux.

### In Home Assistant

Add the share in Home Assistant's **Settings → System → Storage → Add network storage**. It then appears under `/media`, `/share` or `/backup` in the add-on. Add that folder as a place.

## Limits

- On Windows, network drives and removable drives don't show as drives. Add a network share as a place instead.
- A folder on a network share takes longer to count than a local folder.
- Everything counts only the places it indexes. For a place it doesn't index, the Excluded tab shows **Not indexed**.
- KopiaLens only reads folders. It never changes, moves or deletes a file on disk.

## Related

- [Excluded](excluded.md)
- [Settings](settings.md)
- [Running KopiaLens in Docker](docker.md)
- [Home Assistant](home-assistant.md)
