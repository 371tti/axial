use crate::cli::{Options, endpoint};
use clap::Parser;
use rustyline::{
    Context, Editor, Helper, completion::Completer, error::ReadlineError, highlight::Highlighter,
    hint::Hinter, history::MemHistory, validate::Validator,
};

const COMMANDS: &[(&str, &str)] = &[
    ("/connect", "[HOST[:PORT]]  接続（Enter でも可）"),
    ("/server", "HOST[:PORT]    接続先だけ変更"),
    ("/settings", "               現在値と既定値を比較"),
    (
        "/benchmark",
        "[秒]           表示性能を測定（既定 10 秒、1–300 秒）",
    ),
    ("/fps", "1–120          目標 FPS"),
    ("/bitrate", "100–100000     kbps または auto"),
    ("/gop", "1–600          キーフレーム間隔"),
    ("/resolution", "WIDTHxHEIGHT|auto  接続時の解像度を指定"),
    ("/stats", "               統計表示の切り替え"),
    ("/reset", "               初期設定に戻す"),
    ("/help", "               操作一覧"),
    ("/quit", "               終了"),
];

struct Commands;
impl Helper for Commands {}
impl Validator for Commands {}
impl Highlighter for Commands {
    fn highlight_hint<'h>(&self, hint: &'h str) -> std::borrow::Cow<'h, str> {
        format!("\x1b[2m{hint}\x1b[0m").into()
    }
}

struct Suggestion(String, usize);
impl rustyline::hint::Hint for Suggestion {
    fn display(&self) -> &str {
        &self.0
    }
    fn completion(&self) -> Option<&str> {
        self.0.get(..self.1).filter(|s| !s.is_empty())
    }
}
impl Hinter for Commands {
    type Hint = Suggestion;
    fn hint(&self, line: &str, pos: usize, _: &Context<'_>) -> Option<Suggestion> {
        if pos != line.len() || !line.starts_with('/') {
            return None;
        }
        if line == "/" {
            return Some(Suggestion(
                COMMANDS
                    .iter()
                    .map(|(name, _)| format!("  {}", &name[1..]))
                    .collect(),
                0,
            ));
        }
        COMMANDS.iter().find_map(|(name, usage)| {
            let rest = format!("{name} ").strip_prefix(line)?.to_owned();
            Some(Suggestion(format!("{rest}  {}", usage.trim()), rest.len()))
        })
    }
}
impl Completer for Commands {
    type Candidate = String;
    fn complete(
        &self,
        line: &str,
        pos: usize,
        _: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<String>)> {
        Ok((
            0,
            COMMANDS
                .iter()
                .filter(|(name, _)| name.starts_with(&line[..pos]))
                .map(|(name, _)| format!("{name} "))
                .collect(),
        ))
    }
}

fn settings(o: &Options) {
    let defaults = Options::parse_from(["axial-rd-client"]);
    println!(
        "\n  設定          {:<24}既定値              変更方法",
        "現在値"
    );
    for (name, current, default, command) in [
        (
            "接続先    ",
            o.addr.clone(),
            defaults.addr,
            "/server HOST[:PORT]",
        ),
        (
            "目標 FPS  ",
            o.fps.to_string(),
            defaults.fps.to_string(),
            "/fps 1–120",
        ),
        (
            "映像 kbps ",
            o.bitrate.map_or("auto".into(), |v| v.to_string()),
            "auto".into(),
            "/bitrate auto | 100–100000",
        ),
        (
            "GOP 長    ",
            o.gop.to_string(),
            defaults.gop.to_string(),
            "/gop 1–600",
        ),
        (
            "解像度    ",
            o.resolution
                .map_or_else(|| "auto".into(), |(w, h)| format!("{w}x{h}")),
            "auto".into(),
            "/resolution WIDTHxHEIGHT|auto",
        ),
        (
            "統計表示  ",
            if o.stats { "ON" } else { "OFF" }.into(),
            "OFF".into(),
            "/stats",
        ),
    ] {
        let mark = if current == default { " " } else { "*" };
        println!("  {name} {mark}  {current:<21}{default:<20}{command}");
    }
    println!(
        "  * 変更済み  ·  auto は解像度と FPS から決定（上限 12000 kbps）  ·  /reset で初期化\n"
    );
}

fn status(o: &Options) {
    let rate = o
        .bitrate
        .map_or_else(|| "auto".into(), |v| format!("{v} kbps"));
    let stats = if o.stats { "ON" } else { "OFF" };
    println!(
        "  {}  ·  {} fps  ·  {}  ·  GOP {}  ·  解像度 {}  ·  統計 {stats}",
        o.addr,
        o.fps,
        rate,
        o.gop,
        o.resolution
            .map_or_else(|| "auto".into(), |(w, h)| format!("{w}x{h}"))
    );
}

pub fn start(mut options: Options) -> Result<(), Box<dyn std::error::Error>> {
    let mut editor = Editor::<Commands, MemHistory>::new()?;
    editor.set_helper(Some(Commands));
    println!(
        "\n  ◆ Axial RD  v{}    AV1  /  暗号化なし・信頼できるネットワーク専用",
        env!("CARGO_PKG_VERSION")
    );
    println!(
        "  接続先を入力 または Enter で接続  ·  / で一覧  ·  Tab 補完  ·  ↑ 履歴  ·  Ctrl+D 終了"
    );
    println!("  /settings 設定一覧  ·  /benchmark 表示性能  ·  Ctrl+Shift+Esc で切断\n");
    status(&options);
    loop {
        let line = match editor.readline("› ") {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let line = line.trim();
        editor.add_history_entry(line)?;
        let (cmd, value) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(c, v)| (c, v.trim()));
        match cmd {
            "/quit" | "/q" => return Ok(()),
            "/" | "/help" | "?" => {
                for (name, usage) in COMMANDS {
                    println!("  {name:<11} {usage}");
                }
                println!("  例  /fps 60  →  /bitrate 12000  →  workstation:7410");
            }
            "/settings" if value.is_empty() => {
                settings(&options);
                continue;
            }
            "/server" => match endpoint(value) {
                Ok(addr) => options.addr = addr,
                Err(e) => eprintln!("  {e}"),
            },
            "/benchmark" => {
                let seconds = if value.is_empty() { "10" } else { value };
                let Ok(args) = Options::try_parse_from(["axial-rd-client", "--benchmark", seconds])
                else {
                    eprintln!("  /benchmark には 1〜300 の秒数を指定してください。");
                    continue;
                };
                options.benchmark = args.benchmark;
                if let Err(e) = crate::run(&options) {
                    eprintln!("  計測終了 · {e}");
                }
                options.benchmark = None;
            }
            "/reset" => options = Options::parse_from(["axial-rd-client"]),
            "/stats" if value.is_empty() => options.stats = !options.stats,
            "/bitrate" if value == "auto" => options.bitrate = None,
            "/resolution" if value == "auto" => options.resolution = None,
            "/resolution" => match crate::cli::resolution(value) {
                Ok(resolution) => options.resolution = Some(resolution),
                Err(error) => eprintln!("  {error}"),
            },
            "/fps" | "/bitrate" | "/gop" => {
                match Options::try_parse_from([
                    "axial-rd-client",
                    &format!("--{}", &cmd[1..]),
                    value,
                ]) {
                    Ok(o) if cmd == "/fps" => options.fps = o.fps,
                    Ok(o) if cmd == "/gop" => options.gop = o.gop,
                    Ok(o) => options.bitrate = o.bitrate,
                    Err(e) => eprintln!("  {}", e.to_string().lines().next().unwrap_or_default()),
                }
            }
            c if c.starts_with('/') && c != "/connect" => {
                eprintln!("  不明な操作です。/help で一覧を表示します。");
            }
            _ => {
                let target = if cmd == "/connect" { value } else { line };
                if !target.is_empty() {
                    match endpoint(target) {
                        Ok(addr) => options.addr = addr,
                        Err(e) => {
                            eprintln!("  {e}");
                            continue;
                        }
                    }
                }
                if let Err(e) = crate::run(&options) {
                    eprintln!("  接続終了 · {e}");
                }
                println!("\n  Enter で再接続  ·  接続先を入力して変更  ·  /quit で終了");
            }
        }
        status(&options);
    }
}
