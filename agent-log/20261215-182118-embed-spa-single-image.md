<!-- nexxo-fp: c1ec3e91 -->
# Embed the SPA in the Rust binary, ship one image

- **Tool / model:** pi coding agent / deepseek/deepseek-v4.1-flash-1017-free
- **Task:** the web app was a static build served by a Caddy container that proxied
  `/api` to the API. Serve it from inside the Rust binary instead, so one process
  and one port answer the frontend and the API; update CI and Docker to match.

## What changed

- `server/src/web.rs` (new) — `rust-embed` reads `frontend/build` (disk in debug
  builds, embedded in release), serves the file, falls back to `index.html` for
  client-side routes, 404s unknown `/api/*`, sets content type and
  `cache-control: immutable` for `_app/immutable`, and adds the Caddy security
  headers as middleware.
- `server/src/routes/mod.rs` — `.fallback(web::serve)`, `CompressionLayer` (gzip +
  zstd; the default predicate already skips SSE), security-header middleware.
- `server/src/main.rs` — `mod web;`.
- `server/Cargo.toml` — `rust-embed = "8"`, tower-http `compression-gzip` /
  `compression-zstd`.
- `server/Dockerfile` — node stage builds the SPA, cargo stage copies it to
  `/frontend/build` before the release build, one runtime image, port 8080.
  Build context is now the repo root; `.dockerignore` (new, root) replaces
  `server/.dockerignore`.
- `docker-compose.yml` — one `app` service, `APP_PORT` (default 8088) → 8080,
  image `ghcr.io/gnuzd/tiny-ledger-wallet`, `APP_IMAGE` to pin a digest.
- `.github/workflows/ci.yml` — `web` job uploads `frontend/build`; `api` job
  downloads it, and now also asserts the binary serves `/`, the shell on
  `/wallet`, and 404 on an unknown API route; one image matrix + one manifest.
- Deleted `frontend/Caddyfile`, `frontend/Dockerfile`, `server/.dockerignore`.
- Docs: `README.md` (run, images, architecture, env table, security notes),
  `.env.example` (`WEB_PORT` → `APP_PORT`), `docs/api.md`, and the comment in
  `frontend/src/routes/+layout.ts`. No frontend code changed: every call was
  already a relative `/api/...`.

## How it was checked

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
  (3 pass).
- Debug binary against a local Postgres: `/` 200 html, `/wallet` returns the same
  shell, `/api/nope` 404, asset gzip + `immutable` + security headers,
  `scripts/smoke.sh` all checks pass.
- Release binary with `frontend/build` moved away: `/` and `_app/immutable/*`
  still serve, proving the files are embedded.
- `docker build -f server/Dockerfile .` (exit 0, 173MB image), ran it against the
  same database: health, `/`, a client route and a gzipped asset all 200,
  `scripts/smoke.sh` all checks pass.
- `docker compose config -q` with the required env; `scripts/nexxo-fp.sh --check`.

Not checked: the arm64 image (built only in CI), and a real deploy behind a TLS
terminator.
