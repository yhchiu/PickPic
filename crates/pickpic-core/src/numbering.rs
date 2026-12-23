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
    fn roman_numerals_subtract_where_they_should() {
        let upper = |n| Numbering::UpperRoman.format(n);
        assert_eq!([3, 4, 9, 14, 40, 1994].map(upper), ["III", "IV", "IX", "XIV", "XL", "MCMXCIV"]);
        assert_eq!(Numbering::LowerRoman.format(8), "viii");
        assert_eq!(upper(4000), "4000");
    }
}
