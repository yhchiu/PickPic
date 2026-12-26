//! How numbered steps count.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Numbering {
    #[default]
    Decimal,
    Upper,
    Lower,
    UpperRoman,
    LowerRoman,
}

impl Numbering {
    pub const ALL: [Numbering; 5] =
        [Numbering::Decimal, Numbering::Upper, Numbering::Lower, Numbering::UpperRoman, Numbering::LowerRoman];

    /// `number` counts from 1.
    pub fn format(self, number: u32) -> String {
        match self {
            Numbering::Decimal => number.to_string(),
            Numbering::Upper => letters(number),
            Numbering::Lower => letters(number).to_lowercase(),
            Numbering::UpperRoman => roman(number),
            Numbering::LowerRoman => roman(number).to_lowercase(),
        }
    }

    /// The first numbers there can be. Only digits have a zero.
    pub fn starts(self) -> std::ops::RangeInclusive<u32> {
        match self {
            Numbering::Decimal => 0..=9999,
            _ => 1..=3999,
        }
    }

    /// What someone typed, which may always be digits.
    pub fn parse(self, text: &str) -> Option<u32> {
        let text = text.trim().to_uppercase();
        let digits = || text.parse().ok();
        let written = || match self {
            Numbering::Decimal => None,
            Numbering::Upper | Numbering::Lower => {
                let sum = |sum: u32, c: char| Some(sum * 26 + c.is_ascii_uppercase().then(|| c as u32 - 64)?);
                (1..=3).contains(&text.len()).then(|| text.chars().try_fold(0, sum))?
            }
            Numbering::UpperRoman | Numbering::LowerRoman => self.starts().find(|n| roman(*n) == text),
        };
        digits().or_else(written).filter(|number| self.starts().contains(number))
    }
}

/// A to Z, then AA, AB and so on, like the columns of a spreadsheet.
fn letters(mut number: u32) -> String {
    let mut digits = Vec::new();
    while number > 0 {
        number -= 1;
        digits.push(char::from(b'A' + (number % 26) as u8));
        number /= 26;
    }
    digits.iter().rev().collect()
}

fn roman(mut number: u32) -> String {
    if number > 3999 {
        return number.to_string();
    }
    let mut out = String::new();
    for (value, sign) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while number >= value {
            out.push_str(sign);
            number -= value;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_continue_after_z() {
        let upper = |n| Numbering::Upper.format(n);
        assert_eq!([1, 26, 27, 52, 53, 702, 703].map(upper), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
        assert_eq!(Numbering::Lower.format(28), "ab");
    }

    #[test]
    fn what_is_typed_is_understood() {
        for numbering in Numbering::ALL {
            for number in [1, 4, 26, 27, 703, 3999] {
                assert_eq!(numbering.parse(&numbering.format(number)), Some(number), "{numbering:?}");
            }
            assert_eq!(numbering.parse(" 12 "), Some(12));
            assert!(["", "-1", "?", "1.5", "99999", "IIX5"].iter().all(|text| numbering.parse(text).is_none()));
        }
        assert_eq!((Numbering::Upper.parse("c"), Numbering::LowerRoman.parse("IX")), (Some(3), Some(9)));
        assert_eq!((Numbering::Decimal.parse("0"), Numbering::Upper.parse("0")), (Some(0), None));
        assert_eq!((Numbering::Upper.parse("ZZZZ"), Numbering::UpperRoman.parse("IIII")), (None, None));
    }

    #[test]
    fn roman_numerals_subtract_where_they_should() {
        let upper = |n| Numbering::UpperRoman.format(n);
        assert_eq!([3, 4, 9, 14, 40, 1994].map(upper), ["III", "IV", "IX", "XIV", "XL", "MCMXCIV"]);
        assert_eq!(Numbering::LowerRoman.format(8), "viii");
        assert_eq!(upper(4000), "4000");
    }
}
