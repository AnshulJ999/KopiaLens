# Building KopiaLens from source

Most people should use the [official downloads](https://kopialens.com/download). This page is for running KopiaLens from its source code, building it yourself, or working on it.

## Run from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or newer, Python 3.13 or newer for the build scripts, and [kopia](https://kopia.io/docs/installation/).

```
python packaging/build_ui.py
cd backend
set KOPIALENS_DATA_DIR=C:\path\to\a\data\folder
set KOPIALENS_UI=..\frontend-v2\dist
set KOPIALENS_DOCS=..\docs
cargo run --profile quick -p kopialens-server
```

(`export NAME=...` on macOS and Linux.) KopiaLens opens on `http://127.0.0.1:7123`; set `KOPIALENS_PORT` to use another port. `KOPIALENS_DATA_DIR` is where its settings and index are kept. A build without a version number needs one, so that it never opens an installed copy's data.

KopiaLens looks for kopia on `PATH`, in the usual install locations, and in the copy KopiaUI bundles. Set `KOPIALENS_KOPIA` to point it at a specific kopia binary.

To reset the sign-in password: `cargo run --profile quick -p kopialens-server -- --reset-password`.

How the two parts are put together: [backend/README.md](backend/README.md) and [frontend-v2/README.md](frontend-v2/README.md).

## Checks

```
cargo clippy --all-targets          (in backend)
npm run check                       (in frontend-v2: types and rules)
```

GitHub compiles the server on Linux and macOS and starts it on an empty data folder after every push to `main` or `beta` and for pull requests.

The tests of the server start the finished program on throwaway repositories, with kopia as the judge: `pip install -r tests/requirements.txt`, then `python -m pytest tests`. [tests/README.md](tests/README.md) says what is in them and how to write one.

The Python server of KopiaLens 1.x keeps its own tests while it is here: `pip install -r requirements.txt -r requirements-dev.txt`, then `python -m pytest app/tests`.

## Commit checks

`git config core.hooksPath .githooks` turns on this repository's git hooks. They stop a commit or push that holds a secret (found by [gitleaks](https://github.com/gitleaks/gitleaks), if it is installed) or a private file such as `.env` or `settings.json`.

## Build the server

```
set KOPIALENS_BUILD_OUT=C:\path\to\build-output
python packaging/build_rust_server.py
```

(`export KOPIALENS_BUILD_OUT=...` on macOS and Linux.) The output is `kopialens.dist/` in that folder: one program with the interface and the docs beside it, which needs neither Python nor Node.js. Rust needs a C compiler for some libraries: Visual Studio Build Tools on Windows, gcc on Linux, or the Xcode command line tools on macOS.

## Build the Docker image

```
docker build -f packaging/docker/Dockerfile.rust -t kopialens:local .
```

## What the official builds add

- **The desktop app** (`shell/src-tauri`, built with [Tauri](https://tauri.app)) wraps the server with a window, a tray icon and updates. It's built by the maintainer's release pipeline (`packaging/release.py`), which needs the maintainer's signing keys and private licensing tools, so it doesn't run from a public checkout.
- **The Notes widget** (Settings > Experimental) is a review tool whose source lives in a separate project. Builds from this repository leave it out; nothing else changes.
- **Pro** is a licence key for the official builds. See the licence section of the [README](README.md#source-and-licence).
