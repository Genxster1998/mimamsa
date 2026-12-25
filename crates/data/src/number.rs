//! Numbers as they stand in files, and as people read them.

/// The powers of ten that a number can hold exactly.
const TEN: [f64; 23] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22];

/// Whole numbers are exact up to here (2 to the power of 53).
const EXACT: f64 = 9_007_199_254_740_992.0;

/// Reads the plain number at `at`, which nearly all are, and says where the
/// separator or line break after it is. `None` means: look more closely.
/// `text` has to end with a line break.
#[inline]
pub(crate) fn quick(text: &[u8], mut at: usize, separator: u8, point: u8) -> Option<(f64, usize)> {
    let negative = text[at] == b'-';
    at += usize::from(negative);
    let mut digits = 0;
    let mut whole: u64 = 0;
    let mut run = |at: &mut usize| {
        let from = *at;
        loop {
            let digit = text[*at].wrapping_sub(b'0');
            if digit > 9 {
                break;
            }
            whole = whole.wrapping_mul(10).wrapping_add(u64::from(digit));
            *at += 1;
        }
        digits += *at - from;
        *at - from
    };
    run(&mut at);
    let mut places = 0;
    if text[at] == point && point != separator {
        at += 1;
        places = run(&mut at);
    }
    if text[at] == b'\r' && text[at + 1] == b'\n' {
        at += 1;
    }
    // Fifteen digits are exact, and so is dividing them by a power of ten.
    if (text[at] != separator && text[at] != b'\n') || digits == 0 || digits > 15 {
        return None;
    }
    let value = whole as f64 / TEN[places];
    Some((if negative { -value } else { value }, at))
}

/// The number a cell holds, if all of it is one. Long codes that only look
/// like numbers stay text, as a number couldn't hold all their digits.
pub(crate) fn parse(cell: &[u8], point: u8) -> Option<f64> {
    if cell.is_empty() || cell.len() > 64 {
        return None;
    }
    let mut plain = [0; 64];
    let plain = &mut plain[..cell.len()];
    let (mut digits, mut points, mut exponent) = (0, 0, None);
    for (i, &c) in cell.iter().enumerate() {
        plain[i] = c;
        match c {
            b'0'..=b'9' => digits += 1,
            b'+' | b'-' if i == 0 || exponent == Some(i - 1) => {}
            // `1E5` is more often a code than a number. Programs write `1E+05`.
            b'e' | b'E' if digits > 0 && exponent.is_none() && (points > 0 || matches!(cell.get(i + 1), Some(b'+' | b'-'))) => exponent = Some(i),
            _ if c == point && points == 0 && exponent.is_none() => {
                points = 1;
                plain[i] = b'.';
            }
            _ => return None,
        }
    }
    if digits == 0 {
        return None;
    }
    let value: f64 = std::str::from_utf8(plain).ok()?.parse().ok()?;
    let code = points == 0 && exponent.is_none() && value.abs() >= EXACT;
    (value.is_finite() && !code).then_some(value)
}

/// A number written out in full.
pub fn exact(value: f64) -> String {
    let size = value.abs();
    if size != 0.0 && !(1e-5..1e15).contains(&size) { format!("{value:e}") } else { format!("{value}") }
}

/// A number as people read it in a table: up to ten digits, without the last
/// ones that only come from how computers keep numbers.
pub fn short(value: f64) -> String {
    if value.fract() == 0.0 || !value.is_finite() {
        return exact(value);
    }
    exact(format!("{value:.9e}").parse().unwrap_or(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_reads_what_parse_reads() {
        for cell in ["0", "7", "-3", "42", "3.25", "-0.5", ".5", "5.", "0001", "123456789012345", "0.1", "12345.678901234", "99999.9999999999"] {
            for after in [",x\n", "\n", "\r\n"] {
                let text = format!("{cell}{after}");
                let (value, end) = quick(text.as_bytes(), 0, b',', b'.').unwrap_or_else(|| panic!("{cell}"));
                assert_eq!(value.to_bits(), cell.parse::<f64>().unwrap().to_bits(), "{cell}");
                assert_eq!(Some(value), parse(cell.as_bytes(), b'.'), "{cell}");
                assert_eq!(end, text.find([',', '\n']).unwrap());
            }
        }
        for cell in ["", "-", ".", "-.", "a", "1a", "1 ", " 1", "1e5", "1.5e+3", "\"1\"", "1234567890123456"] {
            assert_eq!(quick(format!("{cell},\n").as_bytes(), 0, b',', b'.'), None, "{cell}");
        }
        assert_eq!(quick(b"1,5;2\n", 0, b';', b','), Some((1.5, 3)));
        assert_eq!(quick(b"1,5\n", 0, b',', b','), Some((1.0, 1)), "a comma can't be both");
    }

    #[test]
    fn only_numbers_are_numbers() {
        let read = |s: &str| parse(s.as_bytes(), b'.');
        assert_eq!(read("+5"), Some(5.0));
        assert_eq!(read("1e-05"), Some(1e-5));
        assert_eq!(read("1.5E3"), Some(1500.0));
        assert_eq!(read("1234567890123456"), Some(1_234_567_890_123_456.0));
        assert_eq!(read("0.12345678901234567"), Some(0.123_456_789_012_345_67));
        for code in ["12345678901234567890", "1E5", "12e3", "nan", "inf", "infinity", "0x1F", "1_000", "1,5", "1.2.3", "--1", "1-", "1e", "1e+", "e+5", "5%"] {
            assert_eq!(read(code), None, "{code}");
        }
        assert_eq!(parse(b"1,5", b','), Some(1.5));
        assert_eq!(parse(b"1.5", b','), None);
    }

    #[test]
    fn numbers_read_well() {
        for (value, text) in [(5.0, "5"), (-0.5, "-0.5"), (0.1 + 0.2, "0.3"), (1.0 / 3.0, "0.3333333333"), (1e15, "1e15"), (1.5e-7, "1.5e-7"), (0.0, "0"), (123_456.789, "123456.789")] {
            assert_eq!(short(value), text);
        }
        assert_eq!(exact(0.1 + 0.2), "0.30000000000000004");
    }
}
