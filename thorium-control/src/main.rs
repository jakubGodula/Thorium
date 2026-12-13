mod federation;
mod http;
mod routes;
mod scorer;
mod standards;
mod store;
mod syslog;
mod tls;
mod util;
mod ws;

use anyhow::Result;
use clap::Parser;
use http::HttpRuntime;
use std::path::PathBuf;
use std::sync::Arc;
use store::Store;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, Mutex};
use tokio_rustls::TlsAcceptor;

#[derive(Parser)]
#[command(name = "thorium-control", about = "Thorium XDR/SIEM/Inventory Control Plane")]
struct Cli {
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: String,
    #[arg(long, default_value = "data/thorium-db")]
    data_dir: PathBuf,
    #[arg(long)]
    api_key: Option<String>,
    #[arg(long)]
    webhook_url: Option<String>,
    #[arg(long, help = "Optional HTTP endpoint for external ML/ONNX ThreatScorer sidecar")]
    ml_scorer_url: Option<String>,
    #[arg(long, help = "Peer control-plane base URL for enclave federation (repeatable)")]
    federation_peer: Vec<String>,
    #[arg(long)]
    syslog_listen: Option<String>,
    #[arg(long, help = "Path to PEM certificate chain to enable native TLS 1.3")]
    tls_cert: Option<PathBuf>,
    #[arg(long, help = "Path to PEM private key (0600) for native TLS 1.3")]
    tls_key: Option<PathBuf>,
    #[arg(long, help = "Optional PEM CA bundle to enable mutual TLS (mTLS) client verification")]
    tls_client_ca: Option<PathBuf>,
    #[arg(long, default_value_t = false, help = "Require mTLS client certificates")]
    tls_require_mtls: bool,
}

fn build_tls_acceptor(cli: &Cli) -> Result<Option<TlsAcceptor>> {
    match (&cli.tls_cert, &cli.tls_key) {
        (Some(cert), Some(key)) => {
            let cfg = tls::build_tls13_server_config(
                cert,
                key,
                cli.tls_client_ca.as_deref(),
                cli.tls_require_mtls,
            )?;
            Ok(Some(TlsAcceptor::from(cfg)))
        }
        (None, None) if !cli.tls_require_mtls => Ok(None),
        _ => anyhow::bail!("both --tls-cert and --tls-key must be provided to enable TLS 1.3"),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let store = Arc::new(Mutex::new(Store::open(&cli.data_dir)?));
    let tls_acceptor = build_tls_acceptor(&cli)?;
    let (ws_tx, _) = broadcast::channel::<String>(512);
    let runtime = Arc::new(HttpRuntime {
        store: store.clone(),
        api_key: Arc::new(cli.api_key.clone()),
        webhook_url: Arc::new(cli.webhook_url.clone()),
        ml_scorer_url: Arc::new(cli.ml_scorer_url.clone()),
        federation_peers: Arc::new(cli.federation_peer.clone()),
        ws_tx: ws_tx.clone(),
    });

    if let Some(syslog_addr) = cli.syslog_listen.clone() {
        tokio::spawn(async move {
            if let Err(e) = syslog::run_syslog_udp(&syslog_addr, store, ws_tx).await {
                eprintln!("[syslog] Listener error on {syslog_addr}: {e}");
            }
        });
    }

    let listener = TcpListener::bind(&cli.listen).await?;
    let scheme = if tls_acceptor.is_some() { "https" } else { "http" };
    println!(
        "[control-plane] Listening on {scheme}://{} (data_dir={}, mtls={}, peers={})",
        cli.listen,
        cli.data_dir.display(),
        cli.tls_client_ca.is_some(),
        cli.federation_peer.len()
    );

    loop {
        let (stream, _) = listener.accept().await?;
        let rt = runtime.clone();
        let acceptor = tls_acceptor.clone();
        tokio::spawn(async move {
            let res = match acceptor {
                Some(acc) => match acc.accept(stream).await {
                    Ok(tls_stream) => http::handle_connection(tls_stream, rt).await,
                    Err(e) => Err(e.into()),
                },
                None => http::handle_connection(stream, rt).await,
            };
            if let Err(e) = res {
                eprintln!("[control-plane] HTTP error: {e}");
            }
        });
    }
}
