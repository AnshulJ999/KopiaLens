# Tests

These tests start the finished program on small new repositories, talk to it as the page does, and ask kopia afterwards what is true. They know nothing of how the server is built, so they survive any change inside it, and they fail when somebody using KopiaLens would notice.

## Run them

You need Rust, Python 3.12 or newer, and [kopia](https://kopia.io/docs/installation/) on the `PATH`.

```
pip install -r tests/requirements.txt
python -m pytest tests
```

The first run builds the server, which takes some minutes. After that, all of them take about two and a half minutes on a desktop PC with eight cores. `python -m pytest tests/test_restores.py -k stopped` runs one of them.

Everything happens in the temp folder, with a data folder, a port, and a repository for each test. Nothing reaches your own repositories, your KopiaLens, your keychain, or the internet.

## What is in them

| File | What it proves |
|---|---|
| `test_deletes.py` | Exactly what a preview showed goes |
| `test_in_a_row.py` | Changes that meet: one waits, one is stopped, KopiaLens ends in between |
| `test_restores.py` | Everything comes back whole, or is named |
| `test_backups.py` | Backups that KopiaLens makes, beside other programs, and Verify |
| `test_policies.py` | A change touches only what was asked. Simulate and the next backup are as kopia has them |
| `test_numbers.py` | Every figure of Snapshots, Search, Tree, and Sources |
| `test_index.py` | The index after a crash, damage, or encryption says the same as a new one |
| `test_drives.py` | The lists of drives, and the state of every file in Excluded |
| `test_recovery_key.py` | The key gets back passwords that really open the backups |
| `test_safety.py` | Signing in, tokens, read-only, passwords in files, and leaving kopia alone |
| `test_licence.py` | Pro opens with a real licence only, and getting files back is free |
| `test_start_and_stop.py` | Data folders, ports, a second copy, a forgotten password |
| `test_upgrade.py` | Data of an older version (`old_data/`) opens with everything in it |

`support/` has the helpers. `support/gate.rs` is a small program in front of kopia: a test can hold a command at its beginning and let it go again, so no test has to guess how long something takes. `support/build.py` builds the server with a licence key that is made on your computer, since deletes need Pro. The product trusts no such key.

## Write one

- Say what somebody would lose if it failed. If nobody would notice, leave it out.
- Take the truth from outside KopiaLens: kopia, the files on the disk, the system, or an older version.
- A test for a bug has to fail on the code before the fix.
- Wait for a state (`until`), never for a time.
- Leave out what another test proves already.
