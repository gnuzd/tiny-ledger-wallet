<!-- nexxo-fp: 1713ec09 -->
# Tiny Ledger Wallet

A small wallet for the Nexxo technical test: hold a balance, send money to
another person, top up by card, and share a payment link that anyone can pay by
card or from their own wallet.

Every balance is the sum of entries in a double-entry ledger. Amounts are
integers in minor units, never floats. Every movement is one database
transaction, and retries cannot post twice.

- **Stack:** Rust (axum + sqlx) serving the API and an embedded SvelteKit (static
  SPA) + Tailwind build, PostgreSQL.
- **Deployed:** see the repository's release notes or run it in one command (below).
- **License:** Apache-2.0.

---

## Run it

### Production shape, one command

```sh
cp .env.example .env      # set DATABASE_URL and PUBLIC_ORIGIN
docker compose up -d --build
open http://localhost:8088
```

That builds the Rust binary and the SPA, which is compiled into that binary, so
one process serves the app and the API on one origin and one port. Migrations
run at boot. The database is not part of the stack: point `DATABASE_URL` at any
Postgres (managed service, or the container `scripts/dev.sh` runs for
development).

### Run the published images

CI publishes the image to the GitHub Container Registry on every push (no
registry password needed, the package is public), so a server can pull a
finished artifact instead of building one:

```sh
cp .env.example .env      # set DATABASE_URL and PUBLIC_ORIGIN
docker compose pull && docker compose up -d
open http://localhost:8088
```

| Image | Tags |
| --- | --- |
| `ghcr.io/gnuzd/tiny-ledger-wallet` | `<commit sha>`, `latest` |

It is multi-arch (`linux/amd64`, `linux/arm64`), so the same tag works on an
Apple silicon laptop and on an amd64 server. Compose falls back to `build:` when
the image is missing, so `docker compose up -d --build` still works offline.

To pin a deployment to one exact build, use the digest instead of the tag. Read
it from the image you just pulled:

```sh
docker inspect --format '{{index .RepoDigests 0}}' ghcr.io/gnuzd/tiny-ledger-wallet:latest
# ghcr.io/gnuzd/tiny-ledger-wallet@sha256:...

export APP_IMAGE=ghcr.io/gnuzd/tiny-ledger-wallet@sha256:...
docker compose pull && docker compose up -d
```

Set `SMTP_HOST` for real email and `STRIPE_SECRET_KEY` for card payments;
without them the app runs in demo mode (sign-in codes are returned by the API
and shown on screen; card buttons are hidden).

### Development

```sh
scripts/dev.sh
```

Starts a Postgres container, the app on `:8080`, and the SvelteKit dev server on
`:5173` with `/api` proxied. Debug builds read `frontend/build` from disk rather
than carrying it, so `npm run build` is only needed for a release binary.

### Tests

```sh
cd server && cargo test            # Stripe signature verification
scripts/smoke.sh                   # 13 API checks against a fresh database
cd frontend && npx playwright test # two-party transfer, link payment, passkey
```

`scripts/smoke.sh` expects the API on `:8080` (override with `BASE_URL`) and a
throwaway database. It signs in via the OTP dev echo, so run it with `OTP_ECHO`
on.

---

## Scope

**In:** email one-time-code sign-in, passkeys, wallet balance, peer-to-peer
transfer, card top-up (Stripe Checkout) behind a webhook, payment links paid by
wallet or card, history, demo funding for testing without Stripe, session
management, rate limits.

**Out on purpose:** multi-currency, refunds and disputes, KYC, pooling
merchants, email templates, admin tooling, SMS. Each is a product on its own and
none of them makes the ledger more trustworthy.

The topic is the wallet option from the brief. I picked it because the wallet
forces the hard part (a ledger that cannot disagree with itself) instead of
hiding it behind a checkout redirect.

---

## Architecture

```
browser ──▶ Rust binary :8080 ──▶ /api/*  ──▶ axum handlers ──▶ PostgreSQL
                              └──────▶ embedded SPA (frontend/build)
```

- `server/` — axum API. `ledger.rs` is the only code that writes money.
  `auth/` is sessions, OTP, passkeys. `stripe.rs` is the card path. `web.rs`
  serves the static build out of the binary and falls back to the app shell.
- `frontend/` — SvelteKit SPA (`ssr = false`, static adapter). Built into
  `frontend/build`, embedded at compile time, so it talks to the API on the same
  origin with no proxy; in development the vite server proxies `/api`.
- `server/migrations/` — schema plus the database-level invariants.
- `scripts/smoke.sh`, `frontend/e2e/` — the checks described above.
- `docs/api.md` — endpoint contract.
- `agent-log/` — one file per task, written by the agent that did it.

### Money model

- Amounts are `BIGINT` minor units plus an ISO currency. `serde` rejects floats,
  and the API validates `amount_minor > 0` and a maximum.
- A transaction is a row in `ledger_transactions`; money moves as rows in
  `ledger_entries`. The database enforces the rules a bug could otherwise break:
  a deferred constraint trigger rejects a transaction whose entries do not sum to
  zero, entries are append-only (an `UPDATE` or `DELETE` raises), amounts are
  never zero, and a transaction's currency must match its accounts.
- Balances are derived, not stored: `sum(amount_minor)` over an account's
  entries. A transfer locks every account it touches `FOR UPDATE`, in id order,
  and checks the balance under that lock, so two concurrent transfers cannot both
  spend the last dollar and two transfers cannot deadlock each other.
- Idempotency is a table, not a retry loop. `POST /api/transfers` and link
  payments require an `Idempotency-Key`, scoped to the user who sent it (two
  people may pick the same key); a replay returns the original response with
  `idempotent-replayed: true`, and a replay with a different body is a 409.
  Stripe events dedupe on `stripe_event_id`.

### Authentication

Two ways in, one session.

- **One-time code by email.** Six digits from a CSPRNG, hashed with HMAC-SHA256
  under a fresh random salt and stored as `salt:hash`, so the database never
  holds a code. Five-minute lifetime, single use, five wrong tries burn it, one
  request per 30 seconds and five per hour per email. The comparison is
  constant-time (`subtle::ConstantTimeEq`).
- **Passkeys (WebAuthn).** Registration and sign-in are both challenge-response,
  and the challenge lives server-side in memory, bound to the caller, single use.
  Only the public key, credential id, and counter are stored. Sign-in requires
  user verification, and the origin and `rp_id` come from `PUBLIC_ORIGIN`.
- **Sessions.** 32 random bytes, hex, returned once as an `HttpOnly`,
  `SameSite=Lax`, `Secure`-in-production cookie. The database stores only
  `sha256(token)`, so a database leak does not hand out live sessions. Logging
  out deletes the row.

Why not passwords: they would add a credential database, reset flows, and
phishing surface, and the brief asks for simple sign-in. Why not magic links:
they leak through referrers and mail scanners, and they are slower on mobile than
six digits.

Why not stateless JWTs: sessions here must be revocable in one row, and the API
is a single service, so the database lookup is cheaper than the key rotation
story.

### Card payments

Stripe Checkout, server-created, with `client_reference_id` pointing at our
session row. The webhook verifies the signature with a five-minute tolerance and
dedupes on `stripe_event_id`, then posts to the ledger exactly like a transfer.
A `/api/topups/sync` fallback covers a missed webhook by asking Stripe for the
session state.

The browser never talks to Stripe: there is no Stripe.js and no SDK in the
frontend. `Add money` calls `POST /api/topups`, the API creates the session with
the secret key and answers `checkout_url`, and the browser navigates to Stripe's
hosted page. When Stripe redirects back to `/wallet?topup=done&session_id=...`,
the app calls `POST /api/topups/sync`, which asks Stripe for the truth and only
then credits the ledger. The webhook is the same settlement path, signed. That is
also why no card data ever touches this code, and why the deployment needs
nothing beyond SAQ A: the fields belong to Stripe's iframe.

Verified against a real test-mode key: `/api/topups` answers a live `cs_test_...`
session whose amount and `success_url` match what we asked for, checked back at
`api.stripe.com`. Completing the hosted page needs a browser session, so that
step is not in CI and is the gap below. New Stripe accounts enable Managed
Payments by default, which demands a product tax code on every line item; a
wallet top-up is a transfer, not a taxable sale, so the session sends
`managed_payments[enabled]=false`. Without it Stripe rejects the session with
"the product tax code is missing".

What is tested without Stripe: signature verification (valid, tampered, stale)
and the ledger side of a settlement.

### The ledger browser

The wallet shows one side of each movement: your entries. `/ledger` shows both
sides, because that is the claim worth checking: in every transaction the legs
add to zero. Rows are grouped by transaction with the flow, the memo and the
transaction id, then one line per account, positive on one side and negative on
the other. If a transaction ever failed to balance, the page says so in red
instead of quietly rounding.

It is a demo switch, not a feature. `LEDGER_VIEW=true` serves the page and
`GET /api/ledger/all`; the gate defaults off because the page shows every user's
payments. On a real deployment the honest version is an admin role plus an audit
log, not a flag, and that is what I would build with more time. The flag is the
smallest thing that lets a reviewer see the invariant without inventing a role
system for a demo. Filters narrow by flow and by handle, and the page follows new
transactions over `GET /api/events?scope=all`, gated by the same flag.

### Motion

Three animations, each explaining something rather than decorating: a new
activity row slides in from above, a payment request chip crossfades when it
turns `paid`, and a success tick scales in after a send or a payment. The balance
never animates. A count-up would spend a second showing a number that was never
true, and this app's whole point is that the numbers are exact. Everything is
`transform`/`opacity`, and `prefers-reduced-motion: reduce` sets every duration to
zero through `frontend/src/lib/motion.ts`.

---

## Decisions and trade-offs

| Decision | Why | Cost |
| --- | --- | --- |
| One Postgres, one API, no microservices | The invariant that matters (entries sum to zero) lives in one place; one process keeps it honest | Scales vertically before it scales horizontally |
| Ledger invariants in the database, not only in Rust | A bug or a bad migration cannot create money | Triggers are harder to evolve than application code |
| Balance derived from entries | One source of truth; a reconcile script is impossible | Balance reads are a sum, which is fine at this size and can be cached later |
| Idempotency-Key required on money POSTs | Retries are normal; double-posting is not | Clients must generate keys |
| OTP echo in demo mode | Lets the reviewer (and the tests) use the app without an inbox | Must be impossible in production: `OTP_ECHO` is refused when SMTP is set |
| SPA instead of SSR | No server-side rendering secrets, deployable to any static host, and the API stays the only trusted surface | No SEO, no first-paint from the server; fine for an app behind a login |
| Dev funding account | A reviewer funds a wallet in one click, with or without Stripe; every ledger path stays testable | It exists only in demo sign-in mode, so a real deployment has no free money |
| webauthn-rs, sqlx, axum | Mature, typed, no surprises | A few dependencies is the honest cost of not hand-rolling crypto |
| Ledger browser behind `LEDGER_VIEW`, off by default | A reviewer can see both legs of every transaction without a role system | Shows every user's payments, so it must never be on by default |
| Motion only on arrival, chip and tick; balance never animated | Animation explains state, it must not delay the truth of a number | A little less flash |

---

## Evaluations and checks

This is the part of the brief I optimised for: code that can be *checked*.

1. **Database invariants** (SQL, in `scripts/smoke.sh` and the ledger tests):
   every transaction sums to zero, every account balance equals the sum of its
   entries, no negative balance, entries immutable.
2. **API smoke** (`scripts/smoke.sh`): sign-in, top-up, transfer, replay,
   overdraft, payment link, double payment, anonymous access. Fails loudly on the
   first mismatch.
3. **Concurrency**: eight parallel transfers from a balance that only affords
   two; exactly two succeed, six get `insufficient_funds`, and the balance is
   exactly right afterwards.
4. **Unit tests**: Stripe signature verification (valid, tampered, stale);
   money formatting and parsing are covered by the browser suite.
5. **Browser end-to-end** (Playwright, real Chromium): two people sign in, move
   money, settle a payment link, and a passkey is registered and used. The
   passkey test drives Chromium's virtual authenticator over CDP, so a full
   WebAuthn ceremony runs in CI without hardware. A third test opens `/ledger`,
   asserts both legs of a transfer and their signs, then filters by handle; it
   sends from the second browser and waits for the row to arrive with no
   refresh, which covers the live feed end to end.
6. **Live updates**: `GET /api/events` is a cursor over `ledger_entries.seq`, so
   the wallet of the person being paid updates while the payer is still on the
   payment page. A proxy that buffers until the first chunk would hide the
   headers, so the stream sends a `ready` comment on connect.
7. **Static checks**: `cargo build` with no warnings, `cargo clippy`,
   `npm run check` (svelte-check, zero errors), `npm run build`.

What is *not* covered: live Stripe, real email delivery, a real authenticator,
and load beyond a few dozen concurrent requests. The honest reason is time, and
each one needs a credential or hardware I would not invent.

---

## How the agents were used

- The work was planned first (schema, ledger API, auth, payments, frontend,
  deployment) and then executed in slices, each slice verified before the next:
  compile, then the API against a real database, then the browser.
- The repository rules in `AGENTS.md` were the contract: fingerprint every file,
  write a log per task, mark every commit with the tool and model.
- `agent-log/` holds one file per finished task with the model, the files, and
  how the work was checked. Commit messages end with `Agent: <tool> / <model>`.
- Where the human had to step in: the replay path returned 500 until the
  unique-violation case was wrapped in a savepoint; SvelteKit 3 removed `$lib`
  and the agent kept using it; the WebAuthn payload arrives wrapped in
  `publicKey`; and a bodyless POST silently became a GET until the method was
  made explicit. All four are in the logs. That is the pattern: agents are fast
  at producing plausible code and blind to state that only exists at runtime, so
  every slice ended with something executing it.

### What I would do with more time

- Live Stripe test-mode run, with a recorded webhook replay fixture.
- Load test the transfer path (the concurrency test is 8 goroutines, not a
  benchmark).
- Refresh-token rotation and a session list ("sign out everywhere").
- Refunds and reversals as compensating transactions, not edits.
- Per-account statement export (CSV) from the ledger, not the API view.
- A CI workflow that runs the fingerprint check, `cargo test`, the smoke script
  against a service container, and the Playwright suite against a deployed
  preview.

---

## Environment

| Variable | Required | Meaning |
| --- | --- | --- |
| `DATABASE_URL` | yes | Postgres connection string |
| `PUBLIC_ORIGIN` | yes | Public URL; drives cookies, passkey `rp_id`, link URLs |
| `PORT` | no (8080) | Port the binary listens on |
| `APP_PORT` | no (8088) | Host port `docker compose` publishes |
| `SMTP_HOST` / `SMTP_PORT` / `SMTP_USERNAME` / `SMTP_PASSWORD` / `SMTP_FROM` | no | Real email; unset means demo mode |
| `OTP_ECHO` | no | `true` to echo codes; refused when SMTP is set |
| `STRIPE_SECRET_KEY` / `STRIPE_WEBHOOK_SECRET` | no | Card payments and webhook verification |
| `LEDGER_VIEW` | no | `true` to serve the demo ledger browser at `/ledger` |
| `SESSION_TTL_DAYS` | no (30) | Session lifetime |
| `RP_NAME` | no | Passkey display name |

---

## Security notes

- No secrets in the repository; `.env` is ignored.
- Cookies: `HttpOnly`, `SameSite=Lax`, `Secure` when `PUBLIC_ORIGIN` is https,
  path `/`, and a session id that is stored hashed.
- Rate limits per IP and per identity on OTP, sign-in, transfers, and dev credit.
- The API never returns a stack trace or an SQL error; every error is mapped to a
  code and a message.
- `Content-Type: application/json` is required on writes, and no wildcard CORS.
  The SPA is same-origin.
- The container sends `X-Content-Type-Options`, `X-Frame-Options: DENY`,
  `Referrer-Policy: no-referrer`, and a restrictive `Permissions-Policy` on
  every response, and gzips or zstd-compresses the SPA assets.

## License

Apache-2.0, see `LICENSE`.
