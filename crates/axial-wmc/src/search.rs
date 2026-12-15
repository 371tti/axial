use super::Candidate;
use axial_management::Window;
/// Complete the window leaf containing `cursor`. Search terms in that leaf are ANDed.
/// Delimiters inside quoted values and escaped quotes are treated as ordinary text.
pub fn complete(input: &str, cursor: usize, windows: &[Window]) -> Vec<Candidate> {
    if cursor > input.len() || !input.is_char_boundary(cursor) {
        return Vec::new();
    }
    let (leaf_start, leaf_end) = leaf_bounds(input, cursor);
    let (start, search_end, query) = leaf_query(input, leaf_start, leaf_end);
    let Some(terms) = parse_terms(query) else {
        return Vec::new();
    };
    windows
        .iter()
        .filter(|window| terms.iter().all(|term| term.matches(window)))
        .map(|window| Candidate {
            range: start..search_end,
            reference: format_ref(&window.name, window.id),
            id: window.id,
        })
        .collect()
}

fn is_delimiter(c: char) -> bool {
    matches!(c, '|' | '/' | '+' | '(' | ')')
}

fn leaf_bounds(input: &str, cursor: usize) -> (usize, usize) {
    let mut start = 0;
    let mut quoted = false;
    let mut chars = input.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' if quoted => {
                chars.next();
            }
            '"' => quoted = !quoted,
            _ if !quoted && is_delimiter(c) => {
                if i >= cursor {
                    return (start, i);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    (start, input.len())
}

fn leaf_query(input: &str, start: usize, end: usize) -> (usize, usize, &str) {
    let leaf = input[start..end].trim_start();
    let start = end - leaf.len();
    let mut query = leaf.trim_end();
    if let Some((prefix, n)) = query.rsplit_once(':')
        && !n.trim().is_empty()
        && n.trim().bytes().all(|b| b.is_ascii_digit())
        && !matches!(
            prefix.split_whitespace().next_back(),
            Some("pid" | "app" | "type" | "tag" | "name" | "proc")
        )
    {
        query = prefix.trim_end();
    }
    (start, start + query.len(), query)
}

#[derive(Debug)]
struct Term {
    field: Field,
    value: String,
}

#[derive(Debug)]
enum Field {
    Any,
    Name,
    Process,
    App,
    Kind,
    Pid,
    Tag,
    Id,
}

impl Term {
    fn matches(&self, window: &Window) -> bool {
        let value = self.value.as_str();
        let fuzzy = |haystack: &str| subsequence(haystack, value);
        match self.field {
            Field::Any => {
                fuzzy(&window.name)
                    || fuzzy(&window.title)
                    || fuzzy(&window.process)
                    || fuzzy(&window.app)
                    || fuzzy(&window.kind)
                    || fuzzy(&window.tag)
                    || window
                        .pid
                        .is_some_and(|pid| subsequence(&pid.to_string(), value))
                    || subsequence(&window.id.to_string(), value)
            }
            Field::Name => fuzzy(&window.name),
            Field::Process => fuzzy(&window.process),
            Field::App => fuzzy(&window.app),
            Field::Kind => fuzzy(&window.kind),
            Field::Pid => window
                .pid
                .is_some_and(|pid| prefix(&pid.to_string(), value)),
            Field::Tag => fuzzy(&window.tag),
            Field::Id => prefix(&window.id.to_string(), value),
        }
    }
}

fn prefix(value: &str, query: &str) -> bool {
    value.starts_with(query)
}

/// Case-insensitive subsequence matching allows short, non-contiguous queries such as `ffx`.
fn subsequence(value: &str, query: &str) -> bool {
    let mut chars = value.chars().flat_map(char::to_lowercase);
    query
        .chars()
        .flat_map(char::to_lowercase)
        .all(|needle| chars.by_ref().any(|candidate| candidate == needle))
}

fn parse_terms(query: &str) -> Option<Vec<Term>> {
    let mut terms = Vec::new();
    let mut i = 0;
    while i < query.len() {
        while query[i..].chars().next().is_some_and(char::is_whitespace) {
            i += query[i..].chars().next()?.len_utf8();
        }
        if i == query.len() {
            break;
        }
        let mut token = String::new();
        let mut quoted = false;
        let mut escaped = false;
        while i < query.len() {
            let c = query[i..].chars().next()?;
            if quoted {
                i += c.len_utf8();
                if escaped {
                    if !matches!(c, '"' | '\\') {
                        token.push('\\');
                    }
                    token.push(c);
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    quoted = false;
                } else {
                    token.push(c);
                }
            } else if c == '"' {
                quoted = true;
                i += c.len_utf8();
            } else if c.is_whitespace() {
                break;
            } else {
                token.push(c);
                i += c.len_utf8();
            }
        }
        if escaped {
            token.push('\\');
        }
        if i < query.len() && query[i..].chars().next()?.is_whitespace() {
            i += query[i..].chars().next()?.len_utf8();
        }
        terms.push(parse_term(&token)?);
    }
    Some(terms)
}

fn parse_term(token: &str) -> Option<Term> {
    let (field, value) = match token.split_once(':') {
        Some(("name", value)) => (Field::Name, value),
        Some(("proc", value)) => (Field::Process, value),
        Some(("app", value)) => (Field::App, value),
        Some(("type", value)) => (Field::Kind, value),
        Some(("pid", value)) => (Field::Pid, value),
        Some(("tag", value)) => (Field::Tag, value),
        Some(_) => return None,
        None if token.starts_with('#') => (Field::Id, &token[1..]),
        None => (Field::Any, token),
    };
    Some(Term {
        field,
        value: value.to_lowercase(),
    })
}

fn format_ref(name: &str, id: u64) -> String {
    let reserved = name.chars().any(|c| {
        c.is_whitespace()
            || matches!(c, '_' | '#' | ':' | '|' | '/' | '+' | '(' | ')' | '"' | '\\')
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
                name: "Firefox Nightly".into(),
                title: "YouTube".into(),
                app: "org.mozilla.firefox".into(),
                process: "firefox".into(),
                pid: Some(82),
                kind: "dialog".into(),
                tag: "media".into(),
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
        let query = "proc:nope tag:media";
        assert!(complete(query, query.len(), &windows).is_empty());
    }

    #[test]
    fn handles_incomplete_terms_and_quoted_escapes() {
        let windows = windows();
        assert_eq!(complete("name:", 5, &windows).len(), 3);
        let query = "name:\"Visual Studio";
        assert_eq!(complete(query, query.len(), &windows)[0].id, 24);
        let escaped = vec![Window {
            id: 7,
            name: "A \"quoted\" name".into(),
            ..Window::default()
        }];
        let query = r##"name:"A \"quoted\" name""##;
        assert_eq!(complete(query, query.len(), &escaped)[0].id, 7);
    }

    #[test]
    fn replaces_utf8_leaf_but_preserves_size_suffix() {
        let windows = windows();
        let input = "call old#4 | Vulk:3 / tail#8";
        let cursor = input.find("Vulk").unwrap() + "Vulk".len();
        let c = &complete(input, cursor, &windows)[0];
        assert_eq!(&input[c.range.clone()], "Vulk");
        assert_eq!(&input[c.range.end..], ":3 / tail#8");

        let unicode = "name:火";
        assert_eq!(complete(unicode, unicode.len(), &windows).len(), 0);
        assert!(complete(unicode, unicode.len() - 1, &windows).is_empty());
    }

    #[test]
    fn emits_escaped_reference_and_supports_id_prefix_search() {
        let quoted = vec![Window {
            id: 37,
            name: "Visual Studio Code".into(),
            ..Window::default()
        }];
        let candidate = &complete("#3", 2, &quoted)[0];
        assert_eq!(candidate.reference, "\"Visual Studio Code\"#37");
        assert_eq!(candidate.range, 0..2);
        assert_eq!(format_ref("A \\\"B", 1), "\"A \\\\\\\"B\"#1");
    }
}
