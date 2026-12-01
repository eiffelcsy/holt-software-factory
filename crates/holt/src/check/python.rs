//! Conservative name extraction; unsupported dependency syntax requests manifest review.
use std::collections::BTreeSet;
fn unquote(s: &str) -> Option<String> {
    let s = s.trim();
    let quote = s.chars().next()?;
    if !matches!(quote, '\'' | '"') || !s.ends_with(quote) || s.len() < 2 {
        return None;
    }
    let inner = &s[1..s.len() - 1];
    if inner.contains(['\\', '\n', quote]) {
        return None;
    }
    Some(inner.into())
}
fn name(s: &str) -> Option<String> {
    let raw: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect();
    if raw.is_empty()
        || !raw.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !raw.ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let mut out = String::new();
    for c in raw.to_lowercase().chars() {
        if "-_.".contains(c) {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}
fn uncomment(s: &str) -> Option<String> {
    let mut quote = None;
    let mut out = String::new();
    for c in s.chars() {
        if c == '\\' {
            return None;
        }
        if Some(c) == quote {
            quote = None;
        } else if quote.is_none() && matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if quote.is_none() && c == '#' {
            break;
        }
        out.push(c);
    }
    Some(out)
}
fn array(s: &str) -> Option<Vec<String>> {
    let inner = s.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut quote = None;
    let mut part = String::new();
    let mut values = Vec::new();
    for c in inner.chars() {
        if Some(c) == quote {
            quote = None;
        } else if quote.is_none() && matches!(c, '\'' | '"') {
            quote = Some(c);
        }
        if c == ',' && quote.is_none() {
            values.push(unquote(&part)?);
            part.clear();
        } else {
            part.push(c);
        }
    }
    if quote.is_some() {
        return None;
    }
    if !part.trim().is_empty() {
        values.push(unquote(&part)?);
    }
    Some(values)
}
pub fn dependencies(text: &str) -> Option<BTreeSet<String>> {
    let mut result = BTreeSet::new();
    let mut section = String::new();
    let mut pending = String::new();
    for raw in text.lines() {
        let cleaned = uncomment(raw)?;
        let line = cleaned.trim();
        if line.is_empty() {
            continue;
        }
        if !pending.is_empty() {
            pending.push_str(line);
            if let Some(values) = array(&pending) {
                for value in values {
                    result.insert(name(&value)?);
                }
                pending.clear();
            }
            continue;
        }
        if line.starts_with('[') {
            if line.contains(['\'', '"']) {
                return None;
            }
            section = line
                .strip_prefix('[')?
                .strip_suffix(']')?
                .trim()
                .to_string();
            if section.starts_with("tool.poetry.dependencies.")
                || section.starts_with("tool.poetry.dev-dependencies.")
                || (section.starts_with("tool.poetry.group.") && section.contains(".dependencies."))
                || section.starts_with("project.optional-dependencies.")
            {
                return None;
            }
            continue;
        }
        let relevant = section == "project"
            || section == "project.optional-dependencies"
            || section == "tool.poetry.dependencies"
            || section == "tool.poetry.dev-dependencies"
            || (section.starts_with("tool.poetry.group.") && section.ends_with(".dependencies"));
        if !relevant {
            continue;
        }
        let (key, value) = line.split_once('=')?;
        let key = key.trim();
        let key = if key.starts_with(['\'', '"']) {
            unquote(key)?
        } else {
            key.to_string()
        };
        let key = key.as_str();
        let value = value.trim();
        if section.starts_with("tool.poetry.") {
            let key = if key.starts_with(['\'', '"']) {
                unquote(key)?
            } else {
                key.into()
            };
            if key != "python" {
                let parsed = name(&key)?;
                if parsed != key.to_lowercase().replace(['_', '.'], "-") {
                    return None;
                }
                result.insert(parsed);
            }
        } else if section == "project.optional-dependencies" || key == "dependencies" {
            if !value.starts_with('[') {
                return None;
            }
            if let Some(values) = array(value) {
                for value in values {
                    result.insert(name(&value)?);
                }
            } else {
                pending = value.into();
            }
        } else if key == "dynamic" && value.contains("dependencies") {
            return None;
        }
    }
    pending.is_empty().then_some(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn python_names_ignore_versions_and_cover_optional_and_poetry_groups() {
        let old=dependencies("[project]\ndependencies = [\"Requests>=2\", 'a_b[extra]>=1; python_version > \"3.9\"']\n[project.optional-dependencies]\ntest = [\"pytest>=7\"]\n").unwrap();
        let new=dependencies("[project]\ndependencies = [\n 'requests>=3',\n]\n[tool.poetry.group.dev.dependencies]\npytest = '^8'\nNewLib = {version = '^1'}\n").unwrap();
        assert_eq!(
            new.difference(&old).cloned().collect::<Vec<_>>(),
            ["newlib"]
        );
        assert!(old.contains("a-b"));
    }
    #[test]
    fn ambiguous_python_dependencies_never_clear_the_gate() {
        for text in [
            "[project]\ndependencies = variable",
            "[tool.poetry.dependencies.new_package]\nversion = '1'",
            "[project]\ndependencies = [\"a\"",
            "[project]\ndynamic = ['dependencies']",
            "[project]\ndependencies = [\"${unknown}\"]",
        ] {
            assert!(dependencies(text).is_none(), "{text}");
        }
    }
}
