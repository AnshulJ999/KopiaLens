# KopiaLens's server in Rust

The server behind the UI in `frontend-v2`: it runs kopia, indexes the backups, answers the UI's questions, and carries out jobs. It is one program without a database or anything else to install.

## The parts

| Crate | What it does |
|---|---|
| `server` | The program: routes, sign-in and permissions, jobs, the scheduler, and everything that starts kopia |
| `index` | The index of a repository: how it is read from kopia, kept on disk, loaded, and searched. It knows nothing about requests |
| `backblaze` | The same for Backblaze Personal Backup's own data, which is only ever read |
| `state` | What an install keeps: settings, accounts, tokens, encryption, licences, logs, and the schedule's rules |
| `cli` | `klens`, the command line, a client of the API |
| `files` | Putting a finished file in place, also while another program looks at it |

The first lines of each file say what it is for.

## Run it

You need [Rust](https://rustup.rs) and [kopia](https://kopia.io/docs/installation/), and the UI built once (`python packaging/build_ui.py`). From this folder:

```
set KOPIALENS_DATA_DIR=C:\path\to\a\data\folder
set KOPIALENS_UI=..\frontend-v2\dist
set KOPIALENS_DOCS=..\docs
cargo run --profile quick -p kopialens-server
```

(`export NAME=...` on macOS and Linux.) A build without a version number only starts with a data folder of its own, so that it never opens an installed copy's data. Profiles: `quick` for trying things out, `ship` for what an install gets.

The same program has other roles:

| Option | What it does |
|---|---|
| `--server`, or none | The server |
| `--cli <command>` | The command line |
| `--reset-password` | Sets a new sign-in password on this computer |
| `--index <repository>` | One index run, which the server starts by itself |
| `--scan ...` | Counts files on a disk, which the server starts by itself |

## Rules that hold everywhere

- Opening a page never starts kopia, except where nothing at all is known yet.
- Commands that only read are checked against a list. Everything that changes a repository is a job, with a preview, a dry run, and a confirmation.
- A deletion removes exactly what its preview showed. What can't be known is shown as unknown, never as empty or free.
- Paths in a backup follow the computer they came from, not the one KopiaLens runs on.
- A file is written beside the old one and then put in its place.
