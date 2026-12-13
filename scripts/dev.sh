#!/usr/bin/env bash
# nexxo-fp: eae7f92e
# Local development in one command: Postgres in Docker, the API on :8080, the
# SvelteKit dev server (with /api proxied) on :5173.
set -euo pipefail

cd "$(dirname "$0")/.."

# Optional local secrets (Stripe test key, SMTP) so dev behaves like the deploy.
if [ -f .env ]; then
	set -a
	# shellcheck disable=SC1091
	. ./.env
	set +a
fi

DB_PORT=${DB_PORT:-55432}
DB_NAME=${DB_NAME:-tlw_dev}
DB_URL="postgres://postgres:pg@localhost:${DB_PORT}/${DB_NAME}"

command -v docker >/dev/null || { echo 'docker is required'; exit 1; }
command -v cargo >/dev/null || { echo 'cargo is required'; exit 1; }
command -v npm >/dev/null || { echo 'node and npm are required'; exit 1; }

echo '→ starting postgres'
if ! docker inspect tlw-dev >/dev/null 2>&1; then
	docker run -d --name tlw-dev -e POSTGRES_PASSWORD=pg -p "${DB_PORT}:5432" postgres:17-alpine >/dev/null
	for _ in $(seq 30); do
		docker exec tlw-dev pg_isready -U postgres >/dev/null 2>&1 && break
		sleep 1
	done
elif ! docker inspect -f '{{.State.Running}}' tlw-dev | grep -q true; then
	docker start tlw-dev >/dev/null
	sleep 2
fi

echo '→ stamping fingerprints (migrations must be stamped before they run)'
./scripts/nexxo-fp.sh > /dev/null

echo '→ building and starting the API'
cargo build --manifest-path server/Cargo.toml
DATABASE_URL="$DB_URL" PORT=8080 PUBLIC_ORIGIN=http://localhost:5173 RUST_LOG=server=info \
	./server/target/debug/server &
api=$!

cleanup() { kill "$api" 2>/dev/null || true; }
trap cleanup EXIT INT TERM

echo '→ starting the web dev server'
cd frontend
[ -d node_modules ] || npm install
API_ORIGIN=http://localhost:8080 npm run dev -- --port 5173
