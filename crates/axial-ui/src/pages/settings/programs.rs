//! Keep partial commands and key changes in the dialog until they form one valid edit.
use super::*;
use anti_webui_md3e::components::{TextFieldStyle, dialog};
use axial_config::{KeyAction, Media};

const MEDIA: [(Media, &str); 10] = [
    (Media::VolumeUp, "Volume up"),
    (Media::VolumeDown, "Volume down"),
    (Media::Mute, "Mute audio"),
    (Media::MicMute, "Mute mic"),
    (Media::PlayPause, "Play/pause"),
    (Media::Previous, "Previous"),
    (Media::Next, "Next"),
    (Media::Play, "Play"),
    (Media::Pause, "Pause"),
    (Media::Stop, "Stop"),
];

#[derive(Clone, Copy)]
enum Apps {
    SingleSeat,
    Shell,
    Clipboard,
}

impl Apps {
    fn title(self) -> &'static str {
        match self {
            Self::SingleSeat => "Single-seat compatibility",
            Self::Shell => "Trusted shell helpers",
            Self::Clipboard => "Clipboard access",
        }
    }

    fn paths(self, p: &Preferences) -> &[PathBuf] {
        match self {
            Self::SingleSeat => &p.single_seat_apps,
            Self::Shell => &p.shell_helpers,
            Self::Clipboard => &p.clipboard_helpers,
        }
    }

    fn paths_mut(self, p: &mut Preferences) -> &mut Vec<PathBuf> {
        match self {
            Self::SingleSeat => &mut p.single_seat_apps,
            Self::Shell => &mut p.shell_helpers,
            Self::Clipboard => &mut p.clipboard_helpers,
        }
    }
}

#[derive(Clone)]
enum Item {
    Shell,
    Terminal,
    Screenshot,
    App(Apps, Option<usize>),
    Command(Option<String>),
    Palette(Option<String>),
}

type Selection = Signal<Option<Item>>;

fn format_command(args: &[String]) -> String {
    // The editor can open a file that the WM has rejected.
    shlex::Quoter::new()
        .allow_nul(true)
        .join(args.iter().map(String::as_str))
        .expect("all strings allowed for display")
}

fn parse_command(line: &str) -> Result<Vec<String>, String> {
    let args = shlex::split(line).ok_or("Finish the quote or escape at the end of the command.")?;
    if args.first().is_none_or(|arg| arg.trim().is_empty()) {
        return Err("Enter an executable name or path.".into());
    }
    if line.contains('\0') {
        return Err("Remove the NUL character from this command.".into());
    }
    Ok(args)
}

impl Item {
    fn has_shortcut(&self) -> bool {
        matches!(self, Self::Terminal | Self::Command(_) | Self::Palette(_))
    }

    fn key(&self) -> Option<&str> {
        match self {
            Self::Command(key) | Self::Palette(key) => key.as_deref(),
            _ => None,
        }
    }

    fn remove(&self, p: &mut Preferences) {
        match self {
            Self::App(kind, Some(index)) => {
                kind.paths_mut(p).remove(*index);
            }
            Self::Command(Some(key)) => {
                p.shortcuts.commands.remove(key);
            }
            Self::Palette(Some(key)) => {
                p.shortcuts.wmc.remove(key);
            }
            _ => {}
        }
    }

    fn apply(
        &self,
        p: &mut Preferences,
        key: &str,
        value: &str,
        action: Action,
        media: Media,
    ) -> Result<(), String> {
        let key = key.trim();
        if self.has_shortcut() && key.is_empty() {
            return Err("Enter a shortcut.".into());
        }
        if self.key().is_some() {
            self.remove(p);
        }
        // Map insertion would silently replace an identical key. The WM checks
        // aliases and conflicts across actions after the replacement is built.
        let taken = match self {
            Self::Command(_) => p.shortcuts.commands.contains_key(key),
            Self::Palette(_) => p.shortcuts.wmc.contains_key(key),
            _ => false,
        };
        if taken {
            return Err(format!("{key} is already assigned. Edit its row instead."));
        }
        match self {
            Self::Shell => {
                p.shell = if value.trim().is_empty() {
                    if !p.shell_helpers.is_empty() {
                        return Err(
                            "Remove trusted shell helpers before clearing the shell.".into()
                        );
                    }
                    Vec::new()
                } else {
                    parse_command(value)?
                }
            }
            Self::App(kind, index) => {
                let path = PathBuf::from(value);
                if !path.is_absolute() {
                    return Err("Enter the full path to the executable.".into());
                }
                let apps = kind.paths_mut(p);
                if apps
                    .iter()
                    .position(|app| app == &path)
                    .is_some_and(|i| Some(i) != *index)
                {
                    return Err("This application is already listed.".into());
                }
                match index {
                    Some(i) => apps[*i] = path,
                    None => apps.push(path),
                }
            }
            Self::Terminal => {
                p.terminal = parse_command(value)?;
                p.shortcuts.terminal = key.into();
            }
            Self::Screenshot => {
                p.shortcuts.screenshot_editor = if value.trim().is_empty() {
                    Vec::new()
                } else {
                    parse_command(value)?
                }
            }
            Self::Command(_) => {
                let binding = match action {
                    Action::Launch => Some(KeyAction::Launch(parse_command(value)?)),
                    Action::Media => Some(KeyAction::Media(media)),
                    Action::Unbind => None,
                };
                p.shortcuts.commands.insert(key.into(), binding);
            }
            Self::Palette(_) => {
                p.shortcuts.wmc.insert(key.into(), value.into());
            }
        }
        p.shortcuts.validate()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Launch,
    Media,
    Unbind,
}

fn media_label(value: Media) -> &'static str {
    MEDIA
        .into_iter()
        .find(|(action, _)| *action == value)
        .expect("known media action")
        .1
}

pub(super) fn section(draft: Draft, page: Page, dialog_height: Signal<f32>) -> Div {
    let selected = signal(None);
    div()
        .flex()
        .flex_col()
        .child(dyn_view(move || list(draft, selected, page)))
        .child(dialog(
            move || selected.get().is_some(),
            move || selected.set(None),
            move || editor(dialog_body(dialog_height), draft, selected),
        ))
}

fn list(draft: Draft, selected: Selection, page: Page) -> Div {
    let p = draft.get();
    let s = &p.shortcuts;
    let edit = |item: Item, icon, label: &str, detail: String, key: &str, restore: Option<Div>| {
        let interaction = Interaction::new();
        let name = row()
            .flex_1()
            .min_w(164.)
            .gap(12_f32)
            .children((page == Page::Programs).then(|| sized_icon(icon, 22.)))
            .child(
                description(label, detail)
                    .min_w(0.)
                    .overflow_clip()
                    .whitespace_nowrap(),
            );
        let mut actions = row().gap(12_f32);
        if !key.is_empty() {
            actions = actions.child(
                div()
                    .flex_none()
                    .rounded(8_f32)
                    .px(10_f32)
                    .py(6_f32)
                    .text_size(13_f32)
                    .dyn_style(|s| s.bg(color_scheme().surface_container_highest))
                    .child(key.replace('+', " + ")),
            );
        }
        let actions = actions
            .child(div().w(32.).flex_none().children(restore))
            .child(
                row()
                    .w(52.)
                    .flex_none()
                    .justify_center()
                    .child(sized_icon(icons::EDIT, 20.)),
            );
        field_row()
            .cursor(CursorIcon::Pointer)
            .focusable()
            .interaction(interaction)
            .dyn_style(move |s| {
                if interaction.focus_visible() || interaction.hovered() {
                    s.bg(color_scheme().surface_container_high)
                } else {
                    s
                }
            })
            .child(name)
            .child(actions)
            .on_click(move |_| selected.set(Some(item.clone())))
    };
    let add_header = |title, item: Item, restore| {
        wrap(12.)
            .pr(INSET)
            .child(heading(title).flex_1().min_w(190.))
            .children(
                matches!(item, Item::App(Apps::Shell | Apps::Clipboard, _)).then(restart_badge),
            )
            .child(restore)
            .child(
                styled_button("Add", ButtonStyle::tonal().icon(icons::ADD))
                    .on_click(move |_| selected.set(Some(item.clone()))),
            )
    };
    let apps = |kind: Apps, icon, hint| {
        let section = column(12.)
            .child(add_header(
                kind.title(),
                Item::App(kind, None),
                reset(
                    draft,
                    move |p, d| kind.paths(p) != kind.paths(d),
                    move |p, d| *kind.paths_mut(p) = kind.paths(d).to_vec(),
                ),
            ))
            .child(caption(hint).px(INSET));
        let paths = kind.paths(&p);
        section.children((!paths.is_empty()).then(|| {
            rows().children(paths.iter().enumerate().map(|(i, path)| {
                edit(
                    Item::App(kind, Some(i)),
                    icon,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    path.display().to_string(),
                    "",
                    None,
                )
            }))
        }))
    };
    if page == Page::Session {
        let startup = rows()
            .child(edit(
                Item::Shell,
                icons::TERMINAL,
                "Desktop shell",
                if p.shell.is_empty() {
                    "None · Set a shell to manage trusted helpers".into()
                } else {
                    format_command(&p.shell)
                },
                "",
                Some(reset(
                    draft,
                    |p, _| !p.shell.is_empty() && p.shell_helpers.is_empty(),
                    |p, _| p.shell.clear(),
                )),
            ))
            .child(card().rounded(5_f32).child(toggle(
                draft,
                "X11 applications",
                "Start Xwayland at login (package required).",
                |p| p.xwayland,
                |p, v| p.xwayland = v,
            )))
            .child(card().rounded(5_f32).child(toggle(
                draft,
                "Application title bars",
                "Ask apps to draw their window decorations.",
                |p| p.decorations == axial_config::Decorations::Client,
                |p, on| {
                    p.decorations = if on {
                        axial_config::Decorations::Client
                    } else {
                        axial_config::Decorations::None
                    }
                },
            )));
        let shell_helpers = !p.shell.is_empty() || !p.shell_helpers.is_empty();
        return column(24.)
            .child(startup_section("Desktop integration", startup))
            .children(shell_helpers.then(|| {
                apps(
                    Apps::Shell,
                    icons::APPS,
                    "Only direct children of your shell can receive shell privileges.",
                )
            }))
            .child(apps(
                Apps::Clipboard,
                icons::CONTENT_PASTE,
                "Only grant clipboard access to apps you trust.",
            ));
    }
    let mut defaults = rows().child(edit(
        Item::Terminal,
        icons::TERMINAL,
        "Terminal",
        format_command(&p.terminal),
        &s.terminal,
        Some(reset(
            draft,
            |p, d| p.terminal != d.terminal || p.shortcuts.terminal != d.shortcuts.terminal,
            |p, d| {
                p.terminal.clone_from(&d.terminal);
                p.shortcuts.terminal.clone_from(&d.shortcuts.terminal);
            },
        )),
    ));
    let overridden = s.commands.keys().any(|k| {
        matches!(
            k.to_ascii_lowercase().as_str(),
            "print" | "sysrq" | "key_print" | "key_sysrq"
        )
    });
    defaults = defaults.child(edit(
        Item::Screenshot,
        icons::SCREENSHOT_MONITOR,
        "Screenshot editor",
        if s.screenshot_editor.is_empty() {
            "Save PNG directly".into()
        } else {
            format_command(&s.screenshot_editor)
        },
        "Print Screen",
        Some(reset(
            draft,
            |p, d| p.shortcuts.screenshot_editor != d.shortcuts.screenshot_editor,
            |p, d| {
                p.shortcuts
                    .screenshot_editor
                    .clone_from(&d.shortcuts.screenshot_editor)
            },
        )),
    ));
    let launch = column(12.).child(add_header(
        "Launch and media keys",
        Item::Command(None),
        reset(
            draft,
            |p, d| p.shortcuts.commands != d.shortcuts.commands,
            |p, d| p.shortcuts.commands.clone_from(&d.shortcuts.commands),
        ),
    ));
    let mut commands = rows();
    for (key, action) in &s.commands {
        let (icon, title, detail) = match action {
            Some(KeyAction::Launch(args)) => {
                (icons::APPS, format_command(args), "Launch application")
            }
            Some(KeyAction::Media(action)) => (
                icons::VOLUME_UP,
                media_label(*action).into(),
                "Media control",
            ),
            None => (
                icons::BLOCK,
                "Unbound".into(),
                "Built-in key action disabled",
            ),
        };
        commands = commands.child(edit(
            Item::Command(Some(key.clone())),
            icon,
            &title,
            detail.into(),
            key,
            None,
        ));
    }
    if s.commands.is_empty() {
        commands = caption("No custom shortcuts. Dedicated media keys use their default actions.")
            .px(INSET);
    }
    let palette_header = add_header(
        "Command palette",
        Item::Palette(None),
        reset(
            draft,
            |p, d| p.shortcuts.wmc != d.shortcuts.wmc,
            |p, d| p.shortcuts.wmc.clone_from(&d.shortcuts.wmc),
        ),
    );
    let mut palette = rows();
    for (key, initial) in &s.wmc {
        let title = if initial.is_empty() {
            "Empty prompt".into()
        } else {
            format!("{initial}▏")
        };
        palette = palette.child(edit(
            Item::Palette(Some(key.clone())),
            icons::KEYBOARD_COMMAND_KEY,
            &title,
            "Open command palette".into(),
            key,
            None,
        ));
    }
    if s.wmc.is_empty() {
        palette = caption("Add a shortcut to open the command palette.").px(INSET);
    }
    column(24.)
        .child(
            super::section("Default applications", defaults).children(overridden.then(|| {
                caption(
                    "Custom Print Screen shortcuts below bypass the built-in screenshot editor.",
                )
                .px(INSET)
            })),
        )
        .child(launch.child(commands))
        .child(column(12.).child(palette_header).child(palette))
        .child(apps(
            Apps::SingleSeat,
            icons::KEYBOARD,
            "Add an app such as Konsole if typing or IME conversion only works locally. \
             Apply changes and restart the app. It will see just one seat at a time.",
        ))
}

fn editor(body: Div, draft: Draft, selected: Selection) -> Div {
    let item = selected.get_untracked().expect("open dialog");
    let original = draft.values.get_untracked().expect("loaded settings");
    let s = &original.shortcuts;
    let mut initial = Action::Launch;
    let mut media = Media::VolumeUp;
    let (title, value) = match &item {
        Item::Shell => ("Desktop shell", format_command(&original.shell)),
        Item::App(kind, index) => (
            kind.title(),
            index
                .map(|i| kind.paths(&original)[i].display().to_string())
                .unwrap_or_default(),
        ),
        Item::Terminal => ("Terminal", format_command(&original.terminal)),
        Item::Screenshot => ("Screenshot editor", format_command(&s.screenshot_editor)),
        Item::Palette(key) => (
            "Command palette",
            key.as_ref().map(|k| s.wmc[k].clone()).unwrap_or_default(),
        ),
        Item::Command(key) => {
            let line = match key.as_ref().map(|k| &s.commands[k]) {
                Some(Some(KeyAction::Launch(args))) => format_command(args),
                Some(Some(KeyAction::Media(action))) => {
                    initial = Action::Media;
                    media = *action;
                    String::new()
                }
                Some(None) => {
                    initial = Action::Unbind;
                    String::new()
                }
                None => String::new(),
            };
            ("Launch and media keys", line)
        }
    };
    let key = signal(match item {
        Item::Terminal => s.terminal.clone(),
        _ => item.key().unwrap_or_default().to_owned(),
    });
    let command = signal(value);
    let action = signal(initial);
    let media = signal(media);
    let error = signal(String::new());
    let mut body = body.child(div().text_size(22_f32).mb(6_f32).child(title));
    if matches!(
        item,
        Item::Shell | Item::App(Apps::Shell | Apps::Clipboard, _)
    ) {
        body = body.child(row().child(restart_badge()));
    }
    if item.has_shortcut() {
        body = body.child(
            wrap(12.)
                .child(
                    text_field(
                        key,
                        TextFieldStyle::new()
                            .label("Shortcut")
                            .placeholder("Mod+E, F13 or BTN_SIDE"),
                    )
                    .flex_1()
                    .min_w(196.),
                )
                .child(input::record_button(
                    move || Some(draft.get().shortcuts.modifier.clone()),
                    error,
                    move |v| {
                        key.set(v);
                        error.set(String::new());
                        Ok(())
                    },
                )),
        );
    }
    if matches!(item, Item::Command(_)) {
        body = body.child(group(
            [
                (Action::Launch, "Launch"),
                (Action::Media, "Media"),
                (Action::Unbind, "Unbind"),
            ],
            move |mode| action.get() == mode,
            move |mode| action.set_if_changed(mode),
        ));
    }
    let (label, hint) = match item {
        Item::Shell => ("Startup command", "Leave blank for no shell."),
        Item::App(..) => (
            "Executable path",
            "Paste the path from WMC info or search by name. Use the app itself, without quotes or arguments.",
        ),
        Item::Palette(_) => (
            "Initial text",
            "Leave blank for an empty prompt. Presets include a trailing space.",
        ),
        Item::Screenshot => (
            "Editor command",
            "The editor reads PNG from stdin. Leave blank to save directly.",
        ),
        _ => (
            "Command",
            "Quote spaces and leading # signs. Commands run without a shell.",
        ),
    };
    let suggest = matches!(item, Item::Shell | Item::Command(_) | Item::App(..));
    let absolute = matches!(item, Item::App(..));
    let choices = presets(&item);
    body = body.child(dyn_view(move || match action.get() {
        Action::Media => group(
            MEDIA,
            move |key| media.get() == key,
            move |key| media.set(key),
        ),
        Action::Unbind => div()
            .child("Disable the default action for this key. Remove the binding to restore it."),
        Action::Launch => {
            let mut fields = column(8.)
                .child(text_field(command, TextFieldStyle::new().label(label)).w_full())
                .child(caption(hint));
            if suggest {
                fields = fields.child(suggestions(command, absolute));
            }
            if !choices.is_empty() {
                let mut buttons = wrap(4.);
                for &(name, cmd) in &choices {
                    buttons =
                        buttons.child(text_button(name).on_click(move |_| command.set(cmd.into())));
                }
                fields = fields.child(buttons);
            }
            fields
        }
    }));
    let can_remove = item.key().is_some() || matches!(item, Item::App(_, Some(_)));
    let finish = Rc::new(move |remove: bool| {
        if draft.get() != original {
            error.set("Settings changed. Cancel and reopen this entry.".into());
            return;
        }
        let mut next = (*original).clone();
        if remove {
            item.remove(&mut next);
        } else if let Err(e) = item.apply(
            &mut next,
            &key.get(),
            &command.get(),
            action.get(),
            media.get(),
        ) {
            error.set(e);
            return;
        }
        draft.change(|p| *p = next);
        selected.set(None);
    });
    let mut actions = row().gap(8_f32);
    if can_remove {
        let finish = finish.clone();
        actions = actions.child(
            text_button("Remove")
                .dyn_style(|s| s.text_color(color_scheme().error))
                .on_click(move |_| finish(true)),
        );
    }
    body.child(
        div()
            .text_size(13_f32)
            .dyn_style(|s| s.text_color(color_scheme().error))
            .child(text(move || error.get())),
    )
    .child(
        actions
            .child(div().flex_1())
            .child(text_button("Cancel").on_click(move |_| selected.set(None)))
            .child(styled_button("Apply", ButtonStyle::filled()).on_click(move |_| finish(false))),
    )
}

fn presets(item: &Item) -> Vec<(&'static str, &'static str)> {
    let apps: &[_] = match item {
        Item::Shell => &[("None", "", ""), ("DMS", "dms", "dms run")],
        Item::Terminal => &[
            ("Konsole", "konsole", "konsole --separate"),
            ("Alacritty", "alacritty", "alacritty"),
            ("Kitty", "kitty", "kitty"),
            ("Ghostty", "ghostty", "ghostty"),
            ("Foot", "foot", "foot"),
            ("WezTerm", "wezterm", "wezterm start"),
            ("GNOME Terminal", "gnome-terminal", "gnome-terminal"),
        ],
        Item::Screenshot => &[
            ("Save directly", "", ""),
            ("Satty", "satty", "satty --filename -"),
            ("Swappy", "swappy", "swappy -f -"),
            (
                "Spectacle",
                "spectacle",
                "env QT_QPA_PLATFORM=xcb spectacle --new-instance --edit-existing /dev/stdin",
            ),
        ],
        Item::Palette(_) => {
            return vec![
                ("Empty", ""),
                ("Move", "move "),
                ("Call", "call "),
                ("Resize", "resize "),
                ("Place", "place "),
                ("Info", "info "),
            ];
        }
        Item::Command(_) | Item::App(..) => return Vec::new(),
    };
    apps.iter()
        .filter(|(_, bin, _)| bin.is_empty() || installed(bin))
        .map(|&(label, _, command)| (label, command))
        .collect()
}

pub(super) fn installed(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| executable(&dir.join(bin))))
}

fn executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

// Suggest executable names only. The configured command may also be a path or
// a program that will only be available in a future session.
fn suggestions(command: Signal<String>, absolute: bool) -> Div {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut names = std::env::split_paths(&path)
        .filter_map(|dir| dir.read_dir().ok())
        .flatten()
        .flatten()
        .filter_map(|file| file.file_name().into_string().ok())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    div().h(44.).overflow_clip().child(dyn_view(move || {
        let prefix = command.get();
        if prefix.is_empty() {
            return caption("Type a program name to find installed commands.");
        }
        let mut buttons = row().gap(4_f32);
        let start = names.partition_point(|name| name < &prefix);
        for (name, file) in names[start..]
            .iter()
            .take_while(|name| name.starts_with(&prefix))
            .filter_map(|name| {
                std::env::split_paths(&path)
                    .map(|dir| dir.join(name))
                    .find(|file| (!absolute || file.is_absolute()) && executable(file))
                    .map(|file| (name, file))
            })
            .take(4)
        {
            let cmd = if absolute {
                file.display().to_string()
            } else {
                shlex::try_quote(name).expect("file name").into_owned()
            };
            buttons = buttons
                .child(text_button(name.clone()).on_click(move |_| command.set(cmd.clone())));
        }
        buttons
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_a_command_preserves_literal_arguments() {
        let args = [
            "exec",
            "two words",
            "",
            "#42",
            "$HOME",
            "it's ok",
            r"C:\work",
        ]
        .map(String::from);
        assert_eq!(
            parse_command(&format_command(&args)).expect("round trip"),
            args
        );
        assert!(parse_command("editor 'unfinished").is_err());
    }
}
