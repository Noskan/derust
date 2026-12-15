//! Verificação server-side do Cloudflare Turnstile (`siteverify`, fail-closed).

use std::time::Duration;

use serde::Deserialize;

use crate::oauth::encode_form;

const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_TOKEN_LEN: usize = 2048;

#[derive(Debug, Clone)]
pub struct TurnstileConfig {
    pub sitekey: String,
    pub secret: String,
    pub expected_hostnames: Vec<String>,
    pub verify_url: String,
}

impl TurnstileConfig {
    pub fn cloudflare(sitekey: String, secret: String, expected_hostnames: Vec<String>) -> Self {
        Self {
            sitekey,
            secret,
            expected_hostnames,
            verify_url: "https://challenges.cloudflare.com/turnstile/v0/siteverify".to_string(),
        }
    }

    /// Valida o token `cf-turnstile-response` exigindo `success == true`, `action` esperado e
    /// `hostname` dentro da lista permitida. Qualquer erro de rede/JSON falha fechado (`false`).
    pub async fn verify(&self, client: &reqwest::Client, token: &str, remote_ip: &str, expected_action: &str) -> bool {
        let token = token.trim();
        if token.is_empty() || token.len() > MAX_TOKEN_LEN || self.expected_hostnames.is_empty() {
            return false;
        }
        let body = encode_form(&[
            ("secret", self.secret.as_str()),
            ("response", token),
            ("remoteip", remote_ip),
        ]);
        let res = match client
            .post(&self.verify_url)
            .timeout(VERIFY_TIMEOUT)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                tracing::warn!(status = %r.status(), "turnstile siteverify retornou erro HTTP");
                return false;
            }
            Err(e) => {
                tracing::warn!("turnstile siteverify falhou: {e}");
                return false;
            }
        };

        let parsed: SiteVerifyResponse = match res.json().await {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("turnstile siteverify JSON inválido: {e}");
                return false;
            }
        };

        if !parsed.success {
            tracing::info!(codes = ?parsed.error_codes, "turnstile recusou token");
            return false;
        }
        if parsed.action.as_deref() != Some(expected_action) {
            tracing::warn!(
                got = ?parsed.action,
                expected = expected_action,
                "turnstile action divergente"
            );
            return false;
        }
        let host_ok = parsed.hostname.as_deref().is_some_and(|h| {
            self.expected_hostnames
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(h))
        });
        if !host_ok {
            tracing::warn!(
                got = ?parsed.hostname,
                allowed = ?self.expected_hostnames,
                "turnstile hostname fora da allowlist"
            );
            return false;
        }
        true
    }
}

#[derive(Deserialize)]
struct SiteVerifyResponse {
    success: bool,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(rename = "error-codes", default)]
    error_codes: Vec<String>,
}
