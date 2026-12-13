<!-- nexxo-fp: 0cfe4c8b -->
# End-to-end API smoke script

- **Tool / model:** pi / deepseek-v4.1-flash-1017-free
- **Task:** One script that proves the API works against a fresh database: sign
  in, top up, transfer, replay, overdraft, payment link, pay link twice.
- **Files changed:** `scripts/smoke.sh`, `server/src/ledger.rs` (savepoint fix
  for the unique-violation path).
- **How I checked it:** ran it against `tlw-pg-test` and the server on 8099; all
  checks pass; then queried the database for balance/entry invariants.
- **Notes:** the replay bug it caught (aborted transaction after a unique
  violation) was a real 500 in the transfer path.
