use std::{io::Write, ops::Range};

mod resize;
pub use resize::Length;
mod search;
pub use search::{COMMANDS, complete, complete_command, complete_ranked};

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
        match word.as_deref() {
            Some("move") => {
                let id = self.window()?;
                self.ws();
                if self.i != self.s.len() {
                    return self.fail("trailing input");
                }
                Ok(Command::Move(id))
            }
            Some("resize") => {
                let id = self.window()?;
                if !self.peek().is_some_and(char::is_whitespace) {
                    return self.fail("expected width or full");
                }
                Ok(Command::Resize(id, resize::dimensions(&self.s[self.i..])?))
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
                self.fail("expected move, call or resize")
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
            parts.pop().unwrap()
        } else {
            Element {
                layout: match op.unwrap() {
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
        viewport: state.viewport,
        view: state.view,
        destination: None,
        tiles: vec![],
    };
    validate_grid(state)?;
    match command {
        Command::Move(id) => {
            let w = window(state, *id)?;
            plan.destination = Some(state.view.centered_on(w.rect, state.grid));
            plan.tiles.push(Tile {
                id: Some(*id),
                rect: w.rect,
            });
        }
        Command::Resize(id, dimensions) => {
            let w = window(state, *id)?;
            plan.tiles.push(Tile {
                id: Some(*id),
                rect: resize::rect(state, w, *dimensions)?,
            });
        }
        Command::Call(layout) => {
            let measured = Measured::new(layout, state)?;
            let area = state
                .view
                .grid_area(state.grid, measured.min)
                .ok_or("Layout coordinate overflow")?;
            let cells = [0, 1].map(|i| area.size()[i] / state.grid[i]);
            measured.emit(state.grid, area.origin(), cells, &mut plan.tiles)?;
        }
    }
    state.validate(&plan)?;
    Ok(plan)
}
fn validate_grid(s: &State) -> Result<(), String> {
    if s.grid.contains(&0) {
        Err("grid dimensions must be positive".into())
    } else {
        Ok(())
    }
}
fn window(s: &State, id: u64) -> Result<&Window, String> {
    s.windows
        .iter()
        .find(|w| w.id == id)
        .ok_or_else(|| format!("unknown window #{id}"))
}
/// Measure once from the leaves up. Fixed spans count towards their parent's
/// minimum, even when an enclosing group has a different split axis.
struct Measured {
    min: [u32; 2],
    fixed: Option<u32>,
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
                (
                    axial_management::minimum_cells(w.min, state.grid),
                    Content::Leaf(Some(*id)),
                )
            }
            Layout::Empty => ([1; 2], Content::Leaf(None)),
            Layout::Horizontal(items) | Layout::Vertical(items) | Layout::Overlay(items) => {
                let axis = match layout {
                    Layout::Horizontal(_) => Some(0),
                    Layout::Vertical(_) => Some(1),
                    _ => None,
                };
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
                        child.fixed = Some(span);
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
            fixed: None,
            content,
        })
    }

    fn emit(
        &self,
        grid: [u32; 2],
        mut origin: [i64; 2],
        mut cells: [u32; 2],
        out: &mut Vec<Tile>,
    ) -> Result<(), String> {
        match &self.content {
            Content::Leaf(id) => {
                let size = [pixels(cells[0], grid[0])?, pixels(cells[1], grid[1])?];
                out.push(Tile {
                    id: *id,
                    rect: Rect::new(origin, size).ok_or("Layout coordinate overflow")?,
                });
            }
            Content::Group(None, children) => {
                for child in children {
                    child.emit(grid, origin, cells, out)?;
                }
            }
            Content::Group(Some(axis), children) => {
                let i = *axis;
                let sizes = distribute(children, i, cells[i]);
                for (child, span) in children.iter().zip(sizes) {
                    cells[i] = span;
                    child.emit(grid, origin, cells, out)?;
                    origin[i] = origin[i]
                        .checked_add(pixels(span, grid[i])?.into())
                        .ok_or("Layout coordinate overflow")?;
                }
            }
        }
        Ok(())
    }
}

fn pixels(cells: u32, step: u32) -> Result<u32, String> {
    cells
        .checked_mul(step)
        .ok_or_else(|| "Layout pixel size overflow".into())
}

fn distribute(children: &[Measured], axis: usize, mut remaining: u32) -> Vec<u32> {
    let mut sizes = Vec::with_capacity(children.len());
    let mut free = Vec::new();
    for (i, child) in children.iter().enumerate() {
        if let Some(n) = child.fixed {
            remaining -= n
        } else {
            free.push(i)
        }
        sizes.push(child.min[axis]);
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

pub fn execute(
    plan: &Plan,
    command: &str,
    history_limit: usize,
    writer: impl Write,
) -> std::io::Result<()> {
    axial_management::send(
        writer,
        &Execution {
            plan: plan.clone(),
            command: command.to_owned(),
            history_limit,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_management::{Rect, State, Window};

    fn state() -> State {
        State {
            revision: 7,
            viewport: 2,
            view: Rect::new([0, 0], [120, 80]).unwrap(),
            grid: [10, 10],
            windows: vec![
                Window {
                    id: 12,
                    name: "Firefox".into(),
                    title: "Vulkan Documentation".into(),
                    process: "firefox".into(),
                    tag: "dev".into(),
                    min: [20, 10],
                    rect: Rect::new([0, 0], [30, 20]).unwrap(),
                    ..Window::default()
                },
                Window {
                    id: 24,
                    name: "Alacritty".into(),
                    min: [10, 20],
                    rect: Rect::new([0, 0], [20, 20]).unwrap(),
                    ..Window::default()
                },
            ],
        }
    }

    #[test]
    fn resize_uses_the_viewport_grid_and_keeps_the_camera_still() {
        let mut s = state();
        s.view = Rect::new([-123, -82], [126, 84]).unwrap();
        s.windows[0].rect = Rect::new([-100, -40], [30, 20]).unwrap();
        let resize = |args: &str| {
            let cmd = parse(&format!("resize #12 {args}")).unwrap();
            let p = plan(&cmd, &s).unwrap();
            assert_eq!(p.destination, None);
            p.tiles[0].rect
        };
        let full = Rect::new([-120, -80], [120, 80]).unwrap();
        assert_eq!(resize("full"), full);
        assert_eq!(
            plan(&parse("call #12").unwrap(), &s).unwrap().tiles[0].rect,
            full
        );
        assert_eq!(resize("100vw 100vh"), full);
        assert_eq!(
            resize("50vw 100vh"),
            Rect::new([-100, -80], [60, 80]).unwrap()
        );
        assert_eq!(resize("100vh"), Rect::new([-100, -80], [30, 80]).unwrap());
        assert_eq!(resize("5"), Rect::new([-100, -40], [50, 20]).unwrap());
        assert_eq!(resize("25px 0"), Rect::new([-100, -30], [30, 10]).unwrap());
        assert_eq!(resize("0 0").size(), [20, 10]);
    }

    #[test]
    fn resize_snaps_client_edges_and_rejects_impossible_sizes() {
        let mut s = state();
        s.windows[0].rect = Rect::new([-13, 5], [33, 22]).unwrap();
        s.windows[0].max = [40, 0];
        let resize = |args: &str| plan(&parse(&format!("resize Firefox#12 {args}"))?, &s);
        assert_eq!(
            resize("4").unwrap().tiles[0].rect,
            Rect::new([-10, 10], [40, 20]).unwrap()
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
            .unwrap();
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
        let command = parse("call Firefox#12 | Alacritty#24").unwrap();
        let p = plan(&command, &s).unwrap();
        assert_eq!(p.revision, 7);
        assert_eq!(p.tiles[0].rect.origin(), [0, 0]);
        assert_eq!(p.tiles[0].rect.size(), [60, 80]);
        assert_eq!(p.tiles[1].rect.size(), [60, 80]);
        let p = plan(&parse("call Firefox#12:4 | Alacritty#24").unwrap(), &s).unwrap();
        assert_eq!(p.tiles[0].rect.size()[0], 40);
        assert!(plan(&parse("call Firefox#12 | Firefox#12").unwrap(), &s).is_err());
        assert!(plan(&parse("call Firefox#12:1 | Alacritty#24").unwrap(), &s).is_err());

        let mut overflow = s.clone();
        overflow.windows[0].min[1] = 100;
        overflow.windows[1].min[1] = 120;
        let p = plan(&parse("call Firefox#12 | Alacritty#24").unwrap(), &overflow).unwrap();
        assert_eq!(p.tiles[0].rect.origin()[1], 0);
        assert_eq!(p.tiles[1].rect.origin()[1], 0);

        let moved = plan(&parse("move Firefox#12").unwrap(), &s).unwrap();
        assert_eq!(moved.destination, Some([-40, -30]));
    }

    #[test]
    fn stale_or_modified_transaction_is_rejected_as_a_whole() {
        let mut s = state();
        let mut p = plan(&parse("call A#12 | B#24").unwrap(), &s).unwrap();
        s.revision += 1;
        assert!(s.validate(&p).is_err());
        p.revision = s.revision;
        let origin = p.tiles[1].rect.origin();
        p.tiles[1].rect = Rect::new([origin[0] + 1, origin[1]], p.tiles[1].rect.size()).unwrap();
        assert!(s.validate(&p).is_err());
        let origin = p.tiles[1].rect.origin();
        p.tiles[1].rect = Rect::new([origin[0] - 1, origin[1]], p.tiles[1].rect.size()).unwrap();
        s.windows[1].min[0] = 70;
        assert!(s.validate(&p).is_err());
    }

    #[test]
    fn minimums_remainder_and_fixed_groups_preserve_order() {
        let mut s = state();
        s.windows[0].min[0] = 51;
        let p = plan(&parse("call A#12 | _ | B#24").unwrap(), &s).unwrap();
        assert_eq!(
            p.tiles.iter().map(|t| t.rect.size()[0]).collect::<Vec<_>>(),
            [60, 30, 30]
        );
        let p = plan(&parse("call (A#12 + B#24) | _:3 | _").unwrap(), &s).unwrap();
        assert_eq!(p.tiles[0].rect, p.tiles[1].rect);
        assert_eq!(p.tiles[1].id, Some(24));
        assert!(plan(&parse("call (A#12 | B#24):6 / _").unwrap(), &s).is_ok());
        assert!(plan(&parse("call (A#12 / B#24):5 | _").unwrap(), &s).is_err());
        let p = plan(&parse("call A#12:2 / B#24:3").unwrap(), &s).unwrap();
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
