
<h1 align="center"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/logo-heading.svg" width="48" height="56" align="absmiddle" alt="KopiaLens logo"> KopiaLens</h1>

<p align="center"><b>A free, open-source backup app for Kopia, with an analysis engine built in.</b></p>

<p align="center">
  <a href="https://kopialens.com/download"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/windows.svg" alt="Windows"></a>
  <a href="https://kopialens.com/download"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/macos.svg" alt="macOS"></a>
  <a href="https://kopialens.com/download"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/linux.svg" alt="Linux"></a>
  <a href="https://kopialens.com/docs/docker"><img src="https://shieldcn.dev/docker/pulls/anshulj99/kopialens.svg?label=Docker&height=12&fontSize=5&iconSize=6&padX=5&gap=2&labelGap=2&labelOpacity=1&valueColor=FFFFFF&labelTextColor=FFFFFF&logoColor=FFFFFF&color=1D7FD1&logo=docker" width="141" alt="Docker"></a>
  <a href="https://github.com/AnshulJ999/homeassistant-addons"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/home-assistant.svg" alt="Home Assistant"></a>
</p>

<p align="center">
  <a href="https://kopialens.com/download"><img src="https://shieldcn.dev/github/downloads/AnshulJ999/KopiaLens.svg?label=Downloads&height=12&fontSize=5&iconSize=6&padX=5&gap=2&labelGap=2&labelOpacity=1&valueColor=FFFFFF&labelTextColor=FFFFFF&logoColor=FFFFFF&color=3A3F47&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI0ZGRkZGRiIgZD0iTTUsMjBIMTlWMThINU0xOSw5SDE1VjNIOVY5SDVMMTIsMTZMMTksOVoiLz48L3N2Zz4%3D" width="145" alt="Downloads"></a>
  <a href="https://kopialens.com/docs"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/docs.svg" alt="Docs"></a>
  <a href="https://kopialens.com/pricing"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/pricing.svg" alt="Pricing"></a>
  <a href="https://github.com/AnshulJ999/KopiaLens/blob/main/ROADMAP.md"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/roadmap.svg" alt="Roadmap"></a>
  <a href="https://discord.gg/22EU4cqEf6"><img src="https://raw.githubusercontent.com/AnshulJ999/KopiaLens/main/assets/header/discord.svg" alt="Discord"></a>
</p>

![The KopiaLens dashboard, one page to monitor all your backups](assets/readme-dashboard-light.webp)

<p align="center"><a href="https://kopialens.com/#demo"><b>▶ Watch the video demo</b></a></p>

## Overview

KopiaLens is a desktop and server app for [Kopia](https://github.com/kopia/kopia) backups. It creates repositories, runs your backups on a schedule, restores files, runs maintenance, and much more. It works on the repositories you already have, and KopiaUI and the kopia CLI can keep working alongside it.

It's built for the questions Kopia can't answer quickly. Is everything really backed up? What would I get back if this drive failed today? What does each folder really cost after deduplication? Which snapshots hold this file, and how much would deleting it actually free?

I built it for my own backups: about 5 TB across two repositories. It found 400+ GB of junk, which I reclaimed, and its analysis helped re-organize my backup strategy.

**KopiaLens 2.0 is out.** I rebuilt the whole thing in Rust and React over Christmas, and the nightly index of my 1.1 TB repository went from 15 minutes to under 20 seconds. [See what's new](https://kopialens.com/docs/whats-new-2)

## Features

### Back up

- **Dashboard:** one page to monitor all your backups, including Backblaze. If anything needs you, it links straight to the fix.
- **New backup:** suggests what to back up, and shows how much junk you can leave out before you start.
- **Scheduled backups on Kopia's engine:** encrypted, compressed, and deduplicated, to any storage Kopia supports (local or network drives, SFTP, S3 and S3-compatible, Backblaze B2, Azure, Google Cloud, and more).
- **Policies and retention**, with a Kopia-aware editor that shows what each folder inherits, and what exclusion rules keep out.
- **Maintenance, verify, and notifications:** email, Pushover, webhooks, and ntfy.
- **Desktop app with a tray**, or headless in Docker and Home Assistant, used from any browser, including a new mobile UI in 2.0.

### Recover

- **Restore, download, or mount** any file or folder, any version, from any snapshot.
- **Drive recovery:** see what you'd get back if a drive died today, and rehearse it with one folder. When it happens for real, one plan restores the whole drive (Pro).
- **Check a restore:** compare the restored files with the originals, even if the originals are gone.
- **Recovery key:** one optional key that gets you back in if you forget a repository's password.

### See inside

- **Real sizes** for every folder and source: logical, physical after deduplication, and reclaimable.
- **Search** every file in every snapshot, across all your Kopia repositories, with filters like `size:>1gb`.
- **Tree:** browse any snapshot like a disk, largest folders first.
- **Churn:** the files and folders that add new data on every backup.
- **Excluded:** what isn't backed up on your drives, file by file, and the rule that leaves it out.
- **Simulate** a retention policy, see what it would free, and apply it.
- **Backblaze:** see what Backblaze Personal Backup is really backing up ([more below](#backblaze-personal-backup)).

### Clean up (Pro)

- **Remove files and folders** from every snapshot that holds them, without deleting the snapshots.
- **Prune versions:** keep the versions of a file you want and remove the rest.
- **Smart excludes and exclude & delete:** stop backing something up and take it out of the past in one step.

### Backblaze Personal Backup

I've used Backblaze Personal Backup for over 5 years, and its app tells you very little about what it's actually backing up. KopiaLens reads Backblaze's own data folder (`bzdata`) and shows you:

- **Every file Backblaze knows about,** backed up or excluded, searchable, plus a folder tree with each folder's status.
- **What it skips, and why:** the rule that keeps each file out, and your rules that match nothing.
- **Coverage per drive,** checked against Backblaze's own counts.
- **What Backblaze would bring back** if a drive failed, and which files of a drive it doesn't have yet.
- **What's waiting to upload,** which folders keep adding new files, and what was backed up each day.
- **Health checks:** a drive that suddenly shows no backed-up files (a lost file list), an interrupted drive scan, a mass deletion, files Backblaze lost track of and queued again, and whether a newer Backblaze version is out.

It only reads, and never changes anything in Backblaze. It's free, you don't need Kopia for it, it works with Backblaze on Windows and Mac, and it can even read another computer's Backblaze folder over your network. [Backblaze docs](https://kopialens.com/docs/backblaze)

### Scripts and AI agents

- **[`klens` command line](https://kopialens.com/docs/cli) and an [HTTP API](https://kopialens.com/docs/api)**, with a token per script or agent.
- **Approvals:** an agent can plan a removal, and nothing is deleted until you approve it in the app.

## Install

| Platform | Get it |
|---|---|
| Windows 10 and 11 | Installer or portable zip |
| macOS (Apple silicon and Intel) | App (.dmg) |
| Linux (x64, arm64) | AppImage, .deb, .rpm |
| Docker (amd64, arm64) | `anshulj99/kopialens` or `ghcr.io/anshulj999/kopialens`: [compose example](compose.example.yml), [guide](https://kopialens.com/docs/docker) |
| Home Assistant | [Add-on repository](https://github.com/AnshulJ999/homeassistant-addons) |

All files are on the [releases page](../../releases/latest), with checksums. Install steps for each: [kopialens.com/download](https://kopialens.com/download). Every download includes kopia.

The Windows and macOS apps aren't code-signed, so Windows shows a SmartScreen warning and macOS blocks the first open. The [download page](https://kopialens.com/download) shows how to get past both.

## Getting started

1. **Install** it from the [download page](https://kopialens.com/download) or from GitHub Releases.
2. **Connect your repository.** KopiaLens finds the ones KopiaUI and the kopia command line already use, or you can connect any other or create a new one.
3. **Build the index.** The first run reads the whole repository once; after that it keeps up by itself.

The [first-time setup guide](https://kopialens.com/docs/getting-started) walks through each step.

Coming from KopiaUI or BlinkDisk? [KopiaLens alongside KopiaUI](https://kopialens.com/docs/kopiaui) and [Using KopiaLens with BlinkDisk](https://kopialens.com/docs/blinkdisk) cover sharing a repository and moving your schedules over.

Using another backup app or still deciding? [See how KopiaLens compares](https://kopialens.com/compare).

## Free and Pro

The whole backup app is free: backups, restore, search, and every analysis view, with no time limit and no account. Pro enables the actions that remove junk from inside your old backups, and restores a whole drive with one plan. It also lets you arrange the Dashboard, save your own themes, and look back more than 30 days at what was on a drive. Most Pro actions have cleanup previews, and all Pro actions can be tested on sample data. [See pricing](https://kopialens.com/pricing).

## How KopiaLens handles your backups

- **Your backups are standard Kopia backups.** KopiaUI and the kopia command line can always open, restore and keep running them. Your backups don't depend on KopiaLens.
- **Reading is the default.** Nothing in a repository changes unless you start an action, and every action shows exactly what it will do first.
- **You choose how much it may change.** Permissions range from read-only to full access, for the whole app or per repository.
- **Everything is on the record.** The audit log lists every action, and whether a person, a token or an agent started it.
- **Your file names stay on your computer.** No file names, paths or contents are ever sent anywhere. A daily update check sends anonymous usage numbers, and you can turn off either one ([what is sent](https://kopialens.com/docs/usage-stats)).

More detail: [How KopiaLens works](ARCHITECTURE.md) and [Security](SECURITY.md).

## Tested on

I test KopiaLens on my own backups every day. They're two very different shapes:

| | Main repository | Big repository |
|---|---|---|
| What's in it | A whole PC: system, apps, documents | Large data and media |
| Shape | Many small files, very frequent snapshots | Fewer, much bigger files |
| Stored data | About 1 TB | About 4 TB |
| Snapshots | About 9,500 | About 4,500 |
| Paths | About 5.4 million | About 3.2 million |
| File versions | About 19.5 million | About 18.5 million |

Both are on local disks and index in less than 20 seconds. I haven't measured speed at this size on cloud storage, and I haven't tried repositories much bigger than these. If you do, I'd love to hear how it goes!

More on memory and disk use: [Hardware and memory](https://kopialens.com/docs/hardware).

## AI Disclosure

I built KopiaLens with a lot of AI help, mainly Claude Opus, and more than 500 hours of my own. I designed it, planned it and reviewed the work, and I've used it for my own backups every day since June 2026. If something's wrong, that's on me, so please open an issue and I'll fix it.

## Feedback and Bugs

- Found a bug or want a feature? [Open an issue](../../issues/new/choose). 
- Questions and setup help: [the docs](https://kopialens.com/docs), [Discord](https://discord.gg/22EU4cqEf6) or support@kopialens.com.
- Pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first.
- Found a security problem? Please report it privately: [SECURITY.md](SECURITY.md).

## Thanks to Kopia

❤️ Thank you to the Kopia team and contributors. KopiaLens wouldn't exist without Kopia. It's one of the best backup engines out there: fast, secure and dependable. 

KopiaLens is an independent project, not affiliated with or endorsed by the Kopia project.

## Source and Licence

KopiaLens is open source under the [GNU Affero General Public License v3.0](LICENSE) (AGPL-3.0-only). You can read, build, change and share it under that licence. If you share a changed version, or run one for other people over a network, its source has to be available to them under the same licence.

Pro is a licence key that unlocks the Pro actions in the official builds; buying it is how the project is funded. Organisations that can't use AGPL software can get KopiaLens under commercial terms instead: [support@kopialens.com](mailto:support@kopialens.com). [Building from source](BUILDING.md) · [Contributing](CONTRIBUTING.md)

The KopiaLens name and logo are not covered by the licence.

## Support the project

KopiaLens is built by one independent developer. If you'd like to back its development, use the Sponsor button at the top of this page, or see [kopialens.com/sponsor](https://kopialens.com/sponsor).

---

## Credits

KopiaLens is built on the work of these open-source projects:

- [Kopia](https://github.com/kopia/kopia): the backup engine underneath everything
- [Apache Arrow and Parquet](https://github.com/apache/arrow-rs) and [rayon](https://github.com/rayon-rs/rayon): the index
- [axum](https://github.com/tokio-rs/axum) and [tokio](https://github.com/tokio-rs/tokio): the server
- [Tauri](https://github.com/tauri-apps/tauri): the desktop app
- [React](https://github.com/facebook/react), [TanStack Query and Router](https://github.com/TanStack), [Tailwind CSS](https://github.com/tailwindlabs/tailwindcss), and [Tabulator](https://github.com/olifolkerd/tabulator): the interface
- [Phosphor Icons](https://github.com/phosphor-icons/core): icons
- [RustCrypto](https://github.com/RustCrypto) and [rustls](https://github.com/rustls/rustls): encryption
- [Everything](https://www.voidtools.com) by voidtools: fast disk lookups on Windows

The full list of components and their licences ships with every release (`THIRD-PARTY-NOTICES.txt`) and is in the app under **Settings → About → Third-party notices**.