use std::fmt;

use crate::models::GlossaryEntry;

const MAX_LENGTH_RATIO_STANDARD: f32 = 1.5;
const MAX_LENGTH_RATIO_SHORT: f32 = 2.5;
const SHORT_STRING_THRESHOLD: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum QaIssue {
    MissingTag(String),
    MissingGlossaryTerm { source: String, expected: String },
    EmptyTranslation,
    TooLong { orig_len: usize, tr_len: usize, ratio: f32 },
    UntranslatedLatin,
}

impl fmt::Display for QaIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QaIssue::MissingTag(tag) => write!(f, "Missing required tag: {tag}"),
            QaIssue::MissingGlossaryTerm { source, expected } => {
                write!(f, "Missing glossary term for '{source}': expected '{expected}'")
            }
            QaIssue::EmptyTranslation => write!(f, "Translation is empty"),
            QaIssue::TooLong {
                orig_len,
                tr_len,
                ratio,
            } => write!(
                f,
                "Translation too long ({tr_len} vs {orig_len} chars, ratio {ratio:.2})"
            ),
            QaIssue::UntranslatedLatin => write!(f, "Translation contains untranslated Latin text"),
        }
    }
}

/// Validates a translated Arabic game string against the original source string,
/// expected markup/placeholder tags, and glossary entries.
pub fn check_translation(
    orig: &str,
    translated: &str,
    tags: &[String],
    glossary: &[GlossaryEntry],
) -> Vec<QaIssue> {
    let mut issues = Vec::new();

    if !orig.trim().is_empty() && translated.trim().is_empty() {
        issues.push(QaIssue::EmptyTranslation);
        return issues;
    }

    // 1. Tag preservation
    for tag in tags {
        if tag.is_empty() {
            continue;
        }
        let orig_count = orig.matches(tag.as_str()).count();
        let tr_count = translated.matches(tag.as_str()).count();
        if (orig_count > 0 && tr_count < orig_count) || (orig_count == 0 && tr_count == 0) {
            issues.push(QaIssue::MissingTag(tag.clone()));
        }
    }

    // 2. Glossary compliance (diacritic- and alef-normalized for Arabic matching)
    let normalized_tr = normalize_arabic(translated);
    for entry in glossary {
        if entry.source_term.is_empty() {
            continue;
        }
        if !contains_term_case_insensitive(orig, &entry.source_term) {
            continue;
        }

        let expected = if entry.target_term.is_empty() && entry.locked {
            &entry.source_term
        } else {
            &entry.target_term
        };

        if expected.is_empty() {
            continue;
        }

        let normalized_expected = normalize_arabic(expected);
        let found = if normalized_expected.is_ascii() {
            contains_term_case_insensitive(translated, expected)
        } else {
            normalized_tr.contains(&normalized_expected)
        };

        if !found {
            issues.push(QaIssue::MissingGlossaryTerm {
                source: entry.source_term.clone(),
                expected: expected.clone(),
            });
        }
    }

    // 3. Length ratio check (excluding tags and Arabic combining marks)
    let orig_len = visible_char_count(orig, tags);
    let tr_len = visible_char_count(translated, tags);
    if orig_len > 0 {
        let ratio = tr_len as f32 / orig_len as f32;
        let max_ratio = if orig_len < SHORT_STRING_THRESHOLD {
            MAX_LENGTH_RATIO_SHORT
        } else {
            MAX_LENGTH_RATIO_STANDARD
        };
        if ratio > max_ratio {
            issues.push(QaIssue::TooLong {
                orig_len,
                tr_len,
                ratio,
            });
        }
    }

    // 4. Untranslated Latin check (ignoring tags and locked glossary terms)
    if has_untranslated_latin(translated, tags, glossary) {
        issues.push(QaIssue::UntranslatedLatin);
    }

    issues
}

/// Word-wraps Arabic text to at most `max_chars` visible characters per line,
/// preserving existing `\n` line breaks and keeping markup/placeholder tags intact.
pub fn wrap_arabic_lines(text: &str, max_chars: usize) -> String {
    if max_chars == 0 || text.is_empty() {
        return text.to_string();
    }

    let mut result_lines = Vec::new();

    for raw_line in text.split('\n') {
        if raw_line.trim().is_empty() {
            result_lines.push(String::new());
            continue;
        }

        let tokens = tokenize_preserving_tags(raw_line);
        let mut current_line = String::new();
        let mut current_len = 0usize;

        for token in tokens {
            let token_len = visible_token_len(&token);

            if current_line.is_empty() {
                current_line.push_str(&token);
                current_len = token_len;
            } else if current_len + 1 + token_len <= max_chars {
                current_line.push(' ');
                current_line.push_str(&token);
                current_len += 1 + token_len;
            } else {
                result_lines.push(current_line);
                current_line = token;
                current_len = token_len;
            }
        }

        if !current_line.is_empty() {
            result_lines.push(current_line);
        }
    }

    result_lines.join("\n")
}

fn is_arabic_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{064B}'..='\u{065F}'
        | '\u{0670}'
        | '\u{06D6}'..='\u{06ED}'
    )
}

fn normalize_arabic(input: &str) -> String {
    input
        .chars()
        .filter(|&c| !is_arabic_combining_mark(c) && c != '\u{0640}')
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            _ => c,
        })
        .collect::<String>()
        .to_lowercase()
}

fn strip_tags(text: &str, tags: &[String]) -> String {
    let mut cleaned = text.to_string();
    let mut sorted_tags: Vec<&str> = tags
        .iter()
        .map(String::as_str)
        .filter(|t| !t.is_empty())
        .collect();
    sorted_tags.sort_by_key(|t| std::cmp::Reverse(t.len()));
    for tag in sorted_tags {
        cleaned = cleaned.replace(tag, "");
    }
    cleaned
}

fn visible_char_count(text: &str, tags: &[String]) -> usize {
    let stripped = strip_tags(text, tags);
    stripped
        .chars()
        .filter(|&c| !is_arabic_combining_mark(c) && c != '\n' && c != '\r')
        .count()
}

fn visible_token_len(token: &str) -> usize {
    token
        .chars()
        .filter(|&c| !is_arabic_combining_mark(c))
        .count()
}

fn contains_term_case_insensitive(haystack: &str, needle: &str) -> bool {
    let hay_lower = haystack.to_lowercase();
    let needle_lower = needle.to_lowercase();

    if needle_lower.is_empty() {
        return false;
    }

    let needle_starts_alnum = needle_lower
        .chars()
        .next()
        .map(|c| c.is_alphanumeric())
        .unwrap_or(false);
    let needle_ends_alnum = needle_lower
        .chars()
        .last()
        .map(|c| c.is_alphanumeric())
        .unwrap_or(false);

    let mut search_start = 0;
    while let Some(rel_idx) = hay_lower[search_start..].find(&needle_lower) {
        let start = search_start + rel_idx;
        let end = start + needle_lower.len();

        let left_ok = !needle_starts_alnum
            || hay_lower[..start]
                .chars()
                .next_back()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);
        let right_ok = !needle_ends_alnum
            || hay_lower[end..]
                .chars()
                .next()
                .map(|c| !c.is_alphanumeric())
                .unwrap_or(true);

        if left_ok && right_ok {
            return true;
        }

        if let Some(next_ch) = hay_lower[start..].chars().next() {
            search_start = start + next_ch.len_utf8();
        } else {
            break;
        }
    }

    false
}

fn has_untranslated_latin(translated: &str, tags: &[String], glossary: &[GlossaryEntry]) -> bool {
    let mut cleaned = strip_tags(translated, tags);

    for entry in glossary {
        if entry.locked {
            if !entry.target_term.is_empty() {
                cleaned = cleaned.replace(&entry.target_term, " ");
            }
            if !entry.source_term.is_empty() {
                cleaned = cleaned.replace(&entry.source_term, " ");
            }
        }
    }

    cleaned.split_whitespace().any(|word| {
        let ascii_alpha_count = word.chars().filter(|c| c.is_ascii_alphabetic()).count();
        ascii_alpha_count >= 2
    })
}

fn tokenize_preserving_tags(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = line.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }

        if let Some(closing) = matching_tag_closer(ch) {
            if let Some(end_offset) = line[idx + ch.len_utf8()..].find(closing) {
                let tag_end = idx + ch.len_utf8() + end_offset + closing.len_utf8();
                current.push_str(&line[idx..tag_end]);
                while let Some(&(next_idx, _)) = chars.peek() {
                    if next_idx < tag_end {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
        }

        current.push(ch);
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
}

fn matching_tag_closer(open: char) -> Option<char> {
    match open {
        '<' => Some('>'),
        '{' => Some('}'),
        '[' => Some(']'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glossary_entry(source: &str, target: &str, locked: bool) -> GlossaryEntry {
        GlossaryEntry {
            id: 1,
            project_id: Some(1),
            source_term: source.to_string(),
            target_term: target.to_string(),
            category: "term".to_string(),
            locked,
        }
    }

    #[test]
    fn detects_empty_translation() {
        let issues = check_translation("Start Game", "   ", &[], &[]);
        assert_eq!(issues, vec![QaIssue::EmptyTranslation]);
    }

    #[test]
    fn detects_missing_tag() {
        let tags = vec!["{player}".to_string(), "</color>".to_string()];
        let issues = check_translation(
            "Welcome {player}</color>",
            "مرحباً {player}",
            &tags,
            &[],
        );
        assert_eq!(issues, vec![QaIssue::MissingTag("</color>".to_string())]);
    }

    #[test]
    fn validates_glossary_with_arabic_diacritics() {
        let glossary = vec![glossary_entry("Mana", "المانا", false)];
        let issues = check_translation("Restore Mana", "استعد المَانَا الآن", &[], &glossary);
        assert!(issues.is_empty());
    }

    #[test]
    fn detects_missing_glossary_term() {
        let glossary = vec![glossary_entry("Health", "الصحة", true)];
        let issues = check_translation("Low Health", "طاقة منخفضة", &[], &glossary);
        assert_eq!(
            issues,
            vec![QaIssue::MissingGlossaryTerm {
                source: "Health".to_string(),
                expected: "الصحة".to_string(),
            }]
        );
    }

    #[test]
    fn detects_too_long_and_ignores_short_button_expansion() {
        let short_issues = check_translation("OK", "موافق", &[], &[]);
        assert!(short_issues.is_empty());

        let long_issues = check_translation(
            "Save game now",
            "قم بحفظ تقدم اللعبة الحالي على القرص الصلب الآن فوراً",
            &[],
            &[],
        );
        assert!(matches!(long_issues.as_slice(), [QaIssue::TooLong { .. }]));
    }

    #[test]
    fn detects_untranslated_latin_while_allowing_tags_and_locked_terms() {
        let tags = vec!["{player_name}".to_string()];
        let glossary = vec![glossary_entry("XP", "XP", true)];

        let ok_issues = check_translation(
            "{player_name} gained 50 XP",
            "حصل {player_name} على 50 XP",
            &tags,
            &glossary,
        );
        assert!(ok_issues.is_empty());

        let bad_issues = check_translation(
            "Press Start to continue",
            "اضغط Start للمتابعة",
            &tags,
            &glossary,
        );
        assert_eq!(bad_issues, vec![QaIssue::UntranslatedLatin]);
    }

    #[test]
    fn wraps_arabic_lines_preserving_newlines_and_tags() {
        let input = "مرحباً <color=#FF0000>{player name}</color> في عالم المغامرات\nسطر جديد هنا";
        let wrapped = wrap_arabic_lines(input, 25);
        assert_eq!(
            wrapped,
            "مرحباً\n<color=#FF0000>{player name}</color>\nفي عالم المغامرات\nسطر جديد هنا"
        );
    }
}
