use crate::gen::{BoxGen, Gen};
use crate::generator::integral::int_range;
use crate::shrinker::string::shrink_string;

const SURROGATE_START: u32 = 0xD800;
const SURROGATE_LEN: u32 = 0x800;

/// Uniform `char` in `[min, max]`, skipping the surrogate gap; shrinks
/// towards `min`.
pub fn char_range(min: char, max: char) -> BoxGen<char> {
    assert!(min <= max, "char_range: min > max");
    // index space with the surrogate gap removed
    let to_index = |c: char| {
        let c = c as u32;
        if c >= SURROGATE_START {
            c - SURROGATE_LEN
        } else {
            c
        }
    };
    let (lo, hi) = (to_index(min), to_index(max));
    int_range(0u32, hi - lo).map(move |offset| {
        let i = lo + *offset;
        let code = if i >= SURROGATE_START {
            i + SURROGATE_LEN
        } else {
            i
        };
        char::from_u32(code).expect("surrogates are skipped")
    })
}

/// ASCII characters `0x01..=0x7f` (cppproptest's default).
pub fn ascii_char() -> BoxGen<char> {
    char_range('\u{1}', '\u{7f}')
}

/// Any Unicode scalar value except NUL.
pub fn unicode_char() -> BoxGen<char> {
    char_range('\u{1}', char::MAX)
}

/// Strings with `min_len..=max_len` characters drawn from `chars`.
pub fn string_of(
    chars: impl Gen<Value = char> + 'static,
    min_len: usize,
    max_len: usize,
) -> BoxGen<String> {
    assert!(min_len <= max_len, "string_of: min_len > max_len");
    BoxGen::from_fn(move |rng| {
        let len = rng.size(min_len, max_len + 1);
        let v: Vec<char> = (0..len).map(|_| *chars.generate(rng).value()).collect();
        shrink_string(v, min_len)
    })
}

/// ASCII strings.
pub fn ascii_string(min_len: usize, max_len: usize) -> BoxGen<String> {
    string_of(ascii_char(), min_len, max_len)
}

/// Unicode strings; lengths are in `char`s, not bytes.
pub fn unicode_string(min_len: usize, max_len: usize) -> BoxGen<String> {
    string_of(unicode_char(), min_len, max_len)
}
