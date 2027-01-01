# Repository

The Repository tab shows the repository itself: its health, storage, maintenance and settings. Check it when something looks wrong, or before you run maintenance.

![Screenshot: the Repository tab with its cards and details](images/repository.png)

## Health

The **Health** card lists anything that needs attention. **All checks passed.** means none of these were found:

- This connection can't run maintenance, because another user or computer is the [maintenance owner](glossary.md#maintenance-owner).
- Snapshots in the repository use a different spelling of this computer's name, or two spellings.
- Maintenance has never run, or there was no full maintenance for more than 7 days. Space from deleted data isn't freed until it runs. It doesn't matter who starts it: full maintenance from a script counts too.
- The repository has no KopiaLens index yet.
- The drive or volume holding the repository is nearly full.
- The repository grew a lot in the past week.
- KopiaLens's retention check disagrees with kopia for some sources.

Where a fix is a kopia command, **Copy fix** copies it. The **X** dismisses a warning until something new happens. Dismissed ones stay behind the **dismissed** link beside the title.

## The cards

| Card | What it shows |
|---|---|
| **Storage** | The storage type (for example `filesystem`, `s3`), where the repository is, and the free space where KopiaLens can read it |
| **Content** | How many pieces the repository stores, their total size before and after compression, and the change over 7 days |
| **Maintenance** | The maintenance owner, when maintenance last ran, and when the next quick and full runs are due. While maintenance runs on this computer, also who runs it and since when. **Run maintenance…** starts one ([Maintenance](maintenance.md)) |
| **KopiaLens index** | The size of KopiaLens's index for this repository, how many paths and file versions it holds, and the size of the audit log |

Select **Refresh** to read the numbers again from kopia.

## Details

The **Details** table lists the repository's settings as kopia reports them:

| Row | What it means |
|---|---|
| **Description** | The repository's name in KopiaLens and KopiaUI. **Edit…** changes it |
| **Connection file** | The [connection file](glossary.md#connection-file) KopiaLens uses |
| **Connected as** | The user and computer this connection backs up as. **(read-only)** for a [read-only connection](glossary.md#read-only-connection) |
| **Snapshot scripts** | Whether this computer runs a policy's own commands before and after a backup ([Snapshot scripts](backups.md#snapshot-scripts)) |
| **Speed limits** | How fast kopia may upload to and download from the repository. **Edit…** changes them ([below](#speed-limits)) |
| **Encryption**, **Hash**, **Splitter** | How kopia encrypts data, names pieces and cuts files into pieces. Chosen when the repository was created |
| **Error correction** | Extra data kopia stores to repair small storage errors, or **Off** |
| **Format version**, **Pack size**, **Epoch index** | kopia's storage format details |

**Show command** shows the kopia command behind the table. **Verify backups…** checks that your snapshots can be read ([Checking backups](backups.md#checking-backups)). **Change password…** gives the repository a new password.

## Speed limits

A limit keeps backups from using your whole connection. Next to **Speed limits**, select **Edit…** and enter megabytes per second. An empty field means no limit. An upload limit slows backups. A download limit slows restoring, verifying, and indexing.

kopia keeps the limits in the [connection file](glossary.md#connection-file), so they count for this computer only, and for every app that uses the same file. If KopiaUI shares the connection, restart KopiaUI to apply them there. Backups that KopiaLens runs follow a new limit at once. A backup or restore you started yourself keeps the speed it began with. Kopia evens the speed out over a minute, so a short backup can still go at full speed.

A repository you reach through a kopia server has its limits on that server.

## Change the password

**Change password…** asks for the current password and the new one. Your backups stay as they are and are open to the new password only.

- **Nobody can recover the password.** Store the new one somewhere safe, such as a password manager.
- **Other computers** that use the repository need the new password afterwards. Until then, their backups fail.
- **Quit KopiaUI first** if it has the repository open. If it shares KopiaLens's connection file, it knows the new password after its next start. With a connection of its own, it needs the new password.
- KopiaLens doesn't change the password while a backup, an index run, or another job is running on the repository, or while a snapshot of it is mounted.
- **If a change is cut off,** by a crash or a storage that stops answering, KopiaLens puts the old password back, at the latest when it starts again.

It needs **Full Access**, and API tokens can't do it. Repositories created with kopia 0.8 or older can't change their password.

## Versions worth pruning

This list finds old versions of big files that free the most space on their own. Select **Find them**. Each row names the file, the version, its size and what deleting that version gives back. **Prune…** opens [Prune versions](prune.md) for that file.

The list needs an index. On a repository indexed for the first time, it's available after the next index run.

## Raw kopia output

**Raw kopia output** shows kopia's own text for the repository. **Run blob stats…** counts every stored file in the repository's storage. It's slow on large repositories and asks before it starts.

## Related

- [Maintenance](maintenance.md)
- [Repositories](repositories.md)
- [How KopiaLens counts space](space.md#when-the-space-comes-back)
