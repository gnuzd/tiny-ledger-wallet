# Build the Rust API. The SQL migrations are embedded at compile time, so the
# image only needs the binary at runtime.
FROM rust:1-slim-bookworm AS build

WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# Compile the dependency graph once, before the source land, so a code change
# does not rebuild every crate.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release && rm -rf src

COPY . .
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
