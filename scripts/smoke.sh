#!/usr/bin/env bash
# nexxo-fp: 68964cf7
# End-to-end smoke test against a running server. Exits non-zero on the first
# broken expectation.
set -euo pipefail

BASE="${BASE:-http://localhost:8080}"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

json() { python3 -c "import json,sys; d=json.load(sys.stdin); print(eval(sys.argv[1], {'d': d}))" "$1"; }

sign_in() {
  local email="$1" jar="$2"
  local code
  code="$(curl -sf -X POST "$BASE/api/auth/otp/request" -H 'content-type: application/json' \
    -d "{\"email\":\"$email\"}" | json "d['dev_code']")"
  curl -sf -c "$jar" -X POST "$BASE/api/auth/otp/verify" -H 'content-type: application/json' \
    -d "{\"email\":\"$email\",\"code\":\"$code\"}" > /dev/null
}

expect() { # expect <label> <actual> <wanted>
  if [[ "$2" != "$3" ]]; then echo "FAIL $1: got $2, wanted $3" >&2; exit 1; fi
  echo "ok   $1"
}

status() { curl -s -o "$tmp/body" -w '%{http_code}' "$@"; }

alice_email="alice-$RANDOM@example.com"
bob_email="bob-$RANDOM@example.com"
sign_in "$alice_email" "$tmp/alice"
sign_in "$bob_email" "$tmp/bob"

alice_balance="$(curl -sf -b "$tmp/alice" "$BASE/api/me" | json "d['balance_minor']")"
expect "new wallet starts empty" "$alice_balance" "0"

curl -sf -b "$tmp/alice" -X POST "$BASE/api/dev/credit" -H 'content-type: application/json' \
  -d '{"amount_minor": 50000}' > /dev/null
alice_balance="$(curl -sf -b "$tmp/alice" "$BASE/api/me" | json "d['balance_minor']")"
expect "dev credit lands" "$alice_balance" "50000"

code="$(status -b "$tmp/alice" -X POST "$BASE/api/transfers" -H 'content-type: application/json' \
  -H 'idempotency-key: e2e-transfer-1' -d "{\"to_email\":\"$bob_email\",\"amount_minor\":1250,\"memo\":\"coffee\"}")"
expect "transfer accepted" "$code" "201"
curl -sf -D "$tmp/headers" -b "$tmp/alice" -X POST "$BASE/api/transfers" -H 'content-type: application/json' \
  -H 'idempotency-key: e2e-transfer-1' -d "{\"to_email\":\"$bob_email\",\"amount_minor\":1250,\"memo\":\"coffee\"}" > /dev/null
grep -qi 'idempotent-replayed: true' "$tmp/headers"
expect "replay is marked" "$?" "0"

code="$(status -b "$tmp/alice" -X POST "$BASE/api/transfers" -H 'content-type: application/json' \
  -H 'idempotency-key: e2e-transfer-1' -d "{\"to_email\":\"$bob_email\",\"amount_minor\":9999}")"
expect "reused key with new body is a conflict" "$code" "409"

code="$(status -b "$tmp/alice" -X POST "$BASE/api/transfers" -H 'content-type: application/json' \
  -H 'idempotency-key: e2e-transfer-2' -d "{\"to_email\":\"$bob_email\",\"amount_minor\":99999999}")"
expect "overdraft is refused" "$code" "409"

bob_balance="$(curl -sf -b "$tmp/bob" "$BASE/api/me" | json "d['balance_minor']")"
expect "recipient was credited once" "$bob_balance" "1250"

n="$(curl -sf -b "$tmp/alice" "$BASE/api/ledger" | json "len(d['items'])")"
expect "ledger lists two entries" "$n" "2"

slug="$(curl -sf -b "$tmp/alice" -X POST "$BASE/api/links" -H 'content-type: application/json' \
  -d '{"amount_minor":700,"memo":"sandwich"}' | json "d['slug']")"
code="$(status -b "$tmp/bob" -X POST "$BASE/api/public/links/$slug/pay/wallet" \
  -H 'idempotency-key: e2e-link-pay-1')"
expect "wallet pays the link" "$code" "201"
code="$(status -b "$tmp/bob" -X POST "$BASE/api/public/links/$slug/pay/wallet" \
  -H 'idempotency-key: e2e-link-pay-2')"
expect "paid link cannot be paid again" "$code" "409"
state="$(curl -sf "$BASE/api/public/links/$slug" | json "d['status']")"
expect "link is marked paid" "$state" "paid"

code="$(status -b "$tmp/alice" "$BASE/api/me")"
expect "signed-out /me is still 200" "$code" "200"
code="$(status -X POST "$BASE/api/transfers" -H 'content-type: application/json' \
  -H 'idempotency-key: e2e-anon-1' -d "{\"to_email\":\"$bob_email\",\"amount_minor\":1}")"
expect "anonymous transfer is refused" "$code" "401"

# The ledger browser is a demo switch: the smoke server runs without it.
code="$(status -b "$tmp/alice" "$BASE/api/ledger/all")"
expect "ledger browser is off by default" "$code" "404"

echo "all smoke checks passed"
