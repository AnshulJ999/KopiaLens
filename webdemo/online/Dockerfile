# syntax=docker/dockerfile:1
# The online demo in one container: the gateway, KopiaLens's server, its page, and the sample data.
# The data is made elsewhere and comes in by name. Build (from the KopiaLens folder) without the recorded answers, record them
# from it (record.mjs), and build again with them:
#   docker build -f webdemo/online/Dockerfile --target bare --build-context data=<the sample's folder> -t kopialens-demo:bare .
#   docker build -f webdemo/online/Dockerfile --build-context data=<the sample's folder> --build-context answers=<what record.mjs wrote> -t kopialens-demo .
# Run:
#   docker run --rm -p 7850:8080 --read-only --tmpfs /tmp:size=300m,mode=1777 --memory 512m kopialens-demo
ARG DEBIAN=trixie

FROM --platform=$BUILDPLATFORM node:24-slim AS ui
WORKDIR /src
COPY frontend frontend
COPY frontend-v2 frontend-v2
RUN cd frontend-v2 && npm ci --no-fund --no-audit && npm run build

FROM rust:1-slim-${DEBIAN} AS server
WORKDIR /src
COPY VERSION CHANGELOG.md ./
COPY docs docs
COPY frontend frontend
COPY frontend-v2 frontend-v2
COPY backend backend
ARG PROFILE=ship
ARG JOBS=8
RUN --mount=type=cache,target=/target --mount=type=cache,target=/usr/local/cargo/registry/cache \
    cd backend && CARGO_TARGET_DIR=/target cargo build --locked -j "${JOBS}" --profile "${PROFILE}" -p kopialens-server && cp "/target/${PROFILE}/kopialens-server" /kopialens-server

FROM node:24-${DEBIAN}-slim AS bare
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tini && rm -rf /var/lib/apt/lists/*
COPY --from=server /kopialens-server /app/kopialens-server
COPY --from=ui /src/frontend-v2/dist /app/ui
COPY frontend/vendor/icons/material /app/static/vendor/icons/material
COPY frontend/vendor/icons/fluent-emoji /app/static/vendor/icons/fluent-emoji
COPY docs /app/docs
COPY webdemo/online /app/online
RUN node /app/online/pack.mjs /app/ui/assets /app/static/vendor/icons
COPY --from=data . /demo/data
ENV PORT=8080 HOST=0.0.0.0 DEMO_DATA=/demo/data DEMO_SERVER=/app/kopialens-server DEMO_UI=/app/ui DEMO_DOCS=/app/docs TZ=UTC
USER node
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD node -e "fetch('http://127.0.0.1:'+process.env.PORT+'/healthz').then(r=>process.exit(r.ok?0:1),()=>process.exit(1))"
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["node", "/app/online/gateway.mjs"]

FROM bare
USER root
COPY --from=answers . /demo/answers
RUN node /app/online/pack.mjs /demo/answers
USER node
