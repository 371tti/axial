use base64::{Engine, engine::general_purpose::STANDARD};
use opaque_ke::{
    CipherSuite, ClientLogin, ClientRegistration, CredentialFinalization, CredentialRequest,
    CredentialResponse, ServerLogin, ServerRegistration, ServerSetup,
};
use rand::rngs::OsRng;
use std::io;

struct Suite;
impl CipherSuite for Suite {
    type OprfCs = opaque_ke::Ristretto255;
    type KeyExchange = opaque_ke::TripleDh<opaque_ke::Ristretto255, sha2::Sha512>;
    type Ksf = argon2::Argon2<'static>;
}

fn denied<T>(_: T) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "RD login failed")
}

pub fn username(name: &str) -> io::Result<&str> {
    if !(1..=64).contains(&name.len()) || name.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(io::Error::other(
            "RD username must be 1–64 bytes without whitespace",
        ));
    }
    Ok(name)
}

pub fn register(name: &str, password: &[u8]) -> io::Result<String> {
    let id = username(name)?.as_bytes();
    let setup = ServerSetup::<Suite>::new(&mut OsRng);
    let client = ClientRegistration::<Suite>::start(&mut OsRng, password).map_err(denied)?;
    let server = ServerRegistration::start(&setup, client.message, id).map_err(denied)?;
    let result = client
        .state
        .finish(&mut OsRng, password, server.message, Default::default())
        .map_err(denied)?;
    let record = ServerRegistration::<Suite>::finish(result.message);
    Ok(format!(
        "{name}\n{}\n{}\n",
        STANDARD.encode(setup.serialize()),
        STANDARD.encode(record.serialize())
    ))
}

pub struct Account {
    name: String,
    setup: ServerSetup<Suite>,
    record: ServerRegistration<Suite>,
}

impl Account {
    pub fn parse(text: &str) -> io::Result<Self> {
        let mut lines = text.lines();
        let name = username(lines.next().unwrap_or_default())?.to_owned();
        let mut read = || {
            STANDARD
                .decode(lines.next().unwrap_or_default())
                .map_err(denied)
        };
        let setup = ServerSetup::deserialize(&read()?).map_err(denied)?;
        let record = ServerRegistration::deserialize(&read()?).map_err(denied)?;
        Ok(Self {
            name,
            setup,
            record,
        })
    }

    pub fn verify(
        &self,
        request: &str,
        exchange: impl FnOnce(String) -> io::Result<String>,
    ) -> io::Result<()> {
        let (name, bytes) = request.split_once(' ').ok_or_else(|| denied(()))?;
        let message = CredentialRequest::deserialize(&STANDARD.decode(bytes).map_err(denied)?)
            .map_err(denied)?;
        let record = (name == self.name).then(|| self.record.clone());
        let login = ServerLogin::start(
            &mut OsRng,
            &self.setup,
            record,
            message,
            name.as_bytes(),
            Default::default(),
        )
        .map_err(denied)?;
        let answer = exchange(STANDARD.encode(login.message.serialize()))?;
        let proof = CredentialFinalization::deserialize(&STANDARD.decode(answer).map_err(denied)?)
            .map_err(denied)?;
        login
            .state
            .finish(proof, Default::default())
            .map_err(denied)?;
        Ok(())
    }
}

pub fn authenticate(
    name: &str,
    password: &[u8],
    exchange: impl FnOnce(String) -> io::Result<String>,
) -> io::Result<String> {
    let name = username(name)?;
    let login = ClientLogin::<Suite>::start(&mut OsRng, password).map_err(denied)?;
    let response = exchange(format!(
        "{name} {}",
        STANDARD.encode(login.message.serialize())
    ))?;
    let message = CredentialResponse::deserialize(&STANDARD.decode(response).map_err(denied)?)
        .map_err(denied)?;
    let result = login
        .state
        .finish(&mut OsRng, password, message, Default::default())
        .map_err(denied)?;
    Ok(STANDARD.encode(result.message.serialize()))
}
