//! [`Fetch`] por HTTP(S), com o ureq (rustls e as raízes do webpki-roots, sem depender dos
//! certificados do Windows).

use std::io::Read;
use std::time::Duration;

use crate::update::Fetch;

pub struct Http {
    base: String,
    agent: ureq::Agent,
}

impl Http {
    /// `base` é a URL da pasta do manifest (com ou sem `/` no fim).
    pub fn new(base: &str) -> Http {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .user_agent(concat!("derust-launcher/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Http {
            base: base.trim_end_matches('/').to_string(),
            agent,
        }
    }
}

impl Fetch for Http {
    fn open(&self, rel: &str) -> Result<Box<dyn Read + Send>, String> {
        let url = format!("{}/{rel}", self.base);
        let resp = self
            .agent
            .get(&url)
            .header("Cache-Control", "no-cache")
            .call()
            .map_err(|e| format!("{url}: {e}"))?;
        Ok(Box::new(resp.into_body().into_reader()))
    }
}
