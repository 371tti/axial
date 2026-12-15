use axial_rd_protocol::login::{self, Account};
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};

fn path() -> io::Result<PathBuf> {
    let dir = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::other("set XDG_CONFIG_HOME or HOME"))?;
    Ok(dir.join("axial/rd.account"))
}

pub fn load() -> io::Result<Account> {
    match fs::read_to_string(path()?) {
        Ok(text) => Account::parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound && io::stdin().is_terminal() => {
            eprint!("初回登録 · RD ユーザー名: ");
            let mut name = String::new();
            io::stdin().read_line(&mut name)?;
            save(name.trim())?;
            Account::parse(&fs::read_to_string(path()?)?)
        }
        Err(e) => Err(io::Error::new(
            e.kind(),
            format!("RD account: {e}. Run axial-rd-server passwd USER"),
        )),
    }
}

pub fn save(name: &str) -> io::Result<()> {
    login::username(name)?;
    let password = rpassword::prompt_password("RD 専用パスワード（12文字以上）: ")?;
    if password.chars().count() < 12 || password != rpassword::prompt_password("確認: ")? {
        return Err(io::Error::other("password too short or mismatched"));
    }
    let record = login::register(name, password.as_bytes())?;
    let path = path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(record.as_bytes())?;
    file.sync_all()?;
    fs::rename(tmp, path)?;
    eprintln!("RD ユーザー {name} を登録しました。起動中のサーバーには再起動後に反映されます。");
    Ok(())
}
