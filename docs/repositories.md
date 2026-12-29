# Repositories

Open the repository menu at the top left to switch repositories, add one, or manage them. **Manage repositories…** opens **Settings → Repositories**.

## Adding a repository

Select **Add repository…**. kopia connections found on this computer are listed first: tick the ones you want and select **Use this repository**. Below them you can add another one:

- **Connect to an existing one**: choose where it is, fill in how to reach it, and enter its repository password.
- **Create a new repository**: choose where your backups go, and a password. For another drive, KopiaLens suggests a folder and shows how much space is free. It warns you when the place is on the same drive as your own files, since both would be gone if that drive failed.

The repository password opens your backups, and nobody can reset it. Save it in a password manager or on paper, away from this computer.

If you close the window after you typed something, KopiaLens asks first.

A new repository is indexed at the next scheduled time, or when you select **Index now** in the top bar.

### Where the connection file goes

Connecting or creating a repository writes a small kopia connection file: where the repository is and how to reach it. **Advanced options → Connection file** picks its place:

- **KopiaLens's folder** (the default): used by this KopiaLens only. Removing the repository can remove it too.
- **kopia's folder, shared with KopiaUI**: KopiaUI and the kopia command line see the connection too. KopiaUI then lists the repository and may run its own backups and maintenance on it. Not offered in Docker.
- **Another folder…**: any folder you choose.

Connections found on this computer stay where they are.

## Managing repositories

Each repository in **Settings → Repositories** shows where it's stored and when it was last indexed.

- **Order**: the arrows set the order of the repository menu.
- **Check**: asks kopia whether the repository can be reached. If kopia no longer remembers the repository password, enter it here.
- **Index**: updates the index for that repository.
- **Edit…**: rename the repository or change its short name. **Move connection…** in the same window moves its [connection file](glossary.md#connection-file) into KopiaLens's folder.
- **Read-only connection**: see below.
- **Remove…**: see below.

## Read-only connections

A read-only connection is kopia's own lock: kopia refuses every change made through it. KopiaLens can still browse, search, index, mount and restore, but it can't back up, delete, pin or edit policies there, and those actions show as unavailable.

Turn it on when connecting (**Read-only connection**), or later in **Settings → Repositories**. It suits a computer that should only look at a repository, for example a second KopiaLens on another machine.

The lock belongs to the connection file. If KopiaUI or BlinkDisk uses the same connection, KopiaLens asks first, because that app then can't back up to the repository either. Turning it on or off opens the repository, so its storage must be reachable.

## Removing a repository

Removing a repository deletes what KopiaLens stores for it: its index and history. **The kopia repository and your backups are not touched**, and you can add the repository again later.

If KopiaLens created the connection file, you can delete it too. Keep it if KopiaUI or the kopia command line use that connection.

## Browsing a snapshot

In the Snapshots tab, double-click a snapshot (or select **Show in Tree** from its menu) to look inside it. An indexed repository opens it in the Tree tab. A repository that isn't indexed yet, or one reached through a kopia server, opens a folder browser that reads one folder at a time from kopia. Select **Restore…** on any file or folder to restore it.

## Repositories reached through a kopia server

A repository you connect to through a kopia server (KopiaUI or `kopia server start` on another computer) is browse-only:

- **Works**: the snapshot list, browsing and restoring files, pins, comparing two snapshots, mounting a snapshot, and the policies your server account may change.
- **Not available**: the index, and everything built on it (dashboard, space analysis, dedup, search, churn and cleanup). kopia doesn't allow those reads through a server.
- **You see the snapshots your server account may see.** By default that's the snapshots made as that account (`user@host`). If yours aren't listed, enter the user and computer the snapshots were made with under **Connect as** when you connect.

For full analysis, install KopiaLens on the computer that runs the kopia server, or connect to the storage directly.

## The kopia program

The bottom of **Settings → Repositories** shows which kopia program KopiaLens uses and its version. Select **Change…** to point to a different kopia, or **Find automatically** to go back to the default.
