//! Testes do portal web (Conta Mestre Google, sessões web, criação/reset de conta de jogo,
//! ranking público normalizado e busca por e-mail no painel GM).

use sqlx::PgPool;
use w2db::model::Status;
use w2db::portal::{self, CreateGameAccountOutcome, ResetPasswordOutcome};
use w2db::{admin, store};

#[sqlx::test(migrations = "./migrations")]
async fn master_account_sessions_and_game_accounts(pool: PgPool) {
    let user = portal::upsert_google_user(&pool, "sub-123", "Alice@Example.com", "Alice")
        .await
        .unwrap()
        .expect("usuário ativo");
    assert_eq!(user.email, "Alice@Example.com");

    // Atualização de nome/e-mail mantém o mesmo id.
    let updated = portal::upsert_google_user(&pool, "sub-123", "alice@example.com", "Alice Silva")
        .await
        .unwrap()
        .expect("usuário atualizado");
    assert_eq!(updated.id, user.id);
    assert_eq!(updated.display_name, "Alice Silva");

    // Sessão web.
    let tok = admin::new_token().unwrap();
    let csrf = admin::new_token().unwrap();
    portal::web_session_create(&pool, user.id, &tok, &csrf, 24)
        .await
        .unwrap();
    let sess = portal::web_session_get(&pool, &tok)
        .await
        .unwrap()
        .expect("sessão ativa");
    assert_eq!(sess.web_user_id, user.id);
    assert_eq!(sess.csrf, csrf);
    portal::web_session_delete(&pool, &tok).await.unwrap();
    assert!(portal::web_session_get(&pool, &tok).await.unwrap().is_none());

    // Validações de nome e senha.
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"ab", b"senha123", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::InvalidName
    );
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice_1", b"senha123", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::InvalidName
    );
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice01", b"12345", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::InvalidPassword
    );
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice01", b"1234567890123456", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::InvalidPassword
    );

    // Criação até o limite de 3 contas de jogo.
    let CreateGameAccountOutcome::Created { id: acc1 } =
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice01", b"segredo1", 3)
            .await
            .unwrap()
    else {
        panic!("esperava Created")
    };
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"ALICE01", b"segredo2", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::NameTaken
    );
    assert!(matches!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice02", b"segredo2", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::Created { .. }
    ));
    assert!(matches!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice03", b"segredo3", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::Created { .. }
    ));
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice04", b"segredo4", 3)
            .await
            .unwrap(),
        CreateGameAccountOutcome::LimitReached { max: 3 }
    );

    // Login no jogo com a conta criada.
    let (st, _, _) = store::login_account(&pool, b"ALICE01", b"segredo1").await.unwrap();
    assert_eq!(st, Status::Ok);

    // Lista de contas da Conta Mestre.
    let list = portal::list_user_game_accounts(&pool, user.id).await.unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].name, "Alice01");

    // Painel GM vê o e-mail Google e encontra na busca por e-mail.
    let hits = admin::search(&pool, "alice@example.com", 10).await.unwrap();
    assert_eq!(hits.len(), 3);
    let view = admin::account_view(&pool, acc1).await.unwrap().unwrap();
    assert_eq!(view.info.web_user_email.as_deref(), Some("alice@example.com"));

    // Outro usuário não consegue redefinir senha da conta da Alice.
    let bob = portal::upsert_google_user(&pool, "sub-999", "bob@example.com", "Bob")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        portal::reset_game_password(&pool, bob.id, &bob.email, acc1, b"novasenha")
            .await
            .unwrap(),
        ResetPasswordOutcome::NotFound
    );

    // Redefinição pela dona limpa lock e grava nova senha.
    sqlx::query("UPDATE accounts SET failed_logins = 5, locked_until = now() + interval '10 min', online_since = now() WHERE id = $1")
        .bind(acc1)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        portal::reset_game_password(&pool, user.id, &updated.email, acc1, b"novasenha")
            .await
            .unwrap(),
        ResetPasswordOutcome::Updated { online: true }
    );
    let (st, _, _) = store::login_account(&pool, b"ALICE01", b"novasenha").await.unwrap();
    assert_eq!(st, Status::Ok);

    // Conta Mestre desativada não cria mais conta nem mantém sessão.
    sqlx::query("UPDATE web_users SET disabled = true WHERE id = $1")
        .bind(user.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        portal::upsert_google_user(&pool, "sub-123", "alice@example.com", "Alice")
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        portal::create_game_account(&pool, user.id, &updated.email, b"Alice05", b"segredo5", 5)
            .await
            .unwrap(),
        CreateGameAccountOutcome::UserDisabled
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn public_ranking_order_filters_and_gm_exclusion(pool: PgPool) {
    let user = portal::upsert_google_user(&pool, "sub-rank", "rank@example.com", "Rank")
        .await
        .unwrap()
        .unwrap();
    let CreateGameAccountOutcome::Created { id: acc } =
        portal::create_game_account(&pool, user.id, &user.email, b"RankAcc", b"segredo1", 3)
            .await
            .unwrap()
    else {
        panic!()
    };

    // Insere personagens: Mortal (2) lv 399, Arch (1) lv 100, Celestial (3) lv 50, GM lv 1010.
    for (slot, name, class, master, level, exp) in [
        (0i16, "MortalMax", 0i16, 2i16, 399i32, 9_000_000i64),
        (1i16, "ArchMid", 1i16, 1i16, 100i32, 500_000i64),
        (2i16, "CelestLow", 2i16, 3i16, 50i32, 100_000i64),
        (3i16, "GmBoss", 3i16, 4i16, 1010i32, 99_999_999i64),
    ] {
        sqlx::query(
            "INSERT INTO characters (account_id, slot, name, name_key, class, class_master, level, exp, coin, guild, guild_level, pos_x, pos_y, data)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 0, 0, 0, 2100, 2100, '{}'::jsonb)",
        )
        .bind(acc)
        .bind(slot)
        .bind(name)
        .bind(name.to_ascii_uppercase())
        .bind(class)
        .bind(master)
        .bind(level)
        .bind(exp)
        .execute(&pool)
        .await
        .unwrap();
    }

    let all = portal::public_ranking(&pool, None, None, 50).await.unwrap();
    let names: Vec<&str> = all.iter().map(|r| r.name.as_str()).collect();
    // Celestial (3) > Arch (1->2) > Mortal (2->1); GM excluído.
    assert_eq!(names, vec!["CelestLow", "ArchMid", "MortalMax"]);

    let only_fm = portal::public_ranking(&pool, Some(1), None, 50).await.unwrap();
    assert_eq!(only_fm.len(), 1);
    assert_eq!(only_fm[0].name, "ArchMid");

    let only_mortal = portal::public_ranking(&pool, None, Some(2), 50).await.unwrap();
    assert_eq!(only_mortal.len(), 1);
    assert_eq!(only_mortal[0].name, "MortalMax");

    let counts = portal::server_counts(&pool).await.unwrap();
    assert_eq!(counts.total_accounts, 1);
    assert_eq!(counts.total_characters, 3);
    assert_eq!(counts.online_accounts, 0);
}
