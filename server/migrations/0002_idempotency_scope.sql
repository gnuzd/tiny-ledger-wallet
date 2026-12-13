-- nexxo-fp: 8d884f8f
-- An idempotency key belongs to the person who sent it. A global unique index
-- let two users who happened to pick the same key replay each other's
-- transaction: the insert collided, the lookup found a row that was not theirs,
-- and the request came back as a conflict.
ALTER TABLE ledger_transactions
    DROP CONSTRAINT IF EXISTS ledger_transactions_idempotency_key_key;

CREATE UNIQUE INDEX ledger_transactions_created_by_idempotency_key_idx
    ON ledger_transactions (created_by, idempotency_key)
    WHERE idempotency_key IS NOT NULL;
