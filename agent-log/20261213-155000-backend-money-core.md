<!-- nexxo-fp: dda5b88c -->
# Backend: schema, ledger, transfers

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** Build the Postgres schema and the double-entry ledger every money
  movement goes through: users, sessions, OTP codes, accounts, ledger
  transactions/entries, payment links, idempotency keys, Stripe checkout
  sessions.
- **Files changed:** `server/migrations/0001_init.sql`, `server/src/ledger.rs`,
  `server/src/money.rs`, `server/src/error.rs`, `server/src/state.rs`,
  `server/src/config.rs`, `server/src/main.rs`, `server/Cargo.toml`.
- **How I checked it:** `cargo build` with no warnings; migrations applied to a
  throwaway Postgres 17 container; invariants queried with SQL (every
  transaction sums to zero, balances match entries, entries immutable, balances
  non-negative); 8 parallel distinct-key transfers from a small balance gave
  exactly the affordable number of successes.
