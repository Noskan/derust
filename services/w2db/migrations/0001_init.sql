-- Esquema consolidado do w2db v2 (docs/W2DB.md).
--
-- Unidade de gravação: a conta (personagens, baú e itens juntos), com concorrência otimista por
-- `version`. Estado de mundo vivo (guildas, sapphire, ranking) também reside no Postgres.

CREATE TABLE accounts (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name            text NOT NULL,
    -- Maiúsculas ASCII do nome (W2StrUpper): unicidade e busca.
    name_key        text NOT NULL UNIQUE,
    password_hash   text NOT NULL,
    numeric_hash    text,
    discord_id      text,
    cargo_coin      integer NOT NULL DEFAULT 0,
    donate          integer NOT NULL DEFAULT 0,
    year            integer NOT NULL DEFAULT 0,
    year_day        integer NOT NULL DEFAULT 0,
    temp_key        bytea NOT NULL DEFAULT '\x',
    -- Bytes das vagas vazias (EmptySlot), para round-trip fiel no export/import.
    empty_slots     jsonb NOT NULL DEFAULT '[]',
    version         bigint NOT NULL DEFAULT 1,
    failed_logins   integer NOT NULL DEFAULT 0,
    locked_until    timestamptz,
    -- Conta carregada no DBSrv (AddAccountList) até sair (RemoveAccountList).
    online_since    timestamptz,
    -- Bloqueio pelo GM: login devolve Status::Banned até esta hora (ano 9999 = permanente).
    banned_until    timestamptz,
    ban_reason      text,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    last_login_at   timestamptz,
    last_logout_at  timestamptz
);

CREATE INDEX accounts_name_key_prefix ON accounts (name_key text_pattern_ops);
CREATE INDEX accounts_discord_id ON accounts (discord_id) WHERE discord_id IS NOT NULL;
CREATE INDEX accounts_online ON accounts (id) WHERE online_since IS NOT NULL;

CREATE TABLE characters (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id      bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    slot            smallint NOT NULL CHECK (slot BETWEEN 0 AND 3),
    name            text NOT NULL,
    name_key        text NOT NULL UNIQUE,
    -- Colunas indexáveis para consulta (ranking, painel de GM); o corpo completo vai em `data`.
    class           smallint NOT NULL,
    class_master    smallint NOT NULL,
    level           integer NOT NULL,
    exp             bigint NOT NULL,
    coin            integer NOT NULL,
    guild           integer NOT NULL,
    guild_level     smallint NOT NULL,
    pos_x           integer NOT NULL,
    pos_y           integer NOT NULL,
    -- Corpo completo do personagem: {mob, extra, affects, short_skill}.
    data            jsonb NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (account_id, slot)
);

CREATE INDEX characters_guild ON characters (guild) WHERE guild <> 0;
CREATE INDEX characters_name_key_prefix ON characters (name_key text_pattern_ops);
CREATE INDEX characters_ranking ON characters (class_master DESC, level DESC, exp DESC);

-- container: 0 sem lugar (órfão/em trânsito; purgado após TTL), 1 equipamento (0..15),
-- 2 inventário (0..63), 3 baú (0..127).
CREATE TABLE items (
    serial          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id      bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    character_id    bigint REFERENCES characters (id) ON DELETE SET NULL,
    container       smallint NOT NULL CHECK (container BETWEEN 0 AND 3),
    slot            smallint,
    item_index      smallint NOT NULL,
    ef1             smallint NOT NULL,
    ev1             smallint NOT NULL,
    ef2             smallint NOT NULL,
    ev2             smallint NOT NULL,
    ef3             smallint NOT NULL,
    ev3             smallint NOT NULL,
    -- Conta que perdeu o item numa troca em que ela ainda não havia gravado.
    contested_from  bigint REFERENCES accounts (id) ON DELETE SET NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CHECK (
        (container = 0 AND slot IS NULL)
        OR (container = 1 AND slot BETWEEN 0 AND 15)
        OR (container = 2 AND slot BETWEEN 0 AND 63)
        OR (container = 3 AND slot BETWEEN 0 AND 127)
    ),
    CHECK ((container IN (1, 2)) = (character_id IS NOT NULL)),
    CHECK (contested_from IS NULL OR contested_from <> account_id)
);

CREATE UNIQUE INDEX items_char_slot ON items (character_id, container, slot) WHERE container IN (1, 2);
CREATE UNIQUE INDEX items_cargo_slot ON items (account_id, slot) WHERE container = 3;
CREATE INDEX items_account_active ON items (account_id) WHERE container <> 0;
CREATE INDEX items_contested ON items (contested_from) WHERE contested_from IS NOT NULL;
CREATE INDEX items_orphans_updated ON items (updated_at) WHERE container = 0;

-- kind: create, move, transfer, contest, remove, destroy, dupe_suspect, import, delete_character, restore.
CREATE TABLE item_events (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at              timestamptz NOT NULL DEFAULT now(),
    serial          bigint NOT NULL,
    kind            text NOT NULL,
    account_id      bigint,
    from_account_id bigint,
    item_index      smallint,
    detail          jsonb NOT NULL DEFAULT '{}'
);

CREATE INDEX item_events_serial ON item_events (serial);
CREATE INDEX item_events_account ON item_events (account_id, at);
CREATE INDEX item_events_original_serial ON item_events ((detail->>'original_serial'))
    WHERE detail ? 'original_serial';
CREATE INDEX item_events_old_serial ON item_events ((detail->>'old_serial'))
    WHERE detail ? 'old_serial';

-- Últimas versões de cada conta (model::Account em JSONB, com seriais) para rollback por personagem.
CREATE TABLE account_versions (
    account_id      bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    version         bigint NOT NULL,
    saved_at        timestamptz NOT NULL DEFAULT now(),
    snapshot        jsonb NOT NULL,
    PRIMARY KEY (account_id, version)
);

-- Estado vivo de guildas (Common/GuildInfo + alianças + guerras), persistido em write-through pelo DBSrv.
CREATE TABLE guilds (
    guild_id        integer PRIMARY KEY CHECK (guild_id BETWEEN 0 AND 65535),
    fame            smallint NOT NULL DEFAULT 0,
    clan            smallint NOT NULL DEFAULT 0,
    citizen         smallint NOT NULL DEFAULT 0,
    sub1            smallint NOT NULL DEFAULT 0,
    sub2            smallint NOT NULL DEFAULT 0,
    sub3            smallint NOT NULL DEFAULT 0,
    ally_guild      integer NOT NULL DEFAULT 0 CHECK (ally_guild BETWEEN 0 AND 65535),
    war_guild       integer NOT NULL DEFAULT 0 CHECK (war_guild BETWEEN 0 AND 65535),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

-- Configuração global persistida por grupo de servidor (substitui DBSRV/Run/Config.txt no modo Postgres).
CREATE TABLE world_config (
    server_index    smallint PRIMARY KEY CHECK (server_index >= 0),
    sapphire        integer NOT NULL DEFAULT 8,
    last_capsule    integer NOT NULL DEFAULT 0,
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE invites (
    code            text PRIMARY KEY,
    discord_id      text NOT NULL,
    created_by      text NOT NULL DEFAULT 'cli',
    created_at      timestamptz NOT NULL DEFAULT now(),
    used_at         timestamptz,
    revoked_at      timestamptz,
    account_id      bigint REFERENCES accounts (id)
);

CREATE INDEX invites_open ON invites (discord_id) WHERE used_at IS NULL AND revoked_at IS NULL;
CREATE INDEX invites_account ON invites (account_id) WHERE account_id IS NOT NULL;

-- Links de uso único do /registrar. Só o sha256 do token fica no banco.
CREATE TABLE registrations (
    token_hash      bytea PRIMARY KEY,
    invite_code     text NOT NULL REFERENCES invites (code),
    created_at      timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    used_at         timestamptz
);

CREATE INDEX registrations_expires ON registrations (expires_at) WHERE used_at IS NULL;

CREATE TABLE bug_reports (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id      bigint REFERENCES accounts (id),
    character_name  text NOT NULL,
    server          integer NOT NULL,
    pos_x           integer NOT NULL,
    pos_y           integer NOT NULL,
    text            text NOT NULL,
    status          text NOT NULL DEFAULT 'open',
    created_at      timestamptz NOT NULL DEFAULT now(),
    posted_at       timestamptz,
    post_attempts   integer NOT NULL DEFAULT 0
);

CREATE INDEX bug_reports_unposted ON bug_reports (id) WHERE posted_at IS NULL;
CREATE INDEX bug_reports_character ON bug_reports (character_name, created_at);

CREATE TABLE gm_users (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name            text NOT NULL UNIQUE,
    password_hash   text NOT NULL,
    totp_secret     bytea NOT NULL,
    -- Último passo de 30 s aceito: impede reutilização do mesmo código TOTP.
    totp_last_step  bigint NOT NULL DEFAULT 0,
    failed_logins   integer NOT NULL DEFAULT 0,
    locked_until    timestamptz,
    disabled        boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE gm_sessions (
    token_hash      bytea PRIMARY KEY,
    gm_id           bigint NOT NULL REFERENCES gm_users (id) ON DELETE CASCADE,
    csrf            text NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL
);

CREATE TABLE gm_audit (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at              timestamptz NOT NULL DEFAULT now(),
    actor           text NOT NULL,
    action          text NOT NULL,
    target          text,
    detail          jsonb NOT NULL DEFAULT '{}'
);

CREATE INDEX gm_audit_at ON gm_audit (at);
