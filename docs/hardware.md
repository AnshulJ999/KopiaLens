# Hardware and memory

KopiaLens runs on an ordinary desktop, laptop or home server. This page says how much memory and disk space it needs, and what affects them.

## Memory

KopiaLens itself needs about 20 MB. While you use it, it also holds the index of the repositories you look at. With both repositories in [Tested setups](#tested-setups) in use, that was:

| | Memory |
|---|---|
| While you click around | up to 800 MB |
| Half a minute later | about 400 MB |
| Three minutes after the last click | about 80 MB |

There is nothing to set. The first click after a break loads the index again, which takes about a tenth of a second.

An index run needs the most: about 1.6 GB at its peak for Repository A, and much less for smaller repositories. It runs in its own process, which ends when the run is done, so its memory is released afterwards.

KopiaLens uses at most half the computer's processor cores, so the computer stays responsive.

Kopia itself also uses memory while KopiaLens reads from it, and while it runs backups.

## Disk space

KopiaLens keeps its data in its data folder. What takes the space:

- **The index**: its size depends on how many files and versions your backups hold, not on how big the files are. As a guide, about 8 MB per million file versions.
- **Index backups**: each older version kept takes up to the size of the index again. One is kept by default ([Copies of KopiaLens's data](indexing.md#copies-of-kopialenss-data)).
- **Kopia's cache**: kopia keeps a local cache for each repository connection, up to 5000 MB for file data and 5000 MB for metadata by default. Kopia sets these, not KopiaLens.
- **Logs**: small. Old job logs are cleaned up ([Logs](logs.md)).

First-time setup estimates the index size for each repository before the first index ([First-time setup](getting-started.md#3-build-the-index)).

An SSD makes indexing and searching faster. The data folder can live on any drive with enough space.

## Processor

Any recent processor works. After KopiaLens starts, it waits 5 minutes by default before any background work, so starting your computer isn't slowed down (**Settings → Advanced → Quiet period after startup**).

## Network

For a repository on cloud storage, the first index downloads its folder listings once. Later runs only download what changed. Some cloud services charge for downloads or for requests, so a first index of a large cloud repository can cost a little.

## Tested setups

KopiaLens is measured on these repositories, both on local disks:

| | Repository A | Repository B |
|---|---|---|
| Stored data | About 1 TB | About 4.1 TB |
| Snapshots | About 7,500 | About 3,500 |
| Paths | About 5.4 million | About 3.2 million |
| File versions | About 19.5 million | About 18.5 million |
| Index size | About 170 MB | About 145 MB |
| Full index, on a fast desktop | About 2 minutes | About 1 minute |
| Index run without new backups | About 7 seconds | About 5 seconds |

## Related

- [How indexing works](how-indexing-works.md)
- [Indexing](indexing.md)
- [Installing KopiaLens](install.md)
