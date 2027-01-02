# The online demo

KopiaLens in the browser, without installing anything, on invented data. Nothing a visitor does reaches another visitor, a real repository, or the machine it runs on.

## How it works

- `gateway.mjs` takes the visitors and runs a `kopialens-server` that only this machine can reach. Everybody who looks around shares it, so 50 visitors at once fit into 512 MB of memory.
- The first action, such as a restore or a delete, gives a visitor a server of their own on a copy of the same data. It ends after 4 minutes without a click. Only a few run at the same time; when all are taken, the visitor is asked to try again later and can keep looking around.
- The theme, the table columns, and the last repository are kept in the gateway for each visitor, and stay when their own server starts or ends.
- KopiaLens knows that the data is a demo: it never runs kopia, and every action is played back.
- The gateway only lets through the requests the demo needs, each named in `gateway.mjs` (`READS`, `ASKS`, `ACTIONS`). Everything else is refused: connecting a repository, setting up drives, helpers, tokens, diagnostics, and whatever looks at the machine it runs on. The folder picker shows the sample's folders.
- One address can have a few visits at once. Heavy requests, such as searches, take turns.
- `index.html`, `bar.js`, and `bar.css` are the bar above the app, with the tour and the download button. The page with the bar begins no visit by itself, so crawlers and link previews cost nothing.

## Run it

```bash
docker build -f webdemo/online/Dockerfile --build-context data=<the sample's folder> -t kopialens-demo .
docker run -d --name kopialens-demo --restart unless-stopped -p 127.0.0.1:7850:8080 \
  --read-only --tmpfs /tmp:size=300m,mode=1777 --memory 512m --cpus 1 --cap-drop ALL --security-opt no-new-privileges kopialens-demo
```

With 1 GB, `DEMO_OWN=6` lets more visitors run actions at the same time.

On a machine that does other work too, give it a network without a way out. The demo needs none, and whatever goes wrong inside then reaches neither the internet nor the machine's own network. Its port can't be published there, so the proxy joins that network and asks for `http://kopialens-demo:8080`:

```bash
docker network create --internal kopialens-demo
docker run -d --name kopialens-demo --restart unless-stopped --network kopialens-demo -e DEMO_ADDRESS_HEADER=cf-connecting-ip \
  --read-only --tmpfs /tmp:size=300m,mode=1777 --memory 512m --cpus 1 --pids-limit 400 --cap-drop ALL --security-opt no-new-privileges kopialens-demo
docker network connect kopialens-demo <the proxy's container>
```

Without Docker: `DEMO_DATA=<folder> DEMO_SERVER=<kopialens-server> DEMO_UI=<frontend-v2/dist> node gateway.mjs`, then open `http://127.0.0.1:7850`.

A hosting service gives the port in `PORT`. Visits are kept in memory, so allow only one instance where a service could start several. Nothing is lost when it sleeps: the next visitor wakes it, and begins anew.

## Settings

| Variable | Default | |
|---|---|---|
| `PORT`, `HOST` | 7850, 127.0.0.1 (8080, 0.0.0.0 in the image) | |
| `DEMO_SESSIONS` | 60 | Most visitors at once |
| `DEMO_SESSIONS_EACH` | 6 | Most visits from one address at once |
| `DEMO_OWN` | 3 | Most visitors with a server of their own, about 70 MB each |
| `DEMO_OWN_EACH` | 1 | The same for one address |
| `DEMO_OWN_IDLE_MINUTES` | 4 | A visitor's own server ends after this long without a click |
| `DEMO_IDLE_MINUTES` | 10 | A visitor whose page asks for nothing for this long is let go |
| `DEMO_LONGEST_MINUTES` | 90 | The longest visit |
| `DEMO_ADDRESS_HEADER` | | The header with the visitor's address, behind a proxy that always sets it itself (Cloudflare: `cf-connecting-ip`). Without it every visitor of a proxy counts as one address |
| `DEMO_MEMORY_EACH` | 300 | A visitor's own server that takes more megabytes ends, and the shared one is replaced by a new one (Linux) |
| `DEMO_SENT_EACH` | 250 | A visit ends after this many megabytes sent |
| `DEMO_PARENTS` | `https://kopialens.com https://www.kopialens.com` | Pages that may embed the demo |

`/healthz` says whether it runs, how many visitors there are, and how many have a server of their own.
