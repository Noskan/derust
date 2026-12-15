-- Mercado Global Offline (Preço Fixo, Ordens de Compra, Cofre > 2G, Entregas e Histórico).

CREATE TABLE market_wallets (
    account_id      bigint PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    balance         bigint NOT NULL DEFAULT 0 CHECK (balance >= 0),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

-- Anúncios de venda a preço fixo (custódia segura no Postgres).
-- status: 'active', 'sold', 'cancelled', 'expired'
CREATE TABLE market_listings (
    id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    seller_account_id   bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    seller_name         text NOT NULL,
    item_serial         bigint,
    item_index          smallint NOT NULL,
    ef1                 smallint NOT NULL DEFAULT 0,
    ev1                 smallint NOT NULL DEFAULT 0,
    ef2                 smallint NOT NULL DEFAULT 0,
    ev2                 smallint NOT NULL DEFAULT 0,
    ef3                 smallint NOT NULL DEFAULT 0,
    ev3                 smallint NOT NULL DEFAULT 0,
    -- Campos normalizados para busca rápida por categoria, grade, refinação e adicionais.
    category            smallint NOT NULL DEFAULT 0,
    grade               smallint NOT NULL DEFAULT 0,
    sanc                smallint NOT NULL DEFAULT 0,
    stat_damage         integer NOT NULL DEFAULT 0,
    stat_magic          integer NOT NULL DEFAULT 0,
    stat_crit           integer NOT NULL DEFAULT 0,
    stat_ac             integer NOT NULL DEFAULT 0,
    stat_hp             integer NOT NULL DEFAULT 0,
    stat_mp             integer NOT NULL DEFAULT 0,
    is_stackable        boolean NOT NULL DEFAULT false,
    quantity            integer NOT NULL CHECK (quantity > 0),
    quantity_left       integer NOT NULL CHECK (quantity_left >= 0 AND quantity_left <= quantity),
    unit_price          bigint NOT NULL CHECK (unit_price > 0),
    status              text NOT NULL DEFAULT 'active',
    created_at          timestamptz NOT NULL DEFAULT now(),
    expires_at          timestamptz NOT NULL,
    updated_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX market_listings_browse ON market_listings (category, grade, sanc, unit_price, id)
    WHERE status = 'active';
CREATE INDEX market_listings_item ON market_listings (item_index, sanc, unit_price)
    WHERE status = 'active';
CREATE INDEX market_listings_seller ON market_listings (seller_account_id, created_at DESC)
    WHERE status = 'active';
CREATE INDEX market_listings_expires ON market_listings (expires_at)
    WHERE status = 'active';

-- Ordens de compra (Buy Orders para itens empilháveis/materiais, com Gold em custódia).
-- status: 'active', 'filled', 'cancelled', 'expired'
CREATE TABLE market_buy_orders (
    id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    buyer_account_id    bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    buyer_name          text NOT NULL,
    item_index          smallint NOT NULL,
    category            smallint NOT NULL DEFAULT 0,
    quantity            integer NOT NULL CHECK (quantity > 0),
    quantity_filled     integer NOT NULL DEFAULT 0 CHECK (quantity_filled >= 0 AND quantity_filled <= quantity),
    unit_price          bigint NOT NULL CHECK (unit_price > 0),
    escrow_remaining    bigint NOT NULL CHECK (escrow_remaining >= 0),
    status              text NOT NULL DEFAULT 'active',
    created_at          timestamptz NOT NULL DEFAULT now(),
    expires_at          timestamptz NOT NULL,
    updated_at          timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX market_buy_orders_item ON market_buy_orders (item_index, unit_price DESC, id ASC)
    WHERE status = 'active';
CREATE INDEX market_buy_orders_buyer ON market_buy_orders (buyer_account_id, created_at DESC)
    WHERE status = 'active';
CREATE INDEX market_buy_orders_expires ON market_buy_orders (expires_at)
    WHERE status = 'active';

-- Caixa de entregas (itens comprados, atendidos por Buy Order, cancelados ou expirados).
CREATE TABLE market_deliveries (
    id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id      bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    source_kind     text NOT NULL,
    source_id       bigint NOT NULL,
    item_serial     bigint,
    item_index      smallint NOT NULL,
    ef1             smallint NOT NULL DEFAULT 0,
    ev1             smallint NOT NULL DEFAULT 0,
    ef2             smallint NOT NULL DEFAULT 0,
    ev2             smallint NOT NULL DEFAULT 0,
    ef3             smallint NOT NULL DEFAULT 0,
    ev3             smallint NOT NULL DEFAULT 0,
    quantity        integer NOT NULL CHECK (quantity > 0),
    created_at      timestamptz NOT NULL DEFAULT now(),
    claimed_at      timestamptz
);

CREATE INDEX market_deliveries_unclaimed ON market_deliveries (account_id, created_at ASC)
    WHERE claimed_at IS NULL;

-- Histórico permanente de vendas (alimenta média 7d/30d, volume e últimas vendas no cliente + web).
CREATE TABLE market_sales_history (
    id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    item_index          smallint NOT NULL,
    sanc                smallint NOT NULL DEFAULT 0,
    ef1                 smallint NOT NULL DEFAULT 0,
    ev1                 smallint NOT NULL DEFAULT 0,
    ef2                 smallint NOT NULL DEFAULT 0,
    ev2                 smallint NOT NULL DEFAULT 0,
    ef3                 smallint NOT NULL DEFAULT 0,
    ev3                 smallint NOT NULL DEFAULT 0,
    quantity            integer NOT NULL CHECK (quantity > 0),
    unit_price          bigint NOT NULL CHECK (unit_price > 0),
    total_price         bigint NOT NULL CHECK (total_price > 0),
    tax_paid            bigint NOT NULL DEFAULT 0 CHECK (tax_paid >= 0),
    seller_account_id   bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    buyer_account_id    bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    kind                text NOT NULL,
    sold_at             timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX market_sales_item_time ON market_sales_history (item_index, sanc, sold_at DESC);
CREATE INDEX market_sales_seller ON market_sales_history (seller_account_id, sold_at DESC);
CREATE INDEX market_sales_buyer ON market_sales_history (buyer_account_id, sold_at DESC);
