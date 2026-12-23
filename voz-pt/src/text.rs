//! Text normalization for spoken Brazilian Portuguese commands.
//!
//! Everything here is allocation-light and deterministic: accents and case are
//! folded, punctuation is dropped (dots and slashes inside words survive for
//! site names), politeness and wake words are removed, numbers spoken in full
//! become digits only where a number is expected, and a small phonetic key
//! tolerates the usual transcription slips ("fexa", "rolha", "aria").

/// Fold one character to lowercase ASCII where a Portuguese accent is involved.
fn fold_char(c: char, out: &mut String) {
    for lower in c.to_lowercase() {
        let mapped = match lower {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ý' | 'ÿ' => 'y',
            'º' | 'ª' | '°' => ' ',
            other => other,
        };
        out.push(mapped);
    }
}

/// Lowercase, accent-free, punctuation-free tokens. A `.`, `/`, `:` or `-`
/// between two alphanumerics is kept so "g1.globo.com" survives.
pub fn tokens(input: &str) -> Vec<String> {
    let mut folded = String::with_capacity(input.len());
    for c in input.chars() {
        fold_char(c, &mut folded);
    }
    let chars: Vec<char> = folded.chars().collect();
    let mut cleaned = String::with_capacity(folded.len());
    for (i, &c) in chars.iter().enumerate() {
        let keep = if c.is_alphanumeric() {
            true
        } else if matches!(c, '.' | '/' | ':' | '-' | '+') {
            let prev = i > 0 && chars[i - 1].is_alphanumeric();
            let next = chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
            prev && next
        } else {
            false
        };
        cleaned.push(if keep { c } else { ' ' });
    }
    cleaned.split_whitespace().map(str::to_owned).collect()
}

/// Wake words and politeness that never change the meaning of a command.
const LEADING_FILLER: &[&[&str]] = &[
    &["ok"],
    &["okay"],
    &["ei"],
    &["hey"],
    &["oi"],
    &["ola"],
    &["agente"],
    &["computador"],
    &["deskdive"],
    &["desk", "dive"],
    &["por", "favor"],
    &["por", "gentileza"],
    &["voce", "pode"],
    &["pode"],
    &["consegue"],
    &["quero", "que", "voce"],
    &["eu", "quero"],
    &["quero"],
    &["e", "ai"],
    &["entao"],
    &["agora"],
    &["tipo"],
    &["bom"],
    &["e"],
];

const TRAILING_FILLER: &[&[&str]] = &[
    &["por", "favor"],
    &["por", "gentileza"],
    &["pfv"],
    &["pf"],
    &["pra", "mim"],
    &["para", "mim"],
    &["ai"],
    &["agora"],
    &["ja"],
    &["rapido"],
    &["obrigado"],
    &["obrigada"],
    &["valeu"],
    &["ta"],
    &["tá"],
];

/// Strip filler at both ends. A lone "pode" or "ok" is an answer, not filler,
/// so a phrase is never reduced to nothing.
pub fn strip_filler(mut words: Vec<String>) -> Vec<String> {
    loop {
        let mut changed = false;
        for filler in LEADING_FILLER {
            if words.len() > filler.len() && words.iter().zip(filler.iter()).all(|(w, f)| w == f) {
                words.drain(..filler.len());
                changed = true;
                break;
            }
        }
        for filler in TRAILING_FILLER {
            let n = words.len();
            if n > filler.len()
                && words[n - filler.len()..]
                    .iter()
                    .zip(filler.iter())
                    .all(|(w, f)| w == f)
            {
                words.truncate(n - filler.len());
                changed = true;
                break;
            }
        }
        // "por favor" also shows up in the middle: "abre por favor o brave".
        if let Some(i) = words
            .windows(2)
            .position(|w| w[0] == "por" && w[1] == "favor")
            && words.len() > 2
        {
            words.drain(i..i + 2);
            changed = true;
        }
        if !changed {
            return words;
        }
    }
}

/// Small numbers spoken in full, cardinal and ordinal, masculine and feminine.
pub fn small_number(word: &str) -> Option<u32> {
    if let Ok(n) = word.parse::<u32>() {
        return Some(n);
    }
    // "3a", "3o" from "3ª", "3º" after folding; "2x" from "2 vezes".
    if let Some(digits) = word
        .strip_suffix(['a', 'o', 'x'])
        .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
    {
        return digits.parse().ok();
    }
    Some(match word {
        "zero" => 0,
        "um" | "uma" | "primeiro" | "primeira" | "hum" => 1,
        "dois" | "duas" | "segundo" | "segunda" | "doiz" | "dos" => 2,
        "tres" | "treis" | "trez" | "terceiro" | "terceira" => 3,
        "quatro" | "quarto" | "quarta" | "cuatro" => 4,
        "cinco" | "quinto" | "quinta" | "sinco" => 5,
        "seis" | "meia" | "sexto" | "sexta" | "ceis" | "seiz" => 6,
        "sete" | "setimo" | "setima" | "cete" => 7,
        "oito" | "oitavo" | "oitava" | "oyto" => 8,
        "nove" | "nono" | "nona" => 9,
        "dez" | "decimo" | "decima" | "des" | "deis" => 10,
        "onze" => 11,
        "doze" => 12,
        "treze" => 13,
        "catorze" | "quatorze" => 14,
        "quinze" => 15,
        "dezesseis" | "dezeseis" => 16,
        "dezessete" | "dezesete" => 17,
        "dezoito" => 18,
        "dezenove" | "dezanove" => 19,
        "vinte" => 20,
        "trinta" => 30,
        "quarenta" => 40,
        "cinquenta" | "cincoenta" => 50,
        "sessenta" => 60,
        "setenta" => 70,
        "oitenta" => 80,
        "noventa" => 90,
        "cem" | "cento" => 100,
        _ => return None,
    })
}

/// Parse a number that may span several words ("trinta e cinco", "cem").
/// Returns the value and how many words it consumed.
pub fn number_at(words: &[String], start: usize) -> Option<(u32, usize)> {
    let first = small_number(words.get(start)?)?;
    // "trinta e cinco": tens, "e", a unit.
    if first >= 20
        && first % 10 == 0
        && first < 100
        && words.get(start + 1).is_some_and(|w| w == "e")
        && let Some(unit) = words.get(start + 2).and_then(|w| small_number(w))
        && (1..10).contains(&unit)
    {
        return Some((first + unit, 3));
    }
    Some((first, 1))
}

/// A coarse Portuguese phonetic key used only for approximate comparison.
pub fn phonetic(word: &str) -> String {
    let w: Vec<char> = word.chars().collect();
    let mut out = String::with_capacity(w.len());
    let mut i = 0;
    while i < w.len() {
        let c = w[i];
        let next = w.get(i + 1).copied();
        let (push, skip): (&str, usize) = match (c, next) {
            ('c', Some('h')) | ('s', Some('h')) => ("x", 2),
            ('l', Some('h')) => ("l", 2),
            ('n', Some('h')) => ("n", 2),
            ('p', Some('h')) => ("f", 2),
            ('q', Some('u')) => ("k", 2),
            ('g', Some('u')) if matches!(w.get(i + 2), Some('e' | 'i')) => ("g", 2),
            ('c', Some('e' | 'i')) => ("s", 1),
            ('c', _) => ("k", 1),
            ('z', _) | ('ç', _) => ("s", 1),
            ('y', _) => ("i", 1),
            ('w', _) => ("u", 1),
            ('h', _) => ("", 1),
            _ => ("", 0),
        };
        if skip > 0 {
            out.push_str(push);
            i += skip;
        } else {
            out.push(c);
            i += 1;
        }
    }
    // Collapse doubled letters ("ss", "rr", "ll").
    let mut collapsed = String::with_capacity(out.len());
    let mut last = None;
    for c in out.chars() {
        if Some(c) != last {
            collapsed.push(c);
        }
        last = Some(c);
    }
    // Final unstressed vowels blur in speech ("crome"/"cromi", "tabe"/"tab").
    while collapsed.len() > 3 && collapsed.ends_with(['e', 'i']) {
        collapsed.pop();
    }
    collapsed
}

/// Levenshtein distance with an early exit above `limit`.
pub fn distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > limit {
            return limit + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Whether a heard word is close enough to a vocabulary word. Short words must
/// match exactly or phonetically; longer ones tolerate one or two edits.
pub fn close(heard: &str, word: &str) -> bool {
    heard == word || close_keys(&phonetic(heard), &phonetic(word))
}

/// [`close`] on precomputed [`phonetic`] keys.
pub fn close_keys(h: &str, w: &str) -> bool {
    if h == w {
        return true;
    }
    let len = w.len().min(h.len());
    let limit = match len {
        0..=4 => 0,
        5..=7 => 1,
        _ => 2,
    };
    limit > 0 && distance(h, w, limit) <= limit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Vec<String> {
        tokens(s)
    }

    #[test]
    fn folds_accents_case_and_punctuation() {
        assert_eq!(t("Área TRÊS!"), ["area", "tres"]);
        assert_eq!(t("  Vá   pró   Zed... "), ["va", "pro", "zed"]);
        assert_eq!(
            t("vai para g1.globo.com/agora."),
            ["vai", "para", "g1.globo.com/agora"]
        );
        assert_eq!(t("Ação, ótimo; ç ñ"), ["acao", "otimo", "c", "n"]);
        assert_eq!(t("3ª área"), ["3", "area"]);
    }

    #[test]
    fn strips_wake_words_and_politeness() {
        let s = |x: &str| strip_filler(tokens(x)).join(" ");
        assert_eq!(s("Ok, abre o Brave, por favor."), "abre o brave");
        assert_eq!(s("Ei computador, fecha a janela aí"), "fecha a janela");
        assert_eq!(s("abre por favor o terminal"), "abre o terminal");
        assert_eq!(s("ok"), "ok");
        assert_eq!(s("pode"), "pode");
        assert_eq!(s("você pode rolar pra baixo pra mim"), "rolar pra baixo");
    }

    #[test]
    fn numbers_in_full() {
        let words = tokens("trinta e cinco");
        assert_eq!(number_at(&words, 0), Some((35, 3)));
        for (w, n) in [
            ("três", 3),
            ("treis", 3),
            ("duas", 2),
            ("décima", 10),
            ("7", 7),
            ("2x", 2),
        ] {
            assert_eq!(small_number(&tokens(w)[0]), Some(n), "{w}");
        }
        assert_eq!(small_number("brave"), None);
    }

    #[test]
    fn approximate_matching_tolerates_common_slips() {
        for (heard, word) in [
            ("fexa", "fecha"),
            ("rolha", "rola"),
            ("avansa", "avanca"),
            ("rolha", "rola"),
            ("recarega", "recarrega"),
            ("seleciona", "selesiona"),
        ] {
            assert!(close(heard, word), "{heard} ~ {word}");
        }
        for (heard, word) in [
            ("aba", "abre"),
            ("cola", "copia"),
            ("vai", "via"),
            ("tab", "tela"),
            ("nova", "mova"),
            ("mudo", "muda"),
            ("roda", "rola"),
        ] {
            assert!(!close(heard, word), "{heard} !~ {word}");
        }
    }
}
