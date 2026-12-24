# Building KopiaLens from source

Most people should use the [official downloads](https://kopialens.com/download). This page is for running KopiaLens from its source code, building it yourself, or working on it.

## Run from source

You need Python 3.13 or newer and [kopia](https://kopia.io/docs/installation/).

```
pip install -r requirements.txt
python main.py
```

KopiaLens opens on `http://127.0.0.1:7123`. Set `KOPIALENS_PORT` to use another port, and `KOPIALENS_DATA_DIR` to choose where its settings and index are kept.

KopiaLens looks for kopia on `PATH`, in the usual install locations, and in the copy KopiaUI bundles. Set `KOPIALENS_KOPIA` to point it at a specific kopia binary.

To reset the sign-in password: `python main.py --reset-password`.

## The new UI

A new UI is being built in `frontend-v2`. It needs [Node.js](https://nodejs.org) 22 or newer:

```
python packaging/build_ui.py
```

Then open `http://127.0.0.1:7123/next`. Without it, KopiaLens works as before with the current page. How it is put together: `frontend-v2/README.md`.

## Tests

```
pip install -r requirements.txt -r requirements-dev.txt
python -m pytest
```

GitHub runs the same suite on Linux and macOS after every push to `main` or `beta` and for pull requests.

The browser tests in `app/tests/ui` also need kopia, Playwright (`pip install playwright`, then `python -m playwright install chromium`) and the disk scanner (`cargo build --release` in `shell/disk-scanner`, with [Rust](https://rustup.rs) installed); they are skipped when kopia or Chromium is missing.

## Commit checks

`git config core.hooksPath .githooks` turns on this repository's git hooks. They stop a commit or push that holds a secret (found by [gitleaks](https://github.com/gitleaks/gitleaks), if it is installed) or a private file such as `.env` or `settings.json`.

## Build the server

The release server is compiled with [Nuitka](https://nuitka.net), which needs a C compiler (Visual Studio Build Tools on Windows, gcc on Linux, the Xcode command line tools on macOS):

```
pip install nuitka==4.2.2
set KOPIALENS_BUILD_OUT=C:\path\to\build-output
python packaging/build_server.py
```

(`export KOPIALENS_BUILD_OUT=...` on macOS and Linux.) The output is `kopialens.dist/` in that folder.

## The server in Rust

A new server is being written in `backend`. It needs [Rust](https://rustup.rs) and Node.js, and no Python once it is built:

```
set KOPIALENS_BUILD_OUT=C:\path\to\build-output
python packaging/build_rust_server.py
```

The output has the same shape as the one above. The Docker image with it is built with `-f packaging/docker/Dockerfile.rust`. How it is put together, and how to run it from source: `backend/README.md`.

## Build the Docker image

```
docker build -f packaging/docker/Dockerfile -t kopialens:local .
```

## What the official builds add

- **The desktop app** (`shell/src-tauri`, built with [Tauri](https://tauri.app)) wraps the server with a window, a tray icon and updates. It's built by the maintainer's release pipeline (`packaging/release.py`), which needs the maintainer's signing keys and private licensing tools, so it doesn't run from a public checkout.
- **The Notes widget** (Settings > Experimental) is a review tool whose source lives in a separate project. Builds from this repository leave it out; nothing else changes.
- **Pro** is a licence key for the official builds. See the licence section of the [README](README.md#source-and-licence).
