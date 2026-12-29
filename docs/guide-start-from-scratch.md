# Start backing up from scratch

This guide is for you if you've never used kopia. By the end, KopiaLens backs up the folders you choose on a schedule, and you've checked that the first backup worked.

## Before you start

You need somewhere to keep the backups, away from the files themselves. A backup on the same drive is lost with the drive. Good choices:

- Another drive in the computer, or a USB drive.
- A network share on a NAS.
- Cloud storage: Backblaze B2, Amazon S3 or another S3-compatible service, SFTP, Google Cloud Storage, Azure, or WebDAV.

Kopia stores your backups in a [repository](glossary.md#repository) there. It encrypts everything with a **repository password** that you choose.

**Warning:** without the repository password, nobody can read the backups, including you. Kopia can't reset it. Store it in a password manager or somewhere safe away from the computer.

## 1. Choose where your backups live

1. Open KopiaLens. On the welcome screen, choose **No, I'm new to kopia**, then **Start setup**.
2. Pick a kind of place. **Another drive in this computer** is chosen already when there is one.
3. Check the folder. KopiaLens suggests one and makes it if it isn't there yet. For cloud storage, fill in its details instead.
4. Enter a **Repository password** twice.
5. Select **Create it**.

If setup is already done, use **Add repository…** in the repository list at the top of the window ([Repositories](repositories.md)).

## 2. Protect KopiaLens

This is a second password, for opening the app. Your backups keep their own. Choose encryption too ([Sign-in and your account](sign-in.md)). You can skip this step. Then save the [recovery key](recovery-key.md) KopiaLens offers: if you forget a password, it's the only way to get it back.

## 3. Choose what to back up

The page is filled in already: your own folders, without caches and temporary files, every day at 22:00, kept for a year. Change anything you like, now or later ([New backup](new-snapshot.md)).

## 4. Start the first backup

1. On the **Summary**, check what you chose.
2. Select **Save a reminder…**. It saves a text file that says where your backups are and what each password is for. The passwords aren't in it.
3. Select **Start the first backup**.

The Dashboard opens and shows how far the backup is. The first backup copies everything, so it takes the longest. Later backups only add what changed. When it's done, KopiaLens reads it into its index by itself.

From now on, KopiaLens backs up on the schedule while it runs. The desktop app starts when you sign in to your computer and stays in the tray.

## 5. Check the backup

1. Open the **Snapshots** tab. Each folder's snapshot is listed with its size.
2. Open the **Tree** tab, pick a folder, and look inside.
3. Right-click a small file and select **Download**. Open the file to check it.

## What to do next

- Keep a second copy somewhere else: add another repository, on another drive or in the cloud ([Repositories](repositories.md)).
- See what's not backed up yet ([Check your backups](guide-check-backups.md)).
- Learn how to get files back ([Restore files](guide-restore-files.md)).
- Get told when a backup fails ([Notifications](notifications.md)).
