//! Owner's quick-entry syntax from their sheets: `Food(198) + Snacks+Drinks(40+20)`.
//! Each part is `Name(amount[+amount...])`; names may themselves contain `+`.

/// Account name for hand-entered (cash/UPI) transactions.
pub const ACCOUNT: &str = "manual";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub category: String,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("can't read entry {0:?}")]
pub struct EntryError(pub String);

/// Parse a whole entry. Any malformed part fails the whole entry (caller flags it for review).
pub fn parse(text: &str) -> Result<Vec<Part>, EntryError> {
    let err = || EntryError(text.to_string());
    let mut parts = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let open = rest.find('(').ok_or_else(err)?;
        let close = open + rest[open..].find(')').ok_or_else(err)?;
        let name = rest[..open].trim().trim_start_matches('+').trim();
        if name.is_empty() {
            return Err(err());
        }
        let mut amount = 0i64;
        for term in rest[open + 1..close].split('+') {
            amount = amount
                .checked_add(to_minor(term.trim()).ok_or_else(err)?)
                .ok_or_else(err)?;
        }
        if amount == 0 || amount > MAX_MINOR {
            return Err(err());
        }
        parts.push(Part {
            category: name.to_string(),
            amount_minor: amount,
        });
        rest = rest[close + 1..].trim_start();
        rest = rest.strip_prefix('+').unwrap_or(rest).trim_start();
    }
    if parts.is_empty() {
        return Err(err());
    }
    Ok(parts)
}

/// "628.35" -> 62835 paise, without floats. At most 2 decimals, no sign.
pub fn to_minor(s: &str) -> Option<i64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if whole.is_empty()
        || frac.len() > 2
        || !(whole.bytes().chain(frac.bytes())).all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let frac = format!("{frac:0<2}");
    let minor = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(frac.parse().ok()?)?;
    // Same ceiling bills and plans use: keeps SQL SUMs from overflowing and bricking every page.
    (minor <= MAX_MINOR).then_some(minor)
}

/// ₹10,000,000,000 in paise.
pub const MAX_MINOR: i64 = 1_000_000_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_and_zero_amounts_are_rejected() {
        assert_eq!(to_minor("10000000000"), Some(MAX_MINOR));
        assert_eq!(to_minor("10000000000.01"), None);
        assert!(parse("Food(0)").is_err());
        assert!(parse("Food(99999999999)").is_err());
    }

    fn p(c: &str, a: i64) -> Part {
        Part {
            category: c.into(),
            amount_minor: a,
        }
    }

    #[test]
    fn parses_owner_syntax() {
        assert_eq!(
            parse("Food(198) + Snacks+Drinks(40+20) +Travel(12.5)").unwrap(),
            vec![
                p("Food", 19800),
                p("Snacks+Drinks", 6000),
                p("Travel", 1250)
            ]
        );
    }

    #[test]
    fn rejects_bad_entries() {
        for bad in [
            "",
            "Drink&Snack",
            "Snacks(60",
            "HospitalBill(628.35(628))",
            "Personal(UPI Lite)(921)",
            "(50)",
            "X(1.234)",
            "X(-5)",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn minor_units() {
        assert_eq!(to_minor("628.35"), Some(62835));
        assert_eq!(to_minor("7.5"), Some(750));
        assert_eq!(to_minor("40"), Some(4000));
        assert_eq!(to_minor("."), None);
        assert_eq!(to_minor("99999999999999999999"), None);
    }
}
