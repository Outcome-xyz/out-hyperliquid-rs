//! Outcome price text: hip4 `1.4.0`'s `formatOutcomePrice` and `stripZeros`.

use crate::actions::Error;
use crate::actions::decimal::PRICE_DECIMALS;
use crate::actions::error::echoed;

/// Significant digits an outcome price of 1 or more keeps.
const SIGNIFICANT_DIGITS: usize = 5;

/// Formats free-form outcome price text for the order wire, by the rule of hip4 `1.4.0`'s
/// `formatOutcomePrice`.
///
/// Zero gives `"0"`. Below 1 the price is rounded half-up to five decimals; at 1 or above
/// to five significant digits, integer digits past the fifth becoming `0`. Trailing zeros
/// are then dropped with [`strip_zeros`]. The arithmetic is on the digit string; no float
/// is involved, so `"0.21600000000000003"` gives `"0.216"`.
///
/// Rounding can reach either edge: `"0.000004"` gives `"0"` and `"0.999996"` gives `"1"`.
/// [`crate::actions::WirePrice::parse`] refuses `"0"`, so an order is never built at a zero price.
/// `"1"` is accepted: an order at that price is built and signed exactly as hip4 `1.4.0`
/// does.
///
/// Stricter than hip4 on purpose: the input must be a plain unsigned decimal, digits with
/// an optional fraction (`"0.5"`, `"00.5"`, `".5"`; leading and trailing zeros are fine).
/// hip4 trims spaces, reads exponents, accepts a leading `+` and a trailing `.` (`"+0.5"`
/// gives `"0.5"`, `"5."` gives `"5"`), and turns a negative price into `"0"`; here each of
/// those is an error. hip4 also prints values of 10^21 and above in exponent form, where
/// this prints plain digits; no real price is that large.
///
/// # Errors
///
/// [`Error::Decimal`] if `price` is not a plain unsigned decimal: empty, a sign, an
/// exponent, surrounding space, a bare or trailing `.`, or any other character.
pub fn format_outcome_price(price: &str) -> Result<String, Error> {
    let refuse = || Error::Decimal {
        what: "outcome price",
        value: echoed(price),
    };
    // `"5."`, `"."` and `""` are refused; `".5"` is not.
    let (int, frac, point_without_fraction) = match price.split_once('.') {
        Some((int, frac)) => (int, frac, frac.is_empty()),
        None => (price, "", price.is_empty()),
    };
    if point_without_fraction || !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(refuse());
    }

    let int = int.trim_start_matches('0');
    if int.is_empty() && frac.bytes().all(|b| b == b'0') {
        return Ok("0".to_owned());
    }

    // Digits with the point after `point` of them. Below 1 the integer part is a single
    // `0`, so keeping `point + 5` digits keeps five decimals; at 1 or above, five digits
    // are the five significant ones.
    let int = if int.is_empty() { "0" } else { int };
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let mut point = int.len();
    let keep = if int == "0" {
        point + PRICE_DECIMALS
    } else {
        SIGNIFICANT_DIGITS
    };

    if digits.len() > keep {
        let round_up = digits[keep] >= 5;
        digits.truncate(keep);
        if round_up && increment(&mut digits) {
            digits.insert(0, 1);
            point += 1;
        }
    }
    // Integer digits past the fifth significant one are zero.
    if digits.len() < point {
        digits.resize(point, 0);
    }

    let mut out = String::with_capacity(digits.len() + 1);
    for (index, digit) in digits.iter().enumerate() {
        if index == point {
            out.push('.');
        }
        out.push(char::from(b'0' + digit));
    }
    Ok(strip_zeros(&out))
}

/// Adds one to the last digit, carrying left. Returns `true` if the carry ran off the
/// front (all digits were 9 and are now 0).
fn increment(digits: &mut [u8]) -> bool {
    for digit in digits.iter_mut().rev() {
        if *digit == 9 {
            *digit = 0;
        } else {
            *digit += 1;
            return false;
        }
    }
    true
}

/// Drops trailing zeros after a decimal point, then a trailing `.` if any zeros were
/// dropped; text without a `.` is returned unchanged. Exactly hip4 `1.4.0`'s `stripZeros`,
/// so `"10.00"` gives `"10"` and `"100"` stays `"100"`.
#[must_use]
pub fn strip_zeros(s: &str) -> String {
    if !s.contains('.') {
        return s.to_owned();
    }
    let trimmed = s.trim_end_matches('0');
    if trimmed.len() == s.len() {
        return s.to_owned();
    }
    trimmed.strip_suffix('.').unwrap_or(trimmed).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{format_outcome_price, strip_zeros};
    use crate::actions::Error;

    #[test]
    fn format_matches_hip4_1_4_0() {
        for (input, want) in [
            ("0.5", "0.5"),
            ("0.2484", "0.2484"),
            ("0.71392", "0.71392"),
            ("0.123456", "0.12346"),
            ("0.123455", "0.12346"),
            ("0.123445", "0.12345"),
            ("0.0123456", "0.01235"),
            ("0.00456", "0.00456"),
            ("0.00012345", "0.00012"),
            ("0.99994", "0.99994"),
            ("0.500", "0.5"),
            ("1.234567", "1.2346"),
            ("12345.67", "12346"),
            ("123456", "123460"),
            ("0", "0"),
            ("0.0", "0"),
            ("00.5", "0.5"),
            (".5", "0.5"),
            ("1.0", "1"),
            ("0.21600000000000003", "0.216"),
            ("0.05001", "0.05001"),
        ] {
            assert_eq!(format_outcome_price(input).unwrap(), want, "{input}");
        }
    }

    #[test]
    fn format_rounds_to_zero_and_one() {
        assert_eq!(format_outcome_price("0.000004").unwrap(), "0");
        assert_eq!(format_outcome_price("0.000005").unwrap(), "0.00001");
        assert_eq!(format_outcome_price("0.999996").unwrap(), "1");
        assert_eq!(format_outcome_price("0.999995").unwrap(), "1");
        assert_eq!(format_outcome_price("0.9999949").unwrap(), "0.99999");
        assert_eq!(format_outcome_price("99999.5").unwrap(), "100000");
        assert_eq!(format_outcome_price("999995").unwrap(), "1000000");
        assert_eq!(format_outcome_price("99999.49").unwrap(), "99999");
    }

    #[test]
    fn format_handles_leading_and_trailing_zeros() {
        for (input, want) in [
            ("000", "0"),
            (".0", "0"),
            ("0000.000040", "0.00004"),
            ("007.10", "7.1"),
            ("0012345678", "12346000"),
            ("1.00000", "1"),
            ("10", "10"),
            ("1.000049", "1"),
            ("1.00005", "1.0001"),
        ] {
            assert_eq!(format_outcome_price(input).unwrap(), want, "{input}");
        }
    }

    #[test]
    fn format_refuses_non_plain_input() {
        for s in [
            "", "-0.5", "+0.5", "1e-5", "0.5.1", " 0.5", "0.5 ", "abc", "5.", ".", "0x1", "-0",
            "1E5", "1_000", "٣",
        ] {
            assert!(
                matches!(format_outcome_price(s), Err(Error::Decimal { .. })),
                "{s}"
            );
        }
    }

    #[test]
    fn strip_zeros_matches_hip4() {
        for (i, o) in [
            ("0.5000", "0.5"),
            ("10.00", "10"),
            ("3", "3"),
            ("100", "100"),
            ("0.0", "0"),
            ("1.", "1."),
            ("1.0", "1"),
            ("", ""),
        ] {
            assert_eq!(strip_zeros(i), o, "{i}");
        }
    }
}
