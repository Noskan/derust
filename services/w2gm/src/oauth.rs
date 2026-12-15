//! Fluxo OAuth 2.0 Authorization Code + PKCE (S256) com Google para a Conta Mestre web.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use data_encoding::BASE64URL_NOPAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const STATE_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_PENDING_STATES: usize = 2048;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub redirect_uri: String,
    pub auth_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
}

impl GoogleOAuthConfig {
    pub fn google(client_id: String, client_secret: String, public_url: &str) -> Self {
        let base = public_url.trim_end_matches('/');
        Self {
            client_id,
            client_secret,
            redirect_uri: format!("{base}/auth/google/callback"),
            auth_endpoint: "https://accounts.google.com/o/oauth2/v2/auth".to_string(),
            token_endpoint: "https://oauth2.googleapis.com/token".to_string(),
            userinfo_endpoint: "https://openidconnect.googleapis.com/v1/userinfo".to_string(),
        }
    }

    pub fn authorize_url(&self, state: &str, code_challenge: &str) -> String {
        let params = [
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", self.redirect_uri.as_str()),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", state),
            ("code_challenge", code_challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ];
        format!("{}?{}", self.auth_endpoint, encode_form(&params))
    }

    pub async fn exchange_code(
        &self,
        client: &reqwest::Client,
        code: &str,
        code_verifier: &str,
    ) -> anyhow::Result<GoogleIdentity> {
        let body = encode_form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
            ("redirect_uri", self.redirect_uri.as_str()),
            ("code_verifier", code_verifier),
        ]);
        let token_res = client
            .post(&self.token_endpoint)
            .timeout(HTTP_TIMEOUT)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body)
            .send()
            .await
            .context("falha ao contactar token endpoint do Google")?;
        if !token_res.status().is_success() {
            bail!("token endpoint Google respondeu HTTP {}", token_res.status());
        }
        let tokens: TokenResponse = token_res
            .json()
            .await
            .context("resposta JSON inválida do token endpoint do Google")?;
        if tokens.access_token.is_empty() {
            bail!("access_token vazio na resposta do Google");
        }

        let info_res = client
            .get(&self.userinfo_endpoint)
            .timeout(HTTP_TIMEOUT)
            .bearer_auth(&tokens.access_token)
            .send()
            .await
            .context("falha ao contactar userinfo do Google")?;
        if !info_res.status().is_success() {
            bail!("userinfo Google respondeu HTTP {}", info_res.status());
        }
        let info: UserInfoResponse = info_res
            .json()
            .await
            .context("resposta JSON inválida do userinfo do Google")?;
        if !info.email_verified.unwrap_or(false) {
            bail!("e-mail Google não verificado");
        }
        let sub = info.sub.trim().to_string();
        let email = info.email.unwrap_or_default().trim().to_string();
        if sub.is_empty() || email.is_empty() {
            bail!("identidade Google incompleta (sub/email vazio)");
        }
        let name = info.name.unwrap_or_default().trim().to_string();
        let display_name = if name.is_empty() {
            email.split('@').next().unwrap_or(&email).to_string()
        } else {
            name
        };
        Ok(GoogleIdentity {
            sub,
            email,
            display_name,
        })
    }
}

#[derive(Debug, Clone)]
pub struct GoogleIdentity {
    pub sub: String,
    pub email: String,
    pub display_name: String,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Deserialize)]
struct UserInfoResponse {
    sub: String,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
}

struct PendingOAuth {
    verifier: String,
    next: String,
    created: Instant,
}

#[derive(Default)]
pub struct OAuthFlowStore {
    pending: Mutex<HashMap<String, PendingOAuth>>,
}

impl OAuthFlowStore {
    pub fn start(&self, next: String) -> anyhow::Result<(String, String)> {
        let state = random_b64url(32)?;
        let verifier = random_b64url(32)?;
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes()));
        let now = Instant::now();
        let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| now.duration_since(v.created) < STATE_TTL);
        if map.len() >= MAX_PENDING_STATES {
            // Remove a entrada mais antiga para evitar crescimento sem limite.
            if let Some(oldest) = map.iter().min_by_key(|(_, v)| v.created).map(|(k, _)| k.clone()) {
                map.remove(&oldest);
            }
        }
        map.insert(
            state.clone(),
            PendingOAuth {
                verifier,
                next,
                created: now,
            },
        );
        Ok((state, challenge))
    }

    pub fn consume(&self, state: &str) -> Option<(String, String)> {
        let now = Instant::now();
        let mut map = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| now.duration_since(v.created) < STATE_TTL);
        map.remove(state).map(|p| (p.verifier, p.next))
    }
}

/// Garante que o destino pós-login seja um caminho relativo seguro dentro do próprio site.
pub fn sanitize_next(next: Option<&str>) -> String {
    let Some(raw) = next else {
        return "/conta".to_string();
    };
    let s = raw.trim();
    if s.starts_with('/') && !s.starts_with("//") && !s.contains('\\') && s.len() <= 200 {
        s.to_string()
    } else {
        "/conta".to_string()
    }
}

fn random_b64url(len: usize) -> anyhow::Result<String> {
    let mut raw = vec![0u8; len];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("getrandom: {e}"))?;
    Ok(BASE64URL_NOPAD.encode(&raw))
}

pub fn encode_form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_next_rejects_external_redirects() {
        assert_eq!(sanitize_next(None), "/conta");
        assert_eq!(sanitize_next(Some("/jogar")), "/jogar");
        assert_eq!(sanitize_next(Some("https://evil.example")), "/conta");
        assert_eq!(sanitize_next(Some("//evil.example")), "/conta");
        assert_eq!(sanitize_next(Some("/\\evil")), "/conta");
    }

    #[test]
    fn pkce_state_is_single_use() {
        let store = OAuthFlowStore::default();
        let (state, challenge) = store.start("/conta".into()).unwrap();
        assert!(!challenge.is_empty());
        let (verifier, next) = store.consume(&state).expect("primeiro uso");
        assert_eq!(next, "/conta");
        assert_eq!(BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes())), challenge);
        assert!(store.consume(&state).is_none(), "uso único");
    }
}
