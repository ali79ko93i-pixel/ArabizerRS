use regex::Regex;
use std::sync::OnceLock;

/// Protects game control codes and format placeholders before sending text to an LLM.
/// Examples: `{0}`, `{player}`, `<br>`, `<color=#fff>`, `%s`, `%d`, `\n`, `[name]`.
pub struct ProtectedText {
    pub masked: String,
    pub tokens: Vec<String>,
}

fn tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(\{[^{}\r\n]+\}|<[^<>\r\n]+>|\[[^\[\]\r\n]+\]|\\[nrt]|%[0-9.]*[sdif])")
            .expect("valid placeholder regex")
    })
}

pub fn protect_tags(input: &str) -> ProtectedText {
    let re = tag_regex();
    let mut tokens = Vec::new();
    let mut masked = String::with_capacity(input.len());
    let mut last = 0;

    for m in re.find_iter(input) {
        masked.push_str(&input[last..m.start()]);
        let idx = tokens.len();
        tokens.push(m.as_str().to_string());
        masked.push_str(&format!("__TAG_{idx}__"));
        last = m.end();
    }
    masked.push_str(&input[last..]);

    ProtectedText { masked, tokens }
}

pub fn restore_tags(translated: &str, tokens: &[String]) -> (String, bool) {
    let mut out = translated.to_string();
    let mut all_present = true;

    for (idx, tok) in tokens.iter().enumerate() {
        let marker = format!("__TAG_{idx}__");
        if out.contains(&marker) {
            out = out.replace(&marker, tok);
        } else {
            all_present = false;
        }
    }
    (out, all_present)
}
