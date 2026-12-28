use anyhow::{Context, Result, ensure};
use axial_rd::protocol as rd;
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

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
        let fingerprint = rd::client::peer_key(connection)?;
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
