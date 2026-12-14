//! As operações do painel de GM e do bot (`w2db::admin`) sobre o `store` direto no Postgres:
//! sessões do DBSrv, bloqueio no login, rollback de personagem, cadastro pelo link e busca.

use dbsrv_core::protocol::types::{Item, Score};
use sqlx::PgPool;
use w2db::admin::{self, Registered, Registration, Rollback};
use w2db::model::{Account, Character, MobData, MobExtraData, SaveAccountReply, Status, StoredItem};
use w2db::store::{self, SaveMode, SaveOutcome};

fn stored(serial: u64, slot: u32, index: i16) -> StoredItem {
    StoredItem {
        serial,
        slot,
        item: Item::new(index, Default::default()),
    }
}

fn character(slot: u32, name: &str) -> Character {
    Character {
        slot,
        name: name.as_bytes().to_vec(),
        mob: MobData {
            class: 1,
            coin: 500,
            base_score: Score {
                level: 7,
                ..Default::default()
            },
            ..Default::default()
        },
        equip: vec![stored(0, 0, 1100)],
        carry: vec![stored(0, 3, 400)],
        affects: Vec::new(),
        short_skill: vec![0xFF; 16],
        extra: MobExtraData::default(),
    }
}

async fn create(pool: &PgPool, name: &str, pass: &str) {
    assert_eq!(
        store::create_account_direct(pool, name.as_bytes(), pass.as_bytes(), false, None, false)
            .await
            .unwrap(),
        Status::Ok,
        "criar {name}"
    );
}

async fn account(pool: &PgPool, name: &str) -> Account {
    store::load_account_by_name(pool, name.as_bytes())
        .await
        .unwrap()
        .unwrap()
}

async fn save(pool: &PgPool, acc: &Account, destroyed: &[u64]) -> SaveAccountReply {
    match store::save_account_with_retry(pool, &acc.name, acc, destroyed, "teste", false, SaveMode::Game)
        .await
        .unwrap()
        .unwrap()
    {
        SaveOutcome::Saved(r) => r,
        other => panic!("esperava Saved, veio {other:?}"),
    }
}

async fn new_char(pool: &PgPool, acc: &str, ch: Character) {
    let version = account(pool, acc).await.version;
    let r = store::create_character(pool, acc.as_bytes(), version, ch)
        .await
        .unwrap();
    assert_eq!(r.status, Status::Ok);
}

async fn id_of(pool: &PgPool, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM accounts WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn events(pool: &PgPool, serial: u64) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM item_events WHERE serial = $1 ORDER BY id")
        .bind(serial as i64)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn sessions_and_ban(pool: PgPool) {
    create(&pool, "Ana", "senha").await;
    let ana = id_of(&pool, "Ana").await;
    let online = |pool: PgPool| async move {
        sqlx::query_scalar::<_, bool>("SELECT online_since IS NOT NULL FROM accounts WHERE name = 'Ana'")
            .fetch_one(&pool)
            .await
            .unwrap()
    };

    assert!(admin::set_session(&pool, b"ana", true).await.unwrap());
    assert!(online(pool.clone()).await);
    assert!(admin::set_session(&pool, b"ANA", false).await.unwrap());
    assert!(!online(pool.clone()).await);
    assert!(!admin::set_session(&pool, b"Ninguem", true).await.unwrap());
    admin::set_session(&pool, b"ANA", true).await.unwrap();
    assert_eq!(admin::reset_sessions(&pool).await.unwrap(), 1);
    assert!(!online(pool.clone()).await, "o DBSrv subiu: ninguém no jogo");

    let tomorrow = chrono::Utc::now() + chrono::Duration::days(1);
    admin::set_ban(&pool, ana, Some(tomorrow), false, "teste", "gm:teste")
        .await
        .unwrap();
    let (st, acc, lock) = store::login_account(&pool, b"ANA", b"senha").await.unwrap();
    assert_eq!(st, Status::Banned);
    assert!(acc.is_none());
    assert!((86_000..=86_400).contains(&lock), "{lock}");
    assert_eq!(
        store::login_account(&pool, b"ANA", b"errada").await.unwrap().0,
        Status::WrongPassword
    );

    admin::set_ban(&pool, ana, None, false, "", "gm:teste").await.unwrap();
    let (st, _, lock) = store::login_account(&pool, b"ANA", b"senha").await.unwrap();
    assert_eq!((st, lock), (Status::Banned, 0));

    admin::set_ban(&pool, ana, None, true, "", "gm:teste").await.unwrap();
    assert_eq!(
        store::login_account(&pool, b"ANA", b"senha").await.unwrap().0,
        Status::Ok
    );

    sqlx::query("UPDATE accounts SET banned_until = now() - interval '1 minute' WHERE id = $1")
        .bind(ana)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        store::login_account(&pool, b"ANA", b"senha").await.unwrap().0,
        Status::Ok
    );

    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM gm_audit WHERE target = 'Ana' ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(actions, ["ban", "ban", "unban"]);
}

#[sqlx::test]
async fn rollback_character(pool: PgPool) {
    create(&pool, "Ana", "a").await;
    create(&pool, "Beto", "b").await;
    new_char(&pool, "ANA", character(0, "Ana1")).await;
    new_char(&pool, "ANA", character(1, "Ana2")).await;
    new_char(&pool, "BETO", character(0, "Beto1")).await;
    let ana = id_of(&pool, "Ana").await;

    let mut acc = account(&pool, "ANA").await;
    acc.characters[0].carry.push(stored(0, 5, 500));
    let good = save(&pool, &acc, &[]).await.version;
    let acc = account(&pool, "ANA").await;
    let a = acc.characters[0].equip[0].serial;
    let b = acc.characters[0].carry.iter().find(|i| i.slot == 3).unwrap().serial;
    let cc = acc.characters[0].carry.iter().find(|i| i.slot == 5).unwrap().serial;

    let mut acc = account(&pool, "ANA").await;
    let ch = &mut acc.characters[0];
    ch.equip.clear();
    ch.carry = vec![stored(0, 7, 600)];
    ch.mob.coin = 999;
    acc.cargo.push(stored(b, 0, 400));
    save(&pool, &acc, &[cc]).await;
    let mut beto = account(&pool, "BETO").await;
    beto.characters[0].carry.push(stored(a, 9, 1100));
    save(&pool, &beto, &[]).await;
    let d = account(&pool, "ANA").await.characters[0].carry[0].serial;

    admin::set_session(&pool, b"ANA", true).await.unwrap();
    assert!(matches!(
        admin::rollback_character(&pool, ana, 0, good as i64, "gm:teste")
            .await
            .unwrap(),
        Rollback::Online
    ));
    admin::set_session(&pool, b"ANA", false).await.unwrap();
    assert!(matches!(
        admin::rollback_character(&pool, ana, 0, 999, "gm:teste").await.unwrap(),
        Rollback::NoVersion
    ));
    assert!(matches!(
        admin::rollback_character(&pool, ana, 3, good as i64, "gm:teste")
            .await
            .unwrap(),
        Rollback::NoCharacter
    ));

    let Rollback::Done(r) = admin::rollback_character(&pool, ana, 0, good as i64, "gm:teste")
        .await
        .unwrap()
    else {
        panic!("rollback recusado");
    };
    assert_eq!(r.restored, 1, "{r:?}");
    assert_eq!(r.elsewhere, [(a, "Beto".to_string())]);
    assert_eq!(r.removed, [d]);
    assert_eq!(r.recreated.len(), 1);
    assert_eq!(r.recreated[0].0, cc);
    let new_c = r.recreated[0].1;

    let acc = account(&pool, "ANA").await;
    assert_eq!(acc.version, r.version);
    let ch = &acc.characters[0];
    assert_eq!(ch.mob.coin, 500, "os dados do personagem voltaram");
    assert!(ch.equip.is_empty(), "a espada está com o Beto e fica com ele");
    let carry: Vec<(u32, u64, i16)> = ch.carry.iter().map(|i| (i.slot, i.serial, i.item.index)).collect();
    assert_eq!(carry, [(3, b, 400), (5, new_c, 500)]);
    assert!(acc.cargo.is_empty(), "a poção saiu do baú e voltou ao inventário");
    assert_eq!(acc.characters[1].carry.len(), 1, "o outro personagem não mudou");
    assert_eq!(
        account(&pool, "BETO").await.characters[0]
            .carry
            .iter()
            .filter(|i| i.serial == a)
            .count(),
        1
    );

    assert_eq!(events(&pool, new_c).await, ["create", "restore"]);
    assert_eq!(events(&pool, b).await.last().unwrap(), "move");
    assert_eq!(events(&pool, d).await.last().unwrap(), "remove");
    let (place, history) = admin::item_history(&pool, cc as i64).await.unwrap();
    assert!(place.is_none(), "o C original foi destruído");
    let kinds: Vec<&str> = history.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["create", "destroy", "restore"]);

    let acc = account(&pool, "ANA").await;
    assert!(save(&pool, &acc, &[]).await.dupe_suspects.is_empty());
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM gm_audit WHERE action = 'rollback'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(audit, 1);
}

#[sqlx::test]
async fn registration_by_link(pool: PgPool) {
    assert!(matches!(
        admin::start_registration(&pool, "111").await.unwrap(),
        Registration::NoInvite
    ));
    assert!(admin::create_invite(&pool, "abc", "gm:teste").await.is_err());
    admin::create_invite(&pool, "111", "gm:teste").await.unwrap();
    let Registration::Link(token) = admin::start_registration(&pool, "111").await.unwrap() else {
        panic!("sem link");
    };
    assert_eq!(
        admin::registration_discord(&pool, &token).await.unwrap().as_deref(),
        Some("111")
    );
    assert_eq!(admin::registration_discord(&pool, "outro").await.unwrap(), None);

    for bad in ["", "com espaço", "acentuação", "nomegrandedemais"] {
        assert_eq!(
            admin::complete_registration(&pool, &token, bad.as_bytes(), b"senha")
                .await
                .unwrap(),
            Registered::InvalidName,
            "{bad}"
        );
    }
    assert_eq!(
        admin::complete_registration(&pool, &token, b"Nova", b"").await.unwrap(),
        Registered::InvalidPassword
    );
    assert_eq!(
        admin::complete_registration(&pool, &token, b"Nova", b"senha1")
            .await
            .unwrap(),
        Registered::Created
    );
    assert_eq!(
        admin::complete_registration(&pool, &token, b"Outra", b"senha1")
            .await
            .unwrap(),
        Registered::BadLink
    );
    assert_eq!(
        store::login_account(&pool, b"NOVA", b"senha1").await.unwrap().0,
        Status::Ok
    );
    let discord: Option<String> = sqlx::query_scalar("SELECT discord_id FROM accounts WHERE name = 'Nova'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(discord.as_deref(), Some("111"));

    admin::create_invite(&pool, "222", "gm:teste").await.unwrap();
    let Registration::Link(t2) = admin::start_registration(&pool, "222").await.unwrap() else {
        panic!("sem link");
    };
    assert_eq!(
        admin::complete_registration(&pool, &t2, b"NOVA", b"x").await.unwrap(),
        Registered::NameTaken
    );
    assert!(admin::registration_discord(&pool, &t2).await.unwrap().is_some());

    let code: String = sqlx::query_scalar("SELECT code FROM invites WHERE discord_id = '222'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(admin::revoke_invite(&pool, &code, "gm:teste").await.unwrap());
    assert!(!admin::revoke_invite(&pool, &code, "gm:teste").await.unwrap());
    assert_eq!(admin::registration_discord(&pool, &t2).await.unwrap(), None);
    assert_eq!(
        admin::complete_registration(&pool, &t2, b"Terceira", b"x")
            .await
            .unwrap(),
        Registered::BadLink
    );
    // Regressão: create_account_direct também recusa convite revogado via take_invite.
    assert_eq!(
        store::create_account_direct(&pool, b"Terceira", b"x", false, Some(&code), true)
            .await
            .unwrap(),
        Status::BadInvite
    );

    admin::create_invite(&pool, "333", "gm:teste").await.unwrap();
    let Registration::Link(t3) = admin::start_registration(&pool, "333").await.unwrap() else {
        panic!("sem link");
    };
    sqlx::query("UPDATE registrations SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        admin::complete_registration(&pool, &t3, b"Quarta", b"x").await.unwrap(),
        Registered::BadLink
    );
}

#[sqlx::test]
async fn search_and_view(pool: PgPool) {
    create(&pool, "Ana", "a").await;
    create(&pool, "Anibal", "a").await;
    create(&pool, "Beto", "b").await;
    new_char(&pool, "BETO", character(0, "Zeca")).await;
    sqlx::query("UPDATE accounts SET discord_id = '42' WHERE name = 'Beto'")
        .execute(&pool)
        .await
        .unwrap();

    let names = |hits: Vec<admin::AccountHit>| hits.into_iter().map(|h| h.name).collect::<Vec<_>>();
    assert_eq!(names(admin::search(&pool, "an", 50).await.unwrap()), ["Ana", "Anibal"]);
    assert_eq!(names(admin::search(&pool, "zec", 50).await.unwrap()), ["Beto"]);
    assert_eq!(names(admin::search(&pool, "42", 50).await.unwrap()), ["Beto"]);
    assert!(admin::search(&pool, "%", 50).await.unwrap().is_empty());
    assert!(admin::search(&pool, "  ", 50).await.unwrap().is_empty());

    let beto = id_of(&pool, "Beto").await;
    let v = admin::account_view(&pool, beto).await.unwrap().unwrap();
    assert_eq!(v.characters.len(), 1);
    assert_eq!(v.items.len(), 2);
    assert!(!v.versions.is_empty());
    assert_eq!(v.versions[0].characters, [(0, "Zeca".to_string(), 7)]);
    assert!(admin::account_view(&pool, 999_999).await.unwrap().is_none());
}
