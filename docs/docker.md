# Running KopiaLens in Docker

KopiaLens runs as a single container with kopia built in. You open it in a browser on port 7123, from the same machine or any other on your network.

## Quick start

1. Download [`compose.example.yml`](https://github.com/AnshulJ999/KopiaLens/blob/main/compose.example.yml) into a folder of your own and rename it `compose.yml`. This is the file:

   ```yaml
   # KopiaLens with Docker Compose. Save as compose.yml, change the time zone and paths, then: docker compose up -d
   services:
     kopialens:
       image: anshulj99/kopialens:latest
       container_name: kopialens
       hostname: kopialens
       restart: unless-stopped         # also how the Restart button in Settings works
       stop_grace_period: 30s
       ports:
         - "7123:7123"
       environment:
         TZ: "Europe/London"           # your time zone, for the nightly index time
         # PUID: "1000"                # run as this user and group (files in /config belong to them)
         # PGID: "1000"
       volumes:
         # Required: settings, the index and kopia's cache. Without it everything is lost on recreate.
         # Use a full path and create the folder first (Synology: /volume1/docker/kopialens, Unraid: /mnt/user/appdata/kopialens).
         - /opt/kopialens:/config
         # Mount your Kopia repository (if it's a local folder or network share) here so KopiaLens can see it.
         - /mnt/backups/kopia:/mnt/backups/kopia
         # Optional: backed-up folders, at the same paths as in your snapshots, so the Excluded
         # browser can compare the disk with your backups. Read-only is enough.
         - /home:/home:ro
         # Optional: snapshot mounts, visible on the host in this folder (see below).
         # - /mnt/kopialens-mounts:/mounts:shared
       # Optional: mounting snapshots. Remove the # from these lines and the /mounts line above.
       # The host needs /dev/fuse, or the container won't start.
       # devices:
       #   - /dev/fuse:/dev/fuse
       # cap_add:
       #   - SYS_ADMIN
       # security_opt:
       #   - apparmor:unconfined
   ```

2. Create the folder for `/config` (see [Folders](#folders)), then change the time zone and the paths under `volumes`.
3. Run `docker compose up -d` and open `https://<server address>:7123`.

KopiaLens serves HTTPS with a certificate it makes itself, so the browser warns about the certificate once. Accept it, or use your own certificate or a reverse proxy instead (see [Remote access and HTTPS](remote-access.md)). To serve plain HTTP, set `KOPIALENS_HTTPS=off`.

The first run shows setup: connect your repositories, choose a password, and start the first index (see [First-time setup](getting-started.md)). For the first 30 minutes after a start, setup is open to anyone who can reach the port. After that it asks for a **setup code**, printed in the container log (`docker logs kopialens`).

A new container has no kopia connections yet. Setup looks for folder repositories in the folders attached to the container, up to 3 folders deep, and lists each one under **Found on this computer**. Select **Connect…** next to it and enter the repository password.

If setup finds nothing, choose **Connect to an existing one**, then **Local folder**, and pick the repository's path inside the container. If that folder isn't there, the running container may have been started without its `volumes` line: `docker inspect kopialens --format '{{json .Mounts}}'` shows what it has.

The image is on Docker Hub as `anshulj99/kopialens` and on GitHub as `ghcr.io/anshulj999/kopialens`, for amd64 and arm64. `latest` is the newest release; a version tag such as `1.0.0` stays on that release.

## Folders

| In the container | What it's for | Needed |
|---|---|---|
| `/config` | Settings, the index, kopia's cache and connection files | Yes |
| Your repository's path | The kopia repository, if it's a folder or a network share | For folder repositories |
| Your backed-up folders | Lets the Excluded tab compare the disk with your backups | Optional |
| `/mounts` | Mounted snapshots | Optional |

**Mount `/config` on a volume.** Without it the index, settings and sign-in are lost whenever the container is recreated, and KopiaLens warns you about this.

**Use a full path for `/config`, and create the folder first.** Portainer and other tools that deploy compose files for you can't use a relative path like `./kopialens`. The usual places:

| Where it runs | Folder for `/config` |
|---|---|
| Linux server | `/opt/kopialens` |
| Synology | `/volume1/docker/kopialens` |
| Unraid | `/mnt/user/appdata/kopialens` |
| TrueNAS | a dataset, for example `/mnt/tank/apps/kopialens` |
| Docker Desktop (Windows, macOS) | `./kopialens`, next to the compose file |

On hosts with SELinux (Fedora, RHEL, Rocky), add `:z` to the `/config` line (`/opt/kopialens:/config:z`) if KopiaLens can't write there.

**Paths inside the container.** Each `volumes` line is a folder on the host, a colon, and the path where KopiaLens sees that folder inside the container.

- **Backed-up folders need the same path on both sides.** kopia records each folder by the path it was backed up from. Mount it at that path (for example `/home:/home:ro`), so KopiaLens finds it where your snapshots say it is.
- **The repository can use any path inside the container.** The same path as on the host is simplest. Setup finds the repository either way.

Cloud repositories (S3, B2, SFTP and the rest) need no folder: connect them in setup.

## Backing up from the container

KopiaLens can run your backups from the container (choose **KopiaLens** in **Who runs backups…**). It backs up only folders mounted into the container, so:

- **Mount each folder at its host path**, as above. kopia files a snapshot under the path it read, so `/home/me/photos` inside the container continues the host's `/home/me/photos` history.
- **Connect as the host's name.** kopia also files every snapshot under a `user@computer` name. Inside a container that would be `root@kopialens`, a separate history from the host's. When you connect the repository, open **More options** and fill **Connect as user** and **Connect as computer** with the name your existing snapshots use (it shows in the Snapshots tab, for example `me@my-server`). To fix an existing connection, KopiaLens offers **Connect as** in **Who runs backups…** when the names differ only in capitals. Otherwise, reconnect with the right name.
- **Read access.** The container's user (see below) must be able to read every folder it backs up. Restores also need write access.

**Docker Desktop on Windows can't continue Windows backups.** A Linux container sees `/data/photos`, not `D:\Photos`, so its snapshots start a new history. Back up Windows folders with the KopiaLens desktop app instead. Docker on Windows is fine for analysis.

Other computers can't be backed up from here: each computer runs its own backups (KopiaLens, KopiaUI or the kopia command line), and KopiaLens analyses all of them.

## Running as your own user

By default KopiaLens runs as root inside the container, like kopia's own image. To have the files in `/config` belong to your user instead, set `PUID` and `PGID` to that user's ids (`id -u` and `id -g` on the host). KopiaLens changes the owner of `/config` and `/mounts` to match on start.

kopia writes repository files that only their owner can read. So with `PUID` set, use the same user that writes your repository (the user kopia or KopiaUI backs up as). If kopia runs as root, for example in kopia's own Docker image, leave `PUID` unset. Your backed-up folders must be readable by that user too.

## Mounting snapshots

Mounting shows a snapshot as a read-only folder. In Docker this needs FUSE: the `/dev/fuse` device, `SYS_ADMIN` and `apparmor:unconfined`, the same settings kopia's own Docker image uses. They're commented out in the example file. To turn mounting on, remove the `#` from those lines and from the `/mounts` line.

The host must have `/dev/fuse`, or Docker won't start the container with these lines in. In a Proxmox LXC container, turn on **FUSE** under the container's **Options → Features** first.

Mounts appear inside the container under `/mounts`. To see them on the host, mount a host folder there with `:shared` (as in the example), then enter that host folder in **Settings → General → Mount folder on the host**, so KopiaLens shows host paths. Some hosts, Synology among them, refuse `:shared` ("not a shared mount"). Mount `/mounts` without it there: mounting still works, the mounts just don't show on the host.

Without FUSE everything else works, and the Mount buttons say what is missing.

Docker Desktop (Windows and macOS) runs containers inside a hidden Linux machine, so mounts work inside the container but can't appear in Explorer or Finder.

## Snapshot scripts in Docker

A policy can [run a script before and after a backup](backups.md#snapshot-scripts). In a container this is off, because everybody who may change policies could then run commands in it. To allow it, add this to the `environment` part of your compose file and recreate the container:

```yaml
      KOPIALENS_ALLOW_SCRIPTS: "1"
```

Then open a policy's Advanced section and use **Turn on scripts**, once for each repository.

The scripts run inside KopiaLens's own container, so they can't stop or start other containers. If you already have a script on the host that prepares your data, let it start the backup when it's done: `docker exec kopialens klens snapshot <repo> <source>` ([Command line](cli.md)).

## Restarting and updating

- **Restart…** at the bottom of Settings, next to Close, stops the container, and Docker starts it again through `restart: unless-stopped`.
- `docker compose stop` stops KopiaLens cleanly. An index pass that was running is picked up again later. The previous index stays usable. A backup that was running keeps what it has uploaded, and the next one goes on from there.
- To update, pull or build the new image and run `docker compose up -d`. Your `/config` folder carries everything over.

## Who can reach it

Without sign-in, anyone who can reach the port can open KopiaLens. Sign-in is your choice: set it up in first-time setup or **Settings → Account**. To limit it to some addresses, set `KOPIALENS_ACCESS=addresses` and `KOPIALENS_ACCESS_ADDRESSES` (for example `192.168.1.0/24`), or choose **These addresses** in **Settings → Remote access**. Behind a reverse proxy, list the proxy under **Trusted proxy addresses**. Details: [Remote access and HTTPS](remote-access.md).

## Encryption in Docker

A container has no keychain to remember the encryption password. With encryption on, the index stays locked after each restart until someone enters the password, and the nightly index waits until then. If that's a problem, choose **Off** in setup, or give the container the password in a file so it unlocks on start:

```yaml
services:
  kopialens:
    environment:
      KOPIALENS_KEY_FILE: /run/secrets/kopialens_key
    secrets:
      - kopialens_key
secrets:
  kopialens_key:
    file: /opt/kopialens_key.txt
```

The file holds the encryption password (your KopiaLens password if you chose to use it for encryption too). Anyone who can read the file can unlock the index.

## Settings that differ in Docker

- **Browse…** shows KopiaLens's own folder list (folders inside the container), since there is no desktop to open a dialog on.
- **Open folder** and **Open in Explorer** buttons are hidden: there is no screen in the container.
- **Disk scanning** uses the KopiaLens scanner, which is off until you choose it in **Settings → Disk scanning**. Everything is Windows-only. To check the computers you back up, mount their shares and add them as places ([Disk scanning](disk-scanning.md#in-docker)). Turn off **Show this computer's drives** so the container's own folders don't show.
- **Update checks and usage stats** are on, as on the desktop. Set `KOPIALENS_NO_UPDATE_CHECK=1` and/or `KOPIALENS_NO_USAGE_STATS=1` to turn them off. Details: [Update checks and usage stats](usage-stats.md).
