//! Development TLS: the node's self-signed certificate, kept in a file or fresh, and the client config that trusts one.

use std::io;
use std::path::Path;
use std::sync::Arc;

use civbb_protocol::ALPN;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::rustls::pki_types::pem::PemObject;
use quinn::rustls::pki_types::{CertificateDer, PrivateKeyDer};
use quinn::rustls::{self, RootCertStore};

use crate::secret;

/// The name the development certificate is issued to; clients connect with it as the server name.
pub const SERVER_NAME: &str = "localhost";

fn tls() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A new self-signed certificate for [`SERVER_NAME`] and its private key, both as PEM.
fn issue() -> io::Result<String> {
    let issued = rcgen::generate_simple_self_signed(vec![SERVER_NAME.into()]).map_err(io::Error::other)?;
    Ok(issued.cert.pem() + &issued.signing_key.serialize_pem())
}

/// The node's certificate and a server config presenting it with the protocol's ALPN. It is the one in the file `identity`,
/// which is made if there is none, so that a certificate handed to friends stays right (ADR 0181); without a file it is a
/// new one.
pub fn server_config(identity: Option<&Path>) -> io::Result<(CertificateDer<'static>, quinn::ServerConfig)> {
    let named = |e: String| match identity {
        Some(path) => io::Error::other(format!("{}: {e}", path.display())),
        None => io::Error::other(e),
    };
    let pem = match identity {
        Some(path) => secret::kept(path, issue).map_err(|e| named(e.to_string()))?,
        None => issue()?,
    };
    let damaged = |e| named(format!("{e:?}; without the file the node makes a new certificate"));
    let certificate = CertificateDer::from_pem_slice(pem.as_bytes()).map_err(damaged)?;
    let key = PrivateKeyDer::from_pem_slice(pem.as_bytes()).map_err(damaged)?;
    let mut config = rustls::ServerConfig::builder_with_provider(tls())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(vec![certificate.clone()], key)
        .map_err(io::Error::other)?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicServerConfig::try_from(config).map_err(io::Error::other)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    server.transport_config(Arc::new(crate::connection::transport()));
    Ok((certificate, server))
}

/// A client config that trusts only `certificate` and speaks the protocol's ALPN.
pub fn client_config(certificate: CertificateDer<'static>) -> io::Result<quinn::ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.add(certificate).map_err(io::Error::other)?;
    let mut config = rustls::ClientConfig::builder_with_provider(tls())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![ALPN.to_vec()];
    let crypto = QuicClientConfig::try_from(config).map_err(io::Error::other)?;
    Ok(quinn::ClientConfig::new(Arc::new(crypto)))
}
