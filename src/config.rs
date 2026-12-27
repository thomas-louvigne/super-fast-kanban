use std::{net::SocketAddr, path::PathBuf};

/// Collaborative text server (markdown / org-mode).
#[derive(clap::Parser, Clone, Debug)]
#[command(version)]
pub struct Config {
    /// Address to listen on.
    #[arg(long, env = "FK_BIND", default_value = "127.0.0.1:3000")]
    pub bind: SocketAddr,
    /// Directory holding the documents.
    #[arg(long, env = "FK_DATA_DIR", default_value = "data")]
    pub data_dir: PathBuf,
    /// Public base URL, used to build document links. Defaults to http://<bind>.
    /// With https, the identity cookie is marked Secure.
    #[arg(long, env = "FK_PUBLIC_URL")]
    pub public_url: Option<String>,
    /// Read the client IP from X-Forwarded-For. Only enable behind a reverse proxy.
    #[arg(long, env = "FK_TRUST_PROXY")]
    pub trust_proxy: bool,
    /// Maximum text size accepted by the REST API, in bytes. The full
    /// collaborative state of a document may use up to four times this.
    #[arg(long, env = "FK_MAX_DOC_BYTES", default_value_t = 1024 * 1024)]
    pub max_doc_bytes: usize,
    /// Maximum simultaneous connections per document.
    #[arg(long, env = "FK_MAX_CONNS_PER_DOC", default_value_t = 100)]
    pub max_conns_per_doc: usize,
    /// Maximum simultaneous WebSocket connections for the whole server.
    #[arg(long, env = "FK_MAX_CONNS", default_value_t = 1000)]
    pub max_conns: usize,
    /// Maximum simultaneous WebSocket connections per IP.
    #[arg(long, env = "FK_MAX_CONNS_PER_IP", default_value_t = 100)]
    pub max_conns_per_ip: usize,
    /// Total size of the data directory, in bytes, above which no document can
    /// be created. Existing ones can still be edited.
    #[arg(long, env = "FK_MAX_TOTAL_BYTES", default_value_t = 10 * 1024 * 1024 * 1024)]
    pub max_total_bytes: u64,
    /// HTTP requests (including WebSocket handshakes) per minute and per IP.
    #[arg(long, env = "FK_REQUESTS_PER_MIN", default_value_t = 300)]
    pub requests_per_min: u32,
    /// Document creations per minute and per IP.
    #[arg(long, env = "FK_CREATIONS_PER_MIN", default_value_t = 10)]
    pub creations_per_min: u32,
    /// Document creations and name changes per day and per IP.
    #[arg(long, env = "FK_CREATIONS_PER_DAY", default_value_t = 200)]
    pub creations_per_day: u32,
}

impl Config {
    pub fn base_url(&self) -> String {
        match &self.public_url {
            Some(url) => url.trim_end_matches('/').to_owned(),
            None => format!("http://{}", self.bind),
        }
    }

    pub fn max_state_bytes(&self) -> usize {
        self.max_doc_bytes * 4
    }
}
