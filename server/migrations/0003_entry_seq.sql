-- nexxo-fp: d4f578b3
-- Cursor for the live feed. created_at can tie between two commits in the same
-- microsecond; a sequence cannot, so a stream never misses or repeats an entry.
ALTER TABLE ledger_entries ADD COLUMN seq bigserial;

CREATE INDEX ledger_entries_account_seq_idx ON ledger_entries (account_id, seq);
