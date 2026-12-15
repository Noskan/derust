//! Testes transacionais do Mercado Global Offline (`w2db::market`):
//! - Extração de stats e decodificação de refinação `+0..+15` (incluindo tinturas `230..=253`)
//! - Cofre > 2G (`BIGINT`)
//! - Anúncios, compra atômica sem corrida (dupla compra concorrente), compra parcial em empilháveis
//! - Cancelamento -> entrega atômica de uso único + `unclaim_delivery`
//! - Ordens de compra com custódia (criação, atendimento parcial/total, cancelamento)
//! - Expiração automática de anúncios e ordens
//! - Filtros combinados (item, categoria, grau, refinação, stat, preço, ordenação, paginação)
//! - Estatísticas de preço, resumo em lote e visão global

use sqlx::PgPool;
use w2db::market::{
    self, BrowseFilter, BuyListingOutcome, CancelBuyOrderOutcome, CancelListingOutcome, CreateBuyOrderInput,
    CreateBuyOrderOutcome, CreateListingInput, CreateListingOutcome, FillBuyOrderOutcome, MarketSort, StatFilterKind,
};
use w2db::store;

async fn mk_account(pool: &PgPool, name: &[u8]) -> i64 {
    let mut tx = pool.begin().await.unwrap();
    let id = store::create_account(&mut tx, name, "hash", None, None)
        .await
        .unwrap()
        .expect("conta criada");
    tx.commit().await.unwrap();
    id
}

#[test]
fn pure_helpers_sanc_stats_fees_and_stack() {
    assert_eq!(market::decode_sanc(0), 0);
    assert_eq!(market::decode_sanc(9), 9);
    assert_eq!(market::decode_sanc(230), 10);
    assert_eq!(market::decode_sanc(233), 10);
    assert_eq!(market::decode_sanc(234), 11);
    assert_eq!(market::decode_sanc(242), 13);
    assert_eq!(market::decode_sanc(250), 15);
    assert_eq!(market::decode_sanc(253), 15);

    let st = market::extract_item_stats([(43, 238), (2, 72), (71, 14)]);
    assert_eq!(st.sanc, 12);
    assert_eq!(st.damage, 72);
    assert_eq!(st.crit, 14);
    assert_eq!(st.quantity, 1);
    assert!(!st.has_amount_effect);

    let st_stack = market::extract_item_stats([(61, 45), (0, 0), (0, 0)]);
    assert_eq!(st_stack.quantity, 45);
    assert!(st_stack.has_amount_effect);

    assert_eq!(market::listing_fee(500_000), 0);
    assert_eq!(market::listing_fee(50_000_000), 0);
    assert_eq!(market::listing_fee(5_000_000_000), 0);

    assert_eq!(market::sales_tax(100_000_000, 5), 5_000_000);
    assert_eq!(market::sales_tax(5_000_000_000, 7), 350_000_000);
    assert_eq!(market::sales_tax(1_000_000, 0), 0);

    assert_eq!(
        market::with_stack_quantity([61, 50, 0, 0, 0, 0], 10, true),
        [61, 10, 0, 0, 0, 0]
    );
    assert_eq!(
        market::with_stack_quantity([61, 50, 0, 0, 0, 0], 1, true),
        [0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        market::with_stack_quantity([0, 0, 0, 0, 0, 0], 25, true),
        [61, 25, 0, 0, 0, 0]
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn wallet_over_2g_and_listing_atomic_buy_race(pool: PgPool) {
    let seller = mk_account(&pool, b"vendedor1").await;
    let buyer1 = mk_account(&pool, b"comprador1").await;
    let buyer2 = mk_account(&pool, b"comprador2").await;

    // Depósito > 2G (`BIGINT`) nos dois compradores.
    let bal1 = market::wallet_deposit(&pool, buyer1, 5_000_000_000).await.unwrap();
    assert_eq!(bal1, 5_000_000_000);
    assert!(market::wallet_withdraw(&pool, buyer1, 6_000_000_000).await.unwrap().is_none());
    assert_eq!(
        market::wallet_withdraw(&pool, buyer1, 1_000_000_000).await.unwrap(),
        Some(4_000_000_000)
    );
    market::wallet_deposit(&pool, buyer2, 4_000_000_000).await.unwrap();

    // Vendedor lista uma arma +12 com 72 dano por 3.5 Bi (> 2G).
    let CreateListingOutcome::Created { listing_id } = market::create_listing(
        &pool,
        CreateListingInput {
            seller_account_id: seller,
            seller_name: "Vendedor".into(),
            item_serial: Some(900_001),
            item_index: 2491,
            effects: [43, 238, 2, 72, 42, 10],
            category: 1,
            grade: 4,
            is_stackable: false,
            quantity: 1,
            unit_price: 3_500_000_000,
            duration_hours: 48,
        },
    )
    .await
    .unwrap() else {
        panic!("esperava Created");
    };

    // Vendedor não pode comprar próprio anúncio.
    assert_eq!(
        market::buy_listing(&pool, seller, listing_id, 1, 3_500_000_000, 5)
            .await
            .unwrap(),
        BuyListingOutcome::CannotBuyOwn
    );

    // Dois compradores tentam comprar simultaneamente o mesmo anúncio: apenas 1 vence.
    let (r1, r2) = tokio::join!(
        market::buy_listing(&pool, buyer1, listing_id, 1, 0, 5),
        market::buy_listing(&pool, buyer2, listing_id, 1, 0, 5),
    );
    let (r1, r2) = (r1.unwrap(), r2.unwrap());

    let (winner_id, loser_id, delivery_id) = match (&r1, &r2) {
        (BuyListingOutcome::Bought { delivery_id, tax_paid, seller_net, .. }, BuyListingOutcome::NotFoundOrSold) => {
            assert_eq!(*tax_paid, 175_000_000);
            assert_eq!(*seller_net, 3_325_000_000);
            (buyer1, buyer2, *delivery_id)
        }
        (BuyListingOutcome::NotFoundOrSold, BuyListingOutcome::Bought { delivery_id, tax_paid, seller_net, .. }) => {
            assert_eq!(*tax_paid, 175_000_000);
            assert_eq!(*seller_net, 3_325_000_000);
            (buyer2, buyer1, *delivery_id)
        }
        other => panic!("corrida inesperada: {other:?}"),
    };

    assert_eq!(market::wallet_balance(&pool, winner_id).await.unwrap(), 500_000_000);
    assert_eq!(market::wallet_balance(&pool, loser_id).await.unwrap(), 4_000_000_000);
    assert_eq!(market::wallet_balance(&pool, seller).await.unwrap(), 3_325_000_000);

    // Resgate de entrega é de uso único.
    let claimed = market::claim_delivery(&pool, winner_id, delivery_id)
        .await
        .unwrap()
        .expect("entrega disponível");
    assert_eq!(claimed.item_index, 2491);
    assert_eq!(claimed.item_serial, Some(900_001));
    assert!(market::claim_delivery(&pool, winner_id, delivery_id).await.unwrap().is_none());

    // `unclaim_delivery` permite devolver para a caixa caso o inventário esteja cheio na hora do pacote.
    market::unclaim_delivery(&pool, winner_id, delivery_id).await.unwrap();
    assert!(market::claim_delivery(&pool, winner_id, delivery_id).await.unwrap().is_some());

    // `item_events` auditou listagem, compra e os dois resgates (antes e após `unclaim_delivery`).
    let ev_cnt: i64 = sqlx::query_scalar!("SELECT count(*) FROM item_events WHERE serial = 900001")
        .fetch_one(&pool)
        .await
        .unwrap()
        .unwrap_or(0);
    assert_eq!(ev_cnt, 4);
}

#[sqlx::test(migrations = "./migrations")]
async fn stackable_partial_buy_cancel_buy_orders_and_expiration(pool: PgPool) {
    let alice = mk_account(&pool, b"alice01").await;
    let bob = mk_account(&pool, b"bob01").await;

    // Alice anuncia 50 Poeiras de Lac (413) a 2.000.000 cada.
    let CreateListingOutcome::Created { listing_id } = market::create_listing(
        &pool,
        CreateListingInput {
            seller_account_id: alice,
            seller_name: "Alice".into(),
            item_serial: None,
            item_index: 413,
            effects: [61, 50, 0, 0, 0, 0],
            category: 4,
            grade: 0,
            is_stackable: true,
            quantity: 50,
            unit_price: 2_000_000,
            duration_hours: 24,
        },
    )
    .await
    .unwrap() else {
        panic!("esperava Created");
    };

    // Bob tenta comprar 20 com saldo insuficiente (`extra_deposit` é revertido pela transação!).
    let res = market::buy_listing(&pool, bob, listing_id, 20, 10_000_000, 5).await.unwrap();
    assert_eq!(
        res,
        BuyListingOutcome::InsufficientFunds {
            required: 40_000_000,
            available: 10_000_000
        }
    );
    assert_eq!(market::wallet_balance(&pool, bob).await.unwrap(), 0);

    // Bob compra 20 trazendo 40kk direto do inventário (`extra_deposit`).
    let BuyListingOutcome::Bought {
        quantity,
        total_price,
        tax_paid,
        delivery_id,
        ..
    } = market::buy_listing(&pool, bob, listing_id, 20, 40_000_000, 5).await.unwrap()
    else {
        panic!("esperava Bought");
    };
    assert_eq!(quantity, 20);
    assert_eq!(total_price, 40_000_000);
    assert_eq!(tax_paid, 2_000_000);
    let del = market::claim_delivery(&pool, bob, delivery_id).await.unwrap().unwrap();
    assert_eq!(del.quantity, 20);
    assert_eq!(del.effects, [61, 20, 0, 0, 0, 0]);

    // Alice cancela as 30 unidades restantes -> entrega com EF_AMOUNT = 30.
    let CancelListingOutcome::Cancelled { delivery_id: cancel_del } =
        market::cancel_listing(&pool, alice, listing_id).await.unwrap()
    else {
        panic!("esperava Cancelled");
    };
    let ret = market::claim_delivery(&pool, alice, cancel_del).await.unwrap().unwrap();
    assert_eq!(ret.quantity, 30);
    assert_eq!(ret.effects, [61, 30, 0, 0, 0, 0]);

    // Bob cria Ordem de Compra de 100 Poeiras de Lac (413) a 1.800.000 cada (180kk em custódia).
    market::wallet_deposit(&pool, bob, 200_000_000).await.unwrap();
    let CreateBuyOrderOutcome::Created {
        order_id,
        escrow_total,
        wallet_balance,
    } = market::create_buy_order(
        &pool,
        CreateBuyOrderInput {
            buyer_account_id: bob,
            buyer_name: "Bob".into(),
            item_index: 413,
            category: 4,
            quantity: 100,
            unit_price: 1_800_000,
            duration_hours: 168,
            extra_deposit: 0,
        },
    )
    .await
    .unwrap()
    else {
        panic!("esperava Created");
    };
    assert_eq!(escrow_total, 180_000_000);
    assert_eq!(wallet_balance, 20_000_000);

    // Alice atende parcialmente 40 unidades da Ordem de Compra.
    let FillBuyOrderOutcome::Filled {
        total_price,
        tax_paid,
        seller_net,
        delivery_id: bo_del,
        ..
    } = market::fill_buy_order(&pool, alice, order_id, None, 413, [61, 40, 0, 0, 0, 0], 40, 5)
        .await
        .unwrap()
    else {
        panic!("esperava Filled");
    };
    assert_eq!(total_price, 72_000_000);
    assert_eq!(tax_paid, 3_600_000);
    assert_eq!(seller_net, 68_400_000);
    assert_eq!(
        market::claim_delivery(&pool, bob, bo_del).await.unwrap().unwrap().quantity,
        40
    );

    // Bob cancela o restante da ordem (60 * 1.8kk = 108kk estornado pro Cofre).
    let CancelBuyOrderOutcome::Cancelled { refunded, wallet_balance } =
        market::cancel_buy_order(&pool, bob, order_id).await.unwrap()
    else {
        panic!("esperava Cancelled");
    };
    assert_eq!(refunded, 108_000_000);
    assert_eq!(wallet_balance, 128_000_000);

    // Testa expiração automática de anúncio e ordem de compra vencidos.
    let CreateListingOutcome::Created { listing_id: exp_l } = market::create_listing(
        &pool,
        CreateListingInput {
            seller_account_id: alice,
            seller_name: "Alice".into(),
            item_serial: None,
            item_index: 412,
            effects: [61, 5, 0, 0, 0, 0],
            category: 4,
            grade: 0,
            is_stackable: true,
            quantity: 5,
            unit_price: 500_000,
            duration_hours: 24,
        },
    )
    .await
    .unwrap() else {
        panic!("esperava Created");
    };
    let CreateBuyOrderOutcome::Created { order_id: exp_b, .. } = market::create_buy_order(
        &pool,
        CreateBuyOrderInput {
            buyer_account_id: bob,
            buyer_name: "Bob".into(),
            item_index: 412,
            category: 4,
            quantity: 10,
            unit_price: 400_000,
            duration_hours: 24,
            extra_deposit: 0,
        },
    )
    .await
    .unwrap() else {
        panic!("esperava Created");
    };

    sqlx::query!("UPDATE market_listings SET expires_at = now() - interval '1 minute' WHERE id = $1", exp_l)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query!("UPDATE market_buy_orders SET expires_at = now() - interval '1 minute' WHERE id = $1", exp_b)
        .execute(&pool)
        .await
        .unwrap();

    let rep = market::expire_stale(&pool).await.unwrap();
    assert_eq!(rep.expired_listings, 1);
    assert_eq!(rep.expired_buy_orders, 1);
    assert_eq!(market::wallet_balance(&pool, bob).await.unwrap(), 128_000_000);

    let alice_dash = market::account_dashboard(&pool, alice).await.unwrap();
    assert_eq!(alice_dash.deliveries.len(), 1);
    assert_eq!(alice_dash.deliveries[0].source_kind, "expired");
    assert_eq!(alice_dash.deliveries[0].quantity, 5);
}

#[sqlx::test(migrations = "./migrations")]
async fn browse_filters_stats_limits_and_summaries(pool: PgPool) {
    let seller = mk_account(&pool, b"mercador1").await;
    let buyer = mk_account(&pool, b"cliente1").await;

    // 3 equipamentos com atributos diferentes.
    for (idx, ef, grade, price) in [
        (2491i16, [43i16, 9, 2, 60, 0, 0], 3i16, 150_000_000i64),
        (2491, [43, 238, 2, 81, 42, 12], 4, 900_000_000),
        (2492, [43, 234, 60, 28, 0, 0], 4, 650_000_000),
    ] {
        let out = market::create_listing(
            &pool,
            CreateListingInput {
                seller_account_id: seller,
                seller_name: "Mercador".into(),
                item_serial: None,
                item_index: idx,
                effects: ef,
                category: 1,
                grade,
                is_stackable: false,
                quantity: 1,
                unit_price: price,
                duration_hours: 48,
            },
        )
        .await
        .unwrap();
        assert!(matches!(out, CreateListingOutcome::Created { .. }));
    }

    // Filtro por refinação >= +11 e dano >= 70.
    let page = market::browse_listings(
        &pool,
        &BrowseFilter {
            min_sanc: Some(11),
            stat_kind: StatFilterKind::Damage,
            stat_min: 70,
            sort: MarketSort::PriceAsc,
            page: 0,
            page_size: 20,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].sanc, 12);
    assert_eq!(page.rows[0].unit_price, 900_000_000);

    // Filtro por mágico >= 25.
    let mag = market::browse_listings(
        &pool,
        &BrowseFilter {
            stat_kind: StatFilterKind::Magic,
            stat_min: 25,
            sort: MarketSort::SancDesc,
            page: 0,
            page_size: 20,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(mag.total, 1);
    assert_eq!(mag.rows[0].item_index, 2492);

    // Compra um item para popular estatísticas de preço e resumo global.
    let all = market::browse_listings(
        &pool,
        &BrowseFilter {
            item_indices: Some(vec![2491]),
            sort: MarketSort::PriceAsc,
            page: 0,
            page_size: 20,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(all.total, 2);
    let cheapest_id = all.rows[0].id;
    assert!(matches!(
        market::buy_listing(&pool, buyer, cheapest_id, 1, 150_000_000, 5)
            .await
            .unwrap(),
        BuyListingOutcome::Bought { .. }
    ));

    let stats = market::item_price_stats(&pool, 2491, None).await.unwrap();
    assert_eq!(stats.active_listing_count, 1);
    assert_eq!(stats.lowest_active_price, Some(900_000_000));
    assert_eq!(stats.avg_price_7d, Some(150_000_000));
    assert_eq!(stats.volume_7d, 1);
    assert_eq!(stats.recent_sales.len(), 1);

    let ov = market::market_global_overview(&pool).await.unwrap();
    assert_eq!(ov.active_listings, 2);
    assert_eq!(ov.sales_24h, 1);
    assert_eq!(ov.volume_gold_24h, 150_000_000);

    let summaries = market::account_market_summary_batch(&pool, &[seller, buyer])
        .await
        .unwrap();
    assert_eq!(summaries[&seller].active_listings, 2);
    assert_eq!(summaries[&seller].wallet_balance, 142_500_000);
    assert_eq!(summaries[&buyer].pending_deliveries, 1);
}
