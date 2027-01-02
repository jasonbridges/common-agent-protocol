//! Linear-time CommonMark-aware scanner for code blocks, comments, anchors, links, and metadata.

use std::collections::{BTreeMap, BTreeSet};

use crate::{ValidationError, require};

fn expand_tabs(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut col = 0usize;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = 4 - (col % 4);
            for _ in 0..spaces {
                out.push(' ');
            }
            col += spaces;
        } else {
            out.push(ch);
            col += 1;
        }
    }
    out
}

fn text_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(str::to_string)
        .collect()
}

fn match_fence(s: &str) -> Option<(char, usize, &str)> {
    let leading = s.bytes().take_while(|&b| b == b' ').count();
    if leading > 3 {
        return None;
    }
    let rest = s.get(leading..)?;
    let first = rest.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = rest.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    let tail = rest.get(count..)?;
    Some((first, count, tail))
}

fn match_quote(s: &str) -> Option<usize> {
    let leading = s.bytes().take_while(|&b| b == b' ').count();
    if leading > 3 {
        return None;
    }
    if s.get(leading..leading + 1) != Some(">") {
        return None;
    }
    let mut end = leading + 1;
    if s.get(end..end + 1) == Some(" ") {
        end += 1;
    }
    Some(end)
}

fn is_rule(s: &str) -> bool {
    let leading = s.bytes().take_while(|&b| b == b' ').count();
    if leading > 3 {
        return false;
    }
    let rest = s.get(leading..).unwrap_or("").trim_end_matches(' ');
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut count = 0usize;
    for ch in rest.chars() {
        if ch == first {
            count += 1;
        } else if ch != ' ' {
            return false;
        }
    }
    count >= 3
}

/// Returns `(marker_end, spaces_after_marker, ordered_digits_opt)`.
fn match_list_item(s: &str) -> Option<(usize, usize, Option<&str>)> {
    let leading = s.bytes().take_while(|&b| b == b' ').count();
    if leading > 3 {
        return None;
    }
    let rest = s.get(leading..)?;
    let (marker_len, digits) = if let Some(b) = rest.as_bytes().first()
        && matches!(b, b'-' | b'*' | b'+')
    {
        (1, None)
    } else {
        let d = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&d) {
            return None;
        }
        let delim = rest.as_bytes().get(d)?;
        if !matches!(delim, b'.' | b')') {
            return None;
        }
        (d + 1, rest.get(..d))
    };
    let after = rest.get(marker_len..)?;
    let spaces = after.bytes().take_while(|&b| b == b' ').count();
    if spaces == 0 && !after.is_empty() {
        return None;
    }
    Some((leading + marker_len, spaces, digits))
}

fn match_heading(s: &str) -> Option<String> {
    let trimmed = s.trim_start();
    let leading = s.len() - trimmed.len();
    if leading > 3 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = trimmed.get(hashes..)?;
    if !after.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let content = after.trim().trim_end_matches('#').trim_end();
    if content.is_empty() {
        None
    } else {
        Some(content.to_string())
    }
}

fn starts_block(s: &str) -> bool {
    let t = s.trim_start();
    if match_heading(t).is_some() || t.starts_with('>') || t.starts_with('|') {
        return true;
    }
    if let Some(first) = t.chars().next()
        && matches!(first, '-' | '*' | '+')
        && t.get(1..).is_some_and(|r| r.starts_with(' '))
    {
        return true;
    }
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && let Some(after) = t.get(digits..)
        && let Some(delim) = after.as_bytes().first()
        && matches!(delim, b'.' | b')')
        && after.get(1..).is_some_and(|r| r.starts_with(' '))
    {
        return true;
    }
    false
}

/// Stateful CommonMark container/fence tracker matching `CodeBlocks` in `verify_documentation.py`.
#[derive(Default)]
pub struct CodeBlocks {
    containers: Vec<usize>,
    marker: Option<(char, usize)>,
    paragraph: bool,
    pub indented: bool,
    pub rest: String,
}

impl CodeBlocks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn code(&mut self, line: &str) -> bool {
        let expanded = expand_tabs(line);
        let mut rest = expanded.as_str();
        let mut matched = 0usize;
        for &width in &self.containers {
            if width == 0 {
                let Some(q_end) = match_quote(rest) else {
                    break;
                };
                rest = rest.get(q_end..).unwrap_or("");
            } else if rest.trim().is_empty() {
                rest = "";
            } else if rest.get(..width).unwrap_or("").trim().is_empty() {
                rest = rest.get(width..).unwrap_or("");
            } else {
                break;
            }
            matched += 1;
        }
        self.rest = rest.to_string();
        if let Some((mc, mlen)) = self.marker {
            if matched == self.containers.len() {
                if let Some((cc, clen, tail)) = match_fence(rest)
                    && cc == mc
                    && clen >= mlen
                    && tail.trim().is_empty()
                {
                    self.marker = None;
                }
                return true;
            }
            self.marker = None;
        }
        let rest_owned = rest.to_string();
        self.open(&rest_owned, matched)
    }

    fn open(&mut self, initial: &str, matched: usize) -> bool {
        let mut rest = initial;
        let mut opened = Vec::new();
        let mut paragraph = self.paragraph;
        loop {
            let item = if is_rule(rest) {
                None
            } else {
                match_list_item(rest)
            };
            if let Some(q_end) = match_quote(rest) {
                opened.push(0usize);
                rest = rest.get(q_end..).unwrap_or("");
            } else if let Some((marker_end, spaces, digits)) = item
                && !(paragraph
                    && matched == self.containers.len()
                    && (marker_end + spaces == rest.len()
                        || (digits.is_some() && digits != Some("1"))))
            {
                let eff_spaces = if marker_end + spaces < rest.len() && (1..=4).contains(&spaces) {
                    spaces
                } else {
                    1
                };
                let width = marker_end + eff_spaces;
                opened.push(width);
                rest = rest.get(width..).unwrap_or("");
            } else {
                break;
            }
            paragraph = false;
        }
        self.rest = rest.to_string();
        let fence = match_fence(rest).and_then(|(c, n, tail)| {
            if c == '`' && tail.contains('`') {
                None
            } else {
                Some((c, n))
            }
        });
        let block = fence.is_some() || match_heading(rest).is_some() || is_rule(rest);
        if !opened.is_empty() || block || rest.trim().is_empty() || !self.paragraph {
            self.containers.truncate(matched);
            self.containers.extend(opened);
        }
        if let Some(f) = fence {
            self.marker = Some(f);
        }
        self.indented = rest.starts_with("    ") && !(self.paragraph && self.containers.is_empty());
        self.paragraph = !rest.trim().is_empty() && !block && !self.indented;
        fence.is_some()
    }
}

fn strip_code_spans_block(block: &str) -> String {
    let bytes = block.as_bytes();
    let mut out = String::with_capacity(block.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if b == b'\\' {
            let next = block.get(i..).and_then(|s| s.chars().nth(1));
            out.push('\\');
            i += 1;
            if let Some(ch) = next {
                out.push(ch);
                i += ch.len_utf8();
            }
            continue;
        }
        if b == b'`' {
            let run_len = bytes
                .get(i..)
                .unwrap_or(&[])
                .iter()
                .take_while(|&&x| x == b'`')
                .count();
            let mut j = i + run_len;
            let mut closed = None;
            while j < bytes.len() {
                if bytes.get(j) == Some(&b'`') {
                    let close_len = bytes
                        .get(j..)
                        .unwrap_or(&[])
                        .iter()
                        .take_while(|&&x| x == b'`')
                        .count();
                    if close_len == run_len {
                        closed = Some(j + close_len);
                        break;
                    }
                    j += close_len;
                } else {
                    j += 1;
                }
            }
            if let Some(end) = closed {
                let inner = block.get(i..end).unwrap_or("");
                for _ in 0..inner.bytes().filter(|&x| x == b'\n').count() {
                    out.push('\n');
                }
                i = end;
            } else {
                for _ in 0..run_len {
                    out.push('`');
                }
                i += run_len;
            }
            continue;
        }
        if let Some(ch) = block.get(i..).and_then(|s| s.chars().next()) {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Remove inline code spans per paragraph while preserving every line boundary.
pub fn without_code_spans(text: &str) -> String {
    let mut result = Vec::new();
    let mut block = Vec::new();
    let mut blocks = CodeBlocks::new();

    let flush = |block: &mut Vec<String>, result: &mut Vec<String>| {
        if !block.is_empty() {
            let joined = block.join("\n");
            result.push(strip_code_spans_block(&joined));
            block.clear();
        }
    };

    for line in text.split('\n') {
        if blocks.code(line) || blocks.indented {
            flush(&mut block, &mut result);
            result.push(line.to_string());
            continue;
        }
        if line.trim().is_empty() || starts_block(line) {
            flush(&mut block, &mut result);
        }
        block.push(line.to_string());
        if line.trim().is_empty() || match_heading(line).is_some() {
            flush(&mut block, &mut result);
        }
    }
    flush(&mut block, &mut result);
    result.join("\n")
}

fn opens_comment(lines: &[String], number: usize, position: usize) -> bool {
    let line = lines.get(number).map(String::as_str).unwrap_or("");
    if line.get(position + 4..).unwrap_or("").contains("-->") {
        return true;
    }
    let indent = line.len() - line.trim_start().len();
    if position == indent {
        return indent < 4
            || lines
                .get(number + 1..)
                .unwrap_or(&[])
                .iter()
                .any(|l| l.contains("-->"));
    }
    for later in lines.get(number + 1..).unwrap_or(&[]) {
        if later.trim().is_empty() {
            return false;
        }
        if later.contains("-->") {
            return true;
        }
    }
    false
}

/// Blank HTML comments outside code blocks/spans while keeping every line boundary.
pub fn without_comments(text: &str) -> String {
    let mut blocks = CodeBlocks::new();
    let mut commented = false;
    let lines = text_lines(text);
    let mut result = Vec::with_capacity(lines.len());

    for (number, line) in lines.iter().enumerate() {
        if !commented && blocks.code(line) {
            result.push(line.clone());
            continue;
        }
        let mut kept = String::with_capacity(line.len());
        let mut pos = 0usize;
        while pos < line.len() {
            let rem = line.get(pos..).unwrap_or("");
            if commented {
                if let Some(end) = rem.find("-->") {
                    commented = false;
                    pos += end + 3;
                } else {
                    break;
                }
            } else if rem.starts_with("<!-->") || rem.starts_with("<!--->") {
                if let Some(gt) = rem.find('>') {
                    pos += gt + 1;
                } else {
                    break;
                }
            } else if rem.starts_with("<!--") {
                if !opens_comment(&lines, number, pos) {
                    kept.push_str("<!--");
                    pos += 4;
                } else {
                    commented = true;
                    pos += 4;
                }
            } else if rem.starts_with('\\') {
                kept.push('\\');
                pos += 1;
                if let Some(ch) = line.get(pos..).and_then(|s| s.chars().next()) {
                    kept.push(ch);
                    pos += ch.len_utf8();
                }
            } else if rem.starts_with('`') {
                let run_len = rem.bytes().take_while(|&b| b == b'`').count();
                let mut j = run_len;
                let mut found_end = None;
                let rb = rem.as_bytes();
                while j < rb.len() {
                    if rb.get(j) == Some(&b'`') {
                        let clen = rb
                            .get(j..)
                            .unwrap_or(&[])
                            .iter()
                            .take_while(|&&x| x == b'`')
                            .count();
                        if clen == run_len {
                            found_end = Some(j + clen);
                            break;
                        }
                        j += clen;
                    } else {
                        j += 1;
                    }
                }
                let take = found_end.unwrap_or(run_len);
                kept.push_str(rem.get(..take).unwrap_or(""));
                pos += take;
            } else if let Some(ch) = rem.chars().next() {
                kept.push(ch);
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        result.push(kept);
    }
    result.join("\n")
}

/// Remove fenced code and comments, and optionally inline code spans.
pub fn visible_markdown(text: &str, strip_inline_code: bool) -> String {
    let mut blocks = CodeBlocks::new();
    let no_comments = without_comments(text);
    let raw_lines: Vec<&str> = no_comments.split('\n').collect();
    let hidden: Vec<bool> = raw_lines.iter().map(|l| blocks.code(l)).collect();
    let stripped = if strip_inline_code {
        without_code_spans(&no_comments)
    } else {
        no_comments
    };
    stripped
        .split('\n')
        .zip(hidden)
        .map(|(line, is_code)| if is_code { "" } else { line })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_link_target(s: &str) -> Option<String> {
    let after_paren = s.strip_prefix('(')?.trim_start_matches([' ', '\t', '\n']);
    if let Some(after_lt) = after_paren.strip_prefix('<') {
        let end = after_lt.find(['>', '\n'])?;
        if after_lt.get(end..end + 1) == Some(">") {
            let target = after_lt.get(..end)?;
            return (!target.is_empty()).then(|| target.to_string());
        }
        return None;
    }
    let end = after_paren
        .find(|c: char| c.is_whitespace() || c == ')')
        .unwrap_or(after_paren.len());
    if end == 0 {
        return None;
    }
    Some(after_paren.get(..end)?.to_string())
}

/// Extract targets of inline links, supporting nested images/brackets and wrapped text.
pub fn inline_links(text: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut blocks = Vec::new();
    let mut cur = Vec::new();
    for line in text.split('\n') {
        if line.trim_matches([' ', '\t']).is_empty() {
            if !cur.is_empty() {
                blocks.push(cur.join("\n"));
                cur.clear();
            }
        } else {
            cur.push(line);
        }
    }
    if !cur.is_empty() {
        blocks.push(cur.join("\n"));
    }

    for block in blocks {
        let mut opened = 0usize;
        let mut pos = 0usize;
        while pos < block.len() {
            let rem = block.get(pos..).unwrap_or("");
            let Some(ch) = rem.chars().next() else {
                break;
            };
            if ch == '\\' {
                pos += 1;
                if let Some(next) = rem.get(1..).and_then(|s| s.chars().next()) {
                    pos += next.len_utf8();
                }
                continue;
            }
            if ch == '[' {
                opened += 1;
            } else if ch == ']' && opened > 0 {
                opened -= 1;
                if let Some(target) = parse_link_target(block.get(pos + 1..).unwrap_or("")) {
                    links.push(target);
                }
            }
            pos += ch.len_utf8();
        }
    }
    links
}

fn parse_reference_def(line: &str) -> Option<(String, String)> {
    let leading = line.bytes().take_while(|&b| b == b' ').count();
    if leading > 3 {
        return None;
    }
    let after_open = line.get(leading..)?.strip_prefix('[')?;
    let close = after_open.find(']')?;
    let label = after_open.get(..close)?;
    if label.is_empty() || label.contains('\n') {
        return None;
    }
    let after_colon = after_open.get(close + 1..)?.strip_prefix(':')?.trim_start();
    let target = if let Some(after_lt) = after_colon.strip_prefix('<') {
        let end = after_lt.find('>')?;
        after_lt.get(..end)?.to_string()
    } else {
        let end = after_colon
            .find(|c: char| c.is_whitespace())
            .unwrap_or(after_colon.len());
        after_colon.get(..end)?.to_string()
    };
    (!target.is_empty()).then(|| (label.to_lowercase(), target))
}

fn reference_uses(content: &str) -> Vec<(String, String)> {
    let mut uses = Vec::new();
    let mut pos = 0usize;
    while pos < content.len() {
        let rem = content.get(pos..).unwrap_or("");
        if rem.starts_with('\\') {
            pos += 1;
            if let Some(ch) = rem.get(1..).and_then(|s| s.chars().next()) {
                pos += ch.len_utf8();
            }
            continue;
        }
        if rem.starts_with('[')
            && let Some(end1) = rem.get(1..).and_then(|s| s.find([']', '\n']))
            && rem.get(1 + end1..1 + end1 + 1) == Some("]")
            && rem.get(1 + end1 + 1..1 + end1 + 2) == Some("[")
            && let Some(end2) = rem.get(1 + end1 + 2..).and_then(|s| s.find([']', '\n']))
            && rem.get(1 + end1 + 2 + end2..1 + end1 + 2 + end2 + 1) == Some("]")
        {
            let text_label = rem.get(1..1 + end1).unwrap_or("").to_string();
            let ref_label = rem
                .get(1 + end1 + 2..1 + end1 + 2 + end2)
                .unwrap_or("")
                .to_string();
            uses.push((text_label, ref_label));
            pos += 1 + end1 + 2 + end2 + 1;
            continue;
        }
        if let Some(ch) = rem.chars().next() {
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    uses
}

/// Return `(all_checked_targets, used_visible_targets)`.
pub fn markdown_targets(text: &str) -> Result<(Vec<String>, Vec<String>), ValidationError> {
    let visible = visible_markdown(text, true);
    let mut definitions = BTreeMap::new();
    let mut kept_lines = Vec::new();
    for line in visible.split('\n') {
        if let Some((label, target)) = parse_reference_def(line) {
            definitions.insert(label, target);
        } else {
            kept_lines.push(line);
        }
    }
    let content = kept_lines.join("\n");
    let mut links = inline_links(&content);
    for (text_label, ref_label) in reference_uses(&content) {
        let key = if ref_label.is_empty() {
            text_label.to_lowercase()
        } else {
            ref_label.to_lowercase()
        };
        let target = definitions.get(&key).ok_or_else(|| {
            ValidationError::msg(format!("missing Markdown reference definition: {key}"))
        })?;
        links.push(target.clone());
    }
    let mut checked = links.clone();
    checked.extend(definitions.values().cloned());
    Ok((checked, links))
}

fn explicit_anchors(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower = line.to_ascii_lowercase();
    let mut pos = 0usize;
    while let Some(rel) = lower.get(pos..).and_then(|s| s.find("<a")) {
        let start = pos + rel;
        let after_a = lower.get(start + 2..).unwrap_or("");
        if after_a.starts_with(|c: char| c.is_whitespace())
            && let Some(gt_rel) = after_a.find('>')
        {
            let tag_inner = line.get(start + 2..start + 2 + gt_rel).unwrap_or("");
            let tag_lower = tag_inner.to_ascii_lowercase();
            for attr in ["id", "name"] {
                let mut apos = 0usize;
                while let Some(arel) = tag_lower.get(apos..).and_then(|s| s.find(attr)) {
                    let astart = apos + arel;
                    let prev_ok = astart == 0
                        || tag_lower
                            .get(..astart)
                            .and_then(|s| s.chars().next_back())
                            .is_some_and(|c| c.is_whitespace());
                    let after_attr = tag_inner.get(astart + attr.len()..).unwrap_or("");
                    let trimmed = after_attr.trim_start();
                    if prev_ok && let Some(after_eq) = trimmed.strip_prefix('=') {
                        let after_eq = after_eq.trim_start();
                        if let Some(q) = after_eq.chars().next()
                            && (q == '"' || q == '\'')
                            && let Some(end) = after_eq.get(1..).and_then(|s| s.find(q))
                        {
                            let val = after_eq.get(1..1 + end).unwrap_or("");
                            if !val.is_empty() {
                                out.push(val.to_string());
                            }
                        }
                    }
                    apos = astart + attr.len();
                }
            }
            pos = start + 2 + gt_rel + 1;
        } else {
            pos = start + 2;
        }
    }
    out
}

fn strip_heading_links_and_markup(name: &str) -> String {
    // Replace [text](url) with text.
    let mut no_links = String::with_capacity(name.len());
    let mut pos = 0usize;
    while pos < name.len() {
        let rem = name.get(pos..).unwrap_or("");
        if rem.starts_with('[')
            && let Some(close_b) = rem.get(1..).and_then(|s| s.find(']'))
            && rem.get(1 + close_b + 1..1 + close_b + 2) == Some("(")
            && let Some(close_p) = rem.get(1 + close_b + 2..).and_then(|s| s.find(')'))
        {
            no_links.push_str(rem.get(1..1 + close_b).unwrap_or(""));
            pos += 1 + close_b + 2 + close_p + 1;
            continue;
        }
        if let Some(ch) = rem.chars().next() {
            no_links.push(ch);
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    // Strip tags outside backtick spans; keep code text without backticks.
    let mut cleaned = String::with_capacity(no_links.len());
    pos = 0;
    while pos < no_links.len() {
        let rem = no_links.get(pos..).unwrap_or("");
        if rem.starts_with('`') {
            let run_len = rem.bytes().take_while(|&b| b == b'`').count();
            let rb = rem.as_bytes();
            let mut j = run_len;
            let mut found = None;
            while j < rb.len() {
                if rb.get(j) == Some(&b'`') {
                    let clen = rb
                        .get(j..)
                        .unwrap_or(&[])
                        .iter()
                        .take_while(|&&x| x == b'`')
                        .count();
                    if clen == run_len {
                        found = Some(j);
                        break;
                    }
                    j += clen;
                } else {
                    j += 1;
                }
            }
            if let Some(end_inner) = found {
                cleaned.push_str(rem.get(run_len..end_inner).unwrap_or(""));
                pos += end_inner + run_len;
            } else {
                cleaned.push_str(rem.get(..run_len).unwrap_or(""));
                pos += run_len;
            }
            continue;
        }
        if rem.starts_with('<')
            && let Some(gt) = rem.find('>')
        {
            pos += gt + 1;
            continue;
        }
        if let Some(ch) = rem.chars().next() {
            cleaned.push(ch);
            pos += ch.len_utf8();
        } else {
            break;
        }
    }
    cleaned
}

fn is_setext_underline(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && (t.bytes().all(|b| b == b'=') || t.bytes().all(|b| b == b'-'))
}

/// Extract GitHub-style heading anchors and explicit `<a id|name>` anchors.
pub fn markdown_anchors(raw: &str) -> BTreeSet<String> {
    let mut blocks = CodeBlocks::new();
    let mut result = BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let no_comments = without_comments(raw);
    let lines: Vec<&str> = no_comments.split('\n').collect();
    let outside_owned = without_code_spans(&no_comments);
    let outside_lines: Vec<&str> = outside_owned.split('\n').collect();

    for (index, line) in lines.iter().enumerate() {
        if blocks.code(line) {
            continue;
        }
        if let Some(out_line) = outside_lines.get(index) {
            result.extend(explicit_anchors(out_line));
        }
        let mut name = match_heading(&blocks.rest).unwrap_or_default();
        if name.is_empty()
            && !line.trim().is_empty()
            && lines.get(index + 1).is_some_and(|n| is_setext_underline(n))
            && !line.trim_start().starts_with(['-', '*', '+', '>', '|'])
        {
            name = line.trim().to_string();
        }
        if name.is_empty() {
            continue;
        }
        let lower = strip_heading_links_and_markup(&name).to_lowercase();
        let slug: String = lower
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '_' || c.is_whitespace() || *c == '-')
            .collect::<String>()
            .trim()
            .replace(' ', "-");
        if !slug.is_empty() {
            let mut occurrence = *seen.get(&slug).unwrap_or(&0);
            let mut candidate = if occurrence == 0 {
                slug.clone()
            } else {
                format!("{slug}-{occurrence}")
            };
            while result.contains(&candidate) {
                occurrence += 1;
                candidate = format!("{slug}-{occurrence}");
            }
            seen.insert(slug, occurrence + 1);
            result.insert(candidate);
        }
    }
    result
}

/// Check whether `visible` (with inline code retained) contains a nonempty value line for `field`.
pub fn has_metadata_field(visible: &str, field: &str) -> bool {
    let field_lower = field.to_ascii_lowercase();
    for line in visible.lines() {
        let mut s = line.trim_start_matches([' ', '\t']);
        if let Some(first) = s.chars().next()
            && matches!(first, '-' | '*')
            && let Some(after) = s.get(1..)
            && after.starts_with([' ', '\t'])
        {
            s = after.trim_start_matches([' ', '\t']);
        }
        let value = if let Some(inner) = s.strip_prefix("**")
            && let Some(head) = inner.get(..field_lower.len())
            && head.eq_ignore_ascii_case(&field_lower)
            && let Some(rest) = inner.get(field_lower.len()..)
        {
            rest.strip_prefix(":**")
        } else if let Some(head) = s.get(..field_lower.len())
            && head.eq_ignore_ascii_case(&field_lower)
            && let Some(rest) = s.get(field_lower.len()..)
        {
            rest.strip_prefix(':')
        } else {
            None
        };
        if let Some(val) = value {
            let trimmed = val.trim();
            if !trimmed.is_empty() && !trimmed.trim_matches(['*', '_', ' ', '\t', '`']).is_empty() {
                return true;
            }
        }
    }
    false
}

/// Convenience helper validating all required metadata fields exist on a Markdown document.
pub fn check_metadata_fields(
    content: &str,
    fields: &[&str],
    path: &str,
) -> Result<(), ValidationError> {
    let visible = visible_markdown(content, false);
    for field in fields {
        require(
            has_metadata_field(&visible, field),
            format!("{path}: missing metadata {field}"),
        )?;
    }
    Ok(())
}
