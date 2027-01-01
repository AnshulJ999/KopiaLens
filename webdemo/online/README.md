# The online demo

KopiaLens in the browser, without installing anything. Every visitor gets a real KopiaLens server of their own, on a copy of the same invented data. Nothing a visitor does reaches another visitor, a real repository, or the machine it runs on.

## How it works

- `gateway.mjs` takes the visitors. For each one it copies the sample data, starts a `kopialens-server` that only this machine can reach, and passes requests on. After 10 quiet minutes the server ends and its folder is deleted. One server is always ready, so the first page opens in about half a second.
- KopiaLens knows that the data is a demo: it never runs kopia, and every action is played back.
- The gateway only lets through the requests the demo needs. Connecting a repository, setting up drives, helpers, tokens, diagnostics, and deletions of settings are refused.
- `index.html`, `bar.js`, and `bar.css` are the bar above the app, with the tour and the download button.

## Run it

```bash
docker build -f webdemo/online/Dockerfile --build-context data=<the sample's folder> -t kopialens-demo .
docker run -d --name kopialens-demo --restart unless-stopped -p 127.0.0.1:7850:8080 \
  --read-only --tmpfs /tmp:size=1500m,mode=1777 --memory 2g --cpus 2 --cap-drop ALL --security-opt no-new-privileges kopialens-demo
```

Without Docker: `DEMO_DATA=<folder> DEMO_SERVER=<kopialens-server> DEMO_UI=<frontend-v2/dist> node gateway.mjs`, then open `http://127.0.0.1:7850`.

## Settings

| Variable | Default | |
|---|---|---|
| `PORT` | 7850 (8080 in the image) | |
| `DEMO_SESSIONS` | 24 | Most visitors at once. Each takes 50 to 130 MB of memory |
| `DEMO_IDLE_MINUTES` | 10 | A visitor who does nothing for this long is let go |
| `DEMO_LONGEST_MINUTES` | 90 | The longest visit |
| `DEMO_SPARE` | 1 | Servers that are ready before anybody asks |
| `DEMO_PARENTS` | `https://kopialens.com https://www.kopialens.com` | Pages that may embed the demo |

`/healthz` says whether it runs and how many visitors there are.

A visitor always has to reach the same container, since their server runs in it. Behind a service that starts several, allow only one.
