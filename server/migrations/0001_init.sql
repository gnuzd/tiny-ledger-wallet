-- nexxo-fp: 2d39458f
-- Money lives in bigint minor units with an explicit currency. Every transaction
-- must balance to zero across its entries, at commit time, enforced by the
-- database, not only by application code.

CREATE TYPE account_kind AS ENUM ('user_wallet', 'stripe_clearing', 'demo_funding');
CREATE TYPE txn_kind AS ENUM ('transfer', 'topup', 'link_card', 'link_wallet', 'demo_credit');

CREATE TABLE users (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    email      text NOT NULL,
    handle     text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email_key ON users (lower(email));
CREATE UNIQUE INDEX users_handle_key ON users (handle);

CREATE TABLE accounts (
    id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind       account_kind NOT NULL,
    user_id    uuid REFERENCES users (id),
    currency   char(3) NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT accounts_one_wallet_per_user UNIQUE (user_id),
    CONSTRAINT accounts_wallet_owns_user CHECK ((kind = 'user_wallet') = (user_id IS NOT NULL))
);
CREATE UNIQUE INDEX accounts_system_key ON accounts (kind, currency) WHERE kind <> 'user_wallet';

CREATE TABLE ledger_transactions (
    id               uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    kind             txn_kind NOT NULL,
    currency         char(3) NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    idempotency_key  text UNIQUE,
    stripe_event_id  text UNIQUE,
    -- Hash of the request body that carried the idempotency key.
    request_fingerprint text,
    memo             text NOT NULL DEFAULT '',
    created_by       uuid REFERENCES users (id),
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ledger_transactions_created_idx ON ledger_transactions (created_at DESC);

CREATE TABLE ledger_entries (
    id             bigserial PRIMARY KEY,
    transaction_id uuid NOT NULL REFERENCES ledger_transactions (id),
    account_id     uuid NOT NULL REFERENCES accounts (id),
    amount_minor   bigint NOT NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT ledger_entries_nonzero CHECK (amount_minor <> 0)
);
CREATE INDEX ledger_entries_account_idx ON ledger_entries (account_id, id);
CREATE INDEX ledger_entries_txn_idx ON ledger_entries (transaction_id);

-- Append-only: a correction is a new transaction, never an edit.
CREATE FUNCTION ledger_entries_append_only() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'ledger entries are append-only';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER ledger_entries_immutable
    BEFORE UPDATE OR DELETE ON ledger_entries
    FOR EACH ROW EXECUTE FUNCTION ledger_entries_append_only();

-- Deferred so a multi-entry posting is checked once, at commit.
CREATE FUNCTION ledger_assert_balanced() RETURNS trigger AS $$
DECLARE
    txn_currency char(3);
    account_currency char(3);
    total bigint;
BEGIN
    SELECT currency INTO txn_currency FROM ledger_transactions WHERE id = NEW.transaction_id;
    IF txn_currency IS NULL THEN
        RAISE EXCEPTION 'entry % references missing transaction %', NEW.id, NEW.transaction_id;
    END IF;

    SELECT currency INTO account_currency FROM accounts WHERE id = NEW.account_id;
    IF account_currency <> txn_currency THEN
        RAISE EXCEPTION 'entry % mixes currency % with transaction currency %',
            NEW.id, account_currency, txn_currency;
    END IF;

    SELECT COALESCE(sum(amount_minor), 0) INTO total
    FROM ledger_entries WHERE transaction_id = NEW.transaction_id;
    IF total <> 0 THEN
        RAISE EXCEPTION 'transaction % is unbalanced by %', NEW.transaction_id, total;
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE CONSTRAINT TRIGGER ledger_entries_balanced
    AFTER INSERT ON ledger_entries
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION ledger_assert_balanced();

CREATE TABLE sessions (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash   bytea NOT NULL UNIQUE,
    user_agent   text,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL
);
CREATE INDEX sessions_user_idx ON sessions (user_id);

CREATE TABLE otp_codes (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    email       text NOT NULL,
    code_hash   text NOT NULL,
    attempts    smallint NOT NULL DEFAULT 0,
    consumed_at timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now(),
    expires_at  timestamptz NOT NULL
);
CREATE INDEX otp_codes_email_idx ON otp_codes (lower(email), created_at DESC);

CREATE TABLE webauthn_credentials (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id bytea NOT NULL UNIQUE,
    passkey      jsonb NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);
CREATE INDEX webauthn_credentials_user_idx ON webauthn_credentials (user_id);

CREATE TYPE link_status AS ENUM ('open', 'paid', 'cancelled');

CREATE TABLE payment_links (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_user_id       uuid NOT NULL REFERENCES users (id),
    slug                text NOT NULL UNIQUE,
    amount_minor        bigint NOT NULL CHECK (amount_minor > 0),
    currency            char(3) NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    memo                text NOT NULL DEFAULT '',
    status              link_status NOT NULL DEFAULT 'open',
    created_at          timestamptz NOT NULL DEFAULT now(),
    paid_at             timestamptz,
    paid_transaction_id uuid REFERENCES ledger_transactions (id)
);
CREATE INDEX payment_links_owner_idx ON payment_links (owner_user_id, created_at DESC);

-- One row per Stripe Checkout session, whether it funds a wallet (top-up) or
-- settles a payment link. Exactly one of user_id and link_id is set.
CREATE TABLE checkouts (
    id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id           uuid REFERENCES users (id),
    link_id           uuid REFERENCES payment_links (id),
    amount_minor      bigint NOT NULL CHECK (amount_minor > 0),
    currency          char(3) NOT NULL CHECK (currency ~ '^[A-Z]{3}$'),
    stripe_session_id text NOT NULL UNIQUE,
    status            text NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending', 'paid', 'expired')),
    transaction_id    uuid REFERENCES ledger_transactions (id),
    created_at        timestamptz NOT NULL DEFAULT now(),
    paid_at           timestamptz,
    CONSTRAINT checkouts_exactly_one_target CHECK ((user_id IS NULL) <> (link_id IS NULL))
);
CREATE INDEX checkouts_user_idx ON checkouts (user_id, created_at DESC);

-- The two accounts every deployment needs before it can move money.
-- They may go negative: they represent the outside world, not a customer.
INSERT INTO accounts (kind, currency) VALUES
    ('stripe_clearing', 'USD'),
    ('demo_funding', 'USD');
