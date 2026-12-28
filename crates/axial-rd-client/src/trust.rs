use anyhow::{Context, Result, ensure};
use axial_rd::protocol as rd;
use rustls::{
    DigitallySignedStruct, Error, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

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

pub fn tls() -> Result<quinn::ClientConfig> {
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

pub struct HostKey {
    host: String,
    path: PathBuf,
}
impl HostKey {
    pub fn new(host: &str, port: u16) -> Result<Self> {
        ensure!(
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b)),
            "invalid host"
        );
        let host = format!("{}:{port}", host.to_ascii_lowercase());
        let dir = dirs::config_dir()
            .context("no configuration directory")?
            .join("axial/rd/hosts");
        fs::create_dir_all(&dir)?;
        let path = dir.join(host.replace(':', "+"));
        Ok(Self { host, path })
    }

    pub fn forget(&self) -> Result<()> {
        fs::remove_file(&self.path)?;
        println!("Removed saved key for {}", self.host);
        Ok(())
    }

    pub fn verify(&self, connection: &quinn::Connection) -> Result<()> {
        let chain = connection
            .peer_identity()
            .and_then(|c| c.downcast::<Vec<CertificateDer<'static>>>().ok())
            .context("missing peer certificate")?;
        let fingerprint = rd::fingerprint(chain.first().context("empty certificate chain")?)?;
        match fs::read_to_string(&self.path) {
            Ok(saved) => ensure!(
                saved.trim_end() == fingerprint,
                "server key changed for {}. Login refused. Verify the new key independently before using --forget",
                self.host
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!(
                    "First connection to {} ({})\nServer public key SHA-256  {fingerprint}",
                    self.host,
                    connection.remote_address()
                );
                eprint!("Compare with the server. Type yes to trust this key: ");
                io::stderr().flush()?;
                let mut line = String::new();
                io::stdin().read_line(&mut line)?;
                ensure!(line.trim() == "yes", "key not accepted");
                writeln!(fs::File::create_new(&self.path)?, "{fingerprint}")?;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }
}
