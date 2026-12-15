-- Contas mestre web (Google OAuth), sessões de jogadores e vínculo opcional em accounts.

CREATE TABLE web_users (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    google_sub      text NOT NULL UNIQUE,
    email           text NOT NULL,
    display_name    text NOT NULL,
    disabled        boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_login_at   timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX web_users_email_lower ON web_users (lower(email));

CREATE TABLE web_sessions (
    token_hash      bytea PRIMARY KEY,
    web_user_id     bigint NOT NULL REFERENCES web_users (id) ON DELETE CASCADE,
    csrf            text NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL
);

CREATE INDEX web_sessions_expires ON web_sessions (expires_at);

ALTER TABLE accounts
    ADD COLUMN web_user_id bigint REFERENCES web_users (id) ON DELETE SET NULL;

CREATE INDEX accounts_web_user_id ON accounts (web_user_id) WHERE web_user_id IS NOT NULL;
