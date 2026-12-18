//! Pure-Rust Arabic letter shaping (Presentation Forms-B) and basic LTR-token-safe RTL reorder
//! for legacy game engines that lack native Arabic HarfBuzz/BiDi rendering.

/// [isolated, final, initial, medial]
struct ArabicForms {
    base: char,
    isolated: char,
    final_f: char,
    initial: Option<char>,
    medial: Option<char>,
}

const FORMS: &[ArabicForms] = &[
    ArabicForms { base: '\u{0621}', isolated: '\u{FE80}', final_f: '\u{FE80}', initial: None, medial: None }, // ء
    ArabicForms { base: '\u{0622}', isolated: '\u{FE81}', final_f: '\u{FE82}', initial: None, medial: None }, // آ
    ArabicForms { base: '\u{0623}', isolated: '\u{FE83}', final_f: '\u{FE84}', initial: None, medial: None }, // أ
    ArabicForms { base: '\u{0624}', isolated: '\u{FE85}', final_f: '\u{FE86}', initial: None, medial: None }, // ؤ
    ArabicForms { base: '\u{0625}', isolated: '\u{FE87}', final_f: '\u{FE88}', initial: None, medial: None }, // إ
    ArabicForms { base: '\u{0626}', isolated: '\u{FE89}', final_f: '\u{FE8A}', initial: Some('\u{FE8B}'), medial: Some('\u{FE8C}') }, // ئ
    ArabicForms { base: '\u{0627}', isolated: '\u{FE8D}', final_f: '\u{FE8E}', initial: None, medial: None }, // ا
    ArabicForms { base: '\u{0628}', isolated: '\u{FE8F}', final_f: '\u{FE90}', initial: Some('\u{FE91}'), medial: Some('\u{FE92}') }, // ب
    ArabicForms { base: '\u{0629}', isolated: '\u{FE93}', final_f: '\u{FE94}', initial: None, medial: None }, // ة
    ArabicForms { base: '\u{062A}', isolated: '\u{FE95}', final_f: '\u{FE96}', initial: Some('\u{FE97}'), medial: Some('\u{FE98}') }, // ت
    ArabicForms { base: '\u{062B}', isolated: '\u{FE99}', final_f: '\u{FE9A}', initial: Some('\u{FE9B}'), medial: Some('\u{FE9C}') }, // ث
    ArabicForms { base: '\u{062C}', isolated: '\u{FE9D}', final_f: '\u{FE9E}', initial: Some('\u{FE9F}'), medial: Some('\u{FEA0}') }, // ج
    ArabicForms { base: '\u{062D}', isolated: '\u{FEA1}', final_f: '\u{FEA2}', initial: Some('\u{FEA3}'), medial: Some('\u{FEA4}') }, // ح
    ArabicForms { base: '\u{062E}', isolated: '\u{FEA5}', final_f: '\u{FEA6}', initial: Some('\u{FEA7}'), medial: Some('\u{FEA8}') }, // خ
    ArabicForms { base: '\u{062F}', isolated: '\u{FEA9}', final_f: '\u{FEAA}', initial: None, medial: None }, // د
    ArabicForms { base: '\u{0630}', isolated: '\u{FEAB}', final_f: '\u{FEAC}', initial: None, medial: None }, // ذ
    ArabicForms { base: '\u{0631}', isolated: '\u{FEAD}', final_f: '\u{FEAE}', initial: None, medial: None }, // ر
    ArabicForms { base: '\u{0632}', isolated: '\u{FEAF}', final_f: '\u{FEB0}', initial: None, medial: None }, // ز
    ArabicForms { base: '\u{0633}', isolated: '\u{FEB1}', final_f: '\u{FEB2}', initial: Some('\u{FEB3}'), medial: Some('\u{FEB4}') }, // س
    ArabicForms { base: '\u{0634}', isolated: '\u{FEB5}', final_f: '\u{FEB6}', initial: Some('\u{FEB7}'), medial: Some('\u{FEB8}') }, // ش
    ArabicForms { base: '\u{0635}', isolated: '\u{FEB9}', final_f: '\u{FEBA}', initial: Some('\u{FEBB}'), medial: Some('\u{FEBC}') }, // ص
    ArabicForms { base: '\u{0636}', isolated: '\u{FEBD}', final_f: '\u{FEBE}', initial: Some('\u{FEBF}'), medial: Some('\u{FEC0}') }, // ض
    ArabicForms { base: '\u{0637}', isolated: '\u{FEC1}', final_f: '\u{FEC2}', initial: Some('\u{FEC3}'), medial: Some('\u{FEC4}') }, // ط
    ArabicForms { base: '\u{0638}', isolated: '\u{FEC5}', final_f: '\u{FEC6}', initial: Some('\u{FEC7}'), medial: Some('\u{FEC8}') }, // ظ
    ArabicForms { base: '\u{0639}', isolated: '\u{FEC9}', final_f: '\u{FECA}', initial: Some('\u{FECB}'), medial: Some('\u{FECC}') }, // ع
    ArabicForms { base: '\u{063A}', isolated: '\u{FECD}', final_f: '\u{FECE}', initial: Some('\u{FECF}'), medial: Some('\u{FED0}') }, // غ
    ArabicForms { base: '\u{0641}', isolated: '\u{FED1}', final_f: '\u{FED2}', initial: Some('\u{FED3}'), medial: Some('\u{FED4}') }, // ف
    ArabicForms { base: '\u{0642}', isolated: '\u{FED5}', final_f: '\u{FED6}', initial: Some('\u{FED7}'), medial: Some('\u{FED8}') }, // ق
    ArabicForms { base: '\u{0643}', isolated: '\u{FED9}', final_f: '\u{FEDA}', initial: Some('\u{FEDB}'), medial: Some('\u{FEDC}') }, // ك
    ArabicForms { base: '\u{0644}', isolated: '\u{FEDD}', final_f: '\u{FEDE}', initial: Some('\u{FEDF}'), medial: Some('\u{FEE0}') }, // ل
    ArabicForms { base: '\u{0645}', isolated: '\u{FEE1}', final_f: '\u{FEE2}', initial: Some('\u{FEE3}'), medial: Some('\u{FEE4}') }, // م
    ArabicForms { base: '\u{0646}', isolated: '\u{FEE5}', final_f: '\u{FEE6}', initial: Some('\u{FEE7}'), medial: Some('\u{FEE8}') }, // ن
    ArabicForms { base: '\u{0647}', isolated: '\u{FEE9}', final_f: '\u{FEEA}', initial: Some('\u{FEEB}'), medial: Some('\u{FEEC}') }, // ه
    ArabicForms { base: '\u{0648}', isolated: '\u{FEED}', final_f: '\u{FEEE}', initial: None, medial: None }, // و
    ArabicForms { base: '\u{0649}', isolated: '\u{FEEF}', final_f: '\u{FEF0}', initial: None, medial: None }, // ى
    ArabicForms { base: '\u{064A}', isolated: '\u{FEF1}', final_f: '\u{FEF2}', initial: Some('\u{FEF3}'), medial: Some('\u{FEF4}') }, // ي
];

fn lookup(c: char) -> Option<&'static ArabicForms> {
    FORMS.iter().find(|f| f.base == c)
}

fn is_tashkeel(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}')
}

fn lam_alef(alef: char, prev_connects: bool) -> Option<char> {
    match (alef, prev_connects) {
        ('\u{0622}', false) => Some('\u{FEF5}'),
        ('\u{0622}', true) => Some('\u{FEF6}'),
        ('\u{0623}', false) => Some('\u{FEF7}'),
        ('\u{0623}', true) => Some('\u{FEF8}'),
        ('\u{0625}', false) => Some('\u{FEF9}'),
        ('\u{0625}', true) => Some('\u{FEFA}'),
        ('\u{0627}', false) => Some('\u{FEFB}'),
        ('\u{0627}', true) => Some('\u{FEFC}'),
        _ => None,
    }
}

/// Shapes Arabic letters (including Lam-Alef ligatures).
pub fn shape_arabic(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());

    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if let Some(f) = lookup(c) {
            let prev_connects = (0..i)
                .rev()
                .find(|&j| !is_tashkeel(chars[j]))
                .and_then(|j| lookup(chars[j]))
                .map(|pf| pf.initial.is_some())
                .unwrap_or(false);

            let next_idx = (i + 1..chars.len()).find(|&j| !is_tashkeel(chars[j]));
            if c == '\u{0644}' {
                if let Some(ni) = next_idx {
                    if let Some(lig) = lam_alef(chars[ni], prev_connects) {
                        out.push(lig);
                        i = ni + 1;
                        continue;
                    }
                }
            }

            let next_connects = next_idx
                .and_then(|j| lookup(chars[j]))
                .is_some();

            let shaped = match (prev_connects, next_connects) {
                (true, true) => f.medial.unwrap_or(f.final_f),
                (true, false) => f.final_f,
                (false, true) => f.initial.unwrap_or(f.isolated),
                (false, false) => f.isolated,
            };
            out.push(shaped);
        } else {
            out.push(c);
        }
        i += 1;
    }

    out
}

/// Shapes Arabic and reverses each line into visual LTR order for engines without BiDi support.
pub fn shape_and_reverse_rtl(input: &str) -> String {
    input
        .lines()
        .map(|line| shape_arabic(line).chars().rev().collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}
