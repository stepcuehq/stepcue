//! Parser for StepCue step scripts.
//!
//! A script is Markdown. `# Title` names the script, every `## Heading` starts a step, and
//! inside a step these fields are recognised (case-insensitive, at the start of a line):
//!
//! | Field     | Meaning                                                        |
//! |-----------|----------------------------------------------------------------|
//! | `SAY:`    | Talking points, usually bullets                                 |
//! | `SHOW:`   | What to open or point at (file, lines, URL)                    |
//! | `RUN:`    | A command; inline, one per line, or a fenced code block        |
//! | `EXPECT:` | What the output should look like                               |
//! | `NOTE:`   | Anything else for the presenter                                 |
//! | `SCENE:`  | OBS scene to switch to when the step starts                     |
//! | `TIME:`   | Target duration for the step, e.g. `90s`, `2m`, `1m30s`, `2:30` |
//!
//! Text in a step before any field becomes a note. Unknown `WORD:` prefixes are kept as text.
//!
//! ```
//! let script = stepcue_script::parse("# Demo\n## Run it\nRUN: npm test\nEXPECT: 3 passed\n").unwrap();
//! assert_eq!(script.steps[0].run[0].text, "npm test");
//! ```

use serde::Serialize;
use std::fmt;

/// A parsed script.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Script {
    /// Text of the first `# ` heading, if any.
    pub title: Option<String>,
    pub steps: Vec<Step>,
    /// Problems that did not stop parsing, such as an unreadable `TIME:` value.
    pub warnings: Vec<Diagnostic>,
}

/// One step of a script, started by a `## ` heading.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Step {
    pub title: String,
    /// 1-based line number of the step's heading.
    pub line: usize,
    pub say: Vec<Block>,
    pub show: Vec<Block>,
    pub run: Vec<Command>,
    pub expect: Vec<Block>,
    pub note: Vec<Block>,
    pub scene: Option<String>,
    pub target_secs: Option<u32>,
}

/// A piece of field content.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Block {
    /// A paragraph of plain text (consecutive lines are joined with spaces).
    Text { text: String },
    /// A list item; `depth` is 0 for top-level items.
    Bullet { text: String, depth: usize },
    /// A fenced code block.
    Code { text: String, lang: Option<String> },
}

/// A command from a `RUN:` field, ready to copy.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Command {
    pub text: String,
    pub lang: Option<String>,
}

/// A problem found at a line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagnostic {
    pub line: usize,
    pub message: String,
}

/// A problem that stops the script from being used.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Say,
    Show,
    Run,
    Expect,
    Note,
    Scene,
    Time,
}

impl Field {
    fn from_key(key: &str) -> Option<Field> {
        match key.to_ascii_uppercase().as_str() {
            "SAY" => Some(Field::Say),
            "SHOW" => Some(Field::Show),
            "RUN" => Some(Field::Run),
            "EXPECT" => Some(Field::Expect),
            "NOTE" | "NOTES" => Some(Field::Note),
            "SCENE" => Some(Field::Scene),
            "TIME" => Some(Field::Time),
            _ => None,
        }
    }
}

struct Fence {
    marker: String,
    lang: Option<String>,
    line: usize,
    body: Vec<String>,
}

#[derive(Default)]
struct Parser {
    script: Script,
    step: Option<Step>,
    field: Option<Field>,
    /// True when the previous line was blank, so the next text line starts a new paragraph.
    after_blank: bool,
}

/// Parses a StepCue script.
pub fn parse(src: &str) -> Result<Script, ParseError> {
    let mut p = Parser::default();
    let mut fence: Option<Fence> = None;

    for (i, raw) in src.lines().enumerate() {
        let n = i + 1;
        let line = raw.trim_end();

        if let Some(f) = fence.as_mut() {
            let t = line.trim_start();
            if t.starts_with(f.marker.as_str()) && t.trim_start_matches(f.marker.chars().next().unwrap()).trim().is_empty() {
                let f = fence.take().unwrap();
                p.code(f.body.join("\n"), f.lang);
            } else {
                f.body.push(raw.to_string());
            }
            continue;
        }

        let t = line.trim_start();
        if let Some(marker) = fence_marker(t) {
            let lang = t[marker.len()..].trim();
            fence = Some(Fence {
                marker,
                lang: (!lang.is_empty()).then(|| lang.to_string()),
                line: n,
                body: Vec::new(),
            });
            continue;
        }

        if let Some(rest) = line.strip_prefix("## ") {
            p.finish_step();
            p.step = Some(Step { title: rest.trim().to_string(), line: n, ..Step::default() });
            p.field = None;
            p.after_blank = true;
            continue;
        }

        if let Some(rest) = line.strip_prefix("# ") {
            if p.script.title.is_none() && p.step.is_none() && p.script.steps.is_empty() {
                p.script.title = Some(rest.trim().to_string());
                continue;
            }
        }

        if p.step.is_some() {
            if let Some((field, value)) = field_line(t) {
                p.field = Some(field);
                p.after_blank = value.is_empty();
                if !value.is_empty() {
                    p.inline_value(field, value, n);
                }
                continue;
            }
        }

        if t.is_empty() {
            p.after_blank = true;
            continue;
        }
        p.content(line, n);
    }

    if let Some(f) = fence {
        return Err(ParseError { line: f.line, message: "code block opened here is never closed".into() });
    }
    p.finish_step();
    Ok(p.script)
}

impl Parser {
    fn finish_step(&mut self) {
        if let Some(step) = self.step.take() {
            self.script.steps.push(step);
        }
    }

    fn blocks(&mut self) -> Option<&mut Vec<Block>> {
        let field = self.field;
        let step = self.step.as_mut()?;
        Some(match field {
            Some(Field::Say) => &mut step.say,
            Some(Field::Show) => &mut step.show,
            Some(Field::Expect) => &mut step.expect,
            _ => &mut step.note,
        })
    }

    fn code(&mut self, text: String, lang: Option<String>) {
        self.after_blank = true;
        if self.field == Some(Field::Run) {
            if let Some(step) = self.step.as_mut() {
                step.run.push(Command { text: strip_prompts(&text), lang });
            }
            return;
        }
        if let Some(blocks) = self.blocks() {
            blocks.push(Block::Code { text, lang });
        }
    }

    fn inline_value(&mut self, field: Field, value: &str, n: usize) {
        let Some(step) = self.step.as_mut() else { return };
        match field {
            Field::Run => step.run.push(Command { text: strip_command(value), lang: None }),
            Field::Scene => step.scene = Some(value.to_string()),
            Field::Time => match parse_duration(value) {
                Some(secs) => step.target_secs = Some(secs),
                None => self.script.warnings.push(Diagnostic {
                    line: n,
                    message: format!("TIME value {value:?} is not a duration like 90s, 2m, 1m30s or 2:30"),
                }),
            },
            _ => {
                if let Some(blocks) = self.blocks() {
                    blocks.push(text_or_bullet(value));
                }
            }
        }
    }

    fn content(&mut self, line: &str, n: usize) {
        if self.step.is_none() {
            return; // Text before the first step is an introduction for humans; not shown.
        }
        match self.field {
            Some(Field::Run) => {
                let cmd = strip_command(line.trim());
                if !cmd.is_empty() {
                    self.step.as_mut().unwrap().run.push(Command { text: cmd, lang: None });
                }
            }
            Some(Field::Scene) | Some(Field::Time) => {
                let _ = n; // Extra lines under one-value fields are ignored.
            }
            _ => {
                let after_blank = self.after_blank;
                self.after_blank = false;
                let indent = line.len() - line.trim_start().len();
                let t = line.trim();
                let blocks = self.blocks().unwrap();
                if let Some(item) = bullet_text(t) {
                    blocks.push(Block::Bullet { text: item.to_string(), depth: indent / 2 });
                    return;
                }
                match blocks.last_mut() {
                    // A wrapped line continues the paragraph or list item above it.
                    Some(Block::Text { text }) | Some(Block::Bullet { text, .. }) if !after_blank => {
                        text.push(' ');
                        text.push_str(t);
                    }
                    _ => blocks.push(Block::Text { text: t.to_string() }),
                }
            }
        }
    }
}

fn fence_marker(t: &str) -> Option<String> {
    for c in ['`', '~'] {
        let count = t.chars().take_while(|&x| x == c).count();
        if count >= 3 {
            return Some(std::iter::repeat_n(c, count).collect());
        }
    }
    None
}

fn field_line(t: &str) -> Option<(Field, &str)> {
    let (key, rest) = t.split_once(':')?;
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some((Field::from_key(key)?, rest.trim()))
}

fn bullet_text(t: &str) -> Option<&str> {
    for p in ["- ", "* ", "+ "] {
        if let Some(rest) = t.strip_prefix(p) {
            return Some(rest.trim());
        }
    }
    // "1. item" / "1) item"
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some(r.trim());
        }
    }
    None
}

fn text_or_bullet(value: &str) -> Block {
    match bullet_text(value) {
        Some(item) => Block::Bullet { text: item.to_string(), depth: 0 },
        None => Block::Text { text: value.to_string() },
    }
}

/// Strips list markers, a `$ ` prompt and wrapping backticks from a one-line command.
fn strip_command(s: &str) -> String {
    let s = bullet_text(s).unwrap_or(s).trim();
    let s = s.strip_prefix("$ ").unwrap_or(s).trim();
    let s = if s.len() >= 2 && s.starts_with('`') && s.ends_with('`') { s.trim_matches('`').trim() } else { s };
    s.to_string()
}

/// Removes a leading `$ ` prompt from each line of a fenced command.
fn strip_prompts(s: &str) -> String {
    s.lines().map(|l| l.strip_prefix("$ ").unwrap_or(l)).collect::<Vec<_>>().join("\n")
}

/// Parses `90`, `90s`, `2m`, `1m30s`, `1h5m` or `2:30` into seconds.
pub fn parse_duration(s: &str) -> Option<u32> {
    let s = s.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() > 3 {
            return None;
        }
        let mut total = 0u32;
        for p in parts {
            total = total.checked_mul(60)?.checked_add(p.parse::<u32>().ok()?)?;
        }
        return Some(total);
    }
    if let Ok(n) = s.parse::<u32>() {
        return Some(n);
    }
    let mut total = 0u32;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        let n: u32 = num.parse().ok()?;
        num.clear();
        total = total.checked_add(match c {
            'h' => n.checked_mul(3600)?,
            'm' => n.checked_mul(60)?,
            's' => n,
            _ => return None,
        })?;
    }
    if !num.is_empty() {
        return None;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# Episode 3: Model gateway

Intro text for humans is ignored.

## Retries with jitter
SCENE: Code
TIME: 1m30s
SAY:
- Retry only on throttling,
  never on validation errors
- Jitter spreads the retries
SHOW: gateway/retry.ts lines 12-40
RUN: `npm run smoke`
EXPECT:
```text
fallback: haiku
```

## Multi-line command
RUN:
```bash
$ docker compose up -d
$ npm run ingest
```
NOTE: Wait for Qdrant to be healthy first.

Then explain the ingest output.
"#;

    #[test]
    fn parses_title_and_steps() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.title.as_deref(), Some("Episode 3: Model gateway"));
        assert_eq!(s.steps.len(), 2);
        assert_eq!(s.steps[0].title, "Retries with jitter");
        assert_eq!(s.steps[0].line, 5);
    }

    #[test]
    fn parses_fields() {
        let st = &parse(SAMPLE).unwrap().steps[0];
        assert_eq!(st.scene.as_deref(), Some("Code"));
        assert_eq!(st.target_secs, Some(90));
        assert_eq!(
            st.say,
            vec![
                Block::Bullet { text: "Retry only on throttling, never on validation errors".into(), depth: 0 },
                Block::Bullet { text: "Jitter spreads the retries".into(), depth: 0 },
            ]
        );
        assert_eq!(st.show, vec![Block::Text { text: "gateway/retry.ts lines 12-40".into() }]);
        assert_eq!(st.run, vec![Command { text: "npm run smoke".into(), lang: None }]);
        assert_eq!(st.expect, vec![Block::Code { text: "fallback: haiku".into(), lang: Some("text".into()) }]);
    }

    #[test]
    fn fenced_run_strips_prompts_and_keeps_lines() {
        let st = &parse(SAMPLE).unwrap().steps[1];
        assert_eq!(st.run.len(), 1);
        assert_eq!(st.run[0].text, "docker compose up -d\nnpm run ingest");
        assert_eq!(st.run[0].lang.as_deref(), Some("bash"));
        assert_eq!(
            st.note,
            vec![
                Block::Text { text: "Wait for Qdrant to be healthy first.".into() },
                Block::Text { text: "Then explain the ingest output.".into() },
            ]
        );
    }

    #[test]
    fn several_commands_under_one_run() {
        let st = &parse("## S\nRUN:\n- `git checkout ch03-step2`\n$ npm test\n").unwrap().steps[0];
        let cmds: Vec<&str> = st.run.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(cmds, ["git checkout ch03-step2", "npm test"]);
    }

    #[test]
    fn field_keys_are_case_insensitive_and_unknown_keys_are_text() {
        let st = &parse("## S\nsay: hello\nTODO: not a field\n").unwrap().steps[0];
        assert_eq!(st.say, vec![Block::Text { text: "hello TODO: not a field".into() }]);
    }

    #[test]
    fn fields_inside_code_blocks_are_not_parsed() {
        let st = &parse("## S\nEXPECT:\n```\nRUN: not a command\n```\n").unwrap().steps[0];
        assert!(st.run.is_empty());
        assert_eq!(st.expect, vec![Block::Code { text: "RUN: not a command".into(), lang: None }]);
    }

    #[test]
    fn text_before_a_field_is_a_note() {
        let st = &parse("## S\nRemember to zoom in.\nSAY: hi\n").unwrap().steps[0];
        assert_eq!(st.note, vec![Block::Text { text: "Remember to zoom in.".into() }]);
    }

    #[test]
    fn unclosed_fence_is_an_error_with_its_line() {
        let err = parse("## S\nRUN:\n```bash\nnpm test\n").unwrap_err();
        assert_eq!(err.line, 3);
        assert!(err.to_string().contains("never closed"));
    }

    #[test]
    fn bad_time_is_a_warning() {
        let s = parse("## S\nTIME: soon\n").unwrap();
        assert_eq!(s.steps[0].target_secs, None);
        assert_eq!(s.warnings.len(), 1);
        assert_eq!(s.warnings[0].line, 2);
    }

    #[test]
    fn nested_and_numbered_bullets() {
        let st = &parse("## S\nSAY:\n1. First\n  - detail\n2) Second\n").unwrap().steps[0];
        assert_eq!(
            st.say,
            vec![
                Block::Bullet { text: "First".into(), depth: 0 },
                Block::Bullet { text: "detail".into(), depth: 1 },
                Block::Bullet { text: "Second".into(), depth: 0 },
            ]
        );
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("90"), Some(90));
        assert_eq!(parse_duration("90s"), Some(90));
        assert_eq!(parse_duration("2m"), Some(120));
        assert_eq!(parse_duration("1m30s"), Some(90));
        assert_eq!(parse_duration("1h 5m"), Some(3900));
        assert_eq!(parse_duration("2:30"), Some(150));
        assert_eq!(parse_duration("1:02:03"), Some(3723));
        assert_eq!(parse_duration("2x"), None);
        assert_eq!(parse_duration("5m3"), None);
    }

    #[test]
    fn empty_script_has_no_steps() {
        let s = parse("").unwrap();
        assert!(s.steps.is_empty());
        assert!(s.title.is_none());
    }

    #[test]
    fn serializes_blocks_with_kind_tag() {
        let json = serde_json::to_string(&Block::Bullet { text: "a".into(), depth: 0 }).unwrap();
        assert_eq!(json, r#"{"kind":"bullet","text":"a","depth":0}"#);
    }
}
