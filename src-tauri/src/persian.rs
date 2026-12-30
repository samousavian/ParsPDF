//! Persian text normalization, presentation-form decoding, ZWNJ recovery,
//! and visual-to-logical BiDi line reconstruction for PDF search & copy.

/// Contextual joining class of an Arabic/Persian presentation form glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinForm {
    Isolated,
    Final,
    Initial,
    Medial,
    None,
}

/// Decodes an Arabic/Persian Presentation Form (U+FB50..U+FDFF, U+FE70..U+FEFF)
/// and standard Arabic variants (ي, ك, ى) into canonical Persian Unicode + its joining form.
pub fn decode_persian_char(ch: char) -> (&'static str, JoinForm) {
    match ch {
        // Standard Arabic -> Canonical Persian
        '\u{064A}' | '\u{0649}' | '\u{06CC}' => ("ی", JoinForm::None),
        '\u{0643}' | '\u{06A9}' => ("ک", JoinForm::None),

        // Lam-Alef ligatures (U+FEF5..U+FEFC)
        '\u{FEF5}' => ("لآ", JoinForm::Isolated),
        '\u{FEF6}' => ("لآ", JoinForm::Final),
        '\u{FEF7}' => ("لأ", JoinForm::Isolated),
        '\u{FEF8}' => ("لأ", JoinForm::Final),
        '\u{FEF9}' => ("لإ", JoinForm::Isolated),
        '\u{FEFA}' => ("لإ", JoinForm::Final),
        '\u{FEFB}' => ("لا", JoinForm::Isolated),
        '\u{FEFC}' => ("لا", JoinForm::Final),

        // Persian Yeh (U+FBFC..U+FBFF) & Arabic Yeh/Alef Maksura (U+FEEF..U+FEF4)
        '\u{FBFC}' | '\u{FEEF}' | '\u{FEF1}' => ("ی", JoinForm::Isolated),
        '\u{FBFD}' | '\u{FEF0}' | '\u{FEF2}' => ("ی", JoinForm::Final),
        '\u{FBFE}' | '\u{FEF3}' => ("ی", JoinForm::Initial),
        '\u{FBFF}' | '\u{FEF4}' => ("ی", JoinForm::Medial),

        // Persian Keh (U+FB8E..U+FB91) & Arabic Kaf (U+FED9..U+FEDC)
        '\u{FB8E}' | '\u{FED9}' => ("ک", JoinForm::Isolated),
        '\u{FB8F}' | '\u{FEDA}' => ("ک", JoinForm::Final),
        '\u{FB90}' | '\u{FEDB}' => ("ک", JoinForm::Initial),
        '\u{FB91}' | '\u{FEDC}' => ("ک", JoinForm::Medial),

        // Persian Peh (U+FB56..U+FB59)
        '\u{FB56}' => ("پ", JoinForm::Isolated),
        '\u{FB57}' => ("پ", JoinForm::Final),
        '\u{FB58}' => ("پ", JoinForm::Initial),
        '\u{FB59}' => ("پ", JoinForm::Medial),

        // Persian Cheh (U+FB7A..U+FB7D)
        '\u{FB7A}' => ("چ", JoinForm::Isolated),
        '\u{FB7B}' => ("چ", JoinForm::Final),
        '\u{FB7C}' => ("چ", JoinForm::Initial),
        '\u{FB7D}' => ("چ", JoinForm::Medial),

        // Persian Jeh (U+FB8A..U+FB8B)
        '\u{FB8A}' => ("ژ", JoinForm::Isolated),
        '\u{FB8B}' => ("ژ", JoinForm::Final),

        // Persian Gaf (U+FB92..U+FB95)
        '\u{FB92}' => ("گ", JoinForm::Isolated),
        '\u{FB93}' => ("گ", JoinForm::Final),
        '\u{FB94}' => ("گ", JoinForm::Initial),
        '\u{FB95}' => ("گ", JoinForm::Medial),

        // Persian Heh Doachashmee / Goal (U+FBA6..U+FBAD)
        '\u{FBA6}' | '\u{FBAA}' => ("ه", JoinForm::Isolated),
        '\u{FBA7}' | '\u{FBAB}' => ("ه", JoinForm::Final),
        '\u{FBA8}' | '\u{FBAC}' => ("ه", JoinForm::Initial),
        '\u{FBA9}' | '\u{FBAD}' => ("ه", JoinForm::Medial),

        // Hamza & Alef forms (U+FE80..U+FE8E)
        '\u{FE80}' => ("ء", JoinForm::Isolated),
        '\u{FE81}' => ("آ", JoinForm::Isolated),
        '\u{FE82}' => ("آ", JoinForm::Final),
        '\u{FE83}' => ("أ", JoinForm::Isolated),
        '\u{FE84}' => ("أ", JoinForm::Final),
        '\u{FE85}' => ("ؤ", JoinForm::Isolated),
        '\u{FE86}' => ("ؤ", JoinForm::Final),
        '\u{FE87}' => ("إ", JoinForm::Isolated),
        '\u{FE88}' => ("إ", JoinForm::Final),
        '\u{FE89}' => ("ئ", JoinForm::Isolated),
        '\u{FE8A}' => ("ئ", JoinForm::Final),
        '\u{FE8B}' => ("ئ", JoinForm::Initial),
        '\u{FE8C}' => ("ئ", JoinForm::Medial),
        '\u{FE8D}' => ("ا", JoinForm::Isolated),
        '\u{FE8E}' => ("ا", JoinForm::Final),

        // Beh, Teh Marbuta, Teh, Theh, Jeem, Hah, Khah (U+FE8F..U+FEA8)
        '\u{FE8F}' => ("ب", JoinForm::Isolated),
        '\u{FE90}' => ("ب", JoinForm::Final),
        '\u{FE91}' => ("ب", JoinForm::Initial),
        '\u{FE92}' => ("ب", JoinForm::Medial),
        '\u{FE93}' => ("ة", JoinForm::Isolated),
        '\u{FE94}' => ("ة", JoinForm::Final),
        '\u{FE95}' => ("ت", JoinForm::Isolated),
        '\u{FE96}' => ("ت", JoinForm::Final),
        '\u{FE97}' => ("ت", JoinForm::Initial),
        '\u{FE98}' => ("ت", JoinForm::Medial),
        '\u{FE99}' => ("ث", JoinForm::Isolated),
        '\u{FE9A}' => ("ث", JoinForm::Final),
        '\u{FE9B}' => ("ث", JoinForm::Initial),
        '\u{FE9C}' => ("ث", JoinForm::Medial),
        '\u{FE9D}' => ("ج", JoinForm::Isolated),
        '\u{FE9E}' => ("ج", JoinForm::Final),
        '\u{FE9F}' => ("ج", JoinForm::Initial),
        '\u{FEA0}' => ("ج", JoinForm::Medial),
        '\u{FEA1}' => ("ح", JoinForm::Isolated),
        '\u{FEA2}' => ("ح", JoinForm::Final),
        '\u{FEA3}' => ("ح", JoinForm::Initial),
        '\u{FEA4}' => ("ح", JoinForm::Medial),
        '\u{FEA5}' => ("خ", JoinForm::Isolated),
        '\u{FEA6}' => ("خ", JoinForm::Final),
        '\u{FEA7}' => ("خ", JoinForm::Initial),
        '\u{FEA8}' => ("خ", JoinForm::Medial),

        // Dal, Thal, Reh, Zain (right-joining only, U+FEA9..U+FEB0)
        '\u{FEA9}' => ("د", JoinForm::Isolated),
        '\u{FEAA}' => ("د", JoinForm::Final),
        '\u{FEAB}' => ("ذ", JoinForm::Isolated),
        '\u{FEAC}' => ("ذ", JoinForm::Final),
        '\u{FEAD}' => ("ر", JoinForm::Isolated),
        '\u{FEAE}' => ("ر", JoinForm::Final),
        '\u{FEAF}' => ("ز", JoinForm::Isolated),
        '\u{FEB0}' => ("ز", JoinForm::Final),

        // Seen, Sheen, Sad, Dad, Tah, Zah, Ain, Ghain (U+FEB1..U+FED0)
        '\u{FEB1}' => ("س", JoinForm::Isolated),
        '\u{FEB2}' => ("س", JoinForm::Final),
        '\u{FEB3}' => ("س", JoinForm::Initial),
        '\u{FEB4}' => ("س", JoinForm::Medial),
        '\u{FEB5}' => ("ش", JoinForm::Isolated),
        '\u{FEB6}' => ("ش", JoinForm::Final),
        '\u{FEB7}' => ("ش", JoinForm::Initial),
        '\u{FEB8}' => ("ش", JoinForm::Medial),
        '\u{FEB9}' => ("ص", JoinForm::Isolated),
        '\u{FEBA}' => ("ص", JoinForm::Final),
        '\u{FEBB}' => ("ص", JoinForm::Initial),
        '\u{FEBC}' => ("ص", JoinForm::Medial),
        '\u{FEBD}' => ("ض", JoinForm::Isolated),
        '\u{FEBE}' => ("ض", JoinForm::Final),
        '\u{FEBF}' => ("ض", JoinForm::Initial),
        '\u{FEC0}' => ("ض", JoinForm::Medial),
        '\u{FEC1}' => ("ط", JoinForm::Isolated),
        '\u{FEC2}' => ("ط", JoinForm::Final),
        '\u{FEC3}' => ("ط", JoinForm::Initial),
        '\u{FEC4}' => ("ط", JoinForm::Medial),
        '\u{FEC5}' => ("ظ", JoinForm::Isolated),
        '\u{FEC6}' => ("ظ", JoinForm::Final),
        '\u{FEC7}' => ("ظ", JoinForm::Initial),
        '\u{FEC8}' => ("ظ", JoinForm::Medial),
        '\u{FEC9}' => ("ع", JoinForm::Isolated),
        '\u{FECA}' => ("ع", JoinForm::Final),
        '\u{FECB}' => ("ع", JoinForm::Initial),
        '\u{FECC}' => ("ع", JoinForm::Medial),
        '\u{FECD}' => ("غ", JoinForm::Isolated),
        '\u{FECE}' => ("غ", JoinForm::Final),
        '\u{FECF}' => ("غ", JoinForm::Initial),
        '\u{FED0}' => ("غ", JoinForm::Medial),

        // Feh, Qaf, Lam, Meem, Noon, Heh, Waw (U+FED1..U+FEEE)
        '\u{FED1}' => ("ف", JoinForm::Isolated),
        '\u{FED2}' => ("ف", JoinForm::Final),
        '\u{FED3}' => ("ف", JoinForm::Initial),
        '\u{FED4}' => ("ف", JoinForm::Medial),
        '\u{FED5}' => ("ق", JoinForm::Isolated),
        '\u{FED6}' => ("ق", JoinForm::Final),
        '\u{FED7}' => ("ق", JoinForm::Initial),
        '\u{FED8}' => ("ق", JoinForm::Medial),
        '\u{FEDD}' => ("ل", JoinForm::Isolated),
        '\u{FEDE}' => ("ل", JoinForm::Final),
        '\u{FEDF}' => ("ل", JoinForm::Initial),
        '\u{FEE0}' => ("ل", JoinForm::Medial),
        '\u{FEE1}' => ("م", JoinForm::Isolated),
        '\u{FEE2}' => ("م", JoinForm::Final),
        '\u{FEE3}' => ("م", JoinForm::Initial),
        '\u{FEE4}' => ("م", JoinForm::Medial),
        '\u{FEE5}' => ("ن", JoinForm::Isolated),
        '\u{FEE6}' => ("ن", JoinForm::Final),
        '\u{FEE7}' => ("ن", JoinForm::Initial),
        '\u{FEE8}' => ("ن", JoinForm::Medial),
        '\u{FEE9}' => ("ه", JoinForm::Isolated),
        '\u{FEEA}' => ("ه", JoinForm::Final),
        '\u{FEEB}' => ("ه", JoinForm::Initial),
        '\u{FEEC}' => ("ه", JoinForm::Medial),
        '\u{FEED}' => ("و", JoinForm::Isolated),
        '\u{FEEE}' => ("و", JoinForm::Final),

        _ => ("", JoinForm::None),
    }
}

/// Returns true if a canonical Persian letter joins to the following letter on the left
/// (dual-joining). Right-only joiners (ا آ د ذ ر ز ژ و) return false.
fn is_dual_joining_letter(s: &str) -> bool {
    let Some(last) = s.chars().last() else {
        return false;
    };
    !matches!(
        last,
        'ا' | 'آ' | 'أ' | 'إ' | 'د' | 'ذ' | 'ر' | 'ز' | 'ژ' | 'و' | 'ؤ' | 'ء' | 'ة'
    ) && ('\u{0621}'..='\u{06FF}').contains(&last)
}

pub fn is_ignorable_in_search(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{0640}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{FE70}'..='\u{FE7F}'
    )
}

fn unify_digit(ch: char) -> Option<char> {
    if ('\u{06F0}'..='\u{06F9}').contains(&ch) {
        Some(char::from_u32((ch as u32 - 0x06F0) + b'0' as u32).unwrap())
    } else if ('\u{0660}'..='\u{0669}').contains(&ch) {
        Some(char::from_u32((ch as u32 - 0x0660) + b'0' as u32).unwrap())
    } else {
        None
    }
}

/// Normalizes text for Persian/English search and returns:
/// `(normalized_string, norm_char_to_orig_char_index)`.
pub fn normalize_for_search_with_map(input: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(input.len());
    let mut map = Vec::with_capacity(input.len());
    let mut prev_was_space = false;

    for (orig_idx, ch) in input.chars().enumerate() {
        if is_ignorable_in_search(ch) {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_was_space {
                out.push(' ');
                map.push(orig_idx);
                prev_was_space = true;
            }
            continue;
        }
        prev_was_space = false;

        if let Some(d) = unify_digit(ch) {
            out.push(d);
            map.push(orig_idx);
            continue;
        }

        let (mapped, _) = decode_persian_char(ch);
        if !mapped.is_empty() {
            for mch in mapped.chars() {
                let norm_mch = match mch {
                    'أ' | 'إ' => 'ا',
                    'ة' | 'ۀ' => 'ه',
                    'ؤ' => 'و',
                    other => other,
                };
                out.push(norm_mch);
                map.push(orig_idx);
            }
            continue;
        }

        let norm_ch = match ch {
            'أ' | 'إ' => 'ا',
            'ة' | 'ۀ' => 'ه',
            'ؤ' => 'و',
            other => other,
        };
        for lc in norm_ch.to_lowercase() {
            out.push(lc);
            map.push(orig_idx);
        }
    }

    (out, map)
}

/// Mirrors paired brackets when flipping a visually-ordered LTR line into logical RTL order.
fn mirror_bracket(ch: char) -> char {
    match ch {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '«' => '»',
        '»' => '«',
        '<' => '>',
        '>' => '<',
        other => other,
    }
}

fn is_ltr_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || ('\u{06F0}'..='\u{06F9}').contains(&ch)
        || ('\u{0660}'..='\u{0669}').contains(&ch)
}

/// Detects whether a line containing Presentation Forms is stored in visual LTR order.
pub fn is_visually_reversed_line(line: &str) -> bool {
    let mut initial_before_final = 0usize;
    let mut final_before_initial = 0usize;
    let mut word_forms: Vec<JoinForm> = Vec::new();

    let flush_word = |forms: &mut Vec<JoinForm>, ibf: &mut usize, fbi: &mut usize| {
        if forms.len() >= 2 {
            let first = forms[0];
            let last = *forms.last().unwrap();
            if first == JoinForm::Initial && last == JoinForm::Final {
                *ibf += 1;
            } else if first == JoinForm::Final && last == JoinForm::Initial {
                *fbi += 1;
            } else {
                // Also inspect adjacent transitions inside the word
                for pair in forms.windows(2) {
                    match (pair[0], pair[1]) {
                        (JoinForm::Initial, JoinForm::Medial | JoinForm::Final)
                        | (JoinForm::Medial, JoinForm::Final) => *ibf += 1,
                        (JoinForm::Final, JoinForm::Medial | JoinForm::Initial)
                        | (JoinForm::Medial, JoinForm::Initial) => *fbi += 1,
                        _ => {}
                    }
                }
            }
        }
        forms.clear();
    };

    for ch in line.chars() {
        if ch.is_whitespace() {
            flush_word(&mut word_forms, &mut initial_before_final, &mut final_before_initial);
        } else {
            let (_, form) = decode_persian_char(ch);
            if form != JoinForm::None {
                word_forms.push(form);
            }
        }
    }
    flush_word(&mut word_forms, &mut initial_before_final, &mut final_before_initial);

    final_before_initial > initial_before_final
}

/// Reconstructs clean, logical-order UTF-8 Persian text from raw PDF extracted text,
/// fixing reversed visual order, Presentation Forms, and missing ZWNJ (نیم‌فاصله).
pub fn fix_persian_extracted_text(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let lines: Vec<&str> = raw.split('\n').collect();

    for (line_idx, raw_line) in lines.iter().enumerate() {
        if line_idx > 0 {
            result.push('\n');
        }
        let trimmed_cr = raw_line.trim_end_matches('\r');
        if trimmed_cr.is_empty() {
            continue;
        }

        let chars: Vec<char> = if is_visually_reversed_line(trimmed_cr) {
            // 1. Reverse the visual LTR line into logical RTL reading sequence
            let mut rev: Vec<char> = trimmed_cr.chars().rev().map(mirror_bracket).collect();
            // 2. Flip contiguous LTR alphanumeric/digit runs back so "3041" -> "1403" and "FDP" -> "PDF"
            let mut i = 0;
            while i < rev.len() {
                if is_ltr_token_char(rev[i]) {
                    let start = i;
                    i += 1;
                    while i < rev.len()
                        && (is_ltr_token_char(rev[i])
                            || (matches!(rev[i], '.' | ',' | '/' | '-' | ':')
                                && i + 1 < rev.len()
                                && is_ltr_token_char(rev[i + 1])))
                    {
                        i += 1;
                    }
                    rev[start..i].reverse();
                } else {
                    i += 1;
                }
            }
            rev
        } else {
            trimmed_cr.chars().collect()
        };

        // 3. Decode Presentation Forms into standard Persian letters & recover ZWNJ
        let mut prev_decoded: Option<(&'static str, JoinForm)> = None;
        for ch in chars {
            let (mapped, form) = decode_persian_char(ch);
            if !mapped.is_empty() {
                // Recover ZWNJ: if previous letter in the same word was a dual-joining letter
                // in Final/Isolated form and current letter starts a new sub-word (Initial/Isolated),
                // insert U+200C so letters don't fuse together!
                if let Some((prev_str, prev_form)) = prev_decoded {
                    if matches!(prev_form, JoinForm::Final | JoinForm::Isolated)
                        && matches!(form, JoinForm::Initial | JoinForm::Isolated)
                        && is_dual_joining_letter(prev_str)
                    {
                        result.push('\u{200C}');
                    }
                }
                result.push_str(mapped);
                prev_decoded = Some((mapped, form));
            } else {
                result.push(ch);
                prev_decoded = None;
            }
        }
    }

    result
}
