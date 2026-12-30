use crate::*;
use WindowAction::Close;
use std::{
    collections::{HashMap, hash_map::Entry},
    ops::Range,
};

mod search;
pub use search::{complete, complete_command, complete_ranked};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verb {
    Call,
    Move,
    Place,
    Resize,
    Window(WindowAction),
    Info,
    Blur,
    Priority,
    Debug,
    NoArgs(SessionCommand),
}

// Completion order, accepted spellings and the action of each verb.
const VERBS: &[(&str, Verb)] = &[
    ("call", Verb::Call),
    ("move", Verb::Move),
    ("place", Verb::Place),
    ("resize", Verb::Resize),
    ("maximize", Verb::Window(WindowAction::Maximize)),
    ("fullscreen", Verb::Window(WindowAction::Fullscreen)),
    ("minimize", Verb::Window(WindowAction::Minimize)),
    ("restore", Verb::Window(WindowAction::Restore)),
    ("close", Verb::Window(Close(CloseMode::Request))),
    ("disconnect", Verb::Window(Close(CloseMode::Disconnect))),
    ("kill", Verb::Window(Close(CloseMode::Kill))),
    ("info", Verb::Info),
    ("blur", Verb::Blur),
    ("priority", Verb::Priority),
    ("debug", Verb::Debug),
    ("settings", Verb::NoArgs(SessionCommand::Settings)),
    ("reload", Verb::NoArgs(SessionCommand::Reload)),
];

fn verb(name: &str) -> Option<Verb> {
    VERBS
        .iter()
        .find_map(|&(word, verb)| (word == name).then_some(verb))
}

pub fn commands() -> impl Iterator<Item = &'static str> {
    VERBS.iter().map(|&(name, _)| name)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub range: Range<usize>,
    pub label: String,
    pub reference: String,
    pub id: u64,
}

fn blur_mode(value: &str) -> Option<BlurMode> {
    match value {
        "auto" => Some(BlurMode::Auto),
        "on" => Some(BlurMode::On),
        "off" => Some(BlurMode::Off),
        _ => value
            .strip_suffix("px")
            .unwrap_or(value)
            .parse()
            .ok()
            .filter(|r| (1..=512).contains(r))
            .map(BlurMode::Radius),
    }
}

fn viewport_target(target: &str, state: &State) -> Result<Option<usize>, String> {
    if target == "viewport" {
        return Ok(Some(state.viewport));
    }
    let Some(name) = target.strip_prefix("viewport:") else {
        return Ok(None);
    };
    let &(id, _) = state
        .viewports
        .iter()
        .find(|(_, view)| view == name)
        .ok_or_else(|| format!("unknown viewport {name:?}"))?;
    Ok(Some(id))
}

// A window reference may have whitespace between its name and #id.
fn stats_argument(args: &str) -> Option<&str> {
    let (word, target) = args.trim_start().split_once(char::is_whitespace)?;
    (word == "stats" && !target.trim_start().starts_with('#')).then_some(target)
}

fn dimensions(args: &str) -> Result<[Option<Length>; 2], String> {
    let mut args = args.split_whitespace();
    let width = Length::parse(args.next().ok_or("Expected width or full")?)?;
    let height = args.next().map(Length::parse).transpose()?;
    if args.next().is_some() {
        return Err("Expected resize <window> <width> [height]".into());
    }
    Ok(match (width, height) {
        (Length::Full, None) => [Some(Length::Full); 2],
        (Length::Vh(_), None) => [None, Some(width)],
        _ => [Some(width), height],
    })
}

/// Only the local panel submits a preview. Session commands never change placement.
pub fn resolve_execution(input: &str, state: &State, preview: Option<u64>) -> Result<Plan, String> {
    let plan = resolve(input, state)?;
    match (plan.kind, preview) {
        (PlanKind::Session(_), None) => {
            Err("session commands require the local command panel".into())
        }
        (PlanKind::Session(_), Some(_)) => Ok(plan),
        (_, Some(revision)) if revision != state.revision => {
            Err("Windows changed. Review the new preview and press Enter again.".into())
        }
        _ => Ok(plan),
    }
}

/// Resolve against one snapshot, both for preview and for execution.
/// Parsing a split computes its minimum grid span before its parent is measured.
pub fn resolve(input: &str, state: &State) -> Result<Plan, String> {
    if state.grid.contains(&0) {
        return Err("grid dimensions must be positive".into());
    }
    let mut parser = Parser::new(input);
    parser.ws();
    let name = parser.take_while(|c| c.is_ascii_alphabetic());
    let args = &input[parser.i..];
    let session = |command| (PlanKind::Session(command), Vec::new());
    let single = |kind, id, rect| (kind, vec![Tile { id: Some(id), rect }]);
    let Some(verb) = verb(name) else {
        return Err(format!(
            "expected one of {}",
            commands().collect::<Vec<_>>().join(", ")
        ));
    };
    let (kind, tiles) = match verb {
        Verb::NoArgs(action) => {
            parser.end()?;
            session(action)
        }
        Verb::Debug => {
            if args.trim() != "damage" {
                return Err("Expected debug damage".into());
            }
            session(SessionCommand::DebugDamage)
        }
        Verb::Blur => {
            let usage = "Expected blur [<window>] on|off|auto|1px–512px";
            let (target, value) = args
                .trim_end()
                .rsplit_once(char::is_whitespace)
                .ok_or(usage)?;
            let mode = blur_mode(value).ok_or(usage)?;
            let target = if target.trim().is_empty() {
                None
            } else {
                Some(Parser::new(target).window_target(state)?)
            };
            session(SessionCommand::Blur(target, mode))
        }
        Verb::Priority => {
            let usage = "Expected priority <window>|viewport[:name] <integer>|auto";
            let (target, value) = args.trim().rsplit_once(char::is_whitespace).ok_or(usage)?;
            let priority = match value {
                "auto" => None,
                _ => Some(value.parse::<i32>().map_err(|_| usage)?),
            };
            let target = target.trim_end();
            session(if let Some(id) = viewport_target(target, state)? {
                SessionCommand::ViewportPriority(id, priority)
            } else {
                SessionCommand::WindowPriority(Parser::new(target).window_target(state)?, priority)
            })
        }
        Verb::Info => {
            let args = args.trim();
            session(if args == "stats" {
                SessionCommand::Stats(state.viewport)
            } else if let Some(target) = stats_argument(args) {
                let id = viewport_target(target.trim_start(), state)?
                    .ok_or("Expected info stats [viewport[:name]]")?;
                SessionCommand::Stats(id)
            } else {
                SessionCommand::Info(parser.window_target(state)?)
            })
        }
        Verb::Call => (PlanKind::Layout, parser.tiles(state)?),
        Verb::Resize => {
            let w = parser.target(state)?;
            let lengths = dimensions(parser.arguments()?)?;
            let rect = w.limits.resize(w.rect, state.view, state.grid, lengths)?;
            single(PlanKind::Layout, w.id, rect)
        }
        Verb::Place => {
            let w = parser.target(state)?;
            let mut coords = parser.arguments()?.split_whitespace();
            let (Some(x), Some(y), None) = (coords.next(), coords.next(), coords.next()) else {
                return parser.fail("expected place #id x y");
            };
            let parse = |s: &str| s.parse().map_err(|_| "expected a signed World coordinate");
            let size = w
                .limits
                .resize(w.rect, state.view, state.grid, [None; 2])?
                .size();
            let target = Rect::new([parse(x)?, parse(y)?], size).ok_or("World overflow")?;
            let rect = target.centered_on(target, state.grid);
            if let Some(fill) = w.fill
                && (size != w.rect.size() || fill.moved(w.rect, rect).is_none())
            {
                return Err("Invalid move of a maximized or fullscreen window".into());
            }
            single(PlanKind::Place, w.id, rect)
        }
        Verb::Move => {
            let w = parser.target(state)?;
            parser.end()?;
            let (_, focus) = activation_group(
                w.id,
                state.windows.iter().filter_map(|w| {
                    let (parent, modal) = w.parent?;
                    (!w.minimized).then_some((parent, w.id, modal))
                }),
            );
            let camera = state
                .view
                .revealing(window(state, focus)?.rect, state.grid, None);
            single(PlanKind::Move(camera), w.id, w.rect)
        }
        Verb::Window(action) => {
            let w = parser.target(state)?;
            parser.end()?;
            single(
                PlanKind::Window(action),
                w.id,
                state.action_rect(w, action)?,
            )
        }
    };
    Ok(Plan {
        revision: state.revision,
        view: state.view,
        kind,
        tiles,
    })
}

fn window(s: &State, id: u64) -> Result<&Window, String> {
    s.window(id).ok_or_else(|| format!("unknown window #{id}"))
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}
impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, i: 0 }
    }
    fn take_while(&mut self, predicate: impl FnMut(char) -> bool) -> &'a str {
        let start = self.i;
        self.i = self.s.len() - self.s[start..].trim_start_matches(predicate).len();
        &self.s[start..self.i]
    }
    fn ws(&mut self) {
        self.take_while(char::is_whitespace);
    }
    fn end(&mut self) -> Result<(), String> {
        self.ws();
        if self.peek().is_some() {
            return self.fail("trailing input");
        }
        Ok(())
    }
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }
    fn fail<T>(&self, msg: &str) -> Result<T, String> {
        Err(format!("{msg} at byte {}", self.i))
    }
    fn target<'s>(&mut self, state: &'s State) -> Result<&'s Window, String> {
        window(state, self.window()?)
    }

    fn arguments(&self) -> Result<&'a str, String> {
        let args = &self.s[self.i..];
        if !args.starts_with(char::is_whitespace) {
            return self.fail("expected command arguments");
        }
        Ok(args)
    }

    fn tiles(mut self, state: &State) -> Result<Vec<Tile>, String> {
        // Round 30% of the original layout width once, even inside nested groups.
        let columns = u64::from(state.view.size()[0] / state.grid[0]);
        let width = ((columns * 3 + 5) / 10) as u32;
        let mut limits = HashMap::new();
        let mut minimum = |id| {
            let constraints = match limits.entry(id) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => {
                    let constraints = *e.insert(window(state, id)?.limits);
                    // Bound linear scans without indexing every window for small layouts.
                    // Reverse insertion keeps the first match, like State::window.
                    if limits.len() == 16 {
                        limits.extend(state.windows.iter().rev().map(|w| (w.id, w.limits)));
                    }
                    constraints
                }
            };
            let mut min = constraints.minimum_cells(state.grid);
            min[0] = min[0].max(width);
            Ok(min)
        };
        let layout = self.layout(&mut minimum, 0)?;
        self.end()?;
        let area = state
            .view
            .grid_area(state.grid, layout.min)
            .ok_or("Layout coordinate overflow")?;
        let mut tiles = Vec::new();
        layout.emit(state.grid, area, &mut tiles);
        if limits.is_empty() {
            return Err("Select a window".into());
        }
        // Each resolved ID can be consumed only once.
        for tile in &tiles {
            let Some(id) = tile.id else { continue };
            let constraints = limits.remove(&id).ok_or("Duplicate window")?;
            if !constraints.accepts(tile.rect) {
                return Err("Window size outside client constraints".into());
            }
        }
        Ok(tiles)
    }

    fn layout(
        &mut self,
        minimum: &mut impl FnMut(u64) -> Result<[u32; 2], String>,
        depth: usize,
    ) -> Result<Measured, String> {
        if depth > 256 {
            return self.fail("layout nesting exceeds 256");
        }
        let mut part = self.element(minimum, depth)?;
        let Some(op @ ('|' | '/' | '+')) = self.peek() else {
            if part.1.is_some() {
                return self.fail("size requires a split");
            }
            return Ok(part.0);
        };
        let axis = match op {
            '|' => Some(0),
            '/' => Some(1),
            _ => None,
        };
        let mut min = [0u32; 2];
        let mut children = Vec::new();
        loop {
            let (mut child, span) = part;
            if let Some(span) = span {
                let i = axis.ok_or("An overlay has no split axis")?;
                if span < child.min[i] {
                    return Err(format!("Fixed span needs at least {} cells", child.min[i]));
                }
                child.fixed = true;
                child.min[i] = span;
            }
            for (i, extent) in min.iter_mut().enumerate() {
                *extent = if axis == Some(i) {
                    extent.checked_add(child.min[i]).ok_or("Layout too large")?
                } else {
                    (*extent).max(child.min[i])
                };
            }
            children.push(child);
            if !self.eat(op) {
                break;
            }
            part = self.element(minimum, depth)?;
        }
        Ok(Measured {
            min,
            fixed: false,
            content: Content::Group(axis, children),
        })
    }

    fn element(
        &mut self,
        minimum: &mut impl FnMut(u64) -> Result<[u32; 2], String>,
        depth: usize,
    ) -> Result<(Measured, Option<u32>), String> {
        let child = if self.eat('(') {
            let group = self.layout(minimum, depth + 1)?;
            if !self.eat(')') {
                return self.fail("expected )");
            }
            group
        } else if self.peek() == Some('_')
            && self.s[self.i + 1..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || matches!(c, ':' | '|' | '/' | '+' | ')'))
        {
            self.i += 1;
            Measured {
                min: [1; 2],
                fixed: false,
                content: Content::Leaf(None),
            }
        } else {
            let id = self.window()?;
            Measured {
                min: minimum(id)?,
                fixed: false,
                content: Content::Leaf(Some(id)),
            }
        };
        let span = if self.eat(':') {
            self.ws();
            let start = self.i;
            let digits = self.take_while(|c| c.is_ascii_digit());
            self.ws();
            Some(
                digits
                    .parse()
                    .map_err(|_| format!("expected a valid span at byte {start}"))?,
            )
        } else {
            None
        };
        Ok((child, span))
    }
    fn window_target(mut self, state: &State) -> Result<u64, String> {
        let id = self.window()?;
        self.end()?;
        window(state, id)?;
        Ok(id)
    }

    fn window(&mut self) -> Result<u64, String> {
        self.ws();
        if self.eat('"') {
            let start = self.i;
            loop {
                match self.peek() {
                    None => return self.fail("unterminated quoted name"),
                    Some('"') => {
                        self.i += 1;
                        break;
                    }
                    Some('\\') => {
                        self.i += 1;
                        match self.peek() {
                            Some('"' | '\\') => self.i += 1,
                            _ => return self.fail("invalid escape"),
                        }
                    }
                    Some(c) => self.i += c.len_utf8(),
                }
            }
            if self.i == start + 1 {
                return self.fail("empty window name");
            }
        } else {
            let name = self.take_while(|c| {
                !c.is_whitespace()
                    && !matches!(c, '#' | ':' | '|' | '/' | '+' | '(' | ')' | '"' | '\\')
            });
            if name.is_empty() && self.peek() != Some('#') {
                return self.fail("expected window reference");
            }
        }
        if !self.eat('#') {
            return self.fail("expected #window-id");
        }
        self.ws();
        let start = self.i;
        self.take_while(|c| c.is_ascii_digit())
            .parse()
            .map_err(|_| format!("expected a valid window id at byte {start}"))
    }
}

struct Measured {
    min: [u32; 2],
    fixed: bool,
    content: Content,
}

enum Content {
    Leaf(Option<u64>),
    Group(Option<usize>, Vec<Measured>),
}

impl Measured {
    // The checked root contains every child. Only a split changes its axis.
    fn emit(&self, grid: [u32; 2], rect: Rect, out: &mut Vec<Tile>) {
        match &self.content {
            Content::Leaf(id) => out.push(Tile { id: *id, rect }),
            Content::Group(None, children) => {
                for child in children {
                    child.emit(grid, rect, out);
                }
            }
            Content::Group(Some(axis), children) => {
                let i = *axis;
                let mut origin = rect.origin();
                let mut size = rect.size();
                let spans = distribute(children, i, size[i] / grid[i]);
                for (child, cells) in children.iter().zip(spans) {
                    size[i] = cells * grid[i];
                    let part = Rect::new(origin, size)
                        .expect("measured child spans fit their parent rectangle");
                    child.emit(grid, part, out);
                    origin[i] = part.end()[i];
                }
            }
        }
    }
}

fn distribute(children: &[Measured], axis: usize, mut remaining: u32) -> Vec<u32> {
    let mut sizes = Vec::with_capacity(children.len());
    let mut free = Vec::new();
    for (i, child) in children.iter().enumerate() {
        let min = child.min[axis];
        if child.fixed {
            remaining -= min;
        } else {
            free.push(i);
        }
        sizes.push(min);
    }
    // Reserve large minima first, then distribute the remainder in source order.
    while !free.is_empty() {
        let count = free.len() as u32;
        let share = remaining / count;
        free.retain(|&i| {
            if sizes[i] > share {
                remaining -= sizes[i];
                false
            } else {
                true
            }
        });
        if free.len() == count as usize {
            for (j, i) in free.iter().enumerate() {
                sizes[*i] = share + u32::from((j as u32) < remaining % count);
            }
            break;
        }
    }
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rect, State, Window};

    fn rect(origin: [i64; 2], size: [u32; 2]) -> Rect {
        Rect::new(origin, size).expect("valid test rectangle")
    }

    #[test]
    fn settings_and_reload_take_no_targets() {
        let state = state();
        for (verb, action) in [
            ("settings", SessionCommand::Settings),
            ("reload", SessionCommand::Reload),
        ] {
            let plan = resolve(verb, &state).expect("session command");
            assert_eq!(plan.kind, PlanKind::Session(action));
            assert!(plan.tiles.is_empty());
            assert!(resolve(&format!("{verb} #12"), &state).is_err());
            let input = format!("{verb} ");
            assert!(complete_command(&input, input.len(), &state, &[]).is_empty());
        }
    }

    #[test]
    fn priority_resolves_live_targets_without_moving_them_or_granting_external_access() {
        let state = state();
        for (command, action) in [
            (
                r##"priority "My app"#12 -2147483648"##,
                SessionCommand::WindowPriority(12, Some(i32::MIN)),
            ),
            (
                "priority #12 auto",
                SessionCommand::WindowPriority(12, None),
            ),
            (
                "priority viewport 0",
                SessionCommand::ViewportPriority(2, Some(0)),
            ),
            (
                "priority viewport:remote +2147483647",
                SessionCommand::ViewportPriority(7, Some(i32::MAX)),
            ),
            (
                "priority viewport:remote auto",
                SessionCommand::ViewportPriority(7, None),
            ),
        ] {
            let plan = resolve_execution(command, &state, Some(state.revision)).expect("priority");
            assert_eq!(plan.kind, PlanKind::Session(action));
            assert!(plan.tiles.is_empty());
            assert!(resolve_execution(command, &state, None).is_err());
        }
        for command in [
            "priority #999 1",
            "priority viewport:missing auto",
            "priority viewport: 1",
            "priority viewport 2147483648",
            "priority #12 -2147483649",
            "priority #12auto",
            "priority #12 1 2",
            "priority 1",
        ] {
            assert!(resolve(command, &state).is_err(), "{command}");
        }
    }

    #[test]
    fn session_completion_keeps_other_arguments_and_distinguishes_targets_from_auto() {
        let state = state();
        for (prefix, suffix, expected) in [
            ("info st", " viewport", "info stats viewport"),
            (
                "info stats　viewport:rem",
                "",
                "info stats　viewport:remote",
            ),
            (
                "priority viewport:rem",
                " -1",
                "priority viewport:remote -1",
            ),
            ("priority Vulk", " +1", "priority Firefox#12 +1"),
            (
                "priority viewport:remote a",
                "",
                "priority viewport:remote auto",
            ),
            ("priority #12　a", "", "priority #12　auto"),
        ] {
            let mut line = format!("{prefix}{suffix}");
            let choices = complete_command(&line, prefix.len(), &state, &[]);
            let [choice] = choices.as_slice() else {
                panic!("expected one choice for {line}")
            };
            line.replace_range(choice.range.clone(), &choice.reference);
            assert_eq!(line, expected);
            assert!(resolve(&line, &state).is_ok());
        }
    }

    #[test]
    fn damage_toggle_is_local_and_never_completes_a_window() {
        let state = state();
        let input = "debug damage";
        let plan = resolve_execution(input, &state, Some(state.revision)).expect("debug command");
        assert_eq!(plan.kind, PlanKind::Session(SessionCommand::DebugDamage));
        assert!(resolve_execution(input, &state, None).is_err());
        assert!(resolve("debug damage #12", &state).is_err());
        let choices = complete_command("debug d", 7, &state, &[]);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].reference, "damage");
    }

    #[test]
    fn blur_distinguishes_a_session_radius_from_a_window_reference() {
        let state = state();
        for (cmd, target, mode) in [
            ("blur 512px", None, BlurMode::Radius(512)),
            ("blur 32", None, BlurMode::Radius(32)),
            ("blur off", None, BlurMode::Off),
            ("blur #12 1px", Some(12), BlurMode::Radius(1)),
            (r##"blur "My app"#12 auto"##, Some(12), BlurMode::Auto),
        ] {
            let plan = resolve_execution(cmd, &state, Some(state.revision)).expect("blur");
            assert_eq!(
                plan.kind,
                PlanKind::Session(SessionCommand::Blur(target, mode))
            );
            assert!(plan.tiles.is_empty());
        }
        for cmd in [
            "blur 0",
            "blur 4vw",
            "blur 513px",
            "blur #12 513",
            "blur #999 on",
            "blur #12off",
            "blur #12",
            "blur off on",
        ] {
            assert!(resolve(cmd, &state).is_err(), "{cmd}");
        }
        let input = "blur #12　a";
        let items = complete_command(input, input.len(), &state, &[]);
        assert_eq!(items[0].reference, "auto");
        assert_eq!(&input[items[0].range.clone()], "a");
        let input = "blur 6p";
        let items = complete_command(input, input.len(), &state, &[]);
        assert_eq!(items[0].reference, "6px");
    }

    #[test]
    fn inspection_resolves_a_live_target_only_in_the_local_panel() {
        let state = state();
        for (command, action) in [
            ("info #12", SessionCommand::Info(12)),
            ("info stats#12", SessionCommand::Info(12)),
            ("info stats #12", SessionCommand::Info(12)),
            ("info stats", SessionCommand::Stats(2)),
            ("info stats viewport", SessionCommand::Stats(2)),
            ("info stats viewport:remote", SessionCommand::Stats(7)),
        ] {
            let plan = resolve_execution(command, &state, Some(state.revision - 1))
                .expect("read-only inspection");
            assert_eq!(plan.kind, PlanKind::Session(action));
            assert!(plan.tiles.is_empty());
            assert!(resolve_execution(command, &state, None).is_err());
        }
        for invalid in [
            "info",
            "info #999",
            "info #12 #12",
            "info stats remote",
            "info stats viewport:missing",
            "info stats viewport:remote auto",
        ] {
            assert!(resolve(invalid, &state).is_err(), "{invalid}");
        }
        let items = complete_command("info ", 5, &state, &[]);
        assert!(items.iter().any(|item| item.id == 12));
        assert!(items.iter().any(|item| item.reference == "stats"));
    }

    #[test]
    fn stale_panel_can_reopen_settings_but_cannot_apply_window_commands() {
        let state = state();
        let stale = Some(state.revision - 1);
        assert!(resolve_execution("settings", &state, stale).is_ok());
        assert!(resolve_execution("settings", &state, None).is_err());
        for command in ["kill #12", "call _ | #12"] {
            assert!(resolve_execution(command, &state, stale).is_err());
            assert!(resolve_execution(command, &state, Some(state.revision)).is_ok());
        }
    }

    fn state() -> State {
        State {
            revision: 7,
            initial_position: InitialPosition::default(),
            viewport: 2,
            viewports: vec![(2, "DP-1".into()), (7, "remote".into())],
            view: rect([0, 0], [120, 80]),
            grid: [10, 10],
            windows: vec![
                Window {
                    id: 12,
                    name: "Firefox".into(),
                    title: "Vulkan Documentation".into(),
                    process: "firefox".into(),
                    tag: "dev".into(),
                    limits: SizeLimits {
                        min: [20, 10],
                        ..Default::default()
                    },
                    rect: rect([0, 0], [30, 20]),
                    ..Window::default()
                },
                Window {
                    id: 24,
                    name: "Alacritty".into(),
                    limits: SizeLimits {
                        min: [10, 20],
                        ..Default::default()
                    },
                    rect: rect([0, 0], [20, 20]),
                    ..Window::default()
                },
            ],
        }
    }

    #[test]
    fn place_moves_the_window_in_world_coordinates_without_moving_the_camera() {
        let state = state();
        let plan = resolve("place #12 -126 37", &state).expect("valid signed coordinates");
        assert_eq!(plan.tiles[0].rect, rect([-130, 40], [30, 20]));
        assert_eq!(plan.destination(), None);
        assert!(resolve("place #12 9223372036854775807 0", &state).is_err());
    }

    #[test]
    fn resize_uses_the_viewport_grid_and_keeps_the_camera_still() {
        let mut s = state();
        s.view = rect([-123, -82], [126, 84]);
        s.windows[0].rect = rect([-100, -40], [30, 20]);
        let resize = |args: &str| {
            let p = resolve(&format!("resize #12 {args}"), &s)
                .expect("valid resize command must produce a plan");
            assert_eq!(p.destination(), None);
            p.tiles[0].rect
        };
        let full = rect([-120, -80], [120, 80]);
        assert_eq!(resize("full"), full);
        assert_eq!(
            resolve("call #12", &s).expect("valid layout").tiles[0].rect,
            full
        );
        assert_eq!(resize("100vw 100vh"), full);
        assert_eq!(resize("50vw 100vh"), rect([-100, -80], [60, 80]));
        assert_eq!(resize("100vh"), rect([-100, -80], [30, 80]));
        assert_eq!(resize("5"), rect([-100, -40], [50, 20]));
        assert_eq!(resize("25px 0"), rect([-100, -30], [30, 10]));
        assert_eq!(resize("0 0").size(), [20, 10]);
    }

    #[test]
    fn resize_snaps_client_edges_and_rejects_impossible_sizes() {
        let mut s = state();
        s.windows[0].rect = rect([-13, 5], [33, 22]);
        s.windows[0].limits.max[0] = 40;
        let resize = |args: &str| resolve(&format!("resize Firefox#12 {args}"), &s);
        assert_eq!(
            resize("4")
                .expect("four cells fit the client maximum")
                .tiles[0]
                .rect,
            rect([-10, 10], [40, 20])
        );
        for args in ["", "1em", "-2", "2 3 4", "5", "4294967295"] {
            assert!(resize(args).is_err(), "{args}");
        }
    }

    #[test]
    fn resize_completion_keeps_dimensions_out_of_the_window_search() {
        let s = state();
        let mut line = String::from("resize Vulk 50vw 100vh");
        let matches = complete_command(&line, "resize Vulk".len(), &s, &[]);
        let [candidate] = matches.as_slice() else {
            panic!("expected one match for the window title")
        };
        assert_eq!(candidate.id, 12);
        line.replace_range(candidate.range.clone(), &candidate.reference);
        assert_eq!(line, "resize Firefox#12 50vw 100vh");
        assert!(complete_command(&line, line.len(), &s, &[]).is_empty());
        assert_eq!(resolve(&line, &s), resolve("resize #12 50vw 100vh", &s));
    }

    #[test]
    fn parses_nested_layout_and_escaped_reference() {
        let mut s = state();
        s.windows.push(Window {
            id: 37,
            ..Window::default()
        });
        let plan = resolve(
            r##"call "Visual Studio Code"#37 | (Firefox#12 / Alacritty#24):6"##,
            &s,
        )
        .expect("nested layout");
        assert_eq!(
            plan.tiles,
            [
                Tile {
                    id: Some(37),
                    rect: rect([0, 0], [60, 80])
                },
                Tile {
                    id: Some(12),
                    rect: rect([60, 0], [60, 40])
                },
                Tile {
                    id: Some(24),
                    rect: rect([60, 40], [60, 40])
                },
            ]
        );
        for bad in [
            "#12 | #24 / #37",
            "#12:0",
            "#12 # trailing",
            "_ | _",
            "#12:5 + #24",
            "(#12:5) | #24",
        ] {
            assert!(resolve(&format!("call {bad}"), &s).is_err(), "{bad}");
        }
    }

    #[test]
    fn nested_layout_has_a_bounded_parser_stack() {
        let s = state();
        let nested = |depth| format!("call {}#12{}", "(".repeat(depth), ")".repeat(depth));
        assert!(resolve(&nested(256), &s).is_ok());
        assert!(resolve(&nested(257), &s).is_err());
    }

    #[test]
    fn large_overlay_resolves_by_id_and_reports_errors_in_layout_order() {
        let mut s = state();
        s.windows = (1..=32)
            .map(|id| Window {
                id,
                ..Window::default()
            })
            .collect();
        let mut input = String::from("call #32");
        for id in (1..32).rev() {
            input.push_str(&format!(" + #{id}"));
        }
        assert_eq!(resolve(&input, &s).expect("overlay").tiles[31].id, Some(1));
        input.push_str(" + #32");
        assert_eq!(
            resolve(&input, &s).expect_err("invalid overlay"),
            "Duplicate window"
        );
        s.windows[0].limits.max[0] = 50;
        assert_eq!(
            resolve(&input, &s).expect_err("invalid overlay"),
            "Window size outside client constraints"
        );
        input.push_str(" + #33");
        assert_eq!(
            resolve(&input, &s).expect_err("invalid overlay"),
            "unknown window #33"
        );
    }

    #[test]
    fn plans_viewport_grid_placement_and_overflow() {
        let s = state();
        let p = resolve("call Firefox#12 | Alacritty#24", &s)
            .expect("valid call command must produce a plan");
        assert_eq!(p.revision, 7);
        assert_eq!(p.tiles[0].rect.origin(), [0, 0]);
        assert_eq!(p.tiles[0].rect.size(), [60, 80]);
        assert_eq!(p.tiles[1].rect.size(), [60, 80]);
        let p = resolve("call Firefox#12:4 | Alacritty#24", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect.size()[0], 40);
        assert!(resolve("call Firefox#12 | Firefox#12", &s).is_err());
        let mut limited = s.clone();
        limited.windows[1].limits.max[0] = 50;
        assert!(resolve("call #12 | #24", &limited).is_err());
        assert!(resolve("call Firefox#12:1 | Alacritty#24", &s).is_err());

        let mut overflow = s.clone();
        overflow.windows[0].limits.min[1] = 100;
        overflow.windows[1].limits.min[1] = 120;
        let p = resolve("call Firefox#12 | Alacritty#24", &overflow).expect("valid layout");
        assert_eq!(p.tiles[0].rect.origin()[1], 0);
        assert_eq!(p.tiles[1].rect.origin()[1], 0);

        let moved = resolve("move Firefox#12", &s).expect("valid layout");
        assert_eq!(moved.destination(), Some(s.view));
        let mut outside = s.clone();
        outside.windows[0].rect = rect([109, -15], [30, 20]);
        let moved = resolve("move #12", &outside).expect("valid move");
        assert_eq!(moved.destination(), Rect::new([20, -20], s.view.size()));
        assert_eq!(moved.tiles[0].rect, outside.windows[0].rect);
    }

    #[test]
    fn window_actions_preview_only_the_named_target_and_reject_extra_tiles() {
        let mut s = state();
        let original = s.windows[0].rect;
        let full = resolve("fullscreen Firefox#12", &s).expect("window fits");
        assert_eq!(full.tiles[0].rect, s.view);
        assert_eq!(full.tiles.len(), 1);
        assert!(resolve("fullscreen #12 #24", &s).is_err());
        for (name, mode) in [
            ("close", CloseMode::Request),
            ("disconnect", CloseMode::Disconnect),
            ("kill", CloseMode::Kill),
        ] {
            let plan = resolve(&format!("{name} #12"), &s).expect("one target");
            assert_eq!(plan.kind, PlanKind::Window(WindowAction::Close(mode)));
            assert_eq!(plan.tiles[0].rect, original);

            assert!(resolve(&format!("{name} #12 #24"), &s).is_err());
        }
        s.windows[0].rect = s.view;
        s.windows[0].fill = Some(Fill {
            restore: original,
            maximized: false,
            fullscreen: true,
        });
        let restore = |s: &State| resolve("restore #12", s).expect("valid restore").tiles[0].rect;
        assert_eq!(restore(&s), original);
        s.windows[0].minimized = true;
        assert_eq!(restore(&s), s.view);
    }

    #[test]
    fn move_reveals_the_frontmost_modal_descendant_without_changing_the_named_target() {
        let mut s = state();
        s.windows[1].parent = Some((12, true));
        s.windows[1].rect = rect([130, 0], [20, 20]);
        let p = resolve("move #12", &s).expect("dialog");
        assert_eq!(p.destination(), Some(rect([30, 0], [120, 80])));
        assert_eq!(p.tiles[0].id, Some(12));
        s.windows[1].minimized = true;
        assert_eq!(
            resolve("move #12", &s).expect("parent").destination(),
            Some(s.view)
        );
    }

    #[test]
    fn minimums_remainder_and_fixed_groups_preserve_order() {
        let mut s = state();
        s.windows[0].limits.min[0] = 51;
        let p = resolve("call A#12 | _ | B#24", &s).expect("valid layout");
        assert_eq!(
            p.tiles.iter().map(|t| t.rect.size()[0]).collect::<Vec<_>>(),
            [60, 20, 40]
        );
        assert!(resolve("call A#12 | B#24:3", &s).is_err());
        let nested = resolve("call _ | (A#12 | B#24)", &s).expect("nested layout");
        assert_eq!(nested.tiles[2].rect.size()[0], 40);
        let p = resolve("call (A#12 + B#24) | _:3 | _", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect, p.tiles[1].rect);
        assert_eq!(p.tiles[1].id, Some(24));
        assert!(resolve("call (A#12 | B#24):6 / _", &s).is_ok());
        assert!(resolve("call (A#12 / B#24):5 | _", &s).is_err());
        let p = resolve("call A#12:2 / B#24:3", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect.origin()[1], 0);
        assert_eq!(p.tiles[1].rect.origin()[1], 20);
    }
}
