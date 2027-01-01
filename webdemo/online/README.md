# The online demo

KopiaLens in the browser, without installing anything. Every visitor gets a real KopiaLens server of their own, on a copy of the same invented data. Nothing a visitor does reaches another visitor, a real repository, or the machine it runs on.

## How it works

- `gateway.mjs` takes the visitors. For each one it copies the sample data, starts a `kopialens-server` that only this machine can reach, and passes requests on. After 10 quiet minutes the server ends and its folder is deleted. One server is always ready, so the first page opens in about half a second.
- KopiaLens knows that the data is a demo: it never runs kopia, and every action is played back.
- The gateway only lets through the requests the demo needs, each named in `gateway.mjs` (`READS`, `WRITES`). Everything else is refused: connecting a repository, setting up drives, helpers, tokens, diagnostics, and whatever looks at the machine it runs on. The folder picker shows the sample's folders.
- One address can have a few visits at once, and a new visit only begins while there is memory for it. The page with the bar starts no server by itself, so crawlers and link previews cost nothing.
- `index.html`, `bar.js`, and `bar.css` are the bar above the app, with the tour and the download button.

## Run it

```bash
docker build -f webdemo/online/Dockerfile --build-context data=<the sample's folder> -t kopialens-demo .
docker run -d --name kopialens-demo --restart unless-stopped -p 127.0.0.1:7850:8080 \
  --read-only --tmpfs /tmp:size=1500m,mode=1777 --memory 2g --cpus 2 --cap-drop ALL --security-opt no-new-privileges kopialens-demo
```

On a machine that does other work too, give it a network without a way out. The demo needs none, and whatever goes wrong inside then reaches neither the internet nor the machine's own network. Its port can't be published there, so the proxy joins that network and asks for `http://kopialens-demo:8080`:

```bash
docker network create --internal kopialens-demo
docker run -d --name kopialens-demo --restart unless-stopped --network kopialens-demo -e DEMO_ADDRESS_HEADER=cf-connecting-ip \
  --read-only --tmpfs /tmp:size=900m,mode=1777 --memory 1g --cpus 2 --pids-limit 400 --cap-drop ALL --security-opt no-new-privileges kopialens-demo
docker network connect kopialens-demo <the proxy's container>
```

Without Docker: `DEMO_DATA=<folder> DEMO_SERVER=<kopialens-server> DEMO_UI=<frontend-v2/dist> node gateway.mjs`, then open `http://127.0.0.1:7850`.

## Settings

| Variable | Default | |
|---|---|---|
| `PORT`, `HOST` | 7850, 127.0.0.1 (8080, 0.0.0.0 in the image) | |
| `DEMO_SESSIONS` | 8 | Most visitors at once. Each takes 50 to 130 MB of memory, so 8 fit into 1 GB |
| `DEMO_SESSIONS_EACH` | 3 | Most visits from one address at once |
| `DEMO_ADDRESS_HEADER` | | The header with the visitor's address, behind a proxy that always sets it itself (Cloudflare: `cf-connecting-ip`). Without it every visitor of a proxy counts as one address |
| `DEMO_MEMORY_EACH` | 300 | A visitor's server that takes more megabytes is ended (Linux) |
| `DEMO_SENT_EACH` | 250 | A visit ends after this many megabytes sent |
| `DEMO_IDLE_MINUTES` | 10 | A visitor who does nothing for this long is let go |
| `DEMO_LONGEST_MINUTES` | 90 | The longest visit |
| `DEMO_SPARE` | 1 | Servers that are ready before anybody asks |
| `DEMO_PARENTS` | `https://kopialens.com https://www.kopialens.com` | Pages that may embed the demo |

`/healthz` says whether it runs and how many visitors there are.

A visitor always has to reach the same container, since their server runs in it. Behind a service that starts several, allow only one.
