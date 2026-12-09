//! Unicode Normalization Form C (SPEC.md section 2.1), from the generated
//! tables in `nfc_data` plus the Hangul arithmetic.

use crate::nfc_data::{COMPOSITIONS, CCC, DECOMPOSITIONS, DECOMPOSITION_PARTS};

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

pub fn ccc(c: u32) -> u8 {
    CCC.binary_search_by_key(&c, |&(cp, _)| cp).ok().and_then(|i| CCC.get(i)).map_or(0, |&(_, class)| class)
}

fn decompose(c: u32, out: &mut Vec<u32>) {
    if (S_BASE..S_BASE + S_COUNT).contains(&c) {
        let s = c - S_BASE;
        out.push(L_BASE + s / N_COUNT);
        out.push(V_BASE + (s % N_COUNT) / T_COUNT);
        if !s.is_multiple_of(T_COUNT) {
            out.push(T_BASE + s % T_COUNT);
        }
        return;
    }
    let found = DECOMPOSITIONS.binary_search_by_key(&c, |&(cp, _, _)| cp).ok().and_then(|i| DECOMPOSITIONS.get(i));
    match found {
        Some(&(_, start, len)) => {
            let start = usize::from(start);
            for &part in DECOMPOSITION_PARTS.get(start..start + usize::from(len)).unwrap_or_default() {
                decompose(part, out);
            }
        }
        None => out.push(c),
    }
}

fn compose_pair(a: u32, b: u32) -> Option<u32> {
    if (L_BASE..L_BASE + L_COUNT).contains(&a) && (V_BASE..V_BASE + V_COUNT).contains(&b) {
        return Some(S_BASE + ((a - L_BASE) * V_COUNT + (b - V_BASE)) * T_COUNT);
    }
    if (S_BASE..S_BASE + S_COUNT).contains(&a)
        && (a - S_BASE).is_multiple_of(T_COUNT)
        && (T_BASE + 1..T_BASE + T_COUNT).contains(&b)
    {
        return Some(a + (b - T_BASE));
    }
    let i = COMPOSITIONS.binary_search_by_key(&(a, b), |&(pair, _)| pair).ok()?;
    COMPOSITIONS.get(i).map(|&(_, composite)| composite)
}

/// The NFC form of `text`.
pub fn nfc(text: &[u32]) -> Vec<u32> {
    let mut d = Vec::with_capacity(text.len());
    for &c in text {
        decompose(c, &mut d);
    }
    // Canonical ordering: stable sort of each run of nonzero classes.
    let mut i = 0;
    while i < d.len() {
        let run = d.get(i..).unwrap_or_default().iter().take_while(|&&c| ccc(c) != 0).count();
        if run == 0 {
            i += 1;
            continue;
        }
        if let Some(classes) = d.get_mut(i..i + run) {
            classes.sort_by_key(|&c| ccc(c));
        }
        i += run;
    }
    // Composition.
    let mut out: Vec<u32> = Vec::with_capacity(d.len());
    let mut starter: Option<usize> = None;
    // The class of the last code point appended after the starter
    // (None when nothing follows it yet).
    let mut last_class: Option<u8> = None;
    for &c in &d {
        let class = ccc(c);
        if let Some(s) = starter {
            let blocked = match last_class {
                None => false,
                Some(lc) => lc == 0 || lc >= class,
            };
            if !blocked {
                if let Some(slot) = out.get_mut(s) {
                    if let Some(composite) = compose_pair(*slot, c) {
                        *slot = composite;
                        continue;
                    }
                }
            }
        }
        if class == 0 {
            starter = Some(out.len());
            last_class = None;
        } else {
            last_class = Some(class);
        }
        out.push(c);
    }
    out
}

/// The index of the first code point NFC changes, or `None` if the text
/// is in NFC.
pub fn first_change(text: &[char]) -> Option<usize> {
    let cps: Vec<u32> = text.iter().map(|&c| c as u32).collect();
    if cps.iter().all(|&c| c < 0x300) {
        return None;
    }
    let normal = nfc(&cps);
    if normal == cps {
        return None;
    }
    Some(cps.iter().zip(&normal).position(|(a, b)| a != b).unwrap_or(normal.len().min(cps.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_of_nfc_tests() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../unicode/nfc_tests.txt");
        let text = std::fs::read_to_string(path).expect("unicode/nfc_tests.txt");
        let mut count = 0;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let mut words = line.split_whitespace();
            let kind = words.next().expect("a kind");
            let cps: Vec<char> = words
                .map(|w| char::from_u32(u32::from_str_radix(w, 16).expect("hex")).expect("a code point"))
                .collect();
            let is_nfc = first_change(&cps).is_none();
            assert_eq!(is_nfc, kind == "NFC", "line: {line}");
            count += 1;
        }
        assert!(count > 300);
    }

    #[test]
    fn composes_hangul_and_marks() {
        // e + combining acute composes to é.
        assert_eq!(nfc(&[0x65, 0x301]), vec![0xE9]);
        // A Hangul leading consonant and vowel compose to one syllable.
        assert_eq!(nfc(&[0x1100, 0x1161]), vec![0xAC00]);
        // Marks are put in class order (220 before 230), then the 230 one
        // still composes with the starter: á, then the 220 mark.
        assert_eq!(nfc(&[0x61, 0x301, 0x316]), vec![0xE1, 0x316]);
        assert_eq!(first_change(&['e', '\u{301}']), Some(0));
        assert_eq!(first_change(&['a', 'b']), None);
    }
}
