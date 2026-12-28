use anyhow::{Context, Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axial_rd::protocol::{self as rd, Login};
use nix::unistd::geteuid;
use rand_core::OsRng;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub fn config_dir() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("no user configuration directory")?
        .join("axial"))
}

pub fn private_dir() -> Result<PathBuf> {
    let dir = config_dir()?.join("rd");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    let info = dir.symlink_metadata()?;
    ensure!(
        info.is_dir() && info.uid() == geteuid().as_raw() && info.mode() & 0o077 == 0,
        "{} must be a private directory owned by the current user (0700)",
        dir.display()
    );
    Ok(dir)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let mut file = File::options()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    let info = file.metadata()?;
    ensure!(
        info.is_file() && info.uid() == geteuid().as_raw() && info.mode() & 0o077 == 0,
        "{} must be a private file owned by the current user (0600)",
        path.display()
    );
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(
        path.parent()
            .context("account file needs a parent directory")?,
    )?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    if replace {
        file.persist(path)?;
    } else {
        file.persist_noclobber(path)?;
    }
    Ok(())
}

pub fn passwd(dir: &Path, user: &str) -> Result<()> {
    ensure!(
        rd::valid_name(user),
        "use 1–32 letters, digits, '-' or '_' for the RD account name"
    );
    let password = rpassword::prompt_password("New RD password: ")?;
    ensure!(
        !password.is_empty() && password.len() <= 1024,
        "password must be 1–1024 bytes"
    );
    ensure!(
        rpassword::prompt_password("Repeat password: ")? == password,
        "passwords differ"
    );
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("hashing password: {e}"))?;
    write(
        &dir.join("account"),
        format!("{user}\n{hash}\n").as_bytes(),
        true,
    )?;
    println!("Saved RD account {user}.");
    Ok(())
}

pub fn verify(dir: &Path, login: Login) -> Result<bool> {
    let raw = read(&dir.join("account"))?;
    let (name, encoded) = std::str::from_utf8(&raw)?
        .trim_end()
        .split_once('\n')
        .context("invalid account")?;
    let hash = PasswordHash::new(encoded).map_err(|_| anyhow::anyhow!("invalid password hash"))?;
    ensure!(
        hash.algorithm.as_str() == "argon2id",
        "expected an Argon2id hash"
    );
    let valid = Argon2::default()
        .verify_password(login.password.as_bytes(), &hash)
        .is_ok();
    Ok(valid && name == login.user)
}

pub fn tls(dir: &Path) -> Result<quinn::ServerConfig> {
    let key_file = dir.join("server.key");
    let cert_file = dir.join("server.crt");
    if !key_file.try_exists()? && !cert_file.try_exists()? {
        let identity = rcgen::generate_simple_self_signed(vec![rd::TLS_NAME.into()])?;
        write(&key_file, &identity.signing_key.serialize_der(), false)?;
        write(&cert_file, identity.cert.der(), false)?;
    }
    let key = PrivatePkcs8KeyDer::from(read(&key_file)?);
    let cert = CertificateDer::from(read(&cert_file)?);
    let fingerprint = rd::fingerprint(&cert)?;
    let mut config = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_protocol_versions(&[&rustls::version::TLS13])?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key.into())?;
    config.alpn_protocols = vec![rd::ALPN.to_vec()];
    println!("Server public key SHA-256  {fingerprint}");
    let mut config = quinn::ServerConfig::with_crypto(std::sync::Arc::new(
        quinn::crypto::rustls::QuicServerConfig::try_from(config)?,
    ));
    config.transport_config(rd::transport());
    Ok(config)
}
