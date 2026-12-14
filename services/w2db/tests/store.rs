//! Testes de integração da camada `w2db::store` direto sobre PostgreSQL:
//! autenticação, diff incremental de itens/personagens, trocas concorrentes sem deadlock,
//! estado de mundo (guildas, sapphire, ranking), manutenção (`prune`) e `recover-pending`.

use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, Score};
use sqlx::PgPool;
use w2db::model::{
    Account, Character, MobData, MobExtraData, PENDING_SCHEMA_VERSION, PendingAccountFile, ReportBugInput,
    SaveAccountReply, Status, StoredItem,
};
use w2db::store::{self, AuthOutcome, RecoverOutcome, SaveMode, SaveOutcome};
use w2db::{admin, auth};

fn item(index: i16, ef: u8, ev: u8) -> Item {
    Item::new(
        index,
        [
            ItemEffect { effect: ef, value: ev },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

fn stored(serial: u64, slot: u32, it: Item) -> StoredItem {
    StoredItem { serial, slot, item: it }
}

fn character(slot: u32, name: &str) -> Character {
    Character {
        slot,
        name: name.as_bytes().to_vec(),
        mob: MobData {
            class: 1,
            coin: 500,
            exp: 1234,
            home_town_x: 2100,
            home_town_y: 2100,
            base_score: Score {
                level: 7,
                special: [1, 2, 3, 4],
                ..Default::default()
            },
            ..Default::default()
        },
        equip: vec![stored(0, 0, item(1100, 0, 0))],
        carry: vec![stored(0, 3, item(400, 61, 5))],
        affects: vec![Affect {
            kind: 8,
            level: 1,
            value: 3,
            time: 99,
        }],
        short_skill: vec![0xFF; 16],
        extra: MobExtraData {
            class_master: 2,
            fame: 10,
            ..Default::default()
        },
    }
}

async fn save_ok(pool: &PgPool, acc: &Account, destroyed: &[u64]) -> SaveAccountReply {
    match store::save_account_with_retry(pool, &acc.name, acc, destroyed, "teste", false, SaveMode::Game)
        .await
        .unwrap()
        .unwrap()
    {
        SaveOutcome::Saved(r) => r,
        other => panic!("esperava Saved, veio {other:?}"),
    }
}

async fn events(pool: &PgPool, serial: u64) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM item_events WHERE serial = $1 ORDER BY id")
        .bind(serial as i64)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn accounts_login_and_numeric(pool: PgPool) {
    assert_eq!(
        store::create_account_direct(&pool, b"Alice", b"segredo", false, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    assert_eq!(
        store::create_account_direct(&pool, b"ALICE", b"x", false, None, false)
            .await
            .unwrap(),
        Status::AccountExists
    );

    let (st, acc_opt, _) = store::login_account(&pool, b"alice", b"segredo").await.unwrap();
    assert_eq!(st, Status::Ok);
    let acc = acc_opt.unwrap();
    assert_eq!(acc.version, 2);
    assert_eq!(acc.empty_slots[0].short_skill, vec![0xFF; 8]);
    assert!(!acc.numeric_set);

    assert_eq!(
        store::login_account(&pool, b"nobody", b"x").await.unwrap().0,
        Status::NoAccount
    );
    for _ in 0..auth::MAX_FAILURES {
        assert_eq!(
            store::login_account(&pool, b"alice", b"errada").await.unwrap().0,
            Status::WrongPassword
        );
    }
    let (st, _, lock) = store::login_account(&pool, b"alice", b"segredo").await.unwrap();
    assert_eq!(st, Status::Locked);
    assert!(lock > 800);

    assert_eq!(
        store::create_account_direct(&pool, b"Bob", b"b0b", false, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    assert!(matches!(
        store::authenticate_account(&pool, b"BOB", b"1234", true).await.unwrap(),
        AuthOutcome::Fail(Status::NumericNotSet, _)
    ));
    assert_eq!(
        store::set_numeric_by_name(&pool, b"BOB", b"1234").await.unwrap(),
        Status::Ok
    );
    assert!(matches!(
        store::authenticate_account(&pool, b"BOB", b"1234", true).await.unwrap(),
        AuthOutcome::Ok(_)
    ));
    assert!(matches!(
        store::authenticate_account(&pool, b"BOB", b"4321", true).await.unwrap(),
        AuthOutcome::Fail(Status::WrongPassword, _)
    ));
    assert!(
        store::load_account_by_name(&pool, b"BOB")
            .await
            .unwrap()
            .unwrap()
            .numeric_set
    );

    assert_eq!(
        store::create_account_direct(&pool, b"Rico", b"x", true, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    let rico = store::load_account_by_name(&pool, b"RICO").await.unwrap().unwrap();
    assert_eq!(rico.cargo.len(), 100);
    assert!(rico.cargo.iter().all(|i| i.serial != 0));
}

#[sqlx::test]
async fn incremental_diff_swap_and_no_op_writes(pool: PgPool) {
    assert_eq!(
        store::create_account_direct(&pool, b"DiffAcc", b"p", false, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    let v = store::load_account_by_name(&pool, b"DiffAcc")
        .await
        .unwrap()
        .unwrap()
        .version;
    let mut ch = character(0, "DiffHero");
    ch.carry.push(stored(0, 4, item(401, 61, 10)));
    assert_eq!(
        store::create_character(&pool, b"DiffAcc", v, ch).await.unwrap().status,
        Status::Ok
    );

    let mut acc = store::load_account_by_name(&pool, b"DiffAcc").await.unwrap().unwrap();
    let s_equip = acc.characters[0].equip[0].serial;
    let s_carry3 = acc.characters[0].carry.iter().find(|i| i.slot == 3).unwrap().serial;
    let s_carry4 = acc.characters[0].carry.iter().find(|i| i.slot == 4).unwrap().serial;

    // Marca timestamps antigos para confirmar que itens/personagens inalterados não sofrem UPDATE.
    sqlx::query("UPDATE items SET updated_at = '2020-01-01 00:00:00+00'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE characters SET updated_at = '2020-01-01 00:00:00+00'")
        .execute(&pool)
        .await
        .unwrap();

    // Save sem mudar nada no personagem nem nos itens (só cargo_coin): 0 UPDATE em items e characters!
    acc.cargo_coin = 777;
    let rep = save_ok(&pool, &acc, &[]).await;
    acc.version = rep.version;

    let touched_items: i64 =
        sqlx::query_scalar("SELECT count(*) FROM items WHERE updated_at > '2020-01-01 00:00:00+00'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let touched_chars: i64 =
        sqlx::query_scalar("SELECT count(*) FROM characters WHERE updated_at > '2020-01-01 00:00:00+00'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(touched_items, 0, "save sem mudança de itens não deve reescrever items");
    assert_eq!(
        touched_chars, 0,
        "save sem mudança de personagem não deve reescrever characters"
    );

    // Troca de duas vagas no mesmo inventário (slot 3 <-> slot 4) sem unique_violation,
    // preservando o equipamento intacto (updated_at ainda em 2020).
    for it in &mut acc.characters[0].carry {
        if it.serial == s_carry3 {
            it.slot = 4;
        } else if it.serial == s_carry4 {
            it.slot = 3;
        }
    }
    let rep2 = save_ok(&pool, &acc, &[]).await;
    assert!(rep2.dupe_suspects.is_empty());

    let untouched_equip: bool =
        sqlx::query_scalar("SELECT updated_at = '2020-01-01 00:00:00+00' FROM items WHERE serial = $1")
            .bind(s_equip as i64)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(untouched_equip, "item intocado não deve ser atualizado ao mover outros");

    let reloaded = store::load_account_by_name(&pool, b"DiffAcc").await.unwrap().unwrap();
    let c3 = reloaded.characters[0].carry.iter().find(|i| i.slot == 3).unwrap();
    let c4 = reloaded.characters[0].carry.iter().find(|i| i.slot == 4).unwrap();
    assert_eq!((c3.serial, c4.serial), (s_carry4, s_carry3));
}

#[sqlx::test]
async fn concurrent_two_way_trade_no_deadlock_and_dupe_detection(pool: PgPool) {
    assert_eq!(
        store::create_account_direct(&pool, b"Ana", b"a", false, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    assert_eq!(
        store::create_account_direct(&pool, b"Beto", b"b", false, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    let va = store::load_account_by_name(&pool, b"Ana")
        .await
        .unwrap()
        .unwrap()
        .version;
    let vb = store::load_account_by_name(&pool, b"Beto")
        .await
        .unwrap()
        .unwrap()
        .version;
    assert_eq!(
        store::create_character(&pool, b"Ana", va, character(0, "AnaHero"))
            .await
            .unwrap()
            .status,
        Status::Ok
    );
    assert_eq!(
        store::create_character(&pool, b"Beto", vb, character(0, "BetoHero"))
            .await
            .unwrap()
            .status,
        Status::Ok
    );

    let mut ana = store::load_account_by_name(&pool, b"Ana").await.unwrap().unwrap();
    let mut beto = store::load_account_by_name(&pool, b"Beto").await.unwrap().unwrap();
    let sword_a = ana.characters[0].equip[0].clone();
    let sword_b = beto.characters[0].equip[0].clone();

    // Troca simultânea de mão dupla executada em paralelo (testa ORDER BY serial + retry 40P01).
    ana.characters[0].equip[0] = sword_b.clone();
    beto.characters[0].equip[0] = sword_a.clone();
    let (ra, rb) = tokio::join!(
        store::save_account_with_retry(&pool, b"Ana", &ana, &[], "troca", false, SaveMode::Game),
        store::save_account_with_retry(&pool, b"Beto", &beto, &[], "troca", false, SaveMode::Game),
    );
    let SaveOutcome::Saved(ra) = ra.unwrap().unwrap() else {
        panic!("save de Ana falhou");
    };
    let SaveOutcome::Saved(rb) = rb.unwrap().unwrap() else {
        panic!("save de Beto falhou");
    };
    assert!(ra.dupe_suspects.is_empty());
    assert!(rb.dupe_suspects.is_empty());

    // Duplicação real: Ana recebe a poção de Beto (contest: contested_from = Beto) e Beto grava
    // mantendo a cópia da mesma poção -> deve disparar dupe_suspect e registrar no histórico!
    let mut ana_now = store::load_account_by_name(&pool, b"Ana").await.unwrap().unwrap();
    let beto_now = store::load_account_by_name(&pool, b"Beto").await.unwrap().unwrap();
    let beto_potion = beto_now.characters[0].carry[0].clone();
    ana_now.cargo.push(StoredItem {
        serial: beto_potion.serial,
        slot: 0,
        item: beto_potion.item,
    });
    let r_contest = save_ok(&pool, &ana_now, &[]).await;
    assert!(r_contest.dupe_suspects.is_empty());

    // Beto grava ainda segurando o serial contestado -> suspeita de duplicação!
    let dupe_rep = save_ok(&pool, &beto_now, &[]).await;
    assert_eq!(dupe_rep.dupe_suspects.len(), 1);
    let new_ser = dupe_rep.dupe_suspects[0];
    assert_eq!(events(&pool, new_ser).await, ["dupe_suspect"]);

    // Busca no histórico pelo serial original encontra o evento dupe_suspect usando índice parcial.
    let (_, hist) = admin::item_history(&pool, beto_potion.serial as i64).await.unwrap();
    assert!(hist.iter().any(|e| e.kind == "dupe_suspect"));
}

#[sqlx::test]
async fn world_state_guilds_config_and_ranking(pool: PgPool) {
    let info = GuildInfo {
        fame: 1200,
        clan: 7,
        citizen: 1,
        sub1: 2,
        sub2: 3,
        sub3: 4,
    };
    store::upsert_guild_info(&pool, 42, info).await.unwrap();
    store::set_guild_ally(&pool, 42, 77).await.unwrap();
    store::set_guild_war(&pool, 42, 99).await.unwrap();

    let guilds = store::load_guilds(&pool).await.unwrap();
    assert_eq!(guilds.len(), 1);
    assert_eq!(guilds[0].guild_id, 42);
    assert_eq!(guilds[0].info, info);
    assert_eq!(guilds[0].ally_guild, 77);
    assert_eq!(guilds[0].war_guild, 99);

    assert_eq!(store::load_world_config(&pool, 0).await.unwrap(), None);
    let cfg = DbConfig {
        sapphire: 32,
        last_capsule: 5,
    };
    store::save_world_config(&pool, 0, cfg).await.unwrap();
    assert_eq!(store::load_world_config(&pool, 0).await.unwrap(), Some(cfg));

    // Ranking carregado de characters em ordem (class_master DESC, level DESC, exp DESC).
    for (acc, ch_name, cm, lvl, exp) in [
        ("R1", "Mortal100", 2i16, 100i16, 5000i64),
        ("R2", "Arch200", 3, 200, 9000),
        ("R3", "Mortal100B", 2, 100, 8000),
    ] {
        store::create_account_direct(&pool, acc.as_bytes(), b"p", false, None, false)
            .await
            .unwrap();
        let v = store::load_account_by_name(&pool, acc.as_bytes())
            .await
            .unwrap()
            .unwrap()
            .version;
        let mut ch = character(0, ch_name);
        ch.extra.class_master = cm;
        ch.mob.base_score.level = lvl;
        ch.mob.exp = exp;
        assert_eq!(
            store::create_character(&pool, acc.as_bytes(), v, ch)
                .await
                .unwrap()
                .status,
            Status::Ok
        );
    }
    let rank = store::load_top_ranking(&pool, 10).await.unwrap();
    let names: Vec<&str> = rank.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Arch200", "Mortal100B", "Mortal100"]);
}

#[sqlx::test]
async fn prune_orphans_and_expired_registrations(pool: PgPool) {
    store::create_account_direct(&pool, b"PruneAcc", b"p", true, None, false)
        .await
        .unwrap();
    let mut acc = store::load_account_by_name(&pool, b"PruneAcc").await.unwrap().unwrap();
    let removed_serial = acc.cargo.pop().unwrap().serial;
    let kept_serial = acc.cargo[0].serial;
    save_ok(&pool, &acc, &[]).await;

    // Envelhece apenas o órfão para 10 dias atrás.
    sqlx::query("UPDATE items SET updated_at = now() - interval '10 days' WHERE serial = $1")
        .bind(removed_serial as i64)
        .execute(&pool)
        .await
        .unwrap();

    // Cria um registro expirado e um ainda válido.
    admin::create_invite(&pool, "9001", "gm:t").await.unwrap();
    admin::start_registration(&pool, "9001").await.unwrap();
    sqlx::query("UPDATE registrations SET expires_at = now() - interval '1 hour'")
        .execute(&pool)
        .await
        .unwrap();

    let report = store::prune_maintenance(&pool, 7).await.unwrap();
    assert_eq!(report.deleted_orphans, 1);
    assert_eq!(report.deleted_registrations, 1);

    // O item ativo permanece; o histórico do órfão permanece em item_events.
    let kept_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM items WHERE serial = $1)")
        .bind(kept_serial as i64)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(kept_exists);
    assert!(!events(&pool, removed_serial).await.is_empty());
}

#[sqlx::test]
async fn recover_pending_preserves_credentials_and_bans(pool: PgPool) {
    store::create_account_direct(&pool, b"RecAcc", b"minhasenha", false, None, false)
        .await
        .unwrap();
    store::set_numeric_by_name(&pool, b"RecAcc", b"6543").await.unwrap();
    let id = store::account_id(&pool, b"RecAcc").await.unwrap().unwrap();
    admin::set_ban(&pool, id, None, false, "motivo", "gm:teste")
        .await
        .unwrap();

    let mut acc = store::load_account_by_name(&pool, b"RecAcc").await.unwrap().unwrap();
    let base_version = acc.version;
    acc.cargo_coin = 42_000;
    acc.cargo.push(stored(0, 0, item(401, 0, 0)));

    let pending = PendingAccountFile {
        schema_version: PENDING_SCHEMA_VERSION,
        saved_at: chrono::Utc::now(),
        base_version,
        logout: true,
        reason: "gravação".into(),
        account: acc,
    };

    // Bloqueia se a conta estiver online.
    admin::set_session(&pool, b"RecAcc", true).await.unwrap();
    assert_eq!(
        store::recover_pending_account(&pool, &pending, false, false)
            .await
            .unwrap(),
        RecoverOutcome::Online
    );
    admin::set_session(&pool, b"RecAcc", false).await.unwrap();

    // Dry-run valida sem alterar o banco.
    assert!(matches!(
        store::recover_pending_account(&pool, &pending, true, false)
            .await
            .unwrap(),
        RecoverOutcome::WouldApply { items: 1, .. }
    ));

    // Aplica recuperação.
    let RecoverOutcome::Applied {
        new_version, assigned, ..
    } = store::recover_pending_account(&pool, &pending, false, false)
        .await
        .unwrap()
    else {
        panic!("esperava Applied");
    };
    assert_eq!(new_version, base_version + 1);
    assert_eq!(assigned, 1);

    let after = store::load_account_by_name(&pool, b"RecAcc").await.unwrap().unwrap();
    assert_eq!(after.cargo_coin, 42_000);
    assert_eq!(after.cargo.len(), 1);
    // Senha, senha numérica e banimento continuam intactos.
    let (st, _, _) = store::login_account(&pool, b"RecAcc", b"minhasenha").await.unwrap();
    assert_eq!(st, Status::Banned);
    assert!(matches!(
        store::authenticate_account(&pool, b"RecAcc", b"6543", true)
            .await
            .unwrap(),
        AuthOutcome::Ok(_)
    ));

    // Versão divergente exige --force-version.
    assert!(matches!(
        store::recover_pending_account(&pool, &pending, false, false)
            .await
            .unwrap(),
        RecoverOutcome::VersionMismatch { .. }
    ));
    assert!(matches!(
        store::recover_pending_account(&pool, &pending, false, true)
            .await
            .unwrap(),
        RecoverOutcome::Applied { .. }
    ));

    // Bug rate limit continua funcionando.
    for _ in 0..store::BUG_LIMIT_PER_HOUR {
        assert!(
            store::report_bug(
                &pool,
                &ReportBugInput {
                    account_name: b"RecAcc".to_vec(),
                    character_name: b"Heroi".to_vec(),
                    server: 0,
                    pos_x: 1,
                    pos_y: 2,
                    text: b"bug".to_vec(),
                }
            )
            .await
            .unwrap()
            .is_some()
        );
    }
    assert!(
        store::report_bug(
            &pool,
            &ReportBugInput {
                account_name: b"RecAcc".to_vec(),
                character_name: b"Heroi".to_vec(),
                server: 0,
                pos_x: 1,
                pos_y: 2,
                text: b"bug extra".to_vec(),
            }
        )
        .await
        .unwrap()
        .is_none()
    );
}
