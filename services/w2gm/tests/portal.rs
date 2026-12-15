//! Testes de ponta a ponta do portal público do w2gm:
//! - Landing (/), status ao vivo (/api/public/status) e ranking (/ranking)
//! - Fluxo Google OAuth 2.0 + PKCE (state cookie, uso único, e-mail verificado)
//! - Criação de até 3 contas de jogo com Cloudflare Turnstile (sucesso, replay recusado,
//!   action/hostname inválidos), CSRF e redefinição de senha
//! - Isolamento de CSP: /gm segue zero-JS; portal permite apenas self + challenges.cloudflare.com

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::routing::{get, post};
use http_body_util::BodyExt;
use sqlx::PgPool;
use tokio::net::TcpListener;
use tower::ServiceExt;

use w2gm::oauth::GoogleOAuthConfig;
use w2gm::portal::{
    DiscordInviteStats, PortalConfig, TURNSTILE_ACTION_CREATE, extract_discord_invite_code,
};
use w2gm::turnstile::TurnstileConfig;
use w2gm::web;

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

async fn send(app: &Router, req: Request<Body>) -> Reply {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Reply { status, headers, body }
}

fn get_req(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut r = Request::get(uri);
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::empty()).unwrap()
}

fn post_form(uri: &str, cookie: Option<&str>, form: &[(&str, &str)]) -> Request<Body> {
    let body = w2gm::oauth::encode_form(form);
    let mut r = Request::post(uri).header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    r.body(Body::from(body)).unwrap()
}

fn extract_cookie(headers: &HeaderMap, prefix: &str) -> Option<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with(prefix))
        .map(|s| s.split(';').next().unwrap().to_string())
}

fn extract_csrf(body: &str) -> String {
    let marker = "name=\"csrf\" value=\"";
    let at = body.find(marker).expect("página sem csrf") + marker.len();
    body[at..at + body[at..].find('"').unwrap()].to_string()
}

#[derive(Default)]
struct MockExternal {
    used_turnstile_tokens: Mutex<HashSet<String>>,
}

async fn start_mock_external() -> String {
    let st = Arc::new(MockExternal::default());
    let app = Router::new()
        .route(
            "/token",
            post(|body: String| async move {
                assert!(body.contains("code_verifier="), "PKCE ausente: {body}");
                assert!(body.contains("code=valid-code"), "code inesperado: {body}");
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    r#"{"access_token":"mock-access-token"}"#,
                )
            }),
        )
        .route(
            "/userinfo",
            get(|headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer mock-access-token");
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    r#"{"sub":"google-sub-42","email":"jogador@example.com","email_verified":true,"name":"Jogador Teste"}"#,
                )
            }),
        )
        .route(
            "/siteverify",
            post(|State(st): State<Arc<MockExternal>>, body: String| async move {
                let mut token = String::new();
                for pair in body.split('&') {
                    if let Some((k, v)) = pair.split_once('=')
                        && k == "response"
                    {
                        token = v.to_string();
                    }
                }
                let json = match token.as_str() {
                    "bad-action" => {
                        r#"{"success":true,"hostname":"derust.noskan.org","action":"other_action"}"#
                    }
                    "bad-host" => {
                        r#"{"success":true,"hostname":"evil.example","action":"create_account"}"#
                    }
                    t if t.starts_with("ok-") => {
                        let mut used = st.used_turnstile_tokens.lock().unwrap();
                        if used.insert(t.to_string()) {
                            r#"{"success":true,"hostname":"derust.noskan.org","action":"create_account"}"#
                        } else {
                            r#"{"success":false,"error-codes":["timeout-or-duplicate"]}"#
                        }
                    }
                    _ => r#"{"success":false,"error-codes":["invalid-input-response"]}"#,
                };
                ([(header::CONTENT_TYPE, "application/json")], json)
            }),
        )
        .with_state(st);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

#[sqlx::test(migrations = "../w2db/migrations")]
async fn full_portal_oauth_turnstile_accounts_and_ranking(pool: PgPool) {
    let mock_base = start_mock_external().await;

    let tmp_status = std::env::temp_dir().join(format!("derust-serv00-{}.htm", std::process::id()));
    std::fs::write(&tmp_status, "5\n-1\n-1\n").unwrap();

    let cfg = PortalConfig {
        public_url: "https://derust.noskan.org".to_string(),
        google: Some(GoogleOAuthConfig {
            client_id: "cid-123".to_string(),
            client_secret: "csec-456".to_string(),
            redirect_uri: "https://derust.noskan.org/auth/google/callback".to_string(),
            auth_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_endpoint: format!("{mock_base}/token"),
            userinfo_endpoint: format!("{mock_base}/userinfo"),
        }),
        turnstile: Some(TurnstileConfig {
            sitekey: "0xSITEKEY".to_string(),
            secret: "0xSECRET".to_string(),
            expected_hostnames: vec!["derust.noskan.org".to_string()],
            verify_url: format!("{mock_base}/siteverify"),
        }),
        max_game_accounts: 3,
        status_file: Some(tmp_status.clone()),
        discord_invite_url: Some("https://discord.gg/derust".to_string()),
        itemlist_file: None,
        allow_insecure_cookies: false,
    };

    let state = web::AppState::with_portal(pool.clone(), cfg);
    state.portal.set_discord_invite_stats(DiscordInviteStats {
        server_name: "Derust".to_string(),
        online_count: 12,
        member_count: 85,
    });
    assert_eq!(
        extract_discord_invite_code("https://discord.gg/KPR2jvyG6w?utm=1"),
        Some("KPR2jvyG6w".to_string())
    );
    assert_eq!(
        extract_discord_invite_code("https://discord.com/invite/derust/"),
        Some("derust".to_string())
    );
    let app = web::router(state);

    // 1) Landing e /api/public/status mostram servidor online e cabeçalhos de segurança.
    let r = send(&app, get_req("/", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("SERVIDOR ONLINE"));
    assert!(r.body.contains("OPEN BETA"));
    assert!(r.body.contains("1024×768"));
    assert!(r.body.contains("200% Drop"));
    assert!(r.body.contains("https://discord.gg/derust"));
    assert!(r.body.contains("12 Online"));
    assert!(r.body.contains("85 Membros"));
    assert!(r.body.contains("discord-widget"));
    assert!(r.body.contains("/jogar"));
    assert!(r.body.contains("/auth/google"));
    assert!(
        r.headers["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("https://challenges.cloudflare.com")
    );
    let r = send(&app, get_req("/api/public/status", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("\"online\":true"));

    // Páginas legais exigidas pela publicação do Google OAuth em produção externa.
    let r = send(&app, get_req("/privacidade", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Política de Privacidade"));
    let r = send(&app, get_req("/termos", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Termos de Uso"));

    // 2) Visitante sem sessão em /conta vê tela de entrada com Google; /api/public/me = false.
    let r = send(&app, get_req("/conta", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Continuar com Google"));
    let r = send(&app, get_req("/api/public/me", None)).await;
    assert!(r.body.contains("\"authenticated\":false"));

    // 3) Inicia fluxo OAuth Google + PKCE.
    let r = send(&app, get_req("/auth/google?next=/conta", None)).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    let loc = r.headers[header::LOCATION].to_str().unwrap().to_string();
    assert!(loc.contains("code_challenge_method=S256"));
    let oauth_cookie = extract_cookie(&r.headers, "__Host-derust-oauth=").expect("cookie oauth");
    let state = oauth_cookie.strip_prefix("__Host-derust-oauth=").unwrap().to_string();

    // Callback sem state cookie é recusado (anti-CSRF de login).
    let r = send(
        &app,
        get_req(&format!("/auth/google/callback?code=valid-code&state={state}"), None),
    )
    .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // Callback válido cria sessão __Host-derust-user com flags de segurança.
    let r = send(
        &app,
        get_req(
            &format!("/auth/google/callback?code=valid-code&state={state}"),
            Some(&oauth_cookie),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.headers[header::LOCATION], "/conta");
    let session_cookie = extract_cookie(&r.headers, "__Host-derust-user=").expect("cookie sessão");
    let raw_set = r
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|s| s.starts_with("__Host-derust-user="))
        .unwrap();
    for attr in ["Secure", "HttpOnly", "SameSite=Lax", "Path=/"] {
        assert!(raw_set.contains(attr), "{raw_set} sem {attr}");
    }

    // 4) Página /conta exibe formulário + widget Turnstile com action esperado.
    let r = send(&app, get_req("/conta", Some(&session_cookie))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("jogador@example.com"));
    assert!(r.body.contains("data-sitekey=\"0xSITEKEY\""));
    assert!(r.body.contains(&format!("data-action=\"{TURNSTILE_ACTION_CREATE}\"")));
    let csrf = extract_csrf(&r.body);

    // 5) Turnstile rejeita token vazio, action errado e hostname errado.
    for bad_token in ["", "invalid", "bad-action", "bad-host"] {
        let r = send(
            &app,
            post_form(
                "/conta/criar",
                Some(&session_cookie),
                &[
                    ("csrf", &csrf),
                    ("name", "Heroi01"),
                    ("password", "senha123"),
                    ("password2", "senha123"),
                    ("cf-turnstile-response", bad_token),
                ],
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "esperava 403 para token '{bad_token}'");
    }

    // 6) Criação válida funciona uma vez e replay do mesmo token Turnstile é bloqueado!
    let r = send(
        &app,
        post_form(
            "/conta/criar",
            Some(&session_cookie),
            &[
                ("csrf", &csrf),
                ("name", "Heroi01"),
                ("password", "senha123"),
                ("password2", "senha123"),
                ("cf-turnstile-response", "ok-token-1"),
            ],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    assert_eq!(r.headers[header::LOCATION], "/conta?criada=Heroi01");

    // Replay do token ok-token-1 falha com 403.
    let r = send(
        &app,
        post_form(
            "/conta/criar",
            Some(&session_cookie),
            &[
                ("csrf", &csrf),
                ("name", "Heroi02"),
                ("password", "senha123"),
                ("password2", "senha123"),
                ("cf-turnstile-response", "ok-token-1"),
            ],
        ),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::FORBIDDEN,
        "replay do token Turnstile deveria ser recusado"
    );

    // /api/public/me agora lista Heroi01.
    let r = send(&app, get_req("/api/public/me", Some(&session_cookie))).await;
    assert!(r.body.contains("\"authenticated\":true"));
    assert!(r.body.contains("Heroi01"));

    // 7) Redefinir senha da conta de jogo no portal.
    let acc_id: i64 = sqlx::query_scalar("SELECT id FROM accounts WHERE name = 'Heroi01'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let r = send(
        &app,
        post_form(
            &format!("/conta/{acc_id}/senha"),
            Some(&session_cookie),
            &[("csrf", &csrf), ("password", "novasenha9"), ("password2", "novasenha9")],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    let auth = w2db::store::account_auth(&pool, b"HEROI01").await.unwrap().unwrap();
    assert!(w2db::auth::verify(b"novasenha9", &auth.password_hash));

    // 8) Ranking público exibe personagens e filtra por classe.
    sqlx::query(
        "INSERT INTO characters (account_id, slot, name, name_key, class, class_master, level, exp, coin, guild, guild_level, pos_x, pos_y, data)
         VALUES ($1, 0, 'Paladino', 'PALADINO', 0, 1, 199, 50000, 0, 0, 0, 2100, 2100, '{}'::jsonb)",
    )
    .bind(acc_id)
    .execute(&pool)
    .await
    .unwrap();
    let r = send(&app, get_req("/ranking?classe=tk", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Paladino"));
    assert!(r.body.contains("Nv. 200"));
    assert!(r.body.contains("Arch"));

    // 8b) Vitrine pública /mercado, /mercado/item/{id} e resumo de mercado em /conta.
    w2db::market::wallet_deposit(&pool, acc_id, 2_500_000_000).await.unwrap();
    let _ = w2db::market::create_listing(
        &pool,
        w2db::market::CreateListingInput {
            seller_account_id: acc_id,
            seller_name: "Paladino".to_string(),
            item_serial: None,
            item_index: 2491,
            effects: [43, 238, 2, 72, 42, 10],
            category: 0,
            grade: 4,
            is_stackable: false,
            quantity: 1,
            unit_price: 3_500_000_000,
            duration_hours: 48,
        },
    )
    .await
    .unwrap();
    let _ = w2db::market::create_buy_order(
        &pool,
        w2db::market::CreateBuyOrderInput {
            buyer_account_id: acc_id,
            buyer_name: "Paladino".to_string(),
            item_index: 413,
            category: 4,
            quantity: 50,
            unit_price: 2_000_000,
            duration_hours: 168,
            extra_deposit: 0,
        },
    )
    .await
    .unwrap();

    let r = send(&app, get_req("/mercado", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Mercado Global Offline"));
    assert!(r.body.contains("3,50 Bi"));
    assert!(r.body.contains("Dano +72"));

    let r = send(&app, get_req("/mercado?tab=ordens", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("0 / 50"));

    let r = send(&app, get_req("/mercado/item/2491", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("#2491"));
    assert!(r.body.contains("3,50 Bi"));

    let r = send(&app, get_req("/conta", Some(&session_cookie))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains("Cofre do Mercado"));
    assert!(r.body.contains("2,40 Bi Gold"));
    assert!(r.body.contains("1 anúncio(s)"));
    assert!(r.body.contains("1 ordem(ns)"));

    // 9) Sair derruba a sessão web.
    let r = send(
        &app,
        post_form("/conta/sair", Some(&session_cookie), &[("csrf", &csrf)]),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    let r = send(&app, get_req("/api/public/me", Some(&session_cookie))).await;
    assert!(r.body.contains("\"authenticated\":false"));

    let _ = std::fs::remove_file(tmp_status);
}
