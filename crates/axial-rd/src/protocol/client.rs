//! Desktop and Android clients must approve the peer key before sending Login.
use super::{self as rd, Reply, receive};
use anyhow::{Context, Result, bail};
use rustls::{
    DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::lookup_host, time::timeout};
// A TLS handshake proves possession of the key. Login remains unavailable
// until the peer key from this connection has been pinned or approved.
#[derive(Debug)]
struct ServerKey;
impl ServerCertVerifier for ServerKey {
    fn verify_server_cert(
        &self,
        end: &CertificateDer<'_>,
        chain: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let mut roots = rustls::RootCertStore::empty();
        roots.add(end.clone().into_owned())?;
        rustls::client::WebPkiServerVerifier::builder_with_provider(
            Arc::new(roots),
            rustls::crypto::aws_lc_rs::default_provider().into(),
        )
        .build()
        .map_err(|e| Error::General(e.to_string()))?
        .verify_server_cert(end, chain, name, ocsp, now)
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 required".into()))
    }

    fn verify_tls13_signature(
        &self,
        msg: &[u8],
        cert: &CertificateDer<'_>,
        sig: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(
            msg,
            cert,
            sig,
            &rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn tls() -> Result<quinn::ClientConfig> {
    let mut config = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(ServerKey))
    .with_no_client_auth();
    config.alpn_protocols = vec![rd::ALPN.to_vec()];
    let mut config = quinn::ClientConfig::new(Arc::new(
        quinn::crypto::rustls::QuicClientConfig::try_from(config)?,
    ));
    config.transport_config(rd::transport());
    Ok(config)
}

pub async fn connect(host: &str, port: u16) -> Result<(quinn::Endpoint, quinn::Connection)> {
    let mut last = None;
    for addr in lookup_host((host, port)).await? {
        let bind: SocketAddr = if addr.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        }
        .parse()?;
        let mut endpoint = quinn::Endpoint::client(bind)?;
        endpoint.set_default_client_config(tls()?);
        match timeout(
            Duration::from_secs(8),
            endpoint.connect(addr, rd::TLS_NAME)?,
        )
        .await
        {
            Ok(Ok(connection)) => return Ok((endpoint, connection)),
            Ok(Err(e)) => last = Some(format!("{addr}: {e}")),
            Err(_) => last = Some(format!("no response from {addr} over UDP")),
        }
    }
    bail!(
        "{}",
        last.unwrap_or_else(|| format!("no address for {host}"))
    )
}

pub async fn reply(rx: &mut quinn::RecvStream) -> Result<Reply> {
    match timeout(Duration::from_secs(15), receive(rx)).await?? {
        Reply::Error(e) => bail!("server: {e}"),
        other => Ok(other),
    }
}

pub fn peer_key(connection: &quinn::Connection) -> Result<String> {
    let chain = connection
        .peer_identity()
        .and_then(|c| c.downcast::<Vec<CertificateDer<'static>>>().ok())
        .context("missing peer certificate")?;
    rd::fingerprint(chain.first().context("empty certificate chain")?)
}
