<!-- nexxo-fp: e9f0d23a -->
# Card payment on a request link never reached the receiver

- Tool: pi coding agent
- Model: deepseek/deepseek-v4.1-flash-1017-free
- Task (from the user): a payment link paid by an anonymous user via Stripe showed
  "✓ Paid in full" but the receiver's balance stayed at zero.

## Cause

Two things, and they compound:

1. `server/src/routes/links.rs` sent Stripe a success URL of
   `/pay/{slug}?paid=1` with no session id, and `frontend/src/routes/pay/[slug]/+page.svelte`
   treated that query flag as proof of payment. The page said "Paid in full"
   whether or not anything had been settled.
2. A link checkout could only be settled by the Stripe webhook. `sync_topup`
   (the existing fallback for top-ups) is authenticated and refuses checkouts
   with `user_id IS NULL`, so an anonymous card payer had no fallback at all.
   On a deployment without `STRIPE_WEBHOOK_SECRET` the webhook route is not
   registered either (`AppError::WebhookDisabled` → 404), so the money was
   taken by Stripe and never posted to the ledger.

## Changes

- `server/src/routes/stripe.rs` — extracted `pub(crate) async fn session_is_paid(state, session_id)`
  from `sync_topup`; made `SyncBody.session_id` `pub(crate)` so the public route can use it.
- `server/src/routes/links.rs` — success URL now carries
  `&session_id={CHECKOUT_SESSION_ID}`; new `pub async fn sync_card` for
  `POST /api/public/links/{slug}/pay/card/sync`. It resolves the checkout by
  `stripe_session_id` **and** `link_id` (join on the slug, so a session id from
  another link is `404`), skips the Stripe call when the row is already `paid`,
  otherwise asks Stripe and calls the same `settle_checkout` the webhook uses.
  A settle failure is logged and the link status returned, not a 500.
- `server/src/routes/mod.rs` — route for the new endpoint.
- `frontend/src/routes/pay/[slug]/+page.svelte` — new `confirming` / `returned`
  states: the page syncs the session, then renders what the link actually is.
  No more `paid` from the query string; the URL is cleaned immediately; after a
  return that did not settle it shows "Card payment not confirmed yet" instead
  of pay buttons, so a second card payment cannot be started by accident.
- `frontend/src/routes/wallet/+page.svelte` — `describe()` mapped `dev_credit` /
  `stripe_topup` / `stripe_payment`, none of which the API emits; now
  `demo_credit` / `topup` / `link_card`, so the receiver sees "Card payment".
- `docs/api.md` — endpoint row, the fallback's contract, and a note that
  deployments without a webhook secret depend on it.

## How it was checked

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
  (3 pass), `npm run check` (0 errors), `./scripts/nexxo-fp.sh --check`
  `./scripts/nexxo-fp.sh --check` (78 files ok), `BASE=... ./scripts/smoke.sh`
  (all pass).
- Local Postgres (`tlw-dev`), debug server on `:8099` with a fake Stripe key and
  `STRIPE_WEBHOOK_SECRET=whsec_fake`. Inserted a user + wallet + open link +
  pending checkout, then posted a properly HMAC-signed `checkout.session.completed`
  event: owner balance 0 → 2500, link `paid`, checkout `paid`, one transaction
  `link_card` with legs `+2500 / -2500`. Replayed the same webhook: balance
  unchanged at 2500.
- New endpoint: already-settled checkout → `200 {"status":"paid"}` without a
  Stripe call (proves the short-circuit); unknown session → `404`; valid session
  on a different slug → `404`; unpaid checkout with the fake key → `400` and the
  balance untouched.
- Playwright on the return URLs: settled → "Paid in full"; unsettled → "Card
  payment not confirmed yet"; fresh link → pay buttons. Signed in as the
  receiver: balance `$25.00`, Activity row `Card payment · paid by card ·
  cs_test_link1 · +$25.00`.

Not covered: the happy path of `session_is_paid` against the real Stripe API
(only the 401 path is exercised here); it is the same call `sync_topup` has been
using.
