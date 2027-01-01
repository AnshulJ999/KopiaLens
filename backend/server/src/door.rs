//! Where KopiaLens listens: plain, or over HTTPS with a certificate it made or was given.

use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::serve::{IncomingStream, Listener};
use kopialens_state::variable;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio_rustls::server::TlsStream;
use tokio_util::either::Either;
use x509_parser::prelude::{FromDer, GeneralName, X509Certificate};

use crate::own::Own;
use crate::web;

/// How long a browser may take to agree on the encryption.
const PATIENCE: Duration = Duration::from_secs(10);

/// Who is at the other end of a connection.
#[derive(Clone, Copy)]
pub struct Peer(pub SocketAddr);

impl Connected<IncomingStream<'_, Door>> for Peer {
    fn connect_info(stream: IncomingStream<'_, Door>) -> Self {
        Peer(*stream.remote_addr())
    }
}

type Secured = Box<TlsStream<TcpStream>>;

pub enum Door {
    Plain(TcpListener),
    Secure(SocketAddr, mpsc::Receiver<(Secured, SocketAddr)>),
}

impl Door {
    pub fn secure(mut listener: TcpListener, config: Arc<ServerConfig>) -> io::Result<Door> {
        let address = listener.local_addr()?;
        let (tell, arrived) = mpsc::channel(64);
        let acceptor = TlsAcceptor::from(config);
        tokio::spawn(async move {
            while !tell.is_closed() {
                let (stream, peer) = Listener::accept(&mut listener).await;
                let (acceptor, tell) = (acceptor.clone(), tell.clone());
                // Each by itself: one that says nothing must not keep the others waiting
                tokio::spawn(async move {
                    if let Ok(Ok(stream)) = tokio::time::timeout(PATIENCE, acceptor.accept(stream)).await {
                        let _ = tell.send((Box::new(stream), peer)).await;
                    }
                });
            }
        });
        Ok(Door::Secure(address, arrived))
    }
}

impl Listener for Door {
    type Io = Either<TcpStream, Secured>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self {
            Door::Plain(listener) => {
                let (stream, peer) = Listener::accept(listener).await;
                (Either::Left(stream), peer)
            }
            Door::Secure(_, arrived) => match arrived.recv().await {
                Some((stream, peer)) => (Either::Right(stream), peer),
                None => std::future::pending().await,
            },
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        match self {
            Door::Plain(listener) => listener.local_addr(),
            Door::Secure(address, _) => Ok(*address),
        }
    }
}

/// Whether another program answers on this port here. Windows and macOS let two programs have it at once, one for all
/// of the computer's addresses and one for a single one, so that taking it says nothing.
pub fn is_taken(port: u16) -> bool {
    const PATIENCE: Duration = Duration::from_millis(400);
    #[cfg(windows)]
    {
        use socket2::{Domain, Socket, Type};
        // Windows takes long to refuse a knock. This is refused at once when anybody has the port, under any address.
        let all_to_itself = || -> io::Result<()> {
            let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
            socket.set_exclusive_address(true)?;
            socket.bind(&SocketAddr::from(([0, 0, 0, 0], port)).into())
        };
        if all_to_itself().is_ok() {
            return false;
        }
    }
    std::net::TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), PATIENCE).is_ok()
}

fn config(cert: &Path, key: &Path) -> Result<ServerConfig, String> {
    let read = |e: &dyn std::fmt::Display| e.to_string();
    let chain: Vec<CertificateDer> = CertificateDer::pem_file_iter(cert).and_then(Iterator::collect).map_err(|e| read(&e))?;
    let key = PrivateKeyDer::from_pem_file(key).map_err(|e| read(&e))?;
    let ciphers = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let config = ServerConfig::builder_with_provider(ciphers).with_safe_default_protocol_versions().map_err(|e| read(&e))?;
    let mut config = config.with_no_client_auth().with_single_cert(chain, key).map_err(|e| read(&e))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// The names and addresses this computer answers to.
fn names() -> Vec<String> {
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    let mut out = vec!["localhost".to_owned(), "127.0.0.1".to_owned(), "::1".to_owned()];
    out.extend((host.as_str(), 0).to_socket_addrs().into_iter().flatten().map(|a| a.ip().to_string()));
    out.push(host);
    out.sort_unstable();
    out.dedup();
    out
}

/// The certificate HTTPS is served with. `None`: plain HTTP. One that can't be used says so in the log and leaves
/// KopiaLens reachable without it.
pub fn certificate(own: &Own) -> Option<(PathBuf, Arc<ServerConfig>)> {
    let (cert, key) = match own.reach.https() {
        "off" => return None,
        "files" => {
            let file = |name: &str, setting: &str| variable(name).or_else(|| own.settings.get(setting).as_str().map(str::to_owned)).filter(|p| !p.is_empty()).map(PathBuf::from);
            let (Some(cert), Some(key)) = (file("KOPIALENS_HTTPS_CERT", "https_cert"), file("KOPIALENS_HTTPS_KEY", "https_key")) else {
                tracing::error!("HTTPS is set to use certificate files, but they are not set - serving plain HTTP");
                return None;
            };
            (cert, key)
        }
        _ => {
            let names = names();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            match web::certificate(&own.data.join("tls"), "kopialens", &names) {
                Ok(pair) => pair,
                Err(e) => {
                    tracing::error!("could not make an HTTPS certificate ({e}) - serving plain HTTP");
                    return None;
                }
            }
        }
    };
    match config(&cert, &key) {
        Ok(config) => Some((cert, Arc::new(config))),
        Err(e) => {
            tracing::error!("can't use the HTTPS certificate {} with key {} ({e}) - serving plain HTTP", cert.display(), key.display());
            None
        }
    }
}

/// When a certificate stops being good, in seconds since 1970.
pub fn good_until(file: &Path) -> Option<i64> {
    let der = CertificateDer::from_pem_file(file).ok()?;
    X509Certificate::from_der(&der).ok().map(|(_, c)| c.validity().not_after.timestamp())
}

/// What the settings show about the certificate in use.
pub fn about(file: &str) -> Value {
    let read = || -> Result<Value, String> {
        let der = CertificateDer::from_pem_file(file).map_err(|e| e.to_string())?;
        let (_, c) = X509Certificate::from_der(&der).map_err(|e| e.to_string())?;
        let name = |n: &GeneralName| match n {
            GeneralName::DNSName(n) => Some((*n).to_owned()),
            GeneralName::IPAddress(b) => {
                <[u8; 4]>::try_from(*b).map(|b| std::net::Ipv4Addr::from(b).to_string()).or_else(|_| <[u8; 16]>::try_from(*b).map(|b| std::net::Ipv6Addr::from(b).to_string())).ok()
            }
            _ => None,
        };
        let names: Vec<String> = c.subject_alternative_name().ok().flatten().iter().flat_map(|e| &e.value.general_names).filter_map(name).collect();
        let expires = jiff::Timestamp::from_second(c.validity().not_after.timestamp()).map_err(|e| e.to_string())?;
        let print: Vec<String> = Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect();
        Ok(json!({"subject": c.subject().to_string(), "names": names, "expires": expires.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string(), "sha256": print.join(":")}))
    };
    read().unwrap_or_else(|e| json!({"error": e}))
}
