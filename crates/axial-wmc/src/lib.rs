use std::{io::Write, ops::Range};

mod search;
pub use search::complete;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub range: Range<usize>,
    pub reference: String,
    pub id: u64,
}

pub use axial_management::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Move(u64),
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
                self.fail("expected move or call")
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
            if b == self.i {
                return self.fail("expected window reference");
            }
            if &self.s[b..self.i] == "_" {
                return self.fail("reserved window name");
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
            let center = [
                i128::from(w.rect.origin[0]) + i128::from(w.rect.size[0]) / 2,
                i128::from(w.rect.origin[1]) + i128::from(w.rect.size[1]) / 2,
            ];
            let dest = [
                center[0] - i128::from(state.view.size[0]) / 2,
                center[1] - i128::from(state.view.size[1]) / 2,
            ];
            plan.destination = Some([snap(dest[0], state.grid[0])?, snap(dest[1], state.grid[1])?]);
            plan.tiles.push(Tile {
                id: Some(*id),
                rect: w.rect,
            });
        }
        Command::Call(layout) => {
            let extent = [
                state.view.size[0] / state.grid[0],
                state.view.size[1] / state.grid[1],
            ];
            let measured = Measured::new(layout, state)?;
            let mins = measured.min;
            let size = [extent[0].max(mins[0]), extent[1].max(mins[1])];
            let px_height = i128::from(pixels(size[1], state.grid[1])?);
            let bottom = snap(
                i128::from(state.view.origin[1]) + i128::from(state.view.size[1]),
                state.grid[1],
            )?;
            let top = i64::try_from(i128::from(bottom) - px_height)
                .map_err(|_| "layout coordinate overflow")?;
            let anchor = [snap(i128::from(state.view.origin[0]), state.grid[0])?, top];
            measured.emit(state.grid, anchor, size, &mut plan.tiles)?;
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
fn snap(x: i128, g: u32) -> Result<i64, String> {
    let g = i128::from(g);
    let n = ((x + g / 2).div_euclid(g)) * g;
    i64::try_from(n).map_err(|_| "snapped coordinate overflow".into())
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
                    [0, 1].map(|i| w.min[i].div_ceil(state.grid[i]).max(1)),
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
                    rect: Rect { origin, size },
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
                if i == 1 {
                    let spare = cells[i] - sizes.iter().sum::<u32>();
                    origin[i] = origin[i]
                        .checked_add(pixels(spare, grid[i])?.into())
                        .ok_or("Layout coordinate overflow")?;
                }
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

pub fn execute(plan: &Plan, writer: impl Write) -> std::io::Result<()> {
    axial_management::send(writer, plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axial_management::{Rect, State, Window};

    fn state() -> State {
        State {
            revision: 7,
            viewport: 2,
            view: Rect {
                origin: [3, 5],
                size: [120, 80],
            },
            zoom: 1.,
            grid: [10, 10],
            windows: vec![
                Window {
                    id: 12,
                    name: "Firefox".into(),
                    title: "Vulkan Documentation".into(),
                    process: "firefox".into(),
                    tag: "dev".into(),
                    min: [20, 10],
                    rect: Rect {
                        origin: [0, 0],
                        size: [30, 20],
                    },
                    ..Window::default()
                },
                Window {
                    id: 24,
                    name: "Alacritty".into(),
                    min: [10, 20],
                    rect: Rect {
                        origin: [0, 0],
                        size: [20, 20],
                    },
                    ..Window::default()
                },
            ],
        }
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
        assert_eq!(p.tiles[0].rect.origin, [0, 10]);
        assert_eq!(p.tiles[0].rect.size, [60, 80]);
        assert_eq!(p.tiles[1].rect.size, [60, 80]);
        let p = plan(&parse("call Firefox#12:4 | Alacritty#24").unwrap(), &s).unwrap();
        assert_eq!(p.tiles[0].rect.size[0], 40);
        assert!(plan(&parse("call Firefox#12 | Firefox#12").unwrap(), &s).is_err());
        assert!(plan(&parse("call Firefox#12:1 | Alacritty#24").unwrap(), &s).is_err());

        let mut overflow = s.clone();
        overflow.windows[0].min[1] = 100;
        overflow.windows[1].min[1] = 120;
        let p = plan(&parse("call Firefox#12 | Alacritty#24").unwrap(), &overflow).unwrap();
        assert_eq!(p.tiles[0].rect.origin[1], -30);
        assert_eq!(p.tiles[1].rect.origin[1], -30);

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
        p.tiles[1].rect.origin[0] += 1;
        assert!(s.validate(&p).is_err());
        p.tiles[1].rect.origin[0] -= 1;
        s.windows[1].min[0] = 70;
        assert!(s.validate(&p).is_err());
    }

    #[test]
    fn minimums_remainder_and_fixed_groups_preserve_order() {
        let mut s = state();
        s.windows[0].min[0] = 51;
        let p = plan(&parse("call A#12 | _ | B#24").unwrap(), &s).unwrap();
        assert_eq!(
            p.tiles.iter().map(|t| t.rect.size[0]).collect::<Vec<_>>(),
            [60, 30, 30]
        );
        let p = plan(&parse("call (A#12 + B#24) | _:3 | _").unwrap(), &s).unwrap();
        assert_eq!(p.tiles[0].rect, p.tiles[1].rect);
        assert_eq!(p.tiles[1].id, Some(24));
        assert!(plan(&parse("call (A#12 | B#24):6 / _").unwrap(), &s).is_ok());
        assert!(plan(&parse("call (A#12 / B#24):5 | _").unwrap(), &s).is_err());
        let p = plan(&parse("call A#12:2 / B#24:3").unwrap(), &s).unwrap();
        assert_eq!(p.tiles[0].rect.origin[1], 40);
        assert_eq!(p.tiles[1].rect.origin[1], 60);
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
