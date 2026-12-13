<!-- nexxo-fp: 8d2bc285 -->
# Payments: transfers, payment links, Stripe

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** Wallet-to-wallet transfers with idempotency keys, public payment
  links paid from a wallet or by card through Stripe Checkout, and the Stripe
  webhook that credits a top-up or settles a link exactly once.
- **Files changed:** `server/src/routes/transfers.rs`, `server/src/routes/links.rs`,
  `server/src/routes/topups.rs`, `server/src/stripe.rs`, `server/src/ledger.rs`.
- **How I checked it:** `cargo test` (Stripe signature verification: good,
  tampered, stale) and the curl smoke script; ledger invariants after a mixed
  run; replay of a transfer returns the original result and never double-posts.
- **Notes:** the Stripe path is not exercised against live Stripe — only with
  signatures and mocked bodies. Card payment needs `STRIPE_SECRET_KEY`.
