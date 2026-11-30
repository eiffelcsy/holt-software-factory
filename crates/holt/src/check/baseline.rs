//! Coverage floors and finding baselines that only move one way. H-1.
//!
//! Both live in `.factory/baselines/`: `coverage.json` (floors per group or file, lines and branches, rounded down to
//! 0.1 so noise can't fail them; `--raise` only raises) and `findings-<name>.json` (counts per `file::rule`; a key over
//! its count fails; `--shrink` only lowers; raising is never done here: a finding someone keeps gets an inline
//! disable with a reason).

use crate::config::{Format, ProjectConfig};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const DIR: &str = ".factory/baselines";

// ---- coverage ----------------------------------------------------------------------------------------------------

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Counts {
    pub lines: (u64, u64),
    pub branches: (u64, u64),
}

/// A percentage rounded down to one decimal; nothing to cover is 100.
fn pct((covered, total): (u64, u64)) -> f64 {
    (1000 * covered)
        .checked_div(total)
        .map_or(100.0, |n| n as f64 / 10.0)
}

/// `SF:` / `LF` `LH` / `BRF` `BRH` records, per file relative to `root`.
pub fn parse_lcov(text: &str, root: &Path) -> BTreeMap<String, Counts> {
    let mut out = BTreeMap::new();
    let (mut file, mut c) = (None, Counts::default());
    for line in text.lines() {
        let (k, v) = line.split_once(':').unwrap_or((line, ""));
        let n = || v.trim().parse::<u64>().unwrap_or(0);
        match k {
            "SF" => (file, c) = (Some(relative(v.trim(), root)), Counts::default()),
            "LF" => c.lines.1 = n(),
            "LH" => c.lines.0 = n(),
            "BRF" => c.branches.1 = n(),
            "BRH" => c.branches.0 = n(),
            "end_of_record" => {
                if let Some(f) = file.take() {
                    out.insert(f, c);
                }
            }
            _ => {}
        }
    }
    out
}

/// istanbul's `coverage-summary.json`: `{ "<abs path>": { lines: {total, covered}, branches: {…} }, total: … }`.
pub fn parse_istanbul(text: &str, root: &Path) -> Result<BTreeMap<String, Counts>> {
    let v: BTreeMap<String, Value> = serde_json::from_str(text)?;
    let get = |e: &Value, k: &str| -> (u64, u64) {
        (
            e[k]["covered"].as_u64().unwrap_or(0),
            e[k]["total"].as_u64().unwrap_or(0),
        )
    };
    Ok(v.iter()
        .filter(|(f, _)| *f != "total")
        .map(|(f, e)| {
            (
                relative(f, root),
                Counts {
                    lines: get(e, "lines"),
                    branches: get(e, "branches"),
                },
            )
        })
        .collect())
}

fn relative(path: &str, root: &Path) -> String {
    let p = path.strip_prefix("file://").unwrap_or(path);
    Path::new(p)
        .strip_prefix(root)
        .map(|r| r.to_string_lossy().into_owned())
        .unwrap_or_else(|_| p.to_string())
}

/// A whole number written as one (`100`, not `100.0`), as the floors file has always been written.
fn num(x: f64) -> Value {
    if x.fract() == 0.0 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// `holt check coverage [--raise]`.
pub fn coverage(repo: &Path, config: &ProjectConfig, raise: bool) -> Result<u8> {
    let Some(cov) = &config.coverage else {
        bail!(
            "{} has no `coverage` section ({{report, groups, files}})",
            crate::config::PATH
        );
    };
    let Ok(text) = std::fs::read_to_string(repo.join(&cov.report)) else {
        eprintln!(
            "No coverage report at {}. Run the tests with coverage first.",
            cov.report
        );
        return Ok(2);
    };
    let rows = if cov.report.ends_with(".json") {
        parse_istanbul(&text, repo)?
    } else {
        parse_lcov(&text, repo)
    };
    let sum = |picked: &mut dyn Iterator<Item = &Counts>| {
        picked.fold(Counts::default(), |a, c| Counts {
            lines: (a.lines.0 + c.lines.0, a.lines.1 + c.lines.1),
            branches: (a.branches.0 + c.branches.0, a.branches.1 + c.branches.1),
        })
    };
    let mut now: Vec<(String, [f64; 2])> = Vec::new();
    for g in &cov.groups {
        let c = sum(&mut rows
            .iter()
            .filter(|(f, _)| f.starts_with(g.as_str()))
            .map(|(_, c)| c));
        now.push((g.clone(), [pct(c.lines), pct(c.branches)]));
    }
    for f in &cov.files {
        let Some(c) = rows.get(f) else {
            eprintln!(
                "{f} is held to a floor but has no coverage at all. Is it tested, or was it moved?"
            );
            return Ok(1);
        };
        now.push((f.clone(), [pct(c.lines), pct(c.branches)]));
    }

    let path = repo.join(DIR).join("coverage.json");
    let floors: Map<String, Value> = match std::fs::read_to_string(&path) {
        Ok(t) => serde_json::from_str(&t).with_context(|| format!("{}", path.display()))?,
        Err(_) => Map::new(),
    };
    let floor = |key: &str, k: &str| floors.get(key).and_then(|f| f[k].as_f64()).unwrap_or(0.0);
    let mut under = Vec::new();
    for (key, got) in &now {
        for (i, k) in ["lines", "branches"].iter().enumerate() {
            if got[i] < floor(key, k) {
                under.push(format!(
                    "{key}: {k} {}% is under its floor of {}%",
                    got[i],
                    floor(key, k)
                ));
            }
        }
    }
    if raise {
        let mut next = Map::new();
        for (key, got) in &now {
            next.insert(
                key.clone(),
                json!({ "lines": num(got[0].max(floor(key, "lines"))), "branches": num(got[1].max(floor(key, "branches"))) }),
            );
        }
        write_json(&path, &Value::Object(next))?;
        println!("Coverage floors raised to today's numbers (none lowered).");
    }
    if !under.is_empty() {
        eprintln!(
            "Coverage went down:\n  {}\nAdd tests for what changed. Floors only go up.",
            under.join("\n  ")
        );
        return Ok(1);
    }
    let raisable: Vec<_> = now
        .iter()
        .filter(|(k, got)| got[0] > floor(k, "lines") + 1.0)
        .map(|(k, _)| k.as_str())
        .collect();
    if !raise && !raisable.is_empty() {
        println!(
            "Coverage is up in {}: `--raise` lifts the floors.",
            raisable.join(", ")
        );
    }
    println!("Coverage holds its floors.");
    Ok(0)
}

fn write_json(path: &Path, v: &Value) -> Result<()> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    crate::records::write_atomic(path, &format!("{}\n", serde_json::to_string_pretty(v)?))
}

// ---- findings ----------------------------------------------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub struct Finding {
    pub file: String,
    pub rule: String,
    pub line: String,
    pub message: String,
}

impl Finding {
    fn key(&self) -> String {
        format!("{}::{}", self.file, self.rule)
    }
}

pub fn parse(format: Format, text: &str, root: &Path) -> Result<Vec<Finding>> {
    match format {
        Format::Checkstyle => parse_checkstyle(text, root),
        Format::Sarif => parse_sarif(text, root),
        Format::Jsonl => text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let v: Value = serde_json::from_str(l)?;
                let s = |k: &str| {
                    v[k].as_str()
                        .map(String::from)
                        .or_else(|| v[k].as_u64().map(|n| n.to_string()))
                };
                Ok(Finding {
                    file: relative(
                        &s("file").ok_or_else(|| anyhow!("a line has no file"))?,
                        root,
                    ),
                    rule: s("rule").ok_or_else(|| anyhow!("a line has no rule"))?,
                    line: s("line").unwrap_or_else(|| "?".into()),
                    message: s("message").unwrap_or_default(),
                })
            })
            .collect(),
    }
}

/// `<file name=…>` holding `<error line=… source=… message=…>`: a small tag scanner, no XML crate.
fn parse_checkstyle(text: &str, root: &Path) -> Result<Vec<Finding>> {
    if !text.contains("<checkstyle") {
        bail!("not checkstyle output");
    }
    let mut out = Vec::new();
    let mut file = String::new();
    for tag in text.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let attr = |k: &str| xml_attr(attrs, k).unwrap_or_default();
        match name {
            "file" => file = relative(&attr("name"), root),
            "error" => out.push(Finding {
                file: file.clone(),
                rule: attr("source"),
                line: format!("{}:{}", attr("line"), attr("column")),
                message: attr("message"),
            }),
            _ => {}
        }
    }
    Ok(out)
}

fn xml_attr(attrs: &str, key: &str) -> Option<String> {
    let mut rest = attrs;
    while let Some(eq) = rest.find('=') {
        let k = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let q = after.chars().next()?;
        let end = after[1..].find(q)? + 1;
        if k == key {
            return Some(unescape(&after[1..end]));
        }
        rest = &after[end + 1..];
    }
    None
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find(';') else { break };
        let ent = &rest[i + 1..i + j];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| ent.strip_prefix('#').map(|d| d.parse()))
                .and_then(|n| n.ok())
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[i..=i + j]),
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

fn parse_sarif(text: &str, root: &Path) -> Result<Vec<Finding>> {
    let v: Value = serde_json::from_str(text)?;
    let mut out = Vec::new();
    for run in v["runs"]
        .as_array()
        .ok_or_else(|| anyhow!("SARIF has no runs"))?
    {
        for r in run["results"].as_array().into_iter().flatten() {
            let loc = &r["locations"][0]["physicalLocation"];
            out.push(Finding {
                file: relative(loc["artifactLocation"]["uri"].as_str().unwrap_or("?"), root),
                rule: r["ruleId"].as_str().unwrap_or("?").to_string(),
                line: format!(
                    "{}:{}",
                    loc["region"]["startLine"], loc["region"]["startColumn"]
                )
                .replace("null", "?"),
                message: r["message"]["text"].as_str().unwrap_or("").to_string(),
            });
        }
    }
    Ok(out)
}

pub enum Mode {
    Check,
    Shrink,
    Init,
}

/// `holt check findings <name> [--shrink|--init] [files…]`.
pub fn findings(
    repo: &Path,
    config: &ProjectConfig,
    name: &str,
    mode: Mode,
    files: &[String],
) -> Result<u8> {
    let Some(f) = config.findings.iter().find(|f| f.name == name) else {
        let names: Vec<_> = config.findings.iter().map(|f| f.name.as_str()).collect();
        bail!(
            "no findings \"{name}\" in {}. Findings: {}",
            crate::config::PATH,
            names.join(", ")
        );
    };
    let mut cmd = f.run.clone();
    for file in files {
        cmd.push_str(&format!(" '{}'", file.replace('\'', r"'\''")));
    }
    let run = Command::new("sh")
        .args(["-c", &cmd])
        .current_dir(repo)
        .output()?;
    let stdout = String::from_utf8_lossy(&run.stdout);
    let found = match parse(f.format, &stdout, repo) {
        Ok(found) if !(found.is_empty() && !run.status.success()) => found,
        _ => {
            let stderr = String::from_utf8_lossy(&run.stderr);
            eprintln!(
                "{name} didn't run:\n{}",
                if stderr.trim().is_empty() {
                    &stdout
                } else {
                    &stderr
                }
            );
            return Ok(2);
        }
    };
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for x in &found {
        *counts.entry(x.key()).or_default() += 1;
    }
    let path = repo.join(DIR).join(format!("findings-{name}.json"));
    if let Mode::Init = mode {
        if path.exists() {
            eprintln!("A baseline already exists. It may only shrink: use --shrink.");
            return Ok(1);
        }
        write_json(&path, &json!(counts))?;
        println!("Baseline written: {} findings.", found.len());
        return Ok(0);
    }
    let baseline: BTreeMap<String, u64> = match std::fs::read_to_string(&path) {
        Ok(t) => serde_json::from_str(&t).with_context(|| format!("{}", path.display()))?,
        Err(_) => BTreeMap::new(),
    };
    let allowed = |k: &str| baseline.get(k).copied().unwrap_or(0);
    let in_scope =
        |k: &str| files.is_empty() || files.iter().any(|f| k.split("::").next() == Some(f));
    // A key is over when it has more findings than the baseline allows. All of that key's findings are shown,
    // because which one is new can't be told apart from the counts.
    let over: Vec<_> = counts
        .iter()
        .filter(|(k, n)| **n > allowed(k))
        .map(|(k, _)| k.clone())
        .collect();
    let shrinkable = baseline
        .iter()
        .filter(|(k, n)| in_scope(k) && counts.get(*k).copied().unwrap_or(0) < **n)
        .count();

    if let Mode::Shrink = mode {
        if !files.is_empty() {
            eprintln!("--shrink works on the whole repo only.");
            return Ok(2);
        }
        let next: BTreeMap<_, _> = baseline
            .iter()
            .map(|(k, n)| (k.clone(), (*n).min(counts.get(k).copied().unwrap_or(0))))
            .filter(|(_, n)| *n > 0)
            .collect();
        write_json(&path, &json!(next))?;
        println!(
            "Baseline shrunk to {} findings.",
            next.values().sum::<u64>()
        );
    }
    if !over.is_empty() {
        eprintln!("New {name} findings (fix them, or disable one inline with a reason):\n");
        for x in found.iter().filter(|x| over.contains(&x.key())) {
            eprintln!("  {}:{}  {}  {}", x.file, x.line, x.rule, x.message);
        }
        eprintln!();
        for k in &over {
            eprintln!("{k} (baseline {}, now {})", allowed(k), counts[k]);
        }
        return Ok(1);
    }
    match mode {
        Mode::Shrink => {}
        _ if shrinkable > 0 => println!(
            "{name} is clean against the baseline, and {shrinkable} entr{} can shrink: run `holt check findings {name} --shrink`.",
            if shrinkable == 1 { "y" } else { "ies" }
        ),
        _ => println!("{name} is clean against the baseline."),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProjectConfig;

    #[test]
    fn floors_round_down() {
        assert_eq!(pct((691, 1000)), 69.1);
        assert_eq!(pct((2, 3)), 66.6);
        assert_eq!(pct((0, 0)), 100.0);
        assert_eq!(num(100.0), json!(100));
    }

    #[test]
    fn lcov_and_istanbul() {
        let root = Path::new("/r");
        let lcov = "TN:\nSF:/r/src/a.ts\nLF:10\nLH:7\nBRF:4\nBRH:1\nend_of_record\nSF:src/b.ts\nLF:2\nLH:2\nend_of_record\n";
        let m = parse_lcov(lcov, root);
        assert_eq!(
            m["src/a.ts"],
            Counts {
                lines: (7, 10),
                branches: (1, 4)
            }
        );
        assert_eq!(m["src/b.ts"].lines, (2, 2));
        let ist = r#"{"total":{},"/r/src/a.ts":{"lines":{"total":10,"covered":5},"branches":{"total":2,"covered":2}}}"#;
        assert_eq!(
            parse_istanbul(ist, root).unwrap()["src/a.ts"],
            Counts {
                lines: (5, 10),
                branches: (2, 2)
            }
        );
    }

    #[test]
    fn checkstyle_as_oxlint_writes_it() {
        let x = r#"<?xml version="1.0" encoding="utf-8"?><checkstyle version="4.3"><file name="src/main/draw.ts"><error line="143" column="37" severity="error" message="&apos;a&apos; &amp; b" source="typescript(no-unnecessary-type-assertion)" /></file> <file name="src/c.ts"><error line="1" column="2" severity="error" message="m" source="eslint(x)" /><error line="3" column="4" message="n" source="eslint(x)"/></file></checkstyle>"#;
        let f = parse(Format::Checkstyle, x, Path::new("/r")).unwrap();
        assert_eq!(f.len(), 3);
        assert_eq!(
            f[0].key(),
            "src/main/draw.ts::typescript(no-unnecessary-type-assertion)"
        );
        assert_eq!(f[0].message, "'a' & b");
        assert_eq!(f[2].line, "3:4");
        assert!(parse(Format::Checkstyle, "boom", Path::new("/")).is_err());
    }

    #[test]
    fn sarif_and_jsonl() {
        let s = r#"{"runs":[{"results":[{"ruleId":"r1","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///r/a.py"},"region":{"startLine":3}}}]}]}]}"#;
        let f = parse(Format::Sarif, s, Path::new("/r")).unwrap();
        assert_eq!(
            (f[0].key().as_str(), f[0].line.as_str()),
            ("a.py::r1", "3:?")
        );
        let j = "{\"file\":\"a.go\",\"rule\":\"vet\"}\n\n{\"file\":\"b.go\",\"rule\":\"vet\",\"line\":4}\n";
        assert_eq!(
            parse(Format::Jsonl, j, Path::new("/r")).unwrap()[1].line,
            "4"
        );
    }

    fn repo_with(config: &str) -> (tempfile::TempDir, ProjectConfig) {
        let d = tempfile::tempdir().unwrap();
        (d, ProjectConfig::parse(config).unwrap())
    }

    #[test]
    fn findings_over_under_shrink_init() {
        let (d, c) = repo_with("findings: [{ name: lint, run: cat out.jsonl, format: jsonl }]");
        let out =
            |lines: &[&str]| std::fs::write(d.path().join("out.jsonl"), lines.join("\n")).unwrap();
        let (a, b) = (
            r#"{"file":"a.ts","rule":"r"}"#,
            r#"{"file":"b.ts","rule":"r"}"#,
        );
        let base = d.path().join(".factory/baselines/findings-lint.json");
        out(&[a, a, b]);
        assert_eq!(findings(d.path(), &c, "lint", Mode::Init, &[]).unwrap(), 0);
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Init, &[]).unwrap(),
            1,
            "init refuses a second time"
        );
        out(&[a, a, a, b]);
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Check, &[]).unwrap(),
            1,
            "over"
        );
        out(&[a]);
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Check, &[]).unwrap(),
            0,
            "under is fine"
        );
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Shrink, &["a.ts".into()]).unwrap(),
            2
        );
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Shrink, &[]).unwrap(),
            0
        );
        assert_eq!(
            std::fs::read_to_string(&base).unwrap(),
            "{\n  \"a.ts::r\": 1\n}\n"
        );
        out(&[a, a]);
        assert_eq!(
            findings(d.path(), &c, "lint", Mode::Shrink, &[]).unwrap(),
            1,
            "shrink never raises"
        );
        assert_eq!(
            std::fs::read_to_string(&base).unwrap(),
            "{\n  \"a.ts::r\": 1\n}\n"
        );
    }

    #[test]
    fn a_tool_that_crashes_is_not_clean() {
        let (d, c) = repo_with("findings: [{ name: lint, run: exit 3, format: jsonl }]");
        assert_eq!(findings(d.path(), &c, "lint", Mode::Check, &[]).unwrap(), 2);
    }

    #[test]
    fn floors_never_lower() {
        let (d, c) =
            repo_with("coverage: { report: lcov.info, groups: [src/], files: [src/a.ts] }");
        let report = |lh: u32| {
            let t = format!("SF:src/a.ts\nLF:10\nLH:{lh}\nBRF:0\nBRH:0\nend_of_record\n");
            std::fs::write(d.path().join("lcov.info"), t).unwrap()
        };
        let floors =
            || std::fs::read_to_string(d.path().join(".factory/baselines/coverage.json")).unwrap();
        assert_eq!(coverage(d.path(), &c, false).unwrap(), 2, "no report");
        report(8);
        assert_eq!(coverage(d.path(), &c, true).unwrap(), 0);
        assert!(floors().contains("\"lines\": 80"));
        report(6);
        assert_eq!(coverage(d.path(), &c, false).unwrap(), 1, "under its floor");
        assert_eq!(coverage(d.path(), &c, true).unwrap(), 1);
        assert!(floors().contains("\"lines\": 80"), "raise kept the floor");
        let (d2, c2) = repo_with("coverage: { report: lcov.info, files: [src/gone.ts] }");
        std::fs::write(d2.path().join("lcov.info"), "").unwrap();
        assert_eq!(
            coverage(d2.path(), &c2, false).unwrap(),
            1,
            "a held file with no coverage"
        );
    }
}
