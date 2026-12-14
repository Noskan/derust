//! Operação (docs/OPS.md): `/metrics`, relatos do `/bug` no Discord (com webhook falso) e
//! `w2db check`.

use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use sqlx::PgPool;
use tokio::net::TcpListener;
use w2db::model::{ReportBugInput, Status};
use w2db::{check, discord, metrics, store};

fn value(text: &str, series: &str) -> Option<f64> {
    text.lines()
        .find_map(|l| l.strip_prefix(series).and_then(|v| v.strip_prefix(' ')))
        .and_then(|v| v.trim().parse().ok())
}

#[sqlx::test]
async fn metrics_endpoint(pool: PgPool) {
    let listener = metrics::bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(metrics::serve(listener, pool.clone()));

    metrics::METRICS.observe_op("Health", Duration::from_millis(2), true);
    assert_eq!(
        store::create_account_direct(&pool, b"Metrica", b"senha", true, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    let (st, _, _) = store::login_account(&pool, b"Metrica", b"errada").await.unwrap();
    assert_eq!(st, Status::WrongPassword);
    metrics::METRICS.observe_op("AccountLogin", Duration::from_millis(12), true);
    metrics::METRICS.observe_op("SaveAccount", Duration::from_millis(3), false);

    let base = format!("http://{addr}");
    let rsp = reqwest::get(format!("{base}/metrics")).await.unwrap();
    assert!(rsp.status().is_success());
    assert!(
        rsp.headers()[reqwest::header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/plain; version=0.0.4")
    );
    let text = rsp.text().await.unwrap();
    assert!(value(&text, "w2db_rpc_requests_total{method=\"Health\"}").unwrap_or(0.0) >= 1.0);
    assert!(value(&text, "w2db_rpc_errors_total{method=\"SaveAccount\"}").unwrap_or(0.0) >= 1.0);
    assert!(value(&text, "w2db_rpc_duration_seconds_count{method=\"AccountLogin\"}").unwrap_or(0.0) >= 1.0);
    assert!(value(&text, "w2db_login_failures_total{reason=\"wrong_password\"}").unwrap_or(0.0) >= 1.0);
    assert_eq!(value(&text, "w2db_database_up"), Some(1.0));
    assert_eq!(value(&text, "w2db_discord_queue"), Some(0.0));
    assert!(value(&text, "w2db_pool_connections{state=\"total\"}").is_some());
    assert!(value(&text, "w2db_wal_archive_failures_total").is_some());
    let types = text
        .lines()
        .filter(|l| l.starts_with("# TYPE w2db_rpc_requests_total "))
        .count();
    assert_eq!(types, 1);

    let missing = reqwest::get(format!("{base}/outro")).await.unwrap();
    assert_eq!(missing.status(), reqwest::StatusCode::NOT_FOUND);
}

/// Webhook falso: guarda os corpos recebidos e responde com `status`.
async fn fake_webhook(status: u16) -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let got = Arc::new(Mutex::new(Vec::new()));
    let seen = got.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            tokio::spawn(async move {
                let svc = service_fn(move |req: http::Request<Incoming>| {
                    let seen = seen.clone();
                    async move {
                        let body = req.into_body().collect().await.unwrap().to_bytes();
                        seen.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                        Ok::<_, Infallible>(
                            http::Response::builder()
                                .status(status)
                                .body(Full::new(Bytes::new()))
                                .unwrap(),
                        )
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), svc)
                    .await;
            });
        }
    });
    (format!("http://{addr}/api/webhooks/1/segredo"), got)
}

fn bug(name: &str, text: &[u8]) -> ReportBugInput {
    ReportBugInput {
        account_name: b"NINGUEM".to_vec(),
        character_name: name.as_bytes().to_vec(),
        server: 0,
        pos_x: 2100,
        pos_y: 2101,
        text: text.to_vec(),
    }
}

#[sqlx::test]
async fn bug_reports_go_to_discord(pool: PgPool) {
    store::report_bug(&pool, &bug("Fulano", b"@everyone caiu do mapa"))
        .await
        .unwrap();
    store::report_bug(&pool, &bug("Beltrano", b"loja n\xe3o abre"))
        .await
        .unwrap();

    // Webhook fora do ar: o relato fica na fila com a tentativa contada.
    let (down, _) = fake_webhook(500).await;
    let w = discord::Webhook::new(down).unwrap();
    assert_eq!(w.post_pending(&pool).await.unwrap(), 0);
    assert_eq!(store::bug_queue_len(&pool).await.unwrap(), 2);
    let attempts: Vec<i32> = sqlx::query_scalar("SELECT post_attempts FROM bug_reports ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(attempts, vec![1, 1]);

    let (up, got) = fake_webhook(204).await;
    let w = discord::Webhook::new(up).unwrap();
    assert_eq!(w.post_pending(&pool).await.unwrap(), 2);
    assert_eq!(w.post_pending(&pool).await.unwrap(), 0, "o que foi postado sai da fila");
    assert_eq!(store::bug_queue_len(&pool).await.unwrap(), 0);
    let got = got.lock().unwrap().clone();
    assert_eq!(got.len(), 2);
    let first = got[0]["content"].as_str().unwrap();
    assert!(first.contains("Fulano"), "{first}");
    assert!(first.contains("\\@everyone caiu do mapa"), "{first}");
    assert_eq!(got[0]["allowed_mentions"]["parse"], serde_json::json!([]));
    assert!(got[1]["content"].as_str().unwrap().contains("loja não abre"));

    // Métricas dedicadas do Discord (servidas pelo w2gm).
    let dtext = metrics::METRICS.render_discord(&pool).await;
    assert!(value(&dtext, "w2db_discord_posts_total").unwrap_or(0.0) >= 2.0);
    assert_eq!(value(&dtext, "w2db_discord_queue"), Some(0.0));

    // Quem desiste depois de BUG_POST_ATTEMPTS fica no banco, fora da fila.
    let id = store::report_bug(&pool, &bug("Ciclano", b"x")).await.unwrap().unwrap();
    sqlx::query("UPDATE bug_reports SET post_attempts = $2 WHERE id = $1")
        .bind(id)
        .bind(store::BUG_POST_ATTEMPTS)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(store::bug_queue_len(&pool).await.unwrap(), 0);
}

#[sqlx::test]
async fn check_finds_what_constraints_do_not(pool: PgPool) {
    assert_eq!(
        store::create_account_direct(&pool, b"Conferida", b"senha", true, None, false)
            .await
            .unwrap(),
        Status::Ok
    );
    assert_eq!(
        store::create_account_direct(&pool, b"Outra", b"senha", true, None, false)
            .await
            .unwrap(),
        Status::Ok
    );

    let r = check::run(&pool).await.unwrap();
    assert!(r.problems.is_empty(), "{r}");
    assert!(r.ok.iter().any(|l| l.contains("2 conta(s)")), "{r}");
    assert!(r.to_string().ends_with("resultado: OK"));

    let serial: i64 = sqlx::query_scalar("SELECT min(serial) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM item_events WHERE serial = $1")
        .bind(serial)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE accounts SET version = version + 5 WHERE name_key = 'OUTRA'")
        .execute(&pool)
        .await
        .unwrap();
    let r = check::run(&pool).await.unwrap();
    assert_eq!(r.problems.len(), 2, "{r}");
    assert!(
        r.problems
            .iter()
            .any(|p| p.contains("sem evento") && p.contains(&serial.to_string()))
    );
    assert!(r.problems.iter().any(|p| p.contains("última versão")));
    assert!(r.to_string().ends_with("resultado: 2 problema(s)"));
}
