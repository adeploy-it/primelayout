//! QR codes (ISO/IEC 18004), model 2, error correction level M.
//!
//! One segment in the tightest mode that holds the whole text, the smallest
//! version it fits, and the mask the standard's penalty rules pick. Level M
//! recovers from 15% of damage, which is what printed paper usually gets.

/// Error correction codewords per block and number of blocks at level M, by
/// version.
const ECC: [(usize, usize); 40] = [
    (10, 1),
    (16, 1),
    (26, 1),
    (18, 2),
    (24, 2),
    (16, 4),
    (18, 4),
    (22, 4),
    (22, 5),
    (26, 5),
    (30, 5),
    (22, 8),
    (22, 9),
    (24, 9),
    (24, 10),
    (28, 10),
    (28, 11),
    (26, 13),
    (26, 14),
    (26, 16),
    (26, 17),
    (28, 17),
    (28, 18),
    (28, 20),
    (28, 21),
    (28, 23),
    (28, 25),
    (28, 26),
    (28, 28),
    (28, 29),
    (28, 31),
    (28, 33),
    (28, 35),
    (28, 37),
    (28, 38),
    (28, 40),
    (28, 43),
    (28, 45),
    (28, 47),
    (28, 49),
];

const ALPHANUMERIC: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

pub struct Code {
    /// Modules on a side, without the quiet zone.
    pub size: usize,
    dark: Vec<bool>,
    /// Modules that are not data: finders, timing, format and the like.
    fixed: Vec<bool>,
}

/// `None` when the text is longer than the largest code holds.
pub fn encode(text: &[u8]) -> Option<Code> {
    let (version, data) = codewords(text)?;
    let mut code = Code::blank(version);
    code.fill(&interleaved(version, &data));

    let best = (0..8).min_by_key(|&mask| {
        code.mask(mask);
        code.format(mask);
        let penalty = code.penalty();
        code.mask(mask);
        penalty
    })?;
    code.mask(best);
    code.format(best);
    Some(code)
}

// --------------------------------------------------------------------- data

#[derive(Default)]
struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: usize, len: usize) {
        self.0.extend((0..len).rev().map(|i| value >> i & 1 == 1));
    }
}

/// Modules left for data and error correction.
fn raw_modules(version: usize) -> usize {
    let size = version * 4 + 17;
    let align = alignments(version).len();
    // Finders with their separators, both format strips, timing, dark module.
    let mut fixed = 3 * 64 + 31 + 2 * (size - 16);
    if align > 0 {
        // Three corners have a finder instead; those on the timing lines
        // share five modules with them.
        fixed += (align * align - 3) * 25 - 2 * (align - 2) * 5;
    }
    if version >= 7 {
        fixed += 36;
    }
    size * size - fixed
}

fn data_codewords(version: usize) -> usize {
    let (ecc, blocks) = ECC[version - 1];
    raw_modules(version) / 8 - ecc * blocks
}

/// The smallest version, and its data codewords.
fn codewords(text: &[u8]) -> Option<(usize, Vec<u8>)> {
    let numeric = !text.is_empty() && text.iter().all(u8::is_ascii_digit);
    let alphanumeric = text.iter().all(|b| ALPHANUMERIC.contains(b));
    // Mode, and the bits of its length by range of versions.
    let (mode, count_bits) = match (numeric, alphanumeric) {
        (true, _) => (1, [10, 12, 14]),
        (_, true) => (2, [9, 11, 13]),
        _ => (4, [8, 16, 16]),
    };
    let mut body = Bits::default();
    match mode {
        1 => {
            for c in text.chunks(3) {
                let n = c.iter().fold(0, |n, b| n * 10 + usize::from(b - b'0'));
                body.push(n, c.len() * 3 + 1);
            }
        }
        2 => {
            let at = |b: &u8| ALPHANUMERIC.iter().position(|a| a == b).unwrap_or(0);
            for c in text.chunks(2) {
                let n = c.iter().fold(0, |n, b| n * 45 + at(b));
                body.push(n, c.len() * 5 + 1);
            }
        }
        _ => text.iter().for_each(|b| body.push(usize::from(*b), 8)),
    }

    let count = |v: usize| count_bits[usize::from(v > 9) + usize::from(v > 26)];
    let version = (1..=40).find(|&v| {
        text.len() < 1 << count(v) && 4 + count(v) + body.0.len() <= data_codewords(v) * 8
    })?;
    let room = data_codewords(version) * 8;
    let mut bits = Bits::default();
    bits.push(mode, 4);
    bits.push(text.len(), count(version));
    bits.0.extend(body.0);
    bits.push(0, (room - bits.0.len()).min(4));
    bits.push(0, (8 - bits.0.len() % 8) % 8);
    let mut data: Vec<u8> = bits
        .0
        .chunks(8)
        .map(|c| c.iter().fold(0, |n, b| n << 1 | u8::from(*b)))
        .collect();
    let padding = [0xEC, 0x11].into_iter().cycle();
    data.extend(padding.take(room / 8 - data.len()));
    Some((version, data))
}

/// Split into blocks, give each its error correction, and weave them.
fn interleaved(version: usize, data: &[u8]) -> Vec<u8> {
    let (ecc_len, count) = ECC[version - 1];
    let short = data.len() / count;
    let long = data.len() % count;
    let divisor = generator(ecc_len);
    let mut blocks = Vec::with_capacity(count);
    let mut rest = data;
    for i in 0..count {
        // The longer blocks come last.
        let (block, tail) = rest.split_at(short + usize::from(i >= count - long));
        blocks.push((block, remainder(block, &divisor)));
        rest = tail;
    }
    let mut out = Vec::new();
    for i in 0..=short {
        out.extend(blocks.iter().filter_map(|(d, _)| d.get(i)));
    }
    for i in 0..ecc_len {
        out.extend(blocks.iter().map(|(_, e)| e[i]));
    }
    out
}

/// Product in GF(256) modulo x⁸ + x⁴ + x³ + x² + 1.
fn times(a: u8, b: u8) -> u8 {
    let mut z = 0u8;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x1D);
        z ^= (b >> i & 1) * a;
    }
    z
}

/// The Reed-Solomon generator polynomial, without its leading 1.
fn generator(degree: usize) -> Vec<u8> {
    let mut g = vec![0; degree];
    g[degree - 1] = 1;
    let mut root = 1;
    for _ in 0..degree {
        for j in 0..degree {
            g[j] = times(g[j], root) ^ g.get(j + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    g
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut r = vec![0; divisor.len()];
    for b in data {
        let factor = b ^ r[0];
        r.rotate_left(1);
        if let Some(last) = r.last_mut() {
            *last = 0;
        }
        for (x, d) in r.iter_mut().zip(divisor) {
            *x ^= times(*d, factor);
        }
    }
    r
}

// ------------------------------------------------------------------ drawing

/// Centres of the alignment patterns, along either side.
fn alignments(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let n = version / 7 + 2;
    let step = (version * 8 + n * 3 + 5) / (n * 4 - 4) * 2;
    let last = version * 4 + 10;
    let mut at: Vec<usize> = (0..n - 1).map(|i| last - i * step).collect();
    at.push(6);
    at.reverse();
    at
}

impl Code {
    fn blank(version: usize) -> Code {
        let size = version * 4 + 17;
        let mut c = Code {
            size,
            dark: vec![false; size * size],
            fixed: vec![false; size * size],
        };
        for i in 0..size {
            c.fix(6, i, i % 2 == 0);
            c.fix(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            for y in 0..9 {
                for x in 0..9 {
                    // Around the centre, one more ring than the finder: its
                    // separator, where it is inside the code.
                    let (Some(px), Some(py)) = ((cx + x).checked_sub(4), (cy + y).checked_sub(4))
                    else {
                        continue;
                    };
                    let ring = x.abs_diff(4).max(y.abs_diff(4));
                    if px < size && py < size {
                        c.fix(px, py, ring != 2 && ring != 4);
                    }
                }
            }
        }
        let at = alignments(version);
        let last = at.len().saturating_sub(1);
        for (i, &cx) in at.iter().enumerate() {
            for (j, &cy) in at.iter().enumerate() {
                if [(0, 0), (0, last), (last, 0)].contains(&(i, j)) {
                    continue;
                }
                for y in 0..5usize {
                    for x in 0..5usize {
                        let ring = x.abs_diff(2).max(y.abs_diff(2));
                        c.fix(cx + x - 2, cy + y - 2, ring != 1);
                    }
                }
            }
        }
        c.format(0); // claims the place; the real one comes with the mask
        if version >= 7 {
            let mut rest = version;
            for _ in 0..12 {
                rest = (rest << 1) ^ ((rest >> 11) * 0x1F25);
            }
            let bits = version << 12 | rest;
            for i in 0..18 {
                let (a, b) = (size - 11 + i % 3, i / 3);
                c.fix(a, b, bits >> i & 1 == 1);
                c.fix(b, a, bits >> i & 1 == 1);
            }
        }
        c
    }

    fn fix(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.fixed[y * self.size + x] = true;
    }

    fn is_dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    /// The level and the mask, twice, with their own error correction.
    fn format(&mut self, mask: usize) {
        // Level M is written 00.
        let mut rest = mask;
        for _ in 0..10 {
            rest = (rest << 1) ^ ((rest >> 9) * 0x537);
        }
        let bits = (mask << 10 | rest) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        let n = self.size;
        for i in 0..6 {
            self.fix(8, i, bit(i));
        }
        self.fix(8, 7, bit(6));
        self.fix(8, 8, bit(7));
        self.fix(7, 8, bit(8));
        for i in 9..15 {
            self.fix(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.fix(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.fix(8, n + i - 15, bit(i));
        }
        self.fix(8, n - 8, true);
    }

    /// Codewords in pairs of columns from the right, up and down in turn.
    fn fill(&mut self, codewords: &[u8]) {
        let mut bits = codewords
            .iter()
            .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let mut right = self.size - 1;
        let mut upward = true;
        loop {
            for k in 0..self.size {
                let y = if upward { self.size - 1 - k } else { k };
                for x in [right, right - 1] {
                    let at = y * self.size + x;
                    if !self.fixed[at] {
                        self.dark[at] = bits.next().unwrap_or(false);
                    }
                }
            }
            upward = !upward;
            match right {
                1 => break,
                8 => right = 5, // skips the timing column
                _ => right -= 2,
            }
        }
    }

    /// Flip the data under a mask; twice is back to where it was.
    fn mask(&mut self, mask: usize) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flip = match mask {
                    0 => (x + y) % 2,
                    1 => y % 2,
                    2 => x % 3,
                    3 => (x + y) % 3,
                    4 => (x / 3 + y / 2) % 2,
                    5 => x * y % 2 + x * y % 3,
                    6 => (x * y % 2 + x * y % 3) % 2,
                    _ => ((x + y) % 2 + x * y % 3) % 2,
                };
                let at = y * self.size + x;
                self.dark[at] ^= flip == 0 && !self.fixed[at];
            }
        }
    }

    /// How hard the code is to read, by the standard's four rules.
    fn penalty(&self) -> usize {
        let n = self.size;
        let mut total = 0;
        for across in [true, false] {
            for i in 0..n {
                let at = |j: usize| match across {
                    true => self.is_dark(j, i),
                    false => self.is_dark(i, j),
                };
                let mut run = 0;
                for j in 0..n {
                    run = if j > 0 && at(j) == at(j - 1) {
                        run + 1
                    } else {
                        1
                    };
                    total += match run {
                        5 => 3,
                        6.. => 1,
                        _ => 0,
                    };
                }
                // Looks like a finder, with its blank side on either hand.
                const FINDER: [bool; 7] = [true, false, true, true, true, false, true];
                for j in 0..n.saturating_sub(10) {
                    let is = |from: usize| (0..7).all(|k| at(from + k) == FINDER[k]);
                    let blank = |from: usize| (0..4).all(|k| !at(from + k));
                    total += 40 * usize::from(is(j) && blank(j + 7));
                    total += 40 * usize::from(blank(j) && is(j + 4));
                }
            }
        }
        for y in 1..n {
            for x in 1..n {
                let c = self.is_dark(x, y);
                let same = c == self.is_dark(x - 1, y)
                    && c == self.is_dark(x, y - 1)
                    && c == self.is_dark(x - 1, y - 1);
                total += 3 * usize::from(same);
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        let off = (dark * 20).abs_diff(n * n * 10) / (n * n);
        total + off * 10
    }

    /// Dark modules as horizontal runs: `[x, y, length]`.
    pub fn runs(&self) -> impl Iterator<Item = [usize; 3]> + '_ {
        (0..self.size).flat_map(move |y| {
            let mut x = 0;
            std::iter::from_fn(move || {
                while x < self.size && !self.is_dark(x, y) {
                    x += 1;
                }
                let from = x;
                while x < self.size && self.is_dark(x, y) {
                    x += 1;
                }
                (x > from).then_some([from, y, x - from])
            })
        })
    }
}
