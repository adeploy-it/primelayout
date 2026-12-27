//! Barcodes: from a value to the dark modules that spell it (SPEC §6.8).
//!
//! What comes out is a grid of modules, the unit a symbol is built from, with
//! the blank margin its standard asks for. How big a module gets on paper is
//! the business of whoever places it.

use crate::model::Symbology;
use crate::qr;

/// A symbol in modules: dark rectangles as `[x, y, w, h]`. One of bars alone
/// is one module tall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// The quiet zone included.
    pub w: usize,
    pub h: usize,
    pub dark: Vec<[usize; 4]>,
    /// The value as a person reads it, with the check digit when it has one.
    pub text: String,
}

/// Encode a value, or say why this kind of barcode cannot hold it.
pub fn encode(kind: Symbology, value: &str) -> Result<Symbol, String> {
    match kind {
        Symbology::Code128 => {
            let bars = code128(value)?;
            Ok(linear(&bars, 10, 10, value.to_string()))
        }
        Symbology::Code39 => {
            let text = value.to_uppercase();
            Ok(linear(&code39(&text)?, 10, 10, text))
        }
        Symbology::Ean13 => {
            let digits = checked(value, 13)?;
            Ok(linear(&ean13(&digits), 11, 7, joined(&digits)))
        }
        Symbology::Ean8 => {
            let digits = checked(value, 8)?;
            Ok(linear(&ean8(&digits), 7, 7, joined(&digits)))
        }
        Symbology::Qr => {
            let code = qr::encode(value.as_bytes())
                .ok_or("this text is too long for a QR code (2331 bytes at most)")?;
            let quiet = 4;
            let dark = code.runs().map(|[x, y, w]| [x + quiet, y + quiet, w, 1]);
            Ok(Symbol {
                w: code.size + 2 * quiet,
                h: code.size + 2 * quiet,
                dark: dark.collect(),
                text: value.to_string(),
            })
        }
    }
}

/// Bars as widths, dark and light in turn and starting dark.
fn linear(widths: &[u8], before: usize, after: usize, text: String) -> Symbol {
    let mut x = before;
    let mut dark = Vec::with_capacity(widths.len() / 2 + 1);
    for (i, &w) in widths.iter().enumerate() {
        let w = usize::from(w);
        if i % 2 == 0 {
            dark.push([x, 0, w, 1]);
        }
        x += w;
    }
    Symbol {
        w: x + after,
        h: 1,
        dark,
        text,
    }
}

// ------------------------------------------------------------------ Code 128

/// Bars and spaces of each symbol character, by its value.
const CODE128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212",
    "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221",
    "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221",
    "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321",
    "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131",
    "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131",
    "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111",
    "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114",
    "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242",
    "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141",
    "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
const TO_C: usize = 99;
const TO_B: usize = 100;
const START_B: usize = 104;
const START_C: usize = 105;
const STOP: usize = 106;

/// A barcode longer than this does not fit a page, let alone a scanner.
const MAX_LINEAR: usize = 80;

fn code128(value: &str) -> Result<Vec<u8>, String> {
    let s = value.as_bytes();
    if let Some(c) = value.chars().find(|c| !(' '..='~').contains(c)) {
        return Err(format!("Code 128 cannot hold `{c}`"));
    }
    short_enough(s.len())?;

    // Set C packs two digits in a character. Switching costs one, so it pays
    // from four digits at either end and from six in the middle.
    let mut codes = Vec::new();
    let mut in_c = false;
    let mut i = 0;
    while i < s.len() {
        let digits = s[i..].iter().take_while(|b| b.is_ascii_digit()).count();
        let at_edge = i == 0 || i + digits == s.len();
        let whole = i == 0 && digits == s.len() && digits == 2;
        if digits >= if at_edge { 4 } else { 6 } || whole {
            // An odd one stays outside: in front, unless this is the start.
            if digits % 2 == 1 && i > 0 {
                codes.push(usize::from(s[i] - b' '));
                i += 1;
            }
            codes.push(if codes.is_empty() { START_C } else { TO_C });
            in_c = true;
            for _ in 0..digits / 2 {
                codes.push(usize::from(s[i] - b'0') * 10 + usize::from(s[i + 1] - b'0'));
                i += 2;
            }
            continue;
        }
        if in_c || codes.is_empty() {
            codes.push(if codes.is_empty() { START_B } else { TO_B });
            in_c = false;
        }
        // The whole run, or a shorter tail of it would look like an end.
        for _ in 0..digits.max(1) {
            codes.push(usize::from(s[i] - b' '));
            i += 1;
        }
    }
    let sum: usize = codes.iter().enumerate().map(|(i, c)| c * i.max(1)).sum();
    codes.push(sum % 103);
    codes.push(STOP);
    let widths = codes.iter().flat_map(|&c| CODE128[c].bytes());
    Ok(widths.map(|b| b - b'0').collect())
}

fn short_enough(len: usize) -> Result<(), String> {
    match len {
        0 => Err("there is nothing to encode".to_string()),
        n if n > MAX_LINEAR => Err(format!(
            "{n} characters are too many for bars ({MAX_LINEAR} at most): use a QR code"
        )),
        _ => Ok(()),
    }
}

// ------------------------------------------------------------------- Code 39

const CODE39_CHARS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
/// Nine elements each, bar first, from the highest bit; a set bit is wide.
const CODE39: [u16; 44] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
    0x019, 0x118, 0x058, 0x00D, 0x10C, 0x04C, 0x01C, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
    0x007, 0x106, 0x046, 0x016, 0x181, 0x0C1, 0x1C0, 0x091, 0x190, 0x0D0, 0x085, 0x184, 0x0C4,
    0x0A8, 0x0A2, 0x08A, 0x02A, 0x094,
];

fn code39(text: &str) -> Result<Vec<u8>, String> {
    short_enough(text.chars().count())?;
    let start = CODE39.len() - 1;
    let mut codes = vec![start];
    for c in text.chars() {
        // The asterisk marks both ends, so it cannot be inside.
        let at = CODE39_CHARS.find(c).filter(|at| *at != start);
        codes.push(at.ok_or_else(|| format!("Code 39 cannot hold `{c}`"))?);
    }
    codes.push(start);
    let mut widths = Vec::with_capacity(codes.len() * 10);
    for bits in codes.into_iter().map(|c| CODE39[c]) {
        let wide = (0..9).rev().map(|b| bits >> b & 1 == 1);
        widths.extend(wide.map(|w| if w { 3 } else { 1 }));
        widths.push(1); // the gap between characters
    }
    widths.pop();
    Ok(widths)
}

// ----------------------------------------------------------------------- EAN

/// The widths of each digit in set A; set B reads them backwards, and C is A
/// with bars and spaces swapped.
const EAN: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];
/// Which of the six digits on the left are in set B, which spells the first.
const EAN_FIRST: [u8; 10] = [
    0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110,
    0b011010,
];

/// The digits of an EAN, with the check digit worked out when it is missing.
fn checked(value: &str, len: usize) -> Result<Vec<u8>, String> {
    let digits: Vec<u8> = value.bytes().filter(|b| *b != b' ' && *b != b'-').collect();
    if digits.is_empty() {
        return Err("there is nothing to encode".to_string());
    }
    let fits = digits.len() == len || digits.len() + 1 == len;
    if !fits || !digits.iter().all(u8::is_ascii_digit) {
        return Err(format!(
            "an EAN-{len} is {len} digits, or {} without the check digit; this is `{}`",
            len - 1,
            value.chars().take(40).collect::<String>()
        ));
    }
    let mut digits: Vec<u8> = digits.iter().map(|b| b - b'0').collect();
    // Weights 3 and 1 in turn, starting from the digit before the check.
    let body = digits[..len - 1].iter().rev().enumerate();
    let sum: u32 = body
        .map(|(i, d)| u32::from(*d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    let check = ((10 - sum % 10) % 10) as u8;
    match digits.get(len - 1) {
        None => digits.push(check),
        Some(d) if *d != check => {
            return Err(format!(
                "the check digit of `{}` should be {check}",
                joined(&digits)
            ))
        }
        Some(_) => {}
    }
    Ok(digits)
}

fn joined(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

fn ean13(digits: &[u8]) -> Vec<u8> {
    let sets = EAN_FIRST[usize::from(digits[0])];
    halves(&digits[1..7], sets, &digits[7..])
}

fn ean8(digits: &[u8]) -> Vec<u8> {
    halves(&digits[..4], 0, &digits[4..])
}

fn halves(left: &[u8], in_b: u8, right: &[u8]) -> Vec<u8> {
    let mut widths = vec![1, 1, 1];
    for (i, d) in left.iter().enumerate() {
        let mut w = EAN[usize::from(*d)];
        if in_b >> (left.len() - 1 - i) & 1 == 1 {
            w.reverse();
        }
        widths.extend(w);
    }
    widths.extend([1; 5]);
    for d in right {
        widths.extend(EAN[usize::from(*d)]);
    }
    widths.extend([1, 1, 1]);
    widths
}
