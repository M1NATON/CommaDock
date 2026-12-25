//! Shared text structure: protected technical spans and safe model-sized chunks.
use anyhow::{Result, bail};
use std::ops::Range;

const MODEL_WORD_LIMIT: usize = 200;

/// Lines with their exact endings (`\n` or `\r\n`), lossless for concatenation.
pub fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
}

/// Sorted, non-overlapping UTF-8 byte ranges of URLs, emails, inline/fenced
/// backtick code, `::` identifiers and obvious file paths.
pub fn protected_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    backticks(text, &mut ranges);
    for (start, end) in tokens(text) {
        scan_token(text, start, end, &mut ranges);
    }
    merge(ranges)
}

/// Splits text into model-safe chunks while preserving every byte. Lines longer
/// than 200 words are cut only after sentence/phrase punctuation; if no safe
/// boundary exists, it refuses instead of corrupting the text.
pub fn model_lines(text: &str) -> Result<Vec<&str>> {
    split_model_lines(text, |s| Ok(super::word_spans(s).len() <= MODEL_WORD_LIMIT))
}

pub(crate) fn split_model_lines(
    text: &str,
    mut fits: impl FnMut(&str) -> Result<bool>,
) -> Result<Vec<&str>> {
    let mut out = Vec::new();
    if text.is_empty() {
        return Ok(out);
    }
    for line in paragraphs(text) {
        let body_len = line.trim_end_matches(['\r', '\n']).len();
        let body = &line[..body_len];
        if body.is_empty() || fits(body)? {
            out.push(line);
            continue;
        }
        let cuts = safe_boundaries(body);
        let protected = protected_ranges(body);
        let mut start = 0;
        while start < body.len() {
            if fits(&body[start..])? {
                out.push(&line[start..line.len()]);
                break;
            }
            let mut chosen = None;
            for &cut in cuts.iter().filter(|&&cut| cut > start) {
                if protected.iter().any(|r| r.start < cut && cut < r.end) {
                    continue;
                }
                if fits(&body[start..cut])? {
                    chosen = Some(cut);
                } else {
                    break;
                }
            }
            let Some(end) = chosen else {
                bail!("Слишком длинная строка без безопасных границ: раздели её на абзацы");
            };
            out.push(&line[start..end]);
            start = end;
        }
    }
    Ok(out)
}

fn tokens(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, i));
            }
        } else {
            start.get_or_insert(i);
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

fn backticks(text: &str, out: &mut Vec<Range<usize>>) {
    let mut i = 0;
    while i < text.len() {
        let Some(rel) = text[i..].find('`') else {
            break;
        };
        let start = i + rel;
        let n = text[start..].bytes().take_while(|b| *b == b'`').count();
        let mut search = start + n;
        let mut end = None;
        while let Some(rel) = text[search..].find('`') {
            let p = search + rel;
            let m = text[p..].bytes().take_while(|b| *b == b'`').count();
            if m == n {
                end = Some(p + m);
                break;
            }
            search = p + m;
        }
        let stop = end.unwrap_or_else(|| {
            if n >= 3 {
                text.len()
            } else {
                text[start..].find('\n').map_or(text.len(), |p| start + p)
            }
        });
        out.push(start..stop);
        i = stop;
    }
}

fn scan_token(text: &str, start: usize, end: usize, out: &mut Vec<Range<usize>>) {
    let token = &text[start..end];
    let bytes = token.as_bytes();

    let mut search = 0;
    while let Some(rel) = token[search..].find("://") {
        let colon = search + rel;
        let mut s = colon;
        while s > 0 && bytes[s - 1].is_ascii_alphabetic() {
            s -= 1;
        }
        let scheme = &token[s..colon];
        if ["http", "https", "ftp"]
            .iter()
            .any(|x| scheme.eq_ignore_ascii_case(x))
        {
            let a = start + s;
            let b = trim_url_end(text, a, end);
            if b > a {
                out.push(a..b);
            }
        }
        search = colon + 3;
    }

    if bytes.len() >= 4 {
        for i in 0..=bytes.len() - 4 {
            if bytes[i..i + 4].eq_ignore_ascii_case(b"www.")
                && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
            {
                let a = start + i;
                let b = trim_url_end(text, a, end);
                if b > a {
                    out.push(a..b);
                }
            }
        }
    }

    for at in bytes
        .iter()
        .enumerate()
        .filter_map(|(i, b)| (*b == b'@').then_some(i))
    {
        let mut a = at;
        while a > 0 {
            let Some((p, c)) = token[..a].char_indices().next_back() else {
                break;
            };
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-') {
                a = p;
            } else {
                break;
            }
        }
        let mut b = at + 1;
        while b < token.len() {
            let Some(c) = token[b..].chars().next() else {
                break;
            };
            if c.is_alphanumeric() || matches!(c, '.' | '-') {
                b += c.len_utf8();
            } else {
                break;
            }
        }
        while b > at + 1 && token.as_bytes()[b - 1] == b'.' {
            b -= 1;
        }
        let local = &token[a..at];
        let domain = &token[at + 1..b];
        let tld_ok = domain
            .rsplit('.')
            .next()
            .is_some_and(|t| t.chars().count() >= 2 && t.chars().all(char::is_alphabetic));
        if !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && tld_ok {
            out.push(start + a..start + b);
        }
    }

    let mut pos = 0;
    while let Some(rel) = token[pos..].find("::") {
        let at = pos + rel;
        let mut a = at;
        while a > 0 {
            let Some((p, c)) = token[..a].char_indices().next_back() else {
                break;
            };
            if c.is_alphanumeric() || matches!(c, '_' | ':' | '$') {
                a = p;
            } else {
                break;
            }
        }
        let mut b = at + 2;
        while b < token.len() {
            let Some(c) = token[b..].chars().next() else {
                break;
            };
            if c.is_alphanumeric() || matches!(c, '_' | ':' | '$') {
                b += c.len_utf8();
            } else {
                break;
            }
        }
        out.push(start + a..start + b);
        pos = b;
    }

    let trimmed = token.trim_matches(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '<'
                    | '>'
                    | '"'
                    | '\''
                    | '«'
                    | '»'
                    | ','
                    | ';'
                    | '.'
                    | '!'
                    | '?'
            )
    });
    if looks_like_path(trimmed)
        && let Some(rel) = token.find(trimmed)
    {
        let a = start + rel;
        out.push(a..a + trimmed.len());
    }
}

fn trim_url_end(text: &str, start: usize, mut end: usize) -> usize {
    while let Some(c) = text[start..end].chars().next_back() {
        let open = match c {
            ')' => '(',
            ']' => '[',
            '}' => '{',
            _ => '\0',
        };
        if open != '\0' {
            let slice = &text[start..end];
            let opens = slice.chars().filter(|x| *x == open).count();
            let closes = slice.chars().filter(|x| *x == c).count();
            if closes > opens {
                end -= c.len_utf8();
                continue;
            }
            break;
        }
        if matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '»' | '”' | '’'
        ) {
            end -= c.len_utf8();
            continue;
        }
        break;
    }
    end
}

fn looks_like_path(s: &str) -> bool {
    if s.len() < 2 || s.chars().any(char::is_whitespace) {
        return false;
    }
    let b = s.as_bytes();
    if s.starts_with('/')
        || s.starts_with("./")
        || s.starts_with("../")
        || s.starts_with("~/")
        || s.starts_with("~\\")
        || s.starts_with("\\\\")
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && matches!(b[2], b'\\' | b'/'))
    {
        return true;
    }
    if !s.contains(['/', '\\']) {
        return false;
    }
    let last = s.rsplit(['/', '\\']).next().unwrap_or("");
    last.rsplit_once('.').is_some_and(|(name, ext)| {
        !name.is_empty()
            && (1..=8).contains(&ext.len())
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|r| r.start < r.end);
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        if let Some(last) = out.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
            continue;
        }
        out.push(r);
    }
    out
}

fn safe_boundaries(text: &str) -> Vec<usize> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    for (i, &(pos, c)) in chars.iter().enumerate() {
        let dash = c == '-'
            && i > 0
            && chars[i - 1].1.is_whitespace()
            && i + 1 < chars.len()
            && chars[i + 1].1.is_whitespace();
        let punct = matches!(c, '.' | '!' | '?' | '…' | ',' | ';' | ':' | '—' | '–') || dash;
        if !punct {
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && chars[j].1.is_whitespace() {
            j += 1;
        }
        if j == i + 1 || j >= chars.len() {
            continue;
        }
        if c == '.' && is_abbreviation(text, pos) {
            continue;
        }
        out.push(chars[j].0);
    }
    out
}

fn is_abbreviation(text: &str, dot: usize) -> bool {
    let before = &text[..dot];
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '.'))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let word = before[start..].trim_end_matches('.').to_lowercase();
    if word.is_empty() {
        return false;
    }
    if word.chars().count() == 1 {
        return true;
    }
    matches!(
        word.as_str(),
        "mr" | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "st"
            | "etc"
            | "vs"
            | "fig"
            | "no"
            | "т"
            | "д"
            | "г"
            | "гг"
            | "им"
            | "ул"
            | "ст"
            | "см"
            | "п"
            | "пп"
            | "к"
            | "кв"
            | "руб"
            | "тыс"
            | "млн"
            | "млрд"
    )
}
