//! Development artifacts (docs, diagrams, charts, diffs) and inline chart fences.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One version of an artifact. Versions of the same `id` accumulate in the transcript.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    pub id: String,
    /// markdown, chart, svg, diff, code, html, mermaid.
    pub kind: String,
    pub title: String,
    pub content: String,
    pub version: u32,
}

/// What makes an artifact a plan: nothing of it starts before the person answers (MOE-1575). It is on the item, so an answer reaches every screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The cards it is about: a yes accepts their consequences.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<PlanAnswer>,
    /// The issue in draft it shows (MOE-1588). `None`: a plan from before the drafts, which is a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanAnswer {
    /// A yes, or a "not now".
    pub go: bool,
    /// Unix seconds.
    pub at: u64,
    /// The person's words, when they answered in the conversation and not with the button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// What they chose in it, in the words of the options.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<String>,
}

/// What a plan leaves for the person to choose: a line that asks and its options under it, each `- ( ) …`, the recommended one `- (x) …`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// In Markdown, as it was written.
    pub asks: String,
    pub options: Vec<String>,
    pub recommended: Option<usize>,
}

/// A plan in its order: the words, and the choices between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Words(&'a str),
    Ask(Ask),
}

/// An option of a choice: whether it is the recommended one, and its words.
fn option(line: &str) -> Option<(bool, &str)> {
    let item = line.trim_start();
    let item = item.strip_prefix("- ").or_else(|| item.strip_prefix("* "))?;
    let (mark, words) = item.split_at_checked(4)?;
    let on = match mark {
        "(x) " | "(X) " => true,
        "( ) " => false,
        _ => return None,
    };
    Some((on, words.trim())).filter(|(_, words)| !words.is_empty())
}

/// Takes a plan apart. Fewer than two options are no choice, and a block of code is only words.
pub fn pieces(plan: &str) -> Vec<Piece<'_>> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in plan.split_inclusive('\n') {
        lines.push((at, line.trim_end()));
        at += line.len();
    }
    let (mut out, mut from, mut n, mut code) = (Vec::new(), 0, 0, false);
    while n < lines.len() {
        code ^= lines[n].1.trim_start().starts_with("```");
        let all: Vec<(bool, &str)> = lines[n..].iter().map_while(|l| option(l.1)).collect();
        if code || all.len() < 2 {
            n += all.len().max(1);
            continue;
        }
        // The question is the item or the paragraph right over them.
        let first = lines.partition_point(|l| l.0 < from);
        let over = (first..n).rev().take_while(|&l| !lines[l].1.trim().is_empty() && !lines[l].1.starts_with('#'));
        let mut asks = n;
        for l in over {
            asks = l;
            if lines[l].1.trim_start().starts_with("- ") || lines[l].1.trim_start().starts_with("* ") {
                break;
            }
        }
        let words = &plan[from..lines[asks].0];
        if !words.trim().is_empty() {
            out.push(Piece::Words(words));
        }
        let said: Vec<&str> = lines[asks..n].iter().map(|l| l.1.trim()).collect();
        let said = said.join(" ");
        let said = said.strip_prefix("- ").or_else(|| said.strip_prefix("* ")).unwrap_or(&said);
        out.push(Piece::Ask(Ask {
            asks: said.trim().into(),
            recommended: all.iter().position(|o| o.0),
            options: all.iter().map(|o| o.1.to_string()).collect(),
        }));
        n += all.len();
        from = lines.get(n).map_or(plan.len(), |l| l.0);
    }
    if !plan[from..].trim().is_empty() {
        out.push(Piece::Words(&plan[from..]));
    }
    out
}

pub const KINDS: [&str; 7] = ["markdown", "chart", "svg", "diff", "code", "html", "mermaid"];

impl Artifact {
    /// Whether it opens in a browser.
    pub fn opens_in_browser(&self) -> bool {
        matches!(self.kind.as_str(), "html" | "svg")
    }
}

/// Writes an HTML or SVG artifact to the temp file a browser opens (the browser sandboxes it); the same content is the same file.
pub fn browser_file(content: &str, kind: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("moe-artifacts");
    let path = dir.join(format!("{:x}.{}", content.len() ^ content.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)), if kind == "svg" { "svg" } else { "html" }));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&path, content)?;
    Ok(path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Pie,
}

/// A chart from JSON: `{"type": "bar", "title": "…", "data": [{"label": "a", "value": 1}]}`
/// or `{"type": "line", "labels": [...], "values": [...]}`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSpec {
    pub kind: ChartKind,
    pub title: Option<String>,
    pub points: Vec<(String, f64)>,
}

pub fn parse_chart(json: &str) -> Option<ChartSpec> {
    let v: Value = serde_json::from_str(json.trim()).ok()?;
    let kind = match v["type"].as_str().unwrap_or("bar") {
        "line" => ChartKind::Line,
        "area" => ChartKind::Area,
        "pie" | "donut" => ChartKind::Pie,
        _ => ChartKind::Bar,
    };
    let label = |x: &Value| x.as_str().map_or_else(|| x.to_string(), str::to_string);
    let points: Vec<(String, f64)> = if let Some(data) = v["data"].as_array() {
        data.iter()
            .filter_map(|d| {
                let l = d.get("label").or(d.get("x")).or(d.get("name")).map(label)?;
                let n = d.get("value").or(d.get("y")).and_then(Value::as_f64)?;
                Some((l, n))
            })
            .collect()
    } else {
        let labels = v["labels"].as_array()?;
        let values = v["values"].as_array()?;
        labels.iter().zip(values).filter_map(|(l, n)| Some((label(l), n.as_f64()?))).collect()
    };
    (!points.is_empty()).then(|| ChartSpec { kind, title: v["title"].as_str().map(str::to_string), points })
}

/// A piece of an agent message: prose, or a fence Moe draws itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Text(String),
    Chart(ChartSpec),
    Svg(String),
    Mermaid(String),
}

/// Host lifecycle directives are protocol, while examples inside code remain visible.
fn visible_message(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains("::browser-complete{") {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'));
        let run = marker.map_or(0, |c| trimmed.chars().take_while(|x| *x == c).count());
        if let Some((ch, len)) = fence {
            out.push_str(line);
            if marker == Some(ch) && run >= len && trimmed[run..].trim().is_empty() {
                fence = None;
            }
        } else if run >= 3 {
            fence = marker.map(|ch| (ch, run));
            out.push_str(line);
        } else if !trimmed.starts_with("::browser-complete{")
            || !trimmed.ends_with('}')
            || line.starts_with("    ")
            || line.starts_with('\t')
        {
            out.push_str(line);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Splits Markdown into prose and the `chart`, `svg` and `mermaid` fences drawn natively.
/// Other fences stay in the prose. An unclosed fence (still streaming) stays prose too.
pub fn segments(text: &str) -> Vec<Segment> {
    let visible = visible_message(text);
    let text = visible.as_ref();
    let mut out = vec![];
    let mut prose = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let lang_end = after.find('\n').unwrap_or(after.len());
        let lang = after[..lang_end].trim().to_lowercase();
        let body_start = (lang_end + 1).min(after.len());
        let Some(close) = after[body_start..].find("```") else { break };
        let body = &after[body_start..body_start + close];
        let end = start + 3 + body_start + close + 3;
        let seg = match lang.as_str() {
            "chart" => parse_chart(body).map(Segment::Chart),
            "svg" => Some(Segment::Svg(body.to_string())),
            "mermaid" => Some(Segment::Mermaid(body.trim().to_string())),
            _ => None,
        };
        match seg {
            Some(s) => {
                prose.push_str(&rest[..start]);
                if !prose.trim().is_empty() {
                    out.push(Segment::Text(std::mem::take(&mut prose)));
                }
                prose.clear();
                out.push(s);
            }
            None => prose.push_str(&rest[..end]),
        }
        rest = &rest[end.min(rest.len())..];
    }
    prose.push_str(rest);
    if !prose.trim().is_empty() || out.is_empty() {
        out.push(Segment::Text(prose));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_taken_apart_in_its_words_and_its_choices() {
        let plan = "# Plano\n\nFaço assim.\n\n## Você decide\n- **Quem vence?** Um dos dois.\n  Muda o custo.\n  - (x) O que eu escolhi\n  - ( ) O da issue\n- Só um aviso.\n\nQual cor?\n- ( ) Azul\n- ( ) Verde\n\n```\n- ( ) a\n- ( ) b\n```\n- (x) sozinha\n";
        let ask = |asks: &str, options: [&str; 2], recommended| Piece::Ask(Ask { asks: asks.into(), options: options.map(String::from).into(), recommended });
        let all = pieces(plan);
        assert_eq!(all[0], Piece::Words("# Plano\n\nFaço assim.\n\n## Você decide\n"));
        assert_eq!(all[1], ask("**Quem vence?** Um dos dois. Muda o custo.", ["O que eu escolhi", "O da issue"], Some(0)));
        assert_eq!(all[2], Piece::Words("- Só um aviso.\n\n"));
        assert_eq!(all[3], ask("Qual cor?", ["Azul", "Verde"], None));
        assert!(matches!(all[4], Piece::Words(w) if w.contains("- ( ) a") && w.contains("sozinha")), "{:?}", all[4]);
        assert_eq!(all.len(), 5);
        // One with no choice is its words, all of them, and two in a row share nothing.
        assert_eq!(pieces("só\ntexto"), [Piece::Words("só\ntexto")]);
        let two = pieces("A?\n- (x) 1\n- ( ) 2\nB?\n- ( ) 3\n- (x) 4");
        assert_eq!(two, [ask("A?", ["1", "2"], Some(0)), ask("B?", ["3", "4"], Some(1))]);
    }

    #[test]
    fn browser_lifecycle_directives_do_not_leak_but_code_examples_stay() {
        let directive = "::browser-complete{title=\"Checked app access availability\"}";
        assert_eq!(segments(directive), vec![Segment::Text(String::new())]);
        assert_eq!(visible_message(&format!("Before\n{directive}\nAfter\n")), "Before\nAfter\n");
        let tick = '`';
        for example in [format!("{tick}{tick}{tick}text\n{directive}\n{tick}{tick}{tick}"), format!("~~~~text\n{directive}\n~~~~"), format!("    {directive}"), format!("Use {tick}{directive}{tick} here.")] {
            assert_eq!(visible_message(&example), example);
        }
    }

    #[test]
    fn charts_parse_both_shapes() {
        let a = parse_chart(r#"{"type":"line","title":"t","data":[{"label":"jan","value":3},{"x":"feb","y":5}]}"#).unwrap();
        assert_eq!((a.kind, a.points.len(), a.title.as_deref()), (ChartKind::Line, 2, Some("t")));
        let b = parse_chart(r#"{"type":"pie","labels":["a","b"],"values":[1,2.5]}"#).unwrap();
        assert_eq!(b.points[1], ("b".into(), 2.5));
        assert!(parse_chart("not json").is_none());
        assert!(parse_chart(r#"{"data": []}"#).is_none());
    }

    #[test]
    fn fences_split_out_and_others_stay() {
        let t = "Antes\n```chart\n{\"data\":[{\"label\":\"a\",\"value\":1}]}\n```\nmeio ```rust\nfn x(){}\n``` fim\n```mermaid\ngraph TD\n```";
        let s = segments(t);
        assert!(matches!(&s[0], Segment::Text(x) if x.starts_with("Antes")));
        assert!(matches!(&s[1], Segment::Chart(c) if c.points.len() == 1));
        assert!(matches!(&s[2], Segment::Text(x) if x.contains("fn x()") && x.contains("fim")));
        assert_eq!(s[3], Segment::Mermaid("graph TD".into()));
        // Still streaming: the open fence stays prose until it closes.
        assert!(matches!(&segments("x ```chart\n{")[0], Segment::Text(_)));
    }
}
