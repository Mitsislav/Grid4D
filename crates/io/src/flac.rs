//! FLAC, for the sound of an MP4 movie (see
//! `docs/reference/animation-sound.md`): 16-bit stereo at 48 000 a second,
//! without loss. Written from the format's specification (RFC 9639).
//!
//! Each frame holds [`BLOCK`] samples and stands alone. A channel is stored
//! as what a simple prediction from the last few samples gets wrong, in a
//! code that takes few bits for small numbers; the two channels as left and
//! right, or as one of them (or their mean) and their difference, whichever
//! is shortest.

/// Samples a second.
pub(crate) const RATE: u32 = 48_000;
/// Samples in a frame (the last may have fewer).
pub(crate) const BLOCK: usize = 4_096;

/// Numbers of any width in bits, the highest bit first.
#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    /// Bits not yet in `bytes`, and how many (under 8).
    pending: u64,
    count: u32,
}

impl Bits {
    /// The lowest `width` bits of `value` (at most 32).
    fn put(&mut self, value: u32, width: u32) {
        let mask = (1u64 << width) - 1;
        self.pending = (self.pending << width) | (u64::from(value) & mask);
        self.count += width;
        while self.count >= 8 {
            self.count -= 8;
            self.bytes.push(((self.pending >> self.count) & 0xFF) as u8);
        }
        self.pending &= (1 << self.count) - 1;
    }

    /// `value` in `width` bits, negative ones in two's complement.
    fn put_signed(&mut self, value: i32, width: u32) {
        self.put(value.cast_unsigned(), width);
    }

    /// Zeros up to a whole byte.
    fn align(&mut self) {
        if self.count > 0 {
            self.put(0, 8 - self.count);
        }
    }
}

/// The remainder of `bytes` divided by `polynomial` (`width` bits).
fn crc(bytes: &[u8], polynomial: u32, width: u32) -> u32 {
    let top = 1 << (width - 1);
    bytes.iter().fold(0, |crc, &byte| {
        (0..8).fold(crc ^ (u32::from(byte) << (width - 8)), |crc, _| {
            let shifted = crc << 1;
            (if crc & top == 0 { shifted } else { shifted ^ polynomial }) & ((1 << width) - 1)
        })
    })
}

/// The stream's description (`STREAMINFO`, with its header), for a stream of
/// `total` samples whose frames have `sizes` bytes.
pub(crate) fn stream_info(total: u64, sizes: impl Iterator<Item = u32> + Clone) -> Vec<u8> {
    let mut bits = Bits::default();
    // The last block of the description, of type 0, 34 bytes long.
    bits.put(0x8000_0022, 32);
    let block = BLOCK as u32;
    bits.put(block, 16);
    bits.put(block, 16);
    bits.put(sizes.clone().min().unwrap_or(0), 24);
    bits.put(sizes.max().unwrap_or(0), 24);
    bits.put(RATE, 20);
    // Two channels and 16 bits, each less one.
    bits.put(1, 3);
    bits.put(15, 5);
    bits.put((total >> 32) as u32 & 0xF, 4);
    bits.put(total as u32, 32);
    // No checksum of the whole sound.
    bits.bytes.extend([0; 16]);
    bits.bytes
}

/// Frame `number` of a stream: `samples` (1 – [`BLOCK`], and [`BLOCK`] in all
/// but the last).
pub(crate) fn frame(number: u32, samples: &[[i16; 2]]) -> Vec<u8> {
    let channel = |of: fn(i32, i32) -> i32, width| {
        let values = samples
            .iter()
            .map(|&[l, r]| of(i32::from(l), i32::from(r)))
            .collect::<Vec<i32>>();
        Channel::new(values, width)
    };
    let (left, right) = (channel(|l, _| l, 16), channel(|_, r| r, 16));
    let (mid, side) = (channel(|l, r| (l + r) >> 1, 16), channel(|l, r| l - r, 17));
    // Codes for left and right, left and side, side and right, mid and side.
    let ways = [
        (1, &left, &right),
        (8, &left, &side),
        (9, &side, &right),
        (10, &mid, &side),
    ];
    let (assignment, first, second) = ways
        .into_iter()
        .min_by_key(|(_, a, b)| a.bits + b.bits)
        .unwrap_or(ways[0]);

    let mut out = Bits::default();
    // The mark of a frame in a stream of equal blocks.
    out.put(0xFFF8, 16);
    let whole = samples.len() == BLOCK;
    out.put(if whole { 0b1100 } else { 0b0111 }, 4);
    // 48 000 a second.
    out.put(0b1010, 4);
    out.put(assignment, 4);
    // 16 bits, and a reserved bit.
    out.put(0b1000, 4);
    put_number(&mut out, number);
    if !whole {
        out.put(samples.len() as u32 - 1, 16);
    }
    let check = crc(&out.bytes, 0x07, 8);
    out.put(check, 8);
    first.write(&mut out);
    second.write(&mut out);
    out.align();
    let check = crc(&out.bytes, 0x8005, 16);
    out.put(check, 16);
    out.bytes
}

/// A frame's number, as UTF-8 writes a character's (up to 31 bits).
fn put_number(out: &mut Bits, number: u32) {
    if number < 0x80 {
        out.put(number, 8);
        return;
    }
    // Bytes after the first, six bits each; the first has room for 6 − n.
    let more = (1..=5).find(|&n| number >> (5 * n + 6) == 0).unwrap_or(5);
    let lead = (0xFF00u32 >> (more + 1)) & 0xFF;
    out.put(lead | (number >> (6 * more)), 8);
    for i in (0..more).rev() {
        out.put(0x80 | ((number >> (6 * i)) & 0x3F), 8);
    }
}

/// How a channel is stored.
enum Coding {
    /// One value throughout.
    Constant,
    /// The values as they are.
    Verbatim,
    /// What a prediction of this order gets wrong, in `parameters.len()`
    /// parts with a code of their own.
    Fixed {
        order: usize,
        residual: Vec<u32>,
        parameters: Vec<u32>,
    },
}

struct Channel {
    values: Vec<i32>,
    /// Bits in a value.
    width: u32,
    coding: Coding,
    /// Bits it takes.
    bits: usize,
}

/// The highest order of prediction, and of dividing into parts.
const ORDERS: usize = 4;
const PARTS: u32 = 6;
/// The largest parameter four bits can hold (15 means something else).
const LARGEST: u32 = 14;

impl Channel {
    fn new(values: Vec<i32>, width: u32) -> Self {
        let as_is = 8 + values.len() * width as usize;
        let (coding, bits) = if values.iter().all(|v| Some(v) == values.first()) {
            (Coding::Constant, 8 + width as usize)
        } else {
            match predicted(&values, width) {
                Some((coding, bits)) if bits < as_is => (coding, bits),
                _ => (Coding::Verbatim, as_is),
            }
        };
        Self {
            values,
            width,
            coding,
            bits,
        }
    }

    fn write(&self, out: &mut Bits) {
        // A zero, the kind (6 bits), and no wasted bits.
        match &self.coding {
            Coding::Constant => {
                out.put(0, 8);
                out.put_signed(self.values.first().copied().unwrap_or(0), self.width);
            }
            Coding::Verbatim => {
                out.put(0b0000_0010, 8);
                for &value in &self.values {
                    out.put_signed(value, self.width);
                }
            }
            Coding::Fixed {
                order,
                residual,
                parameters,
            } => {
                out.put((0b00_1000 | *order as u32) << 1, 8);
                for &value in &self.values[..*order] {
                    out.put_signed(value, self.width);
                }
                // Parameters of four bits; how many parts, as a power of two.
                out.put(0, 2);
                out.put(parameters.len().trailing_zeros(), 4);
                for (part, &parameter) in parts(residual, *order, parameters.len()).zip(parameters) {
                    out.put(parameter, 4);
                    for &value in part {
                        // As many zeros as the high part says, then a one.
                        let mut zeros = value >> parameter;
                        while zeros >= 24 {
                            out.put(0, 24);
                            zeros -= 24;
                        }
                        out.put(1, zeros + 1);
                        out.put(value, parameter);
                    }
                }
            }
        }
    }
}

/// The parts of a channel's residual: equal lengths of the block, the first
/// without the `order` values stored as they are.
fn parts(residual: &[u32], order: usize, count: usize) -> impl Iterator<Item = &[u32]> {
    let length = (residual.len() + order) / count.max(1);
    let (first, rest) = residual.split_at(length.saturating_sub(order).min(residual.len()));
    std::iter::once(first).chain(rest.chunks(length.max(1)))
}

/// The best prediction of `values` and the bits it takes; `None` for too few.
fn predicted(values: &[i32], width: u32) -> Option<(Coding, usize)> {
    // Differences of differences: each order predicts from one sample more.
    let mut differences = values.to_vec();
    let mut best: Option<(u64, usize, Vec<i32>)> = None;
    for order in 0..=ORDERS.min(values.len().saturating_sub(1)) {
        if order > 0 {
            for i in (order..differences.len()).rev() {
                differences[i] -= differences[i - 1];
            }
        }
        // The sizes from the same place on, to compare like with like.
        let size: u64 = differences
            .iter()
            .skip(ORDERS)
            .map(|v| u64::from(v.unsigned_abs()))
            .sum();
        if best.as_ref().is_none_or(|(least, ..)| size < *least) {
            best = Some((size, order, differences[order..].to_vec()));
        }
    }
    let (_, order, residual) = best?;
    // Small numbers either side of zero as small numbers.
    let residual: Vec<u32> = residual
        .into_iter()
        .map(|v| ((v << 1) ^ (v >> 31)).cast_unsigned())
        .collect();

    let mut choice: Option<(usize, Vec<u32>)> = None;
    for power in 0..=PARTS {
        let count = 1usize << power;
        // Every part has the same length, longer than the prediction needs.
        if !values.len().is_multiple_of(count) || values.len() / count <= order {
            break;
        }
        let mut bits = 0;
        let mut parameters = Vec::with_capacity(count);
        for part in parts(&residual, order, count) {
            let (parameter, size) = parameter(part);
            parameters.push(parameter);
            bits += 4 + size;
        }
        if choice.as_ref().is_none_or(|(least, _)| bits < *least) {
            choice = Some((bits, parameters));
        }
    }
    let (bits, parameters) = choice?;
    Some((
        Coding::Fixed {
            order,
            residual,
            parameters,
        },
        8 + order * width as usize + 6 + bits,
    ))
}

/// The code that takes the fewest bits for `part`, and how many.
fn parameter(part: &[u32]) -> (u32, usize) {
    let sum: u64 = part.iter().map(|&v| u64::from(v)).sum();
    let mean = sum / (part.len() as u64).max(1);
    let near = mean.checked_ilog2().unwrap_or(0).min(LARGEST);
    (near.saturating_sub(1)..=(near + 1).min(LARGEST))
        .map(|k| {
            let high: usize = part.iter().map(|&v| (v >> k) as usize).sum();
            (k, high + part.len() * (1 + k as usize))
        })
        .min_by_key(|&(_, bits)| bits)
        .unwrap_or((0, 0))
}

/// `samples` as a FLAC file.
#[cfg(test)]
pub(crate) fn file(samples: &[[i16; 2]]) -> Vec<u8> {
    let frames: Vec<Vec<u8>> = (0..).zip(samples.chunks(BLOCK)).map(|(i, s)| frame(i, s)).collect();
    let mut file = b"fLaC".to_vec();
    file.extend(stream_info(
        samples.len() as u64,
        frames.iter().map(|f| u32::try_from(f.len()).unwrap()),
    ));
    file.extend(frames.concat());
    file
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{decode_sound, tests::tone};

    fn noise(count: usize, loud: i32) -> Vec<[i16; 2]> {
        let mut state = 1u32;
        let mut next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let value = i32::try_from(state >> 16).unwrap() - 32_768;
            i16::try_from((value * loud) >> 15).unwrap()
        };
        (0..count).map(|_| [next(), next()]).collect()
    }

    #[test]
    fn what_is_written_reads_the_same() {
        let extremes: Vec<[i16; 2]> = (0..5_000)
            .map(|i| {
                if i % 2 == 0 {
                    [i16::MIN, i16::MAX]
                } else {
                    [i16::MAX, i16::MIN]
                }
            })
            .collect();
        let mut step = vec![[0, 0]; 6_000];
        step[5_000..].fill([i16::MAX, i16::MIN]);
        let sounds = [
            ("a tone", tone(RATE, 440.0, 1.0)),
            ("silence", vec![[0, 0]; 10_000]),
            ("steady", vec![[-7, 1_234]; 9_000]),
            ("loud noise", noise(20_000, 32_767)),
            ("quiet noise", noise(20_000, 40)),
            ("extremes", extremes),
            ("a step", step),
            ("one block", noise(BLOCK, 1_000)),
        ];
        for (name, samples) in sounds {
            let file = file(&samples);
            let sound = decode_sound(&file.as_slice().into(), "flac").unwrap();
            assert!(sound.samples() == samples, "{name}");
            assert!(file.len() < samples.len() * 4 + 200, "{name} never grows");
        }
        // Lengths a last block can have near the ends (readers may refuse a
        // stream of one block shorter than 16).
        for count in (16..40).chain(BLOCK - 2..BLOCK + 20) {
            let samples = noise(count, 9_000);
            let sound = decode_sound(&file(&samples).as_slice().into(), "flac").unwrap();
            assert!(sound.samples() == samples, "{count} samples");
        }
    }

    #[test]
    fn a_tone_takes_less_than_half() {
        let samples = tone(RATE, 440.0, 1.0);
        assert!(file(&samples).len() < samples.len() * 2);
    }

    #[test]
    fn frame_numbers_are_written_as_utf8_writes_them() {
        for number in [0, 0x7F, 0x80, 0x7FF, 0x800, 0xFFFF, 0x1_0000, 0x10_FFFF] {
            let mut bits = Bits::default();
            put_number(&mut bits, number);
            let mut expected = [0; 4];
            let character = char::from_u32(number).unwrap();
            assert_eq!(bits.bytes, character.encode_utf8(&mut expected).as_bytes());
        }
        let mut bits = Bits::default();
        put_number(&mut bits, 0x7FFF_FFFF);
        assert_eq!(bits.bytes, [0xFD, 0xBF, 0xBF, 0xBF, 0xBF, 0xBF]);
    }

    #[test]
    fn checksums_match_known_ones() {
        // The usual check of "123456789".
        assert_eq!(crc(b"123456789", 0x07, 8), 0xF4);
        assert_eq!(crc(b"123456789", 0x8005, 16), 0xFEE8);
    }
}
