use super::{Candidate, Parser, VERBS, Verb, blur_mode, stats_argument};
use crate::{State, Window};
use std::{borrow::Cow, ops::Range};

const FIELDS: [&str; 7] = ["name", "app", "title", "proc", "pid", "tag", "type"];

pub fn complete(input: &str, cursor: usize, windows: &[Window]) -> Vec<Candidate> {
    complete_ranked(input, cursor, windows, &[])
}

/// Complete the verb or the current target without replacing other arguments.
pub fn complete_command(
    input: &str,
    cursor: usize,
    state: &State,
    recent: &[u64],
) -> Vec<Candidate> {
    if !input.is_char_boundary(cursor) {
        return Vec::new();
    }
    let line = input.trim_start();
    let start = input.len() - line.len();
    let (command, args) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let offset = input.len() - args.len();
    if cursor <= start + command.len() {
        let prefix = input[start..cursor.max(start)].to_ascii_lowercase();
        return VERBS
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .map(|&(name, verb)| keyword(start..offset, name, !matches!(verb, Verb::NoArgs(_))))
            .collect();
    }
    let mut candidates = complete_args(super::verb(command), args, cursor - offset, state, recent);
    for candidate in &mut candidates {
        candidate.range.start += offset;
        candidate.range.end += offset;
    }
    candidates
}

fn keyword(range: Range<usize>, word: impl Into<String>, space: bool) -> Candidate {
    let label = word.into();
    let mut reference = label.clone();
    if space {
        reference.push(' ');
    }
    Candidate {
        range,
        label,
        reference,
        id: 0,
    }
}

// All replacement ranges here are relative to the start of the arguments.
fn complete_args(
    verb: Option<Verb>,
    args: &str,
    cursor: usize,
    state: &State,
    recent: &[u64],
) -> Vec<Candidate> {
    let Some(verb) = verb else {
        return complete_ranked(args, cursor, &state.windows, recent);
    };
    let options = |start: usize, values: &[&str]| {
        let prefix = args[start..cursor].trim_start();
        values
            .iter()
            .filter(|value| value.starts_with(prefix))
            .map(|&value| {
                let mut option = keyword(start..args.len(), value, false);
                if verb == Verb::Priority {
                    option.label = "auto · restore default priority".into();
                }
                option
            })
            .collect::<Vec<_>>()
    };
    let blur_options = |start: usize| {
        let prefix = args[start..cursor].trim_start();
        match blur_mode(prefix.strip_suffix('p').unwrap_or(prefix)) {
            Some(super::BlurMode::Radius(px)) => options(start, &[&format!("{px}px")]),
            _ => options(start, &["on", "off", "auto"]),
        }
    };
    let viewports = |range: Range<usize>| {
        let prefix = args[range.start..cursor].trim_start();
        let space = verb == Verb::Priority && range.end == args.len();
        std::iter::once("viewport".to_string())
            .chain(
                state
                    .viewports
                    .iter()
                    .map(|(_, name)| format!("viewport:{name}")),
            )
            .filter(move |label| label.starts_with(prefix))
            .map(move |label| keyword(range.clone(), label, space))
    };
    let mut target = args;
    let mut candidates = Vec::new();
    match verb {
        Verb::NoArgs(_) => return candidates,
        Verb::Debug => return options(0, &["damage"]),
        Verb::Info => {
            if let Some(rest) = stats_argument(args) {
                let start = args.len() - rest.len();
                if cursor >= start {
                    return viewports(start..args.len()).collect();
                }
            }
            if "stats".starts_with(args[..cursor].trim_start()) {
                let word = args.trim_start();
                let start = args.len() - word.len();
                let len = word.find(char::is_whitespace).unwrap_or(word.len());
                candidates.push(keyword(start..start + len, "stats", false));
            }
        }
        Verb::Resize | Verb::Place | Verb::Blur | Verb::Priority => {
            let (search, value) = target_and_value(verb, args);
            target = search;
            if let Some(start) = value
                && cursor > target.len()
            {
                if start == target.len() {
                    return candidates;
                }
                return match verb {
                    Verb::Blur => blur_options(start.min(cursor)),
                    Verb::Priority => options(start.min(cursor), &["auto"]),
                    _ => candidates,
                };
            }
            if verb == Verb::Priority {
                if cursor <= target.len() {
                    candidates.extend(viewports(0..target.len()));
                }
                if target.trim_start().starts_with("viewport:") {
                    return candidates;
                }
            }
            if verb == Verb::Blur && target == args {
                candidates = blur_options(0);
            }
        }
        _ => {}
    }
    candidates.extend(complete_ranked(target, cursor, &state.windows, recent));
    candidates
}

// Only a complete target can start value completion. A partial search
// still preserves valid trailing arguments when replacing its target.
fn target_and_value(verb: Verb, args: &str) -> (&str, Option<usize>) {
    let mut parser = Parser::new(args);
    let viewport = verb == Verb::Priority
        && args
            .split_whitespace()
            .next()
            .is_some_and(|word| word == "viewport" || word.starts_with("viewport:"));
    if viewport {
        parser.ws();
        parser.take_while(|c| !c.is_whitespace());
    }
    if viewport || parser.window().is_ok() {
        let target = &args[..parser.i];
        parser.ws();
        return (target, Some(parser.i));
    }
    let mut target = args;
    let count = if matches!(verb, Verb::Resize | Verb::Place) {
        2
    } else {
        1
    };
    for _ in 0..count {
        let Some((prefix, suffix)) = target.trim_end().rsplit_once(char::is_whitespace) else {
            break;
        };
        let argument = match verb {
            Verb::Place => suffix.parse::<i64>().is_ok(),
            Verb::Blur => blur_mode(suffix).is_some(),
            Verb::Priority => suffix == "auto" || suffix.parse::<i32>().is_ok(),
            _ => super::Length::parse(suffix).is_ok(),
        };
        if prefix.trim().is_empty() || !argument {
            break;
        }
        target = prefix.trim_end();
    }
    (target, None)
}

/// Complete one expression leaf. Recent IDs are ordered most-recent first.
pub fn complete_ranked(
    input: &str,
    cursor: usize,
    windows: &[Window],
    recent: &[u64],
) -> Vec<Candidate> {
    if !input.is_char_boundary(cursor) {
        return Vec::new();
    }
    let (start, end) = leaf_bounds(input, cursor);
    // A closed group needs an operator before another window can follow.
    if input[..start].ends_with(')') {
        return Vec::new();
    }
    let range = leaf_value_range(input, start, end);
    let tokens = terms(input, range.start, range.end);
    let active = tokens
        .iter()
        .position(|(r, _)| r.start <= cursor && cursor <= r.end);
    let (token, raw) = active
        .map(|i| tokens[i].clone())
        .unwrap_or((cursor..cursor, ""));
    let mut candidates = vec![];
    let prefix = raw.to_ascii_lowercase();
    for field in FIELDS
        .into_iter()
        .filter(|f| !raw.is_empty() && f.starts_with(&prefix))
    {
        candidates.push((0, 0, keyword(token.clone(), format!("{field}:"), false)));
    }
    let selected = referenced_ids(input, &range);
    let filters: Vec<_> = tokens
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != active)
        .map(|(_, (_, s))| Term::new(s))
        .collect();
    let query = Term::new(raw);
    for w in windows {
        if selected.contains(&w.id) || filters.iter().any(|term| term.find(w).is_none()) {
            continue;
        }
        let Some((rank, matched)) = query.find(w) else {
            continue;
        };
        let reference = format_ref(&w.name, w.id);
        let label = match query.field {
            "" => reference.clone(),
            "#" => format!("#{matched} → {reference}"),
            field => format!("{field}:{matched} → {reference}"),
        };
        let recency = recent
            .iter()
            .position(|&id| id == w.id)
            .unwrap_or(usize::MAX);
        candidates.push((
            rank,
            recency,
            Candidate {
                range: range.clone(),
                reference,
                label,
                id: w.id,
            },
        ));
    }
    candidates.sort_by_key(|(rank, recent, c)| (*rank, *recent, c.id));
    candidates.into_iter().map(|(_, _, c)| c).collect()
}

struct Term<'a> {
    field: &'a str,
    value: String,
}

impl<'a> Term<'a> {
    fn new(raw: &'a str) -> Self {
        let (field, value) = if let Some(digits) = raw.strip_prefix('#') {
            ("#", digits)
        } else if let Some((_, id)) = raw.rsplit_once('#')
            && id.bytes().all(|c| c.is_ascii_digit())
        {
            ("#", id)
        } else {
            raw.split_once(':')
                .filter(|(field, _)| FIELDS.contains(field))
                .unwrap_or(("", raw))
        };
        let value = value
            .trim_matches('"')
            .replace(r#"\""#, "\"")
            .replace(r"\\", "\\")
            .to_lowercase();
        Self { field, value }
    }

    fn find<'w>(&self, w: &'w Window) -> Option<(u8, Cow<'w, str>)> {
        let text = match self.field {
            "" => {
                let mut best = None;
                for text in [&w.name, &w.title, &w.process, &w.app] {
                    if let Some(r) = rank(text, &self.value) {
                        best = Some(best.map_or(r, |old: u8| old.min(r)));
                        if r == 0 {
                            break;
                        }
                    }
                }
                return best.map(|r| (r, Cow::Borrowed("")));
            }
            "name" => &w.name,
            "app" => &w.app,
            "title" => &w.title,
            "proc" => &w.process,
            "tag" => &w.tag,
            "type" => &w.kind,
            "pid" | "#" => {
                let digits = if self.field == "pid" {
                    w.pid?.to_string()
                } else {
                    w.id.to_string()
                };
                return digits
                    .starts_with(&self.value)
                    .then(|| (u8::from(digits != self.value), Cow::Owned(digits)));
            }
            _ => return None,
        };
        if text.is_empty() {
            return None;
        }
        rank(text, &self.value).map(|r| (r, Cow::Borrowed(text.as_str())))
    }
}

fn rank(text: &str, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let text = text.to_lowercase();
    if text == query {
        Some(0)
    } else if text.starts_with(query) {
        Some(1)
    } else if text.contains(query) {
        Some(2)
    } else {
        let mut chars = text.chars();
        query
            .chars()
            .all(|needle| chars.by_ref().any(|c| c == needle))
            .then_some(3)
    }
}

fn is_delimiter(c: char) -> bool {
    matches!(c, '|' | '/' | '+' | '(' | ')')
}

// Completion accepts unfinished quotes. Only unquoted characters can
// separate layout leaves, search terms or window IDs.
fn unquoted(input: &str) -> impl Iterator<Item = (usize, char)> {
    let mut quoted = false;
    let mut escaped = false;
    input.char_indices().filter(move |&(_, c)| {
        if escaped {
            escaped = false;
        } else if c == '"' {
            quoted = !quoted;
        } else if quoted {
            escaped = c == '\\';
        }
        !quoted
    })
}

fn leaf_bounds(input: &str, cursor: usize) -> (usize, usize) {
    let mut start = 0;
    for (i, c) in unquoted(input) {
        if is_delimiter(c) {
            if i >= cursor {
                return (start, i);
            }
            start = i + 1;
        }
    }
    (start, input.len())
}

fn leaf_value_range(input: &str, start: usize, end: usize) -> Range<usize> {
    let leaf = input[start..end].trim_start();
    let begin = end - leaf.len();
    let trimmed = leaf.trim_end();
    let mut value_end = begin + trimmed.len();
    if let Some((prefix, suffix)) = trimmed.rsplit_once(':')
        && !prefix
            .split_whitespace()
            .next_back()
            .is_some_and(|word| FIELDS.contains(&word))
        && !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        value_end = begin + prefix.trim_end().len();
    }
    begin..value_end
}

fn terms(input: &str, start: usize, end: usize) -> Vec<(Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut begin = start;
    for (offset, c) in unquoted(&input[start..end]) {
        if c.is_whitespace() {
            let i = start + offset;
            if begin < i {
                out.push((begin..i, &input[begin..i]));
            }
            begin = i + c.len_utf8();
        }
    }
    if begin < end {
        out.push((begin..end, &input[begin..end]));
    }
    out
}

fn referenced_ids(input: &str, target: &Range<usize>) -> Vec<u64> {
    unquoted(input)
        .filter(|(i, c)| *c == '#' && !target.contains(i))
        .filter_map(|(i, _)| {
            let mut parser = super::Parser::new(&input[i + 1..]);
            parser.take_while(|c| c.is_ascii_digit()).parse().ok()
        })
        .collect()
}

fn format_ref(name: &str, id: u64) -> String {
    let reserved = name.chars().any(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '_' | '#' | ':' | '|' | '/' | '+' | '(' | ')' | '"' | '\\'
            )
    });
    if reserved {
        format!(
            "\"{}\"#{id}",
            name.replace('\\', "\\\\").replace('"', "\\\"")
        )
    } else {
        format!("{name}#{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_completion_replaces_only_the_verb_and_advances_to_arguments() {
        let state = State {
            windows: windows(),
            ..Default::default()
        };
        // Only verbs that expect arguments insert a trailing space.
        for (prefix, expected) in [("se", "settings"), ("mo", "move ")] {
            let candidates = complete_command(prefix, prefix.len(), &state, &[]);
            assert_eq!(candidates.len(), 1);
            assert_eq!(candidates[0].reference, expected);
        }
        let mut line = "  resi #12 50vw 100vh".to_string();
        let c = complete_command(&line, 6, &state, &[]).remove(0);
        line.replace_range(c.range, &c.reference);
        assert_eq!(line, "  resize #12 50vw 100vh");
        let inside = complete_command("call ()", 6, &state, &[]);
        assert!(inside.iter().any(|c| c.id == 12 && c.range == (6..6)));
        let grouped = "call (#12 / _) | ";
        let after = grouped.find('|').expect("split operator");
        assert!(complete_command(grouped, after, &state, &[]).is_empty());
        let next = complete_command(grouped, grouped.len(), &state, &[]);
        assert!(next.iter().any(|c| c.id == 18));
    }

    fn windows() -> Vec<Window> {
        vec![
            Window {
                id: 12,
                name: "Firefox Stable".into(),
                title: "Vulkan Documentation".into(),
                app: "org.mozilla.firefox".into(),
                process: "firefox".into(),
                pid: Some(18240),
                kind: "normal".into(),
                tag: "dev tools".into(),
                ..Window::default()
            },
            Window {
                id: 18,
                name: "Firefox_Nightly".into(),
                title: "YouTube".into(),
                app: "org.mozilla.firefox".into(),
                process: "firefox".into(),
                pid: Some(82),
                kind: "dialog".into(),
                tag: "12".into(),
                ..Window::default()
            },
            Window {
                id: 24,
                name: "Visual Studio Code".into(),
                title: "Axial project".into(),
                app: "code".into(),
                process: "code".into(),
                pid: Some(300),
                kind: "normal".into(),
                tag: String::new(),
                ..Window::default()
            },
        ]
    }

    #[test]
    fn combines_typed_terms_with_and_and_fuzzy_matching() {
        let windows = windows();
        let query = "proc:ffx tag:\"dev tools\"";
        let results = complete(query, query.len(), &windows);
        assert_eq!(results.iter().map(|c| c.id).collect::<Vec<_>>(), [12]);
        let hits = complete("pid:18240", 9, &windows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].range, 0..9);
        let query = "type:dialog #1";
        assert_eq!(complete(query, query.len(), &windows)[0].id, 18);
        let query = "proc:nope tag:dev";
        assert!(complete(query, query.len(), &windows).is_empty());
    }

    #[test]
    fn handles_incomplete_terms_and_quoted_escapes() {
        let windows = windows();
        assert_eq!(complete("name:", 5, &windows).len(), 3);
        let query = "name:\"Visual Studio";
        assert_eq!(complete(query, query.len(), &windows)[0].id, 24);
        let escaped = [Window {
            id: 7,
            name: r#"A \"quoted" name"#.into(),
            ..Window::default()
        }];
        let query = r##"name:"A \\\"quoted\" name""##;
        let candidate = &complete(query, query.len(), &escaped)[0];
        assert_eq!(candidate.reference, r##""A \\\"quoted\" name"#7"##);
    }

    #[test]
    fn replacement_preserves_the_size_and_other_terms() {
        let ws = windows();
        let input = "call old#4 | name:Fire tag:dev:3 / tail#8";
        let cursor = input.find(" tag").expect("cursor after the name");
        let candidate = &complete(input, cursor, &ws)[0];
        assert_eq!(&input[candidate.range.clone()], "name:Fire tag:dev");
        assert_eq!(&input[candidate.range.end..], ":3 / tail#8");
        let unicode = "name:火";
        assert!(complete(unicode, unicode.len() - 1, &ws).is_empty());
    }

    #[test]
    fn completes_field_names_values_and_numeric_prefixes() {
        let ws = windows();
        assert!(
            complete("pi", 2, &ws)
                .iter()
                .any(|c| c.id == 0 && c.reference == "pid:")
        );
        let mut input = "pid:18".to_string();
        let c = &complete(&input, input.len(), &ws)[0];
        input.replace_range(c.range.clone(), &c.reference);
        let state = crate::State {
            grid: [1; 2],
            windows: ws.clone(),
            ..Default::default()
        };
        assert_eq!(
            super::super::resolve(&format!("move {input}"), &state)
                .expect("completed move")
                .tiles[0]
                .id,
            Some(12)
        );
        assert!(complete("tag:1", 5, &ws).iter().any(|c| c.id == 18));
        assert!(complete("title:Vulk", 10, &ws).iter().any(|c| c.id == 12));
    }

    #[test]
    fn ranks_exact_prefix_partial_then_recent_and_excludes_used_windows() {
        let ws = windows();
        let ids: Vec<_> = complete_ranked("Firefox", 7, &ws, &[18, 12])
            .iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, [18, 12]);
        assert_eq!(
            complete(
                "Firefox_Nightly#18 | Fire",
                "Firefox_Nightly#18 | Fire".len(),
                &ws
            )
            .iter()
            .map(|c| c.id)
            .collect::<Vec<_>>(),
            [12]
        );
    }

    #[test]
    fn id_prefix_completion_quotes_names_with_spaces_or_underscores() {
        let ws = windows();
        for (prefix, expected) in [
            ("#2", r##""Visual Studio Code"#24"##),
            ("#18", r##""Firefox_Nightly"#18"##),
        ] {
            let candidate = &complete(prefix, prefix.len(), &ws)[0];
            assert_eq!(candidate.reference, expected);
            assert_eq!(candidate.range, 0..prefix.len());
        }
    }
}
