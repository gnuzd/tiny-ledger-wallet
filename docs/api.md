<!-- nexxo-fp: 74b65c74 -->
# API contract

Base path `/api`. JSON in, JSON out, snake_case fields. All timestamps are ISO
8601 UTC. All amounts are integers in **minor units** (`amount_minor`) and always
travel with a `currency` (`"USD"` today).

## Errors

Every non-2xx response:

```json
{ "error": { "code": "insufficient_funds", "message": "Balance is 12.00 USD" } }
```

| HTTP | Code | When |
|---|---|---|
| 400 | `invalid_request` | malformed JSON, bad email, amount not positive |
| 401 | `unauthenticated` | no session, or expired |
| 403 | `forbidden` | session valid but not allowed (e.g. paying your own link) |
| 404 | `not_found` | unknown recipient, link, or session |
| 409 | `insufficient_funds` | transfer exceeds balance |
| 409 | `idempotency_conflict` | same key, different payload |
| 409 | `link_not_open` | link already paid or cancelled |
| 429 | `rate_limited` | OTP or transfer throttle; includes `Retry-After` |
| 503 | `stripe_not_configured` | card path used while `STRIPE_SECRET_KEY` is unset |
| 500 | `internal` | anything unexpected; the body never leaks internals |

## Session

`POST /api/auth/otp/verify` and the passkey endpoints set a cookie:

```
session=<43 base64url chars>; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000[; Secure]
```

The raw token exists only in the cookie. The database stores SHA-256 of it.

## Auth

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/auth/otp/request` | `{email}` | `202 {delivery: "email" \| "dev", dev_code?: "123456"}` |
| POST | `/auth/otp/verify` | `{email, code}` | `200 {user}` + session cookie |
| POST | `/auth/passkey/register/begin` | – | `200 {challenge_id, options}` (auth required) |
| POST | `/auth/passkey/register/finish` | `{challenge_id, credential}` | `204` |
| POST | `/auth/passkey/login/begin` | `{email}` | `200 {challenge_id, options}` |
| POST | `/auth/passkey/login/finish` | `{challenge_id, credential}` | `200 {user}` + session cookie |
| POST | `/auth/logout` | – | `204`, clears the cookie |
| GET | `/me` | – | `200 {user, balance_minor, currency, has_passkey}` |

`dev_code` is present only when SMTP is unconfigured. With SMTP configured the
field is absent and the flag that would enable it is refused at boot.

`user` is `{id, email, handle}`.

## Money

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/ledger?limit=50&before=<entry_id>` | – | `200 {items, next_cursor}` |
| POST | `/transfers` | `{to_email, amount_minor, memo}` | `201 {transaction_id, balance_minor}` |
| POST | `/topups` | `{amount_minor}` | `201 {session_id, checkout_url}` |
| POST | `/topups/sync` | `{session_id}` | `200 {status, balance_minor}` |
| POST | `/dev/credit` | `{amount_minor}` | `201 {transaction_id, balance_minor}` |

`POST /transfers`, `POST /links` and wallet payments require an
`Idempotency-Key` header (client generated UUID). Replay of the same key returns
the original result with `Idempotent-Replayed: true`; the same key with a
different body is `409 idempotency_conflict`.

A ledger item:

```json
{ "entry_id": 42, "transaction_id": "…", "kind": "transfer", "direction": "in",
  "amount_minor": -1250, "currency": "USD", "memo": "lunch",
  "counterparty": "bob", "created_at": "2026-12-13T16:00:00Z" }
```

`amount_minor` is signed from the perspective of the authenticated wallet:
negative means the money left.

`POST /dev/credit` exists only while `STRIPE_SECRET_KEY` is unset; otherwise 404.
It credits from the `demo_funding` system account, so the ledger still balances.

## Payment links

| Method | Path | Auth | Response |
|---|---|---|---|
| POST | `/links` | yes | `201 {slug, url, amount_minor, currency, memo, status}` |
| GET | `/links` | yes | `200 {items}` |
| POST | `/links/{slug}/cancel` | owner | `204` |
| GET | `/public/links/{slug}` | no | `200 {slug, memo, amount_minor, currency, status, owner_handle}` |
| POST | `/public/links/{slug}/pay/card` | no | `201 {session_id, checkout_url}` |
| POST | `/public/links/{slug}/pay/card/sync` | no | `200 {status}` |
| POST | `/public/links/{slug}/pay/wallet` | yes | `201 {transaction_id, balance_minor}` |

The same link can be attempted by card and by wallet; the first settlement wins
and flips the link to `paid` inside the same database transaction that posts the
ledger entries. A second attempt is `409 link_not_open`.

`/pay/card/sync` is the fallback for a deployment without a public webhook URL:
the payer's browser sends the `session_id` Stripe appended to the success URL,
the server asks Stripe whether it is paid and settles it through the same code
path as the webhook. It needs the checkout row to belong to the slug — anything
else is `404 checkout not found`.

## Webhooks

`POST /api/webhooks/stripe` — raw body, `Stripe-Signature` verified with
`STRIPE_WEBHOOK_SECRET`. Handles `checkout.session.completed` (and
`…async_payment_succeeded`). The credit is keyed on the event id, so a duplicate
delivery is a no-op. Unknown event types return `200` so Stripe stops retrying.

Without `STRIPE_WEBHOOK_SECRET` the route is disabled (`404`) and card payments
settle only through the `/pay/card/sync` fallback, so that fallback is required
for any deployment that cannot receive webhooks.

## Live updates

`GET /api/events` — `text/event-stream`, authenticated, one connection per open
wallet page. An event is a signal, not the data:

```
event: entry
data: {"seq": 42}
```

`seq` is the highest `ledger_entries.seq` in the caller's wallet. When it moves,
the client refetches `/ledger` and `/me`; nothing is rendered from the event
itself, so the stream cannot disagree with the list. A comment ping every 15s
keeps proxies from closing an idle stream. The server checks once a second per
connection (`shortcut:` in `server/src/routes/events.rs`: move to
`LISTEN`/`NOTIFY` before running thousands of streams per process).

## Health

`GET /api/health` → `200 {ok: true, stripe: bool, email: "smtp" | "dev"}`. Used by
compose healthchecks and by the web app to show the DEV MODE banner.

## Notes for the frontend

- Send `credentials: "include"`; the API is same-origin with the app.
- Never compute money in floating point; format `amount_minor / 100` only for
  display and keep strings until then.
- Treat `429` as a normal state with a countdown, not an error dialog.
