use std::ops::Range;

mod search;
pub use search::{complete, complete_command, complete_ranked};

const WINDOW_COMMANDS: [(&str, WindowAction); 7] = [
    ("maximize", WindowAction::Maximize),
    ("fullscreen", WindowAction::Fullscreen),
    ("minimize", WindowAction::Minimize),
    ("restore", WindowAction::Restore),
    ("close", WindowAction::Close(CloseMode::Request)),
    ("disconnect", WindowAction::Close(CloseMode::Disconnect)),
    ("kill", WindowAction::Close(CloseMode::Kill)),
];
pub fn commands() -> impl Iterator<Item = &'static str> {
    ["call", "move", "place", "resize"]
        .into_iter()
        .chain(WINDOW_COMMANDS.map(|(name, _)| name))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub range: Range<usize>,
    pub label: String,
    pub reference: String,
    pub id: u64,
}

pub use axial_management::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Move(u64),
    Window(u64, WindowAction),
    Place(u64, [i64; 2]),
    Resize(u64, [Option<Length>; 2]),
    Call(Layout),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub layout: Layout,
    pub size: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Layout {
    Window(u64),
    Empty,
    Horizontal(Vec<Element>),
    Vertical(Vec<Element>),
    Overlay(Vec<Element>),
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

pub fn parse(input: &str) -> Result<Command, String> {
    Parser::new(input).command()
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}
impl<'a> Parser<'a> {
    fn new(s: &'a str) -> Self {
        Self { s, i: 0 }
    }
    fn ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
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
    fn command(mut self) -> Result<Command, String> {
        self.ws();
        let start = self.i;
        let word = self.ident_word();
        let action = WINDOW_COMMANDS
            .iter()
            .find_map(|&(name, action)| (Some(name) == word.as_deref()).then_some(action));
        match word.as_deref() {
            Some(verb) if verb == "move" || action.is_some() => {
                let id = self.window()?;
                self.ws();
                if self.i != self.s.len() {
                    return self.fail("trailing input");
                }
                Ok(match action {
                    Some(action) => Command::Window(id, action),
                    None => Command::Move(id),
                })
            }
            Some("place") => {
                let id = self.window()?;
                if !self.peek().is_some_and(char::is_whitespace) {
                    return self.fail("expected World coordinates");
                }
                let mut coords = self.s[self.i..].split_whitespace();
                let (Some(x), Some(y), None) = (coords.next(), coords.next(), coords.next()) else {
                    return self.fail("expected place #id x y");
                };
                let parse = |s: &str| s.parse().map_err(|_| "expected a signed World coordinate");
                Ok(Command::Place(id, [parse(x)?, parse(y)?]))
            }
            Some("resize") => {
                let id = self.window()?;
                if !self.peek().is_some_and(char::is_whitespace) {
                    return self.fail("expected width or full");
                }
                Ok(Command::Resize(id, dimensions(&self.s[self.i..])?))
            }
            Some("call") => {
                let root = self.layout(0)?;
                if root.size.is_some() {
                    return self.fail("root size is invalid");
                }
                let layout = root.layout;
                self.ws();
                if self.i != self.s.len() {
                    return self.fail("trailing input");
                }
                if !has_window(&layout) {
                    return self.fail("call requires a window");
                }
                Ok(Command::Call(layout))
            }
            _ => {
                self.i = start;
                self.fail(&format!(
                    "expected one of {}",
                    commands().collect::<Vec<_>>().join(", ")
                ))
            }
        }
    }
    fn ident_word(&mut self) -> Option<String> {
        let b = self.i;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() {
                self.i += c.len_utf8()
            } else {
                break;
            }
        }
        if b == self.i {
            None
        } else {
            Some(self.s[b..self.i].into())
        }
    }
    fn layout(&mut self, depth: usize) -> Result<Element, String> {
        if depth > 256 {
            return self.fail("layout nesting exceeds 256");
        }
        let mut parts = vec![self.element(depth)?];
        self.ws();
        let op = match self.peek() {
            Some('|') => Some('|'),
            Some('/') => Some('/'),
            Some('+') => Some('+'),
            _ => None,
        };
        if let Some(op) = op {
            loop {
                self.i += 1;
                parts.push(self.element(depth)?);
                self.ws();
                if self.peek() != Some(op) {
                    break;
                }
            }
        }
        Ok(if parts.len() == 1 {
            parts.pop().expect("a single layout part must remain")
        } else {
            Element {
                layout: match op.expect("multiple layout parts require an operator") {
                    '|' => Layout::Horizontal(parts),
                    '/' => Layout::Vertical(parts),
                    _ => Layout::Overlay(parts),
                },
                size: None,
            }
        })
    }
    fn element(&mut self, depth: usize) -> Result<Element, String> {
        self.ws();
        let layout = if self.eat('(') {
            let e = self.layout(depth + 1)?;
            if e.size.is_some() {
                return self.fail("size on parenthesized root is invalid");
            }
            if !self.eat(')') {
                return self.fail("expected )");
            }
            e.layout
        } else if self.peek() == Some('_')
            && self.s[self.i + 1..]
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || matches!(c, ':' | '|' | '/' | '+' | ')'))
        {
            self.i += 1;
            Layout::Empty
        } else {
            Layout::Window(self.window()?)
        };
        let size = if self.eat(':') {
            self.ws();
            let b = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.i += 1
            }
            if b == self.i {
                return self.fail("expected positive integer");
            }
            let n = self.s[b..self.i]
                .parse::<u32>()
                .map_err(|_| format!("size out of range at byte {b}"))?;
            if n == 0 {
                return self.fail("size must be positive");
            }
            Some(n)
        } else {
            None
        };
        Ok(Element { layout, size })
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
            let b = self.i;
            while let Some(c) = self.peek() {
                if c.is_whitespace()
                    || matches!(c, '#' | ':' | '|' | '/' | '+' | '(' | ')' | '"' | '\\')
                {
                    break;
                }
                self.i += c.len_utf8()
            }
            if b == self.i && self.peek() != Some('#') {
                return self.fail("expected window reference");
            }
        };
        if !self.eat('#') {
            return self.fail("expected #window-id");
        };
        self.ws();
        let b = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1
        }
        if b == self.i {
            return self.fail("expected window id");
        };
        self.s[b..self.i]
            .parse()
            .map_err(|_| format!("window id out of range at byte {b}"))
    }
}
fn has_window(x: &Layout) -> bool {
    match x {
        Layout::Window(_) => true,
        Layout::Empty => false,
        Layout::Horizontal(v) | Layout::Vertical(v) | Layout::Overlay(v) => {
            v.iter().any(|e| has_window(&e.layout))
        }
    }
}

pub fn plan(command: &Command, state: &State) -> Result<Plan, String> {
    let mut plan = Plan {
        revision: state.revision,
        view: state.view,
        kind: PlanKind::Layout,
        tiles: vec![],
    };
    if state.grid.contains(&0) {
        return Err("grid dimensions must be positive".into());
    }
    match *command {
        Command::Move(id) => {
            let (_, focus) = activation_group(
                id,
                state.windows.iter().filter_map(|w| {
                    let (parent, modal) = w.parent?;
                    (!w.minimized).then_some((parent, w.id, modal))
                }),
            );
            plan.kind = PlanKind::Move(state.view.revealing(
                window(state, focus)?.rect,
                state.grid,
                None,
            ));
            plan.tiles.push(Tile {
                id: Some(id),
                rect: window(state, id)?.rect,
            });
        }
        Command::Window(id, action) => {
            plan.kind = PlanKind::Window(action);
            plan.tiles.push(Tile {
                id: Some(id),
                rect: state.action_rect(window(state, id)?, action)?,
            });
        }
        Command::Place(id, origin) => {
            plan.kind = PlanKind::Place;
            let w = window(state, id)?;
            let size = w
                .limits
                .resize(w.rect, state.view, state.grid, [None; 2])?
                .size();
            let target = Rect::new(origin, size).ok_or("World overflow")?;
            let rect = target.centered_on(target, state.grid);
            if let Some(fill) = w.fill
                && (size != w.rect.size() || fill.moved(w.rect, rect).is_none())
            {
                return Err("Invalid move of a maximized or fullscreen window".into());
            }
            plan.tiles.push(Tile { id: Some(id), rect });
        }
        Command::Resize(id, dimensions) => {
            let w = window(state, id)?;
            let rect = w
                .limits
                .resize(w.rect, state.view, state.grid, dimensions)?;
            plan.tiles.push(Tile { id: Some(id), rect });
        }
        Command::Call(ref layout) => {
            let measured = Measured::new(layout, state)?;
            let area = state
                .view
                .grid_area(state.grid, measured.min)
                .ok_or("Layout coordinate overflow")?;
            measured.emit(state.grid, area, &mut plan.tiles);
        }
    }
    if matches!(plan.kind, PlanKind::Place | PlanKind::Layout) {
        let mut ids = std::collections::HashSet::new();
        for tile in &plan.tiles {
            if !tile.rect.aligned(state.grid) {
                return Err("Invalid grid rectangle".into());
            }
            let Some(id) = tile.id else { continue };
            if !ids.insert(id) {
                return Err("Duplicate window".into());
            }
            if !window(state, id)?.limits.accepts(tile.rect) {
                return Err("Window size outside client constraints".into());
            }
        }
        if ids.is_empty() {
            return Err("Select a window".into());
        }
    }
    Ok(plan)
}
fn window(s: &State, id: u64) -> Result<&Window, String> {
    s.window(id).ok_or_else(|| format!("unknown window #{id}"))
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
    fn new(layout: &Layout, state: &State) -> Result<Self, String> {
        let (min, content) = match layout {
            Layout::Window(id) => {
                let w = window(state, *id)?;
                let mut min = w.limits.minimum_cells(state.grid);
                // Round 30% of the original layout width once, even inside nested groups.
                let columns = u64::from(state.view.size()[0] / state.grid[0]);
                min[0] = min[0].max(((columns * 3 + 5) / 10) as u32);
                (min, Content::Leaf(Some(*id)))
            }
            Layout::Empty => ([1; 2], Content::Leaf(None)),
            Layout::Horizontal(items) | Layout::Vertical(items) | Layout::Overlay(items) => {
                let axis = match layout {
                    Layout::Horizontal(_) => Some(0),
                    Layout::Vertical(_) => Some(1),
                    _ => None,
                };
                if items.is_empty() {
                    return Err("Empty layout group".into());
                }
                let mut min = [0u32; 2];
                let mut children = Vec::with_capacity(items.len());
                for item in items {
                    let mut child = Self::new(&item.layout, state)?;
                    if let Some(span) = item.size {
                        let i = axis.ok_or("An overlay has no split axis")?;
                        if span < child.min[i] {
                            return Err(format!(
                                "Fixed span needs at least {} cells",
                                child.min[i]
                            ));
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
                }
                (min, Content::Group(axis, children))
            }
        };
        Ok(Self {
            min,
            fixed: false,
            content,
        })
    }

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

pub fn resolve(command: &str, state: &State) -> Result<Plan, String> {
    plan(&parse(command)?, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_management::{Rect, State, Window};

    fn rect(origin: [i64; 2], size: [u32; 2]) -> Rect {
        Rect::new(origin, size).expect("valid test rectangle")
    }

    fn layout(input: &str, state: &State) -> Result<Plan, String> {
        plan(&parse(input).expect("valid command syntax"), state)
    }

    fn state() -> State {
        State {
            revision: 7,
            viewport: 2,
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
        let plan = layout("place #12 -126 37", &state).expect("valid signed coordinates");
        assert_eq!(plan.tiles[0].rect, rect([-130, 40], [30, 20]));
        assert_eq!(plan.destination(), None);
        assert!(layout("place #12 9223372036854775807 0", &state).is_err());
    }

    #[test]
    fn resize_uses_the_viewport_grid_and_keeps_the_camera_still() {
        let mut s = state();
        s.view = rect([-123, -82], [126, 84]);
        s.windows[0].rect = rect([-100, -40], [30, 20]);
        let resize = |args: &str| {
            let cmd = parse(&format!("resize #12 {args}")).expect("test command must parse");
            let p = plan(&cmd, &s).expect("valid resize command must produce a plan");
            assert_eq!(p.destination(), None);
            p.tiles[0].rect
        };
        let full = rect([-120, -80], [120, 80]);
        assert_eq!(resize("full"), full);
        assert_eq!(
            layout("call #12", &s).expect("valid layout").tiles[0].rect,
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
        let resize = |args: &str| plan(&parse(&format!("resize Firefox#12 {args}"))?, &s);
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
        let mut line = String::from("resize Fire 50vw 100vh");
        let candidate = complete_command(&line, "resize Fire".len(), &s.windows, &[])
            .into_iter()
            .find(|c| c.id == 12)
            .expect("resize completion must include the matching window");
        line.replace_range(candidate.range, &candidate.reference);
        assert_eq!(line, "resize Firefox#12 50vw 100vh");
        assert!(complete_command(&line, line.len(), &s.windows, &[]).is_empty());
        assert_eq!(parse(&line), parse("resize #12 50vw 100vh"));
    }

    #[test]
    fn parses_nested_layout_and_escaped_reference() {
        assert_eq!(
            parse(r##"call "Visual Studio Code"#37 | (Firefox#12 / Alacritty#24):6"##),
            Ok(Command::Call(Layout::Horizontal(vec![
                Element {
                    layout: Layout::Window(37),
                    size: None
                },
                Element {
                    layout: Layout::Vertical(vec![
                        Element {
                            layout: Layout::Window(12),
                            size: None
                        },
                        Element {
                            layout: Layout::Window(24),
                            size: None
                        }
                    ]),
                    size: Some(6)
                }
            ])))
        );
        assert!(parse("call A#1 | B#2 / C#3").is_err());
        assert!(parse("call A#1:0").is_err());
        assert!(parse("call A#1 # trailing").is_err());
    }

    #[test]
    fn plans_viewport_grid_placement_and_overflow() {
        let s = state();
        let command = parse("call Firefox#12 | Alacritty#24").expect("test command must parse");
        let p = plan(&command, &s).expect("valid call command must produce a plan");
        assert_eq!(p.revision, 7);
        assert_eq!(p.tiles[0].rect.origin(), [0, 0]);
        assert_eq!(p.tiles[0].rect.size(), [60, 80]);
        assert_eq!(p.tiles[1].rect.size(), [60, 80]);
        let p = layout("call Firefox#12:4 | Alacritty#24", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect.size()[0], 40);
        assert!(layout("call Firefox#12 | Firefox#12", &s).is_err());
        let mut limited = s.clone();
        limited.windows[1].limits.max[0] = 50;
        assert!(resolve("call #12 | #24", &limited).is_err());
        assert!(layout("call Firefox#12:1 | Alacritty#24", &s).is_err());

        let mut overflow = s.clone();
        overflow.windows[0].limits.min[1] = 100;
        overflow.windows[1].limits.min[1] = 120;
        let p = layout("call Firefox#12 | Alacritty#24", &overflow).expect("valid layout");
        assert_eq!(p.tiles[0].rect.origin()[1], 0);
        assert_eq!(p.tiles[1].rect.origin()[1], 0);

        let moved = layout("move Firefox#12", &s).expect("valid layout");
        assert_eq!(moved.destination(), Some(s.view));
        let mut outside = s.clone();
        outside.windows[0].rect = rect([109, -15], [30, 20]);
        let moved = layout("move #12", &outside).expect("valid move");
        assert_eq!(moved.destination(), Rect::new([20, -20], s.view.size()));
        assert_eq!(moved.tiles[0].rect, outside.windows[0].rect);
    }

    #[test]
    fn window_actions_preview_only_the_named_target_and_reject_extra_tiles() {
        let mut s = state();
        let original = s.windows[0].rect;
        let full = layout("fullscreen Firefox#12", &s).expect("window fits");
        assert_eq!(full.tiles[0].rect, s.view);
        assert_eq!(full.tiles.len(), 1);
        assert!(parse("fullscreen #12 #24").is_err());
        for (name, mode) in [
            ("close", CloseMode::Request),
            ("disconnect", CloseMode::Disconnect),
            ("kill", CloseMode::Kill),
        ] {
            let plan = layout(&format!("{name} #12"), &s).expect("one target");
            assert_eq!(plan.kind, PlanKind::Window(WindowAction::Close(mode)));
            assert_eq!(plan.tiles[0].rect, original);

            assert!(parse(&format!("{name} #12 #24")).is_err());
        }
        s.windows[0].rect = s.view;
        s.windows[0].fill = Some(Fill {
            restore: original,
            maximized: false,
            fullscreen: true,
        });
        let restore = |s: &State| layout("restore #12", s).expect("valid restore").tiles[0].rect;
        assert_eq!(restore(&s), original);
        s.windows[0].minimized = true;
        assert_eq!(restore(&s), s.view);
    }

    #[test]
    fn move_reveals_the_frontmost_modal_descendant_without_changing_the_named_target() {
        let mut s = state();
        s.windows[1].parent = Some((12, true));
        s.windows[1].rect = rect([130, 0], [20, 20]);
        let p = layout("move #12", &s).expect("dialog");
        assert_eq!(p.destination(), Some(rect([30, 0], [120, 80])));
        assert_eq!(p.tiles[0].id, Some(12));
        s.windows[1].minimized = true;
        assert_eq!(
            layout("move #12", &s).expect("parent").destination(),
            Some(s.view)
        );
    }

    #[test]
    fn minimums_remainder_and_fixed_groups_preserve_order() {
        let mut s = state();
        s.windows[0].limits.min[0] = 51;
        let p = layout("call A#12 | _ | B#24", &s).expect("valid layout");
        assert_eq!(
            p.tiles.iter().map(|t| t.rect.size()[0]).collect::<Vec<_>>(),
            [60, 20, 40]
        );
        assert!(layout("call A#12 | B#24:3", &s).is_err());
        let nested = layout("call _ | (A#12 | B#24)", &s).expect("nested layout");
        assert_eq!(nested.tiles[2].rect.size()[0], 40);
        let p = layout("call (A#12 + B#24) | _:3 | _", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect, p.tiles[1].rect);
        assert_eq!(p.tiles[1].id, Some(24));
        assert!(layout("call (A#12 | B#24):6 / _", &s).is_ok());
        assert!(layout("call (A#12 / B#24):5 | _", &s).is_err());
        let p = layout("call A#12:2 / B#24:3", &s).expect("valid layout");
        assert_eq!(p.tiles[0].rect.origin()[1], 0);
        assert_eq!(p.tiles[1].rect.origin()[1], 20);
    }

    #[test]
    fn completion_filters_and_quotes_names() {
        let s = state();
        let found = complete("Vulk", 4, &s.windows);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, 12);
        assert_eq!(found[0].reference, "Firefox#12");
    }
}
