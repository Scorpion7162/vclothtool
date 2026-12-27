//! Database exports with JSON appearance columns. Retain the original byte
//! ranges so an edit never re-formats account IDs, names or unrelated fields.
use super::*;
use std::{borrow::Cow, ops::Range};

fn record(
    text: &str,
    cursor: &mut usize,
    ranges: &mut Vec<Range<usize>>,
    delimiter: char,
) -> Result<()> {
    ranges.clear();
    let bytes = text.as_bytes();
    loop {
        ensure!(ranges.len() < 4096, "Too many export columns");
        let start = *cursor;
        if bytes.get(start) == Some(&b'"') {
            *cursor += 1;
            loop {
                let end = text[*cursor..].find('"').context("Unclosed field quote")?;
                *cursor += end + 1;
                if bytes.get(*cursor) != Some(&b'"') {
                    break;
                }
                *cursor += 1;
            }
        } else {
            *cursor += text[start..]
                .find(|c| {
                    c == delimiter || c == '\r' || c == '\n' || (c == '"' && delimiter != '\t')
                })
                .unwrap_or(bytes.len() - start);
        }
        ranges.push(start..*cursor);
        match bytes.get(*cursor) {
            None => return Ok(()),
            Some(&ch) if ch == delimiter as u8 => *cursor += 1,
            Some(b'\n') => {
                *cursor += 1;
                return Ok(());
            }
            Some(b'\r') => {
                *cursor += 1;
                if bytes.get(*cursor) == Some(&b'\n') {
                    *cursor += 1;
                }
                return Ok(());
            }
            _ => anyhow::bail!(
                "Unexpected field quote or trailing characters at byte {}",
                *cursor
            ),
        }
    }
}

fn field(raw: &str) -> Cow<'_, str> {
    if raw.starts_with('"') {
        Cow::Owned(raw[1..raw.len() - 1].replace("\"\"", "\""))
    } else {
        Cow::Borrowed(raw)
    }
}

fn payload(name: &str) -> bool {
    matches!(
        name,
        "skin"
            | "appearance"
            | "outfit"
            | "components"
            | "props"
            | "outfitdata"
            | "outfit_data"
            | "data"
    )
}

pub(super) fn convert(
    bytes: &[u8],
    tsv: bool,
    review: &mut Review<'_>,
    mut out: impl Write,
) -> Result<()> {
    let text = std::str::from_utf8(bytes).context("Export the table as UTF-8")?;
    let mut cursor = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut ranges = Vec::new();
    // A quoted heading can contain punctuation. Only unquoted separators
    // select the dialect, and mixed headers are unsafe to infer.
    let delimiter = if tsv {
        '\t'
    } else {
        let mut quoted = false;
        let mut selected = None;
        for ch in text[cursor..].chars() {
            match ch {
                '"' => quoted = !quoted,
                '\r' | '\n' if !quoted => break,
                ',' | ';' if !quoted => {
                    ensure!(
                        selected.get_or_insert(ch) == &ch,
                        "Ambiguous CSV header. Quote commas or semicolons within column names."
                    );
                }
                _ => {}
            }
        }
        selected.unwrap_or(',')
    };
    record(text, &mut cursor, &mut ranges, delimiter).context("Invalid export header")?;
    let mut columns = BTreeMap::new();
    for (index, span) in ranges.iter().enumerate() {
        let name = field(&text[span.clone()]).trim().to_ascii_lowercase();
        ensure!(
            !name.is_empty(),
            "Empty export header at column {}",
            index + 1
        );
        ensure!(
            columns.insert(name.clone(), index).is_none(),
            "Duplicate export column {name}"
        );
    }
    ensure!(
        columns.keys().any(|name| payload(name)),
        "Export requires a JSON appearance column such as skin, outfitdata or components"
    );
    let width = columns.len();
    columns.retain(|name, _| {
        payload(name)
            || matches!(
                name.as_str(),
                "model" | "gender" | "sex" | "outfit_name" | "outfitname" | "label" | "name"
            )
    });
    let mut records = 0;
    let mut written = 0;
    while cursor < bytes.len() {
        progress::checkpoint()?;
        let start = cursor;
        record(text, &mut cursor, &mut ranges, delimiter)
            .with_context(|| format!("Invalid export data row {}", records + 1))?;
        if ranges.len() == 1 && ranges[0].is_empty() {
            continue;
        }
        records += 1;
        ensure!(
            ranges.len() == width,
            "export data row {records} has {} columns, expected {width}",
            ranges.len()
        );
        let path = format!("/row/{records}");
        let mut row = json!({});
        for (name, &index) in &columns {
            let value = field(&text[ranges[index].clone()]);
            if !value.is_empty() {
                row[name] = Value::String(value.into_owned());
            }
        }
        let edits = review.edits.len();
        review.walk(&mut row, None, &path, 0)?;
        if review.edits.len() == edits {
            continue;
        }
        // Apply replacements in file order, including multiple JSON fields.
        let mut changes = Vec::new();
        for (name, &index) in &columns {
            if !payload(name) {
                continue;
            }
            let Some(next) = row[name].as_str() else {
                continue;
            };
            let span = &ranges[index];
            if next != field(&text[span.clone()]) {
                changes.push((span, next));
            }
        }
        changes.sort_unstable_by_key(|(span, _)| span.start);
        for (span, next) in changes {
            out.write_all(&bytes[written..span.start])?;
            if tsv && bytes[span.start] != b'"' {
                ensure!(
                    !next.contains(['\t', '\r', '\n']),
                    "Cannot write multiline raw TSV"
                );
                out.write_all(next.as_bytes())?;
            } else {
                write!(out, "\"{}\"", next.replace('"', "\"\""))?;
            }
            written = span.end;
        }
        debug_assert!(cursor > start);
    }
    ensure!(records > 0, "No export data rows found");
    out.write_all(&bytes[written..])?;
    out.flush()?;
    Ok(())
}
