//! Text-level edits of one member inside a JSON / JSONC document.
//!
//! A config such as `~/.claude.json` or `opencode.jsonc` belongs to the user and to other
//! tools, so installing or removing our entry must not re-serialise the file: that would drop
//! comments, change key order, indentation and line endings. These helpers locate the exact
//! byte range of the managed member and splice only that range; every other byte is kept.
//! The scanner understands `//` and `/* */` comments, trailing commas, a leading BOM and
//! non-ASCII text (all structural characters are ASCII, so byte offsets stay on char
//! boundaries).

use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Map, Value};

struct Member {
    key: String,
    key_start: usize,
    value_start: usize,
    value_end: usize,
    /// Offset of the comma that follows this member, if any.
    comma: Option<usize>,
}

struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

struct Style {
    unit: String,
    eol: &'static str,
}

struct Edit {
    pos: usize,
    remove: usize,
    text: String,
}

fn skip_trivia(b: &[u8], mut i: usize) -> usize {
    loop {
        match b.get(i) {
            Some(c) if c.is_ascii_whitespace() => i += 1,
            Some(b'/') if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            Some(b'/') if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            }
            _ => return i,
        }
    }
}

fn skip_string(b: &[u8], start: usize) -> Result<usize, String> {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Ok(i + 1),
            _ => i += 1,
        }
    }
    Err("unterminated string in config".to_string())
}

fn skip_value(b: &[u8], start: usize) -> Result<usize, String> {
    match b.get(start) {
        Some(b'"') => skip_string(b, start),
        Some(b'{' | b'[') => {
            let mut depth = 0usize;
            let mut i = start;
            while i < b.len() {
                match b[i] {
                    b'"' => {
                        i = skip_string(b, i)?;
                        continue;
                    }
                    b'/' if matches!(b.get(i + 1), Some(b'/' | b'*')) => {
                        i = skip_trivia(b, i);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            Err("unterminated object or array in config".to_string())
        }
        Some(_) => {
            let mut i = start;
            while i < b.len()
                && !matches!(b[i], b',' | b'}' | b']' | b'/')
                && !b[i].is_ascii_whitespace()
            {
                i += 1;
            }
            Ok(i)
        }
        None => Err("unexpected end of config".to_string()),
    }
}

fn parse_object(s: &str, open: usize) -> Result<Object, String> {
    let b = s.as_bytes();
    let mut members = Vec::new();
    let mut i = open + 1;
    loop {
        i = skip_trivia(b, i);
        match b.get(i) {
            Some(b'}') => {
                return Ok(Object {
                    open,
                    close: i,
                    members,
                })
            }
            Some(b'"') => {}
            _ => return Err("unexpected token in config object".to_string()),
        }
        let key_start = i;
        let key_end = skip_string(b, i)?;
        let key: String = serde_json::from_str(&s[key_start..key_end])
            .map_err(|e| format!("invalid key in config: {e}"))?;
        i = skip_trivia(b, key_end);
        if b.get(i) != Some(&b':') {
            return Err("expected ':' after key in config".to_string());
        }
        let value_start = skip_trivia(b, i + 1);
        let value_end = skip_value(b, value_start)?;
        i = skip_trivia(b, value_end);
        let comma = (b.get(i) == Some(&b',')).then_some(i);
        members.push(Member {
            key,
            key_start,
            value_start,
            value_end,
            comma,
        });
        if comma.is_some() {
            i += 1;
        } else if b.get(i) != Some(&b'}') {
            return Err("expected ',' or '}' in config object".to_string());
        }
    }
}

fn root_object(s: &str) -> Result<Object, String> {
    let start = if s.starts_with('\u{feff}') { 3 } else { 0 };
    let i = skip_trivia(s.as_bytes(), start);
    if s.as_bytes().get(i) != Some(&b'{') {
        return Err("expected top-level JSON object".to_string());
    }
    parse_object(s, i)
}

/// Walks `path` from the root. Returns the deepest object reached and how many segments
/// were found; fewer than `path.len()` means the next segment is missing in that object.
fn descend(s: &str, path: &[&str]) -> Result<(Object, usize), String> {
    let mut obj = root_object(s)?;
    for (depth, seg) in path.iter().enumerate() {
        let Some(m) = obj.members.iter().rev().find(|m| m.key == *seg) else {
            return Ok((obj, depth));
        };
        if s.as_bytes().get(m.value_start) != Some(&b'{') {
            return Err(format!("expected '{seg}' to be an object"));
        }
        let start = m.value_start;
        obj = parse_object(s, start)?;
    }
    Ok((obj, path.len()))
}

fn line_start(b: &[u8], pos: usize) -> usize {
    b[..pos]
        .iter()
        .rposition(|c| *c == b'\n')
        .map_or(0, |p| p + 1)
}

fn line_indent(s: &str, pos: usize) -> &str {
    let b = s.as_bytes();
    let start = line_start(b, pos);
    let mut end = start;
    while end < pos && matches!(b[end], b' ' | b'\t') {
        end += 1;
    }
    &s[start..end]
}

fn starts_own_line(b: &[u8], pos: usize) -> bool {
    b[line_start(b, pos)..pos]
        .iter()
        .all(|c| matches!(c, b' ' | b'\t'))
}

fn detect_style(s: &str, root: &Object) -> Style {
    let eol = if s.contains("\r\n") { "\r\n" } else { "\n" };
    let root_indent = line_indent(s, root.open);
    let unit = root
        .members
        .iter()
        .find(|m| starts_own_line(s.as_bytes(), m.key_start))
        .and_then(|m| line_indent(s, m.key_start).strip_prefix(root_indent))
        .filter(|u| !u.is_empty())
        .unwrap_or("  ")
        .to_string();
    Style { unit, eol }
}

fn render(value: &Value, base_indent: &str, style: &Style, pretty: bool) -> String {
    if !pretty {
        return serde_json::to_string(value).unwrap_or_default();
    }
    let mut buf = Vec::new();
    let fmt = PrettyFormatter::with_indent(style.unit.as_bytes());
    let mut ser = Serializer::with_formatter(&mut buf, fmt);
    if value.serialize(&mut ser).is_err() {
        return String::new();
    }
    let text = String::from_utf8(buf).unwrap_or_default();
    text.replace('\n', &format!("{}{base_indent}", style.eol))
}

fn nest(path: &[&str], key: &str, value: &Value) -> Value {
    let mut cur = Map::new();
    cur.insert(key.to_string(), value.clone());
    let mut out = Value::Object(cur);
    for seg in path.iter().rev() {
        let mut m = Map::new();
        m.insert((*seg).to_string(), out);
        out = Value::Object(m);
    }
    out
}

/// End of a comment that sits on the same line right after `pos`, else `pos`.
fn trailing_comment_end(b: &[u8], pos: usize) -> usize {
    let mut i = pos;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    match (b.get(i), b.get(i + 1)) {
        (Some(b'/'), Some(b'/')) => {
            while i < b.len() && !matches!(b[i], b'\n' | b'\r') {
                i += 1;
            }
            i
        }
        (Some(b'/'), Some(b'*')) => {
            let mut j = i + 2;
            while j + 1 < b.len() && !(b[j] == b'*' && b[j + 1] == b'/') {
                if b[j] == b'\n' {
                    return pos;
                }
                j += 1;
            }
            if j + 1 >= b.len() {
                return pos;
            }
            let end = j + 2;
            let mut k = end;
            while matches!(b.get(k), Some(b' ' | b'\t' | b'\r')) {
                k += 1;
            }
            if matches!(b.get(k), None | Some(b'\n')) {
                end
            } else {
                pos
            }
        }
        _ => pos,
    }
}

fn apply(s: &str, mut edits: Vec<Edit>) -> String {
    let mut out = s.to_string();
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by(|a, b| edits[*b].pos.cmp(&edits[*a].pos).then(b.cmp(a)));
    for idx in order {
        let e = std::mem::replace(
            &mut edits[idx],
            Edit {
                pos: 0,
                remove: 0,
                text: String::new(),
            },
        );
        out.replace_range(e.pos..e.pos + e.remove, &e.text);
    }
    out
}

fn insert_member(s: &str, obj: &Object, style: &Style, key: &str, value: &Value) -> Vec<Edit> {
    let b = s.as_bytes();
    let quoted = serde_json::to_string(key).unwrap_or_default();
    let multiline = s[obj.open..obj.close].contains('\n');
    if !multiline {
        let text = format!("{quoted}: {}", render(value, "", style, false));
        return match obj.members.last() {
            None if s[obj.open + 1..obj.close].trim().is_empty() => vec![Edit {
                pos: obj.open + 1,
                remove: obj.close - obj.open - 1,
                text: format!(" {text} "),
            }],
            None => vec![Edit {
                pos: obj.close,
                remove: 0,
                text: format!("{text} "),
            }],
            Some(last) => match last.comma {
                Some(c) => vec![Edit {
                    pos: c + 1,
                    remove: 0,
                    text: format!(" {text},"),
                }],
                None => vec![Edit {
                    pos: last.value_end,
                    remove: 0,
                    text: format!(", {text}"),
                }],
            },
        };
    }
    let obj_indent = line_indent(s, obj.open).to_string();
    let member_indent = obj
        .members
        .first()
        .filter(|m| starts_own_line(b, m.key_start))
        .map_or_else(
            || format!("{obj_indent}{}", style.unit),
            |m| line_indent(s, m.key_start).to_string(),
        );
    let text = format!("{quoted}: {}", render(value, &member_indent, style, true));
    let eol = style.eol;
    match obj.members.last() {
        None if s[obj.open + 1..obj.close].trim().is_empty() => vec![Edit {
            pos: obj.open + 1,
            remove: obj.close - obj.open - 1,
            text: format!("{eol}{member_indent}{text}{eol}{obj_indent}"),
        }],
        None => vec![Edit {
            pos: obj.open + 1,
            remove: 0,
            text: format!("{eol}{member_indent}{text}"),
        }],
        Some(last) => match last.comma {
            Some(c) => vec![Edit {
                pos: trailing_comment_end(b, c + 1),
                remove: 0,
                text: format!("{eol}{member_indent}{text},"),
            }],
            None => {
                let at = trailing_comment_end(b, last.value_end);
                let tail = format!("{eol}{member_indent}{text}");
                if at == last.value_end {
                    vec![Edit {
                        pos: at,
                        remove: 0,
                        text: format!(",{tail}"),
                    }]
                } else {
                    vec![
                        Edit {
                            pos: last.value_end,
                            remove: 0,
                            text: ",".to_string(),
                        },
                        Edit {
                            pos: at,
                            remove: 0,
                            text: tail,
                        },
                    ]
                }
            }
        },
    }
}

/// Sets `path.key` to `value`, replacing only that member (or adding it, creating missing
/// parent objects). Everything else in `raw` is left byte-for-byte as it was.
pub fn upsert_member(raw: &str, path: &[&str], key: &str, value: &Value) -> Result<String, String> {
    let (obj, reached) = descend(raw, path)?;
    let style = detect_style(raw, &root_object(raw)?);
    let edits = if reached == path.len() {
        match obj.members.iter().rev().find(|m| m.key == key) {
            Some(m) => {
                let indent = line_indent(raw, m.key_start);
                vec![Edit {
                    pos: m.value_start,
                    remove: m.value_end - m.value_start,
                    text: render(value, indent, &style, true),
                }]
            }
            None => insert_member(raw, &obj, &style, key, value),
        }
    } else {
        let nested = nest(&path[reached + 1..], key, value);
        insert_member(raw, &obj, &style, path[reached], &nested)
    };
    Ok(apply(raw, edits))
}

fn expand_to_line(b: &[u8], start: usize, end: usize) -> (usize, usize) {
    if !starts_own_line(b, start) {
        // Inline member: also drop the blank run on one side so no double space is left.
        let mut from = start;
        let mut to = end;
        if b.get(end - 1) == Some(&b',') {
            while matches!(b.get(to), Some(b' ' | b'\t')) {
                to += 1;
            }
        } else {
            while from > 0 && matches!(b[from - 1], b' ' | b'\t') {
                from -= 1;
            }
        }
        return (from, to);
    }
    let mut i = end;
    while matches!(b.get(i), Some(b' ' | b'\t' | b'\r')) {
        i += 1;
    }
    match b.get(i) {
        Some(b'\n') => (line_start(b, start), i + 1),
        None => (line_start(b, start), i),
        _ => (start, end),
    }
}

fn remove_one(s: &str, path: &[&str], key: &str) -> Result<Option<String>, String> {
    let (obj, reached) = descend(s, path)?;
    if reached != path.len() {
        return Ok(None);
    }
    let Some(idx) = obj.members.iter().rposition(|m| m.key == key) else {
        return Ok(None);
    };
    let b = s.as_bytes();
    let m = &obj.members[idx];
    let mut edits = Vec::new();
    let end = m.comma.map_or(m.value_end, |c| c + 1);
    if m.comma.is_none() && idx > 0 {
        if let Some(pc) = obj.members[idx - 1].comma {
            edits.push(Edit {
                pos: pc,
                remove: 1,
                text: String::new(),
            });
        }
    }
    let (from, to) = expand_to_line(b, m.key_start, end);
    edits.push(Edit {
        pos: from,
        remove: to - from,
        text: String::new(),
    });
    let mut out = apply(s, edits);
    if obj.members.len() == 1 {
        // The object is now empty: collapse its interior to `{}` unless a comment lives there.
        let shift = to - from;
        let close = obj.close - shift;
        if out[obj.open + 1..close].trim().is_empty() {
            out.replace_range(obj.open + 1..close, "");
        }
    }
    Ok(Some(out))
}

/// Removes `path.key` (every duplicate of it). `None` when it is not present.
pub fn remove_member(raw: &str, path: &[&str], key: &str) -> Result<Option<String>, String> {
    let mut current = raw.to_string();
    let mut changed = false;
    while let Some(next) = remove_one(&current, path, key)? {
        current = next;
        changed = true;
    }
    Ok(changed.then_some(current))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry() -> Value {
        json!({ "command": "/opt/aevra", "args": ["mcp"] })
    }

    #[test]
    fn insert_then_remove_is_byte_identical_for_multiline_files() {
        let original = "{\n  // keep me\n  \"theme\": \"dark\", /* inline */\n  \"mcpServers\": {\n    \"other\": { \"command\": \"é\" } // trailing\n  }\n}\n";
        let with = upsert_member(original, &["mcpServers"], "aevra-desktop", &entry()).unwrap();
        assert!(with.contains("// keep me") && with.contains("/* inline */"));
        assert!(
            with.contains("// trailing\n    \"aevra-desktop\"") || with.contains("// trailing")
        );
        let value: Value =
            serde_json::from_str(&crate::agents::config_edit::strip_jsonc(&with)).unwrap();
        assert_eq!(value["mcpServers"]["aevra-desktop"], entry());
        let back = remove_member(&with, &["mcpServers"], "aevra-desktop")
            .unwrap()
            .unwrap();
        assert_eq!(back, original);
    }

    #[test]
    fn trailing_comment_stays_with_its_own_member() {
        let original = "{\n  \"a\": 1 // about a\n}\n";
        let with = upsert_member(original, &[], "k", &json!(2)).unwrap();
        assert_eq!(with, "{\n  \"a\": 1, // about a\n  \"k\": 2\n}\n");
    }

    #[test]
    fn creates_missing_parents_and_keeps_tabs_and_crlf() {
        let original = "{\r\n\t\"a\": 1\r\n}\r\n";
        let with = upsert_member(original, &["mcp"], "aevra-desktop", &json!({"x": 1})).unwrap();
        assert_eq!(
            with,
            "{\r\n\t\"a\": 1,\r\n\t\"mcp\": {\r\n\t\t\"aevra-desktop\": {\r\n\t\t\t\"x\": 1\r\n\t\t}\r\n\t}\r\n}\r\n"
        );
    }

    #[test]
    fn replaces_an_existing_entry_in_place_with_trailing_commas() {
        let original =
            "{\n  \"mcp\": {\n    \"aevra-desktop\": { \"old\": true },\n    \"z\": 1,\n  },\n}\n";
        let with = upsert_member(original, &["mcp"], "aevra-desktop", &json!({"new": 1})).unwrap();
        assert_eq!(
            with,
            "{\n  \"mcp\": {\n    \"aevra-desktop\": {\n      \"new\": 1\n    },\n    \"z\": 1,\n  },\n}\n"
        );
        let removed = remove_member(&with, &["mcp"], "aevra-desktop")
            .unwrap()
            .unwrap();
        assert_eq!(removed, "{\n  \"mcp\": {\n    \"z\": 1,\n  },\n}\n");
    }

    #[test]
    fn single_line_objects_and_bom_and_missing_member() {
        let with = upsert_member("\u{feff}{ \"a\": 1 }", &[], "k", &json!(true)).unwrap();
        assert_eq!(with, "\u{feff}{ \"a\": 1, \"k\": true }");
        assert!(remove_member(&with, &[], "nope").unwrap().is_none());
        assert_eq!(
            remove_member(&with, &[], "k").unwrap().unwrap(),
            "\u{feff}{ \"a\": 1 }"
        );
    }

    #[test]
    fn refuses_a_non_object_parent() {
        let err = upsert_member("{\"mcp\": []}", &["mcp"], "k", &json!(1)).unwrap_err();
        assert!(err.contains("expected 'mcp' to be an object"), "{err}");
    }
}
