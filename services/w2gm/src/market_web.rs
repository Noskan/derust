//! Vitrine pública do Mercado Global Offline (`/mercado` e `/mercado/item/{id}`),
//! catálogo de nomes de itens (`ItemList.bin` / `itemlist.csv`) e helpers de formatação para `/conta`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use maud::{Markup, PreEscaped, html};
use serde::Deserialize;
use w2db::market::{self, BrowseFilter, MarketSort, SaleHistoryRow, StatFilterKind};

use crate::portal::{current_player, portal_error, portal_layout};
use crate::web::AppState;

const PAGE_SIZE: i64 = 20;

const CATEGORIES: [(i16, &str); 7] = [
    (0, "Armas"),
    (1, "Armaduras"),
    (2, "Acessórios"),
    (3, "Poções"),
    (4, "Refinação"),
    (5, "Montarias"),
    (6, "Diversos"),
];

const STATS: [(u8, &str); 6] = [
    (1, "Dano"),
    (2, "Mágico"),
    (3, "Crítico"),
    (4, "Defesa"),
    (5, "HP"),
    (6, "MP"),
];

/// Catálogo somente leitura de nomes de itens carregado uma vez na inicialização do `w2gm`.
#[derive(Debug, Default)]
pub struct ItemCatalog {
    names: HashMap<i16, String>,
    folded: Vec<(i16, String)>,
}

impl ItemCatalog {
    /// Carrega nomes de um `ItemList.bin` (registros de 140 bytes XOR `0x5A`, nome CP1252 nos
    /// primeiros 64 bytes) ou `itemlist.csv` (`id,Nome,...`). Em caso de erro, retorna catálogo vazio.
    #[must_use]
    pub fn load_optional(path: Option<&Path>) -> Self {
        let Some(p) = path else {
            return Self::default();
        };
        let Ok(bytes) = std::fs::read(p) else {
            tracing::warn!("catálogo de itens não encontrado em {}; exibindo IDs numéricos", p.display());
            return Self::default();
        };
        let is_csv = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        let cat = if is_csv {
            Self::from_csv_bytes(&bytes)
        } else {
            Self::from_bin_bytes(&bytes)
        };
        tracing::info!(
            "catálogo do mercado carregado de {} ({} itens)",
            p.display(),
            cat.names.len()
        );
        cat
    }

    #[must_use]
    pub fn from_bin_bytes(bytes: &[u8]) -> Self {
        const ENTRY_SIZE: usize = 140;
        let mut names = HashMap::new();
        let mut folded = Vec::new();
        for (idx, chunk) in bytes.chunks_exact(ENTRY_SIZE).enumerate() {
            if idx == 0 || idx > i16::MAX as usize {
                continue;
            }
            let mut raw = [0u8; 64];
            for (i, b) in chunk[..64].iter().enumerate() {
                raw[i] = b ^ 0x5A;
            }
            let end = raw.iter().position(|&b| b == 0).unwrap_or(64);
            let name = decode_cp1252_name(&raw[..end]);
            if !name.is_empty() {
                let id = idx as i16;
                folded.push((id, fold_search(&name)));
                names.insert(id, name);
            }
        }
        Self { names, folded }
    }

    #[must_use]
    pub fn from_csv_bytes(bytes: &[u8]) -> Self {
        let mut names = HashMap::new();
        let mut folded = Vec::new();
        for line in bytes.split(|&b| b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let mut cols = line.splitn(3, |&b| b == b',');
            let Some(id_raw) = cols.next() else {
                continue;
            };
            let Some(name_raw) = cols.next() else {
                continue;
            };
            let Ok(id_str) = std::str::from_utf8(id_raw) else {
                continue;
            };
            let Ok(id) = id_str.trim().parse::<i16>() else {
                continue;
            };
            if id <= 0 {
                continue;
            }
            let name = decode_cp1252_name(name_raw);
            if !name.is_empty() {
                folded.push((id, fold_search(&name)));
                names.insert(id, name);
            }
        }
        Self { names, folded }
    }

    #[must_use]
    pub fn name(&self, id: i16) -> String {
        self.names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("Item #{id}"))
    }

    /// Busca por substring sem acento/maiúsculas (ou por `#id` / número direto).
    #[must_use]
    pub fn search_ids(&self, query: &str) -> Vec<i16> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if let Ok(num) = trimmed.trim_start_matches('#').parse::<i16>()
            && num > 0
        {
            return vec![num];
        }
        let needle = fold_search(trimmed);
        if needle.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (id, key) in &self.folded {
            if key.contains(&needle) {
                out.push(*id);
                if out.len() >= 200 {
                    break;
                }
            }
        }
        out
    }
}

fn decode_cp1252_name(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw {
        if b == 0 {
            break;
        }
        if b == b'_' {
            out.push(' ');
        } else if b < 0x80 {
            out.push(b as char);
        } else {
            out.push(char::from(b));
        }
    }
    out.trim().to_string()
}

fn fold_search(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            '_' => ' ',
            'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'É' | 'È' | 'Ê' | 'Ë' | 'é' | 'è' | 'ê' | 'ë' => 'e',
            'Í' | 'Ì' | 'Î' | 'Ï' | 'í' | 'ì' | 'î' | 'ï' => 'i',
            'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' | 'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'Ú' | 'Ù' | 'Û' | 'Ü' | 'ú' | 'ù' | 'û' | 'ü' => 'u',
            'Ç' | 'ç' => 'c',
            other => other.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

/// Formata valores de Gold com pontos de milhar (`3.500.000.000`).
#[must_use]
pub fn format_gold_dots(v: i64) -> String {
    let neg = v < 0;
    let s = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let rem = s.len() % 3;
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (i == rem || (i > rem && (i - rem) % 3 == 0)) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

/// Formata valores de Gold em formato compacto (`3,50 Bi`, `150,00 kk`, `50,0 k`).
#[must_use]
pub fn format_gold_short(v: i64) -> String {
    if v >= 1_000_000_000 {
        format!("{:.2} Bi", v as f64 / 1e9).replace('.', ",")
    } else if v >= 1_000_000 {
        format!("{:.2} kk", v as f64 / 1e6).replace('.', ",")
    } else if v >= 1_000 {
        format!("{:.1} k", v as f64 / 1e3).replace('.', ",")
    } else {
        v.to_string()
    }
}

fn fmt_time_left(expires_at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = (expires_at - now).num_seconds();
    if secs <= 0 {
        return "Expirando".to_string();
    }
    if secs >= 86_400 {
        format!("{}d {}h", secs / 86_400, (secs % 86_400) / 3_600)
    } else if secs >= 3_600 {
        format!("{}h {}m", secs / 3_600, (secs % 3_600) / 60)
    } else {
        format!("{}m", (secs / 60).max(1))
    }
}

fn fmt_effects(ef: [i16; 6]) -> String {
    let mut parts = Vec::new();
    for slot in 0..3 {
        let k = ef[slot * 2];
        let v = ef[slot * 2 + 1];
        if k <= 0 || v <= 0 || k == 43 || k == 61 {
            continue;
        }
        let s = match k {
            2 | 67 | 73 => format!("Dano +{v}"),
            60 | 68 => format!("Mágico +{v}%"),
            42 | 71 => format!("Crítico +{v}%"),
            3 | 53 | 72 => format!("Defesa +{v}"),
            4 | 45 | 69 => format!("HP +{v}"),
            5 | 46 | 70 => format!("MP +{v}"),
            26 => format!("Vel.Atq +{v}"),
            29 => format!("Vel.Mov +{v}"),
            54 => format!("Res.All +{v}"),
            _ => format!("Ef{k}: {v}"),
        };
        parts.push(s);
    }
    if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" · ")
    }
}

fn sanc_badge_class(sanc: i16) -> &'static str {
    if sanc >= 15 {
        "pill sanc-epic"
    } else if sanc >= 12 {
        "pill sanc-gold"
    } else if sanc >= 9 {
        "pill sanc-info"
    } else {
        "pill tag-off"
    }
}

fn category_label(cat: i16) -> &'static str {
    CATEGORIES
        .iter()
        .find(|(c, _)| *c == cat)
        .map_or("Diversos", |(_, l)| *l)
}

fn parse_opt_i16(raw: &str) -> Option<i16> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<i16>().ok()
}

fn parse_opt_i32(raw: &str) -> Option<i32> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<i32>().ok()
}

type St = Arc<AppState>;

#[derive(Debug, Default, Deserialize)]
pub struct MarketQuery {
    #[serde(default)]
    pub tab: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub cat: String,
    #[serde(default)]
    pub sanc: String,
    #[serde(default)]
    pub stat: String,
    #[serde(default)]
    pub stat_min: String,
    #[serde(default)]
    pub sort: String,
    #[serde(default)]
    pub page: i64,
}

fn build_market_qs(q: &MarketQuery, override_tab: Option<&str>, override_page: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    let tab = override_tab.unwrap_or(&q.tab);
    if tab == "ordens" {
        parts.push("tab=ordens".to_string());
    }
    if !q.q.trim().is_empty() {
        parts.push(format!("q={}", crate::oauth::percent_encode(q.q.trim())));
    }
    if !q.cat.trim().is_empty() {
        parts.push(format!("cat={}", crate::oauth::percent_encode(q.cat.trim())));
    }
    if !q.sanc.trim().is_empty() {
        parts.push(format!("sanc={}", crate::oauth::percent_encode(q.sanc.trim())));
    }
    if !q.stat.trim().is_empty() {
        parts.push(format!("stat={}", crate::oauth::percent_encode(q.stat.trim())));
    }
    if !q.stat_min.trim().is_empty() {
        parts.push(format!(
            "stat_min={}",
            crate::oauth::percent_encode(q.stat_min.trim())
        ));
    }
    if !q.sort.trim().is_empty() {
        parts.push(format!("sort={}", crate::oauth::percent_encode(q.sort.trim())));
    }
    if override_page > 0 {
        parts.push(format!("page={override_page}"));
    }
    if parts.is_empty() {
        "/mercado".to_string()
    } else {
        format!("/mercado?{}", parts.join("&"))
    }
}

/// `GET /mercado` — Vitrine pública somente leitura do Mercado Global Offline.
pub async fn market_page(State(st): State<St>, headers: HeaderMap, Query(q): Query<MarketQuery>) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    let overview = market::market_global_overview(&st.pool).await.unwrap_or_default();
    let cat_filter = parse_opt_i16(&q.cat).filter(|c| (0..=6).contains(c));
    let min_sanc = parse_opt_i16(&q.sanc).filter(|s| (0..=15).contains(s));
    let stat_kind = parse_opt_i16(&q.stat)
        .filter(|s| (1..=6).contains(s))
        .map_or(StatFilterKind::None, |s| StatFilterKind::from_u8(s as u8));
    let stat_min = parse_opt_i32(&q.stat_min).unwrap_or(0).max(0);
    let sort = match q.sort.as_str() {
        "price_desc" => MarketSort::PriceDesc,
        "sanc_desc" => MarketSort::SancDesc,
        "newest" => MarketSort::Newest,
        _ => MarketSort::PriceAsc,
    };
    let page = q.page.max(0);
    let is_orders_tab = q.tab == "ordens";

    let item_indices = if q.q.trim().is_empty() {
        None
    } else {
        Some(st.portal.item_catalog.search_ids(&q.q))
    };

    let now = Utc::now();
    let catalog = &st.portal.item_catalog;

    let body = if is_orders_tab {
        let orders_page = match market::browse_buy_orders(
            &st.pool,
            item_indices.as_deref(),
            cat_filter,
            page,
            PAGE_SIZE,
        )
        .await
        {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("erro ao consultar ordens de compra: {e}");
                return portal_error(
                    &st,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    player.as_ref(),
                    "Erro ao carregar mercado",
                    "Não foi possível consultar as ordens de compra agora.",
                );
            }
        };
        let total_pages = (orders_page.total + PAGE_SIZE - 1).max(1) / PAGE_SIZE;

        html! {
            @if orders_page.rows.is_empty() {
                div.card {
                    p { "Nenhuma ordem de compra ativa encontrada com os filtros selecionados." }
                }
            } @else {
                div.table-wrap {
                    table.rank-table {
                        thead {
                            tr {
                                th { "Item" }
                                th { "Categoria" }
                                th { "Progresso" }
                                th { "Oferta Unit." }
                                th { "Comprador" }
                                th { "Restante" }
                            }
                        }
                        tbody {
                            @for o in &orders_page.rows {
                                tr {
                                    td {
                                        a.market-item-link href={ "/mercado/item/" (o.item_index) } {
                                            (catalog.name(o.item_index))
                                        }
                                    }
                                    td { span.pill.tag-off { (category_label(o.category)) } }
                                    td { (o.quantity_filled) " / " (o.quantity) }
                                    td.gold-cell {
                                        strong { (format_gold_short(o.unit_price)) }
                                        span.gold-sub { " (" (format_gold_dots(o.unit_price)) ")" }
                                    }
                                    td { (o.buyer_name) }
                                    td { (fmt_time_left(o.expires_at, now)) }
                                }
                            }
                        }
                    }
                }
                (pagination_bar(&q, page, total_pages, orders_page.total, "ordens ativas"))
            }
        }
    } else {
        let filter = BrowseFilter {
            item_indices,
            category: cat_filter,
            grade: None,
            min_sanc,
            max_price: None,
            stat_kind,
            stat_min,
            sort,
            page,
            page_size: PAGE_SIZE,
        };
        let listings_page = match market::browse_listings(&st.pool, &filter).await {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("erro ao consultar anúncios do mercado: {e}");
                return portal_error(
                    &st,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    player.as_ref(),
                    "Erro ao carregar mercado",
                    "Não foi possível consultar os anúncios do mercado agora.",
                );
            }
        };
        let total_pages = (listings_page.total + PAGE_SIZE - 1).max(1) / PAGE_SIZE;

        html! {
            @if listings_page.rows.is_empty() {
                div.card {
                    p { "Nenhum anúncio ativo encontrado com os filtros selecionados." }
                }
            } @else {
                div.table-wrap {
                    table.rank-table {
                        thead {
                            tr {
                                th { "Item" }
                                th { "Atributos" }
                                th { "Preço Unit." }
                                th { "Vendedor" }
                                th { "Restante" }
                            }
                        }
                        tbody {
                            @for row in &listings_page.rows {
                                tr {
                                    td {
                                        a.market-item-link href={ "/mercado/item/" (row.item_index) } {
                                            (catalog.name(row.item_index))
                                        }
                                        @if row.sanc > 0 {
                                            " "
                                            span class=(sanc_badge_class(row.sanc)) { "+" (row.sanc) }
                                        }
                                        @if row.is_stackable || row.quantity_left > 1 {
                                            " "
                                            span.pill.tag-off { "x" (row.quantity_left) }
                                        }
                                    }
                                    td.muted-cell { (fmt_effects(row.effects)) }
                                    td.gold-cell {
                                        strong { (format_gold_short(row.unit_price)) }
                                        span.gold-sub { " (" (format_gold_dots(row.unit_price)) ")" }
                                    }
                                    td { (row.seller_name) }
                                    td { (fmt_time_left(row.expires_at, now)) }
                                }
                            }
                        }
                    }
                }
                (pagination_bar(&q, page, total_pages, listings_page.total, "anúncios ativos"))
            }
        }
    };

    portal_layout(
        "Mercado Global",
        "mercado",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            section.block {
                div.section-head {
                    div {
                        h1.mt-0 { "Mercado Global Offline" }
                        p { "Vitrine ao vivo de anúncios, ordens de compra e preços do servidor. Imposto revertido para a guilda dona da cidade." }
                    }
                    a.btn.btn-primary.btn-sm href="/jogar" { "Negociar no Jogo (F6)" }
                }

                div.kpi-grid {
                    div.card.kpi-card {
                        span.kpi-label { "Anúncios Ativos" }
                        strong.kpi-val { (overview.active_listings) }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Ordens de Compra" }
                        strong.kpi-val { (overview.active_buy_orders) }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Negócios (24h)" }
                        strong.kpi-val { (overview.sales_24h) }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Volume Gold (24h)" }
                        strong.kpi-val.gold-text { (format_gold_short(overview.volume_gold_24h)) }
                    }
                }

                div.filters {
                    div.filter-group {
                        a class=(if !is_orders_tab { "chip active" } else { "chip" }) href=(build_market_qs(&q, Some("vendas"), 0)) {
                            "Anúncios de Venda"
                        }
                        a class=(if is_orders_tab { "chip active" } else { "chip" }) href=(build_market_qs(&q, Some("ordens"), 0)) {
                            "Ordens de Compra"
                        }
                    }
                }

                form.market-filter-form method="get" action="/mercado" {
                    @if is_orders_tab {
                        input type="hidden" name="tab" value="ordens";
                    }
                    input.m-input type="search" name="q" value=(q.q) placeholder="Buscar item (nome ou #ID)...";
                    select.m-select name="cat" {
                        option value="" { "Todas categorias" }
                        @for (cid, label) in CATEGORIES {
                            option value=(cid) selected[cat_filter == Some(cid)] { (label) }
                        }
                    }
                    @if !is_orders_tab {
                        select.m-select name="sanc" {
                            option value="" { "Refinação (qualquer)" }
                            @for s in 0..=15i16 {
                                option value=(s) selected[min_sanc == Some(s)] { "+" (s) " ou mais" }
                            }
                        }
                        select.m-select name="stat" {
                            option value="" { "Adicional (qualquer)" }
                            @for (sk, label) in STATS {
                                option value=(sk) selected[stat_kind == StatFilterKind::from_u8(sk)] { (label) }
                            }
                        }
                        input.m-input.m-input-sm type="number" name="stat_min" min="0" value=(q.stat_min) placeholder="Mín.";
                        select.m-select name="sort" {
                            option value="price_asc" selected[sort == MarketSort::PriceAsc] { "Menor preço" }
                            option value="price_desc" selected[sort == MarketSort::PriceDesc] { "Maior preço" }
                            option value="sanc_desc" selected[sort == MarketSort::SancDesc] { "Maior refinação" }
                            option value="newest" selected[sort == MarketSort::Newest] { "Mais recentes" }
                        }
                    }
                    button.btn.btn-primary.btn-sm type="submit" { "Filtrar" }
                    a.btn.btn-ghost.btn-sm href=(if is_orders_tab { "/mercado?tab=ordens" } else { "/mercado" }) { "Limpar" }
                }

                (body)
            }
        },
    )
    .into_response()
}

fn pagination_bar(q: &MarketQuery, page: i64, total_pages: i64, total: i64, noun: &str) -> Markup {
    html! {
        div.pager {
            @if page > 0 {
                a.btn.btn-sm href=(build_market_qs(q, None, page - 1)) { "← Anterior" }
            }
            span.pager-info { "Página " (page + 1) " de " (total_pages) " · " (total) " " (noun) }
            @if page + 1 < total_pages {
                a.btn.btn-sm href=(build_market_qs(q, None, page + 1)) { "Próxima →" }
            }
        }
    }
}

/// Gera um gráfico SVG leve (zero JS, zero inline CSS) da tendência de preços das vendas recentes.
fn price_sparkline_svg(sales: &[SaleHistoryRow]) -> Markup {
    if sales.len() < 2 {
        return html! {
            p.hint { "Ainda não há vendas suficientes para desenhar o gráfico de tendência de preço." }
        };
    }
    // `sales` vem em ordem decrescente; invertendo mostramos da venda mais antiga para a mais recente.
    let ordered: Vec<&SaleHistoryRow> = sales.iter().rev().collect();
    let min_p = ordered.iter().map(|s| s.unit_price).min().unwrap_or(0);
    let max_p = ordered.iter().map(|s| s.unit_price).max().unwrap_or(1);
    let span = (max_p - min_p).max(1) as f64;
    let w = 640.0_f64;
    let h = 120.0_f64;
    let pad = 12.0_f64;
    let step_x = (w - 2.0 * pad) / (ordered.len() - 1) as f64;

    let mut pts = String::new();
    for (i, s) in ordered.iter().enumerate() {
        let x = pad + i as f64 * step_x;
        let norm = (s.unit_price - min_p) as f64 / span;
        let y = (h - pad) - norm * (h - 2.0 * pad);
        if !pts.is_empty() {
            pts.push(' ');
        }
        pts.push_str(&format!("{x:.1},{y:.1}"));
    }

    let svg = format!(
        r##"<svg class="sparkline-svg" viewBox="0 0 640 120" preserveAspectRatio="none" role="img" aria-label="Tendência de preço das últimas vendas"><polyline fill="none" stroke="#e0b254" stroke-width="2.5" stroke-linejoin="round" stroke-linecap="round" points="{pts}"/></svg>"##
    );
    html! {
        div.sparkline-box {
            (PreEscaped(svg))
            div.sparkline-meta {
                span { "Mínimo no período: " strong { (format_gold_short(min_p)) } }
                span { "Máximo no período: " strong { (format_gold_short(max_p)) } }
            }
        }
    }
}

/// `GET /mercado/item/{id}` — Inteligência de preço, gráfico de vendas e livro de ofertas de um item.
pub async fn market_item_page(State(st): State<St>, headers: HeaderMap, AxumPath(id): AxumPath<i16>) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    if id <= 0 {
        return portal_error(
            &st,
            StatusCode::NOT_FOUND,
            player.as_ref(),
            "Item não encontrado",
            "Identificador de item inválido.",
        );
    }

    let stats = match market::item_price_stats(&st.pool, id, None).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("erro ao consultar item_price_stats({id}): {e}");
            return portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                player.as_ref(),
                "Erro interno",
                "Não foi possível consultar estatísticas deste item.",
            );
        }
    };
    let active_listings = market::browse_listings(
        &st.pool,
        &BrowseFilter {
            item_indices: Some(vec![id]),
            sort: MarketSort::PriceAsc,
            page: 0,
            page_size: 20,
            ..Default::default()
        },
    )
    .await
    .map(|p| p.rows)
    .unwrap_or_default();
    let active_orders = market::browse_buy_orders(&st.pool, Some(&[id]), None, 0, 20)
        .await
        .map(|p| p.rows)
        .unwrap_or_default();

    let item_name = st.portal.item_catalog.name(id);
    let now = Utc::now();

    portal_layout(
        &format!("{item_name} · Mercado"),
        "mercado",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            section.block {
                p.mb-16 { a href="/mercado" { "← Voltar ao Mercado Global" } }
                div.section-head {
                    div {
                        h1.mt-0 { (item_name) " " span.pill.tag-off { "#" (id) } }
                        p { "Histórico de negociações, livro de anúncios e ordens de compra ao vivo." }
                    }
                    a.btn.btn-primary.btn-sm href="/jogar" { "Negociar no Jogo" }
                }

                div.kpi-grid {
                    div.card.kpi-card {
                        span.kpi-label { "Menor Anúncio Ativo" }
                        strong.kpi-val.gold-text {
                            @if let Some(p) = stats.lowest_active_price { (format_gold_short(p)) } @else { "—" }
                        }
                        span.hint { (stats.active_listing_count) " ativo(s)" }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Melhor Ordem de Compra" }
                        strong.kpi-val {
                            @if let Some(p) = stats.highest_buy_order_price { (format_gold_short(p)) } @else { "—" }
                        }
                        span.hint {
                            @if stats.highest_buy_order_remaining > 0 {
                                "restam " (stats.highest_buy_order_remaining) " un."
                            } @else {
                                "nenhuma ordem ativa"
                            }
                        }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Média 7 dias" }
                        strong.kpi-val {
                            @if let Some(p) = stats.avg_price_7d { (format_gold_short(p)) } @else { "—" }
                        }
                        span.hint { "volume: " (stats.volume_7d) " un." }
                    }
                    div.card.kpi-card {
                        span.kpi-label { "Média 30 dias" }
                        strong.kpi-val {
                            @if let Some(p) = stats.avg_price_30d { (format_gold_short(p)) } @else { "—" }
                        }
                    }
                }

                div.card.mb-16 {
                    h2.mt-0 { "Tendência de Preço (Últimas 20 Vendas)" }
                    (price_sparkline_svg(&stats.recent_sales))
                }

                div.grid-2 {
                    div.card {
                        h3 { "Anúncios Ativos (" (active_listings.len()) ")" }
                        @if active_listings.is_empty() {
                            p.hint { "Nenhum anúncio ativo no momento." }
                        } @else {
                            div.table-wrap {
                                table.rank-table {
                                    thead {
                                        tr {
                                            th { "Ref / Qtd" }
                                            th { "Atributos" }
                                            th { "Preço Unit." }
                                            th { "Vendedor" }
                                        }
                                    }
                                    tbody {
                                        @for r in &active_listings {
                                            tr {
                                                td {
                                                    @if r.sanc > 0 {
                                                        span class=(sanc_badge_class(r.sanc)) { "+" (r.sanc) }
                                                    } @else {
                                                        "x" (r.quantity_left)
                                                    }
                                                }
                                                td.muted-cell { (fmt_effects(r.effects)) }
                                                td.gold-cell { strong { (format_gold_short(r.unit_price)) } }
                                                td { (r.seller_name) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div.card {
                        h3 { "Ordens de Compra (" (active_orders.len()) ")" }
                        @if active_orders.is_empty() {
                            p.hint { "Nenhuma ordem de compra ativa." }
                        } @else {
                            div.table-wrap {
                                table.rank-table {
                                    thead {
                                        tr {
                                            th { "Progresso" }
                                            th { "Oferta Unit." }
                                            th { "Comprador" }
                                            th { "Restante" }
                                        }
                                    }
                                    tbody {
                                        @for o in &active_orders {
                                            tr {
                                                td { (o.quantity_filled) " / " (o.quantity) }
                                                td.gold-cell { strong { (format_gold_short(o.unit_price)) } }
                                                td { (o.buyer_name) }
                                                td { (fmt_time_left(o.expires_at, now)) }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                div.card.mt-18 {
                    h3 { "Últimas Negociações Concluídas" }
                    @if stats.recent_sales.is_empty() {
                        p.hint { "Ainda não há histórico de vendas para este item." }
                    } @else {
                        div.table-wrap {
                            table.rank-table {
                                thead {
                                    tr {
                                        th { "Tipo" }
                                        th { "Ref" }
                                        th { "Qtd" }
                                        th { "Unitário" }
                                        th { "Total" }
                                        th { "Data (UTC)" }
                                    }
                                }
                                tbody {
                                    @for s in &stats.recent_sales {
                                        tr {
                                            td {
                                                @if s.kind == "buy_order" {
                                                    span.pill.cls-tk { "Ordem" }
                                                } @else {
                                                    span.pill.evo-tag { "Anúncio" }
                                                }
                                            }
                                            td {
                                                @if s.sanc > 0 { "+" (s.sanc) } @else { "—" }
                                            }
                                            td { (s.quantity) }
                                            td.gold-cell { (format_gold_dots(s.unit_price)) }
                                            td.gold-cell { strong { (format_gold_short(s.total_price)) } }
                                            td.muted-cell { (s.sold_at.format("%d/%m %H:%M")) }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    )
    .into_response()
}
