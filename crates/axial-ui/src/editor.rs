use axial_config::wmc::Action;
use std::ops::Range;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

impl Line {
    pub fn new(text: String) -> Self {
        Self {
            cursor: text.len(),
            anchor: text.len(),
            text,
        }
    }

    pub fn selection(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }
}

#[derive(Default)]
pub struct Editor {
    pub line: Line,
    pub auto_pairs: bool,
    pub history: Vec<String>,
    browsing: Option<(usize, Line)>,
    undo: Vec<Line>,
    redo: Vec<Line>,
}

fn quote_state(before: &str) -> (bool, bool) {
    let mut quoted = false;
    let mut escaped = false;
    for ch in before.chars() {
        if escaped {
            escaped = false;
        } else if quoted && ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            quoted = !quoted;
        }
    }
    (quoted, escaped)
}

impl Editor {
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        if range.is_empty() && text.is_empty() {
            return;
        }
        self.undo.push(self.line.clone());
        self.redo.clear();
        self.browsing = None;
        self.line.text.replace_range(range.clone(), text);
        self.line.cursor = range.start + text.len();
        self.line.anchor = self.line.cursor;
    }

    fn type_text(&mut self, text: &str) {
        let range = self.line.selection();
        if self.auto_pairs && matches!(text, "(" | ")" | "\"") {
            let (before, rest) = self.line.text.split_at(range.start);
            let (quoted, escaped) = quote_state(before);
            if range.is_empty()
                && rest.starts_with(text)
                && ((!quoted && text == ")") || (quoted && !escaped && text == "\""))
            {
                self.line.cursor += 1;
                self.line.anchor = self.line.cursor;
                return;
            }
            if !quoted && matches!(text, "(" | "\"") {
                let close = if text == "(" { ")" } else { text };
                let wrapped = format!("{text}{}{close}", &self.line.text[range.clone()]);
                let (cursor, anchor) = (self.line.cursor, self.line.anchor);
                self.replace(range, &wrapped);
                self.line.cursor = cursor + 1;
                self.line.anchor = anchor + 1;
                return;
            }
        }
        self.replace(range, text);
    }

    pub fn use_history(&self, older: bool) -> bool {
        self.browsing.is_some() || (older && self.line.text.is_empty() && !self.history.is_empty())
    }

    fn recall(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        let (index, draft) = self
            .browsing
            .take()
            .unwrap_or_else(|| (0, self.line.clone()));
        let index = if older {
            (index + 1).min(self.history.len())
        } else {
            index.saturating_sub(1)
        };
        if index == 0 {
            self.line = draft;
        } else {
            self.line = Line::new(self.history[index - 1].clone());
            self.browsing = Some((index, draft));
        }
    }

    pub fn edit(&mut self, action: Option<Action>, utf8: Option<&str>, shift: bool, ctrl: bool) {
        use Action::*;
        let line = &mut self.line;
        let selected = line.selection();
        let (left, right) = line.text.split_at(line.cursor);
        let prev = if ctrl || action == Some(WordLeft) {
            left.trim_end()
                .trim_end_matches(|c: char| !c.is_whitespace())
                .len()
        } else {
            left.char_indices().next_back().map_or(0, |(i, _)| i)
        };
        let next = if ctrl || action == Some(WordRight) {
            line.text.len()
                - right
                    .trim_start_matches(|c: char| !c.is_whitespace())
                    .trim_start()
                    .len()
        } else {
            line.cursor + right.chars().next().map_or(0, char::len_utf8)
        };
        match action {
            Some(Older | Newer | HistoryOlder | HistoryNewer) => {
                self.recall(matches!(action, Some(Older | HistoryOlder)))
            }
            Some(Undo | Redo) => {
                let (from, to) = if action == Some(Undo) {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                if let Some(old) = from.pop() {
                    self.browsing = None;
                    to.push(std::mem::replace(line, old));
                }
            }
            Some(SelectAll) => {
                line.anchor = 0;
                line.cursor = line.text.len();
            }
            Some(key @ (Left | Right | WordLeft | WordRight | Home | End)) => {
                let collapse = !shift && !selected.is_empty();
                line.cursor = match key {
                    Home => 0,
                    End => line.text.len(),
                    Left | WordLeft if collapse => selected.start,
                    Right | WordRight if collapse => selected.end,
                    Left | WordLeft => prev,
                    _ => next,
                };
                if !shift {
                    line.anchor = line.cursor;
                }
            }
            Some(Backspace | Delete) => {
                let range = if !selected.is_empty() {
                    selected
                } else if action == Some(Backspace) {
                    if self.auto_pairs
                        && !ctrl
                        && ((left.ends_with('(') && right.starts_with(')'))
                            || (left.ends_with('"') && right.starts_with('"')))
                        && !quote_state(&line.text[..prev]).0
                    {
                        prev..next
                    } else {
                        prev..line.cursor
                    }
                } else {
                    line.cursor..next
                };
                self.replace(range, "");
            }
            None if !ctrl => {
                if let Some(text) = utf8.filter(|s| !s.is_empty() && !s.contains(char::is_control))
                {
                    self.type_text(text);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_input_keeps_nested_groups_and_literal_names_intact() {
        let mut e = Editor {
            line: Line::new("call ".into()),
            auto_pairs: true,
            ..Default::default()
        };
        for ch in r##"(("日本語 (版)"#12) / #13)"##.chars() {
            e.edit(None, Some(&ch.to_string()), false, false);
        }
        assert_eq!(
            e.line,
            Line::new("call ((\"日本語 (版)\"#12) / #13)".into())
        );
        e.type_text("(");
        e.edit(Some(Action::Backspace), None, false, false);
        assert_eq!(e.line.text, "call ((\"日本語 (版)\"#12) / #13)");
        e.edit(Some(Action::Undo), None, false, false);
        assert!(e.line.text.ends_with("()"));
        assert_eq!(e.line.cursor, e.line.text.len() - 1);
    }

    #[test]
    fn wrapping_preserves_selection_and_undo_restores_it() {
        let mut e = Editor {
            line: Line::new("call #12 | #13".into()),
            auto_pairs: true,
            ..Default::default()
        };
        e.line.cursor = 5;
        let original = e.line.clone();
        e.type_text("(");
        assert_eq!(e.line.text, "call (#12 | #13)");
        assert_eq!(&e.line.text[e.line.selection()], "#12 | #13");
        e.edit(Some(Action::Undo), None, false, false);
        assert_eq!(e.line, original);
    }

    #[test]
    fn reverse_selection_survives_delete_undo_and_history() {
        let mut e = Editor {
            line: Line::new("call 日本語_名".into()),
            history: vec!["move foo_bar#1".into()],
            ..Default::default()
        };
        e.line.cursor = 5;
        let original = e.line.clone();
        e.replace(e.line.selection(), "");
        assert_eq!(e.line, Line::new("call ".into()));
        for action in [Action::Undo, Action::Older, Action::Newer] {
            e.edit(Some(action), None, false, false);
        }
        assert_eq!(e.line, original);
    }
}
