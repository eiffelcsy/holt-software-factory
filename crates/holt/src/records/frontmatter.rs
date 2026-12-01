//! Read headers and change individual fields without reserializing the document.
use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;

pub fn split(text: &str) -> Result<(&str, &str)> {
    let rest = text.strip_prefix("---\n").context("missing YAML header")?;
    let end = rest.find("\n---\n").context("unterminated YAML header")?;
    Ok((&rest[..end], &rest[end + 5..]))
}
pub fn parse<T: DeserializeOwned>(text: &str) -> Result<T> {
    Ok(serde_yaml_ng::from_str(split(text)?.0)?)
}
fn comment_at(line: &str) -> usize {
    let (mut single, mut double, mut escaped) = (false, false, false);
    for (i, c) in line.char_indices() {
        if c == '#'
            && !single
            && !double
            && (i == 0 || line.as_bytes()[i - 1].is_ascii_whitespace())
        {
            return i;
        }
        if c == '\'' && !double {
            single = !single;
        }
        if c == '"' && !single && !escaped {
            double = !double;
        }
        escaped = c == '\\' && !escaped;
    }
    line.len()
}
pub fn set_field(text: &str, key: &str, value: &str) -> Result<String> {
    let (yaml, _) = split(text)?;
    let mut offset = 4;
    for raw in yaml.split_inclusive('\n') {
        let line = raw.trim_end_matches('\n');
        if let Some(rest) = line.strip_prefix(&format!("{key}:")) {
            let start = key.len() + 1;
            let comment = comment_at(line);
            let end = line[..comment].trim_end().len().max(start);
            let whitespace = rest.len() - rest.trim_start().len();
            let left = (start + whitespace).min(end);
            let mut out = text.to_string();
            let replacement = if left == start {
                format!(" {value}")
            } else {
                value.to_string()
            };
            out.replace_range(offset + left..offset + end, &replacement);
            return Ok(out);
        }
        offset += raw.len();
    }
    let mut out = text.to_string();
    out.insert_str(4 + yaml.len(), &format!("\n{key}: {value}"));
    Ok(out)
}
/// Step records use one YAML flow map per line. Locate separators outside strings and nested collections.
pub fn set_step_field(text: &str, n: u32, key: &str, value: &str) -> Result<String> {
    let (yaml, _) = split(text)?;
    let mut offset = 4;
    let mut in_steps = false;
    for raw in yaml.split_inclusive('\n') {
        let line = raw.trim_end_matches('\n');
        let line_offset = offset;
        offset += raw.len();
        if line.starts_with("steps:") {
            in_steps = true;
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            in_steps = false;
        }
        if !in_steps {
            continue;
        }
        let Some(start) = line.find('{') else {
            continue;
        };
        let Some(end) = line.rfind('}') else {
            continue;
        };
        let map: serde_yaml_ng::Value = serde_yaml_ng::from_str(&line[start..=end])?;
        if map["n"].as_u64() != Some(n as u64) {
            continue;
        }
        let inner = &line[start + 1..end];
        let (mut single, mut double, mut depth, mut escaped) = (false, false, 0i32, false);
        let mut cuts = vec![0];
        for (i, c) in inner.char_indices() {
            if c == ',' && !single && !double && depth == 0 {
                cuts.push(i + 1);
            }
            if c == '\'' && !double {
                single = !single;
            }
            if c == '"' && !single && !escaped {
                double = !double;
            }
            if !single && !double {
                match c {
                    '[' | '{' => depth += 1,
                    ']' | '}' => depth -= 1,
                    _ => {}
                }
            }
            escaped = c == '\\' && !escaped;
        }
        let mut replacement = None;
        for (i, &a) in cuts.iter().enumerate() {
            let b = cuts.get(i + 1).map_or(inner.len(), |x| x - 1);
            let part = &inner[a..b];
            if part.trim_start().starts_with(&format!("{key}:"))
                || part.trim_start().starts_with(&format!("\"{key}\":"))
            {
                let left = a + part.find(':').unwrap() + 1;
                let right = a + part.trim_end().len();
                replacement = Some(format!("{} {value}{}", &inner[..left], &inner[right..]));
            }
        }
        let next = replacement.unwrap_or_else(|| format!("{}, {key}: {value} ", inner.trim_end()));
        let mut out = text.to_string();
        out.replace_range(line_offset + start + 1..line_offset + end, &next);
        return Ok(out);
    }
    bail!("no flow-map step {n}")
}
