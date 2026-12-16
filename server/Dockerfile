# nexxo-fp: 32ef9f88
# One image. The SvelteKit build is embedded in the Rust binary, so the process
# serves the app and the API on one origin and one port. Build from the repo
# root: `docker build -f server/Dockerfile .`

FROM node:22-alpine AS web

WORKDIR /web
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1-slim-bookworm AS build

WORKDIR /app
COPY server/Cargo.toml server/Cargo.lock ./
# Compile the dependency graph once, before the source land, so a code change
# does not rebuild every crate.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release && rm -rf src

COPY server/ ./
# The release build embeds this folder (server/src/web.rs); there is no SPA
# file left on disk at runtime.
COPY --from=web /web/build /frontend/build
RUN touch src/main.rs && cargo build --release

FROM debian:bookworm-slim
RUN apt-get update \
	&& apt-get install -y --no-install-recommends ca-certificates \
	&& rm -rf /var/lib/apt/lists/*

RUN useradd --system --uid 10001 --home /app app
USER app
COPY --from=build /app/target/release/server /usr/local/bin/server

ENV PORT=8080
EXPOSE 8080
CMD ["server"]
