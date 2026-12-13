<!-- nexxo-fp: 3d1e660e -->
# Bug: idempotency keys were global, not per sender

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** A second run of `scripts/smoke.sh` failed with "transfer accepted: got
  409, wanted 201". Find out why and fix the root cause.
- **What was wrong:** `ledger_transactions.idempotency_key` had a global unique
  constraint, and both replay paths looked a key up without filtering by the
  caller. A key is a client's own retry token, so two people using
  `e2e-transfer-1` collided: the second user's insert violated the index, the
  replay lookup found the first user's row, the fingerprint differed, and the
  request came back as `409 idempotency_conflict`. A same-body match would have
  returned another user's transaction id, which is worse.
- **Files changed:** `server/migrations/0002_idempotency_scope.sql`,
  `server/src/ledger.rs` (`replay` now takes `created_by`),
  `server/src/routes/links.rs` (the payment-link pre-check is scoped too).
- **How I checked it:** `scripts/smoke.sh` three times in a row against the same
  database, all checks pass; `cargo build` and `cargo clippy -D warnings` clean;
  Playwright suite still green.
- **Lesson:** a retry token is scoped to whoever issued it. Any unique key on a
  shared table needs the owner in the index and in every lookup.
