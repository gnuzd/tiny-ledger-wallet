<!-- nexxo-fp: 1713ec09 -->
# tiny-ledger-wallet

A small wallet: hold a balance, send money to another user, top up by card, and
share a payment link that anyone can pay by card or from their own wallet. Every
balance is the sum of entries in a double entry ledger, stored as integer minor
units.

Built for the Nexxo Ventures Technical Lead technical test.

> Status: in progress. This README is written as the work lands; the sections
> below are the promised shape, not empty promises.

## What it does

- Sign in with a one time code by email, then add a passkey for one tap sign in.
- Top up your wallet with a card (Stripe Checkout, test mode).
- Send money to another user by email.
- Create a payment link; the payer pays by card without an account, or from their
  wallet balance if they are signed in.
- See a full history, with every movement traceable to a double entry transaction.

## Run it

```sh
cp infra/.env.example infra/.env
docker compose -f infra/compose.yaml up --build
open http://localhost:8080
```

One command. Postgres, the Rust API, the SvelteKit web app and a single Caddy
entry point come up together; migrations run at API boot.

## Design

- **Money is never a float.** Amounts are `BIGINT` minor units with a `currency`
  column, and every transaction must sum to zero across its entries. The database
  rejects a one sided transaction, a zero amount, and a mixed currency
  transaction.
- **Every flow is one posting function.** Transfers, card top ups, link payments
  and dev credits all go through the same ledger code, so the invariants cannot
  be enforced in one path and forgotten in another.
- **Idempotency is a column, not a retry loop.** Client retries send an
  `Idempotency-Key`; Stripe webhooks dedupe on `stripe_event_id`. Replaying
  either returns the original transaction.
- **Authentication is opaque sessions plus WebAuthn.** The session token is
  random, stored only as a SHA-256 hash, and sent as an httpOnly `SameSite=Lax`
  cookie. One time codes are HMAC hashed, single use, short lived and rate
  limited. Passkeys store only public keys and a signature counter.

## Decisions and tradeoffs

Filled in as decisions land. See "Open questions" for what is still unsettled.

## Evaluations and tests

Filled in as the suite lands.

## Agent log

Every task is recorded in `agent-log/`. The README notes where the human had to
step in.

## Open questions

- Deploy domain for the WebAuthn `rp_id` and the Stripe webhook URL.
- SMTP credentials for the deployed demo (until then, one time codes are printed
  to the API log and shown on screen under a DEV MODE banner).
- Stripe test keys for the deployed demo.

## License

Apache-2.0. See `LICENSE`.
