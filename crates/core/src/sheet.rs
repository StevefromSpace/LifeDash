//! One-time import of the owner's yearly Google Sheets export (.xlsx).
//! Layout: one sheet per month (January..December, "Augest" too) with rows
//! `day | day total | Cat(n) + Cat(n)`, plus `Monthly` (recurring), `Income`, `Investment`
//! sheets with rows `month | amount | description`.
//! Ids are deterministic, so importing the same file twice adds nothing.

use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use jiff::civil::Date;

use crate::entry;
use crate::money::{Direction, Source, Status, Txn};

/// Sheet rows have no bank account; they land here until the owner assigns one.
pub const ACCOUNT: &str = "manual";

#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    #[error("not a readable .xlsx file: {0}")]
    Xlsx(#[from] calamine::XlsxError),
}

pub fn import(bytes: &[u8], year: i16) -> Result<Vec<Txn>, SheetError> {
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))?;
    let mut out = Vec::new();
    for name in wb.sheet_names() {
        let kind = name.trim().to_lowercase();
        let range = wb.worksheet_range(&name)?;
        for (row_no, row) in range.rows().enumerate().skip(1) {
            let cell = |i: usize| row.get(i).unwrap_or(&Data::Empty);
            let rows = match kind.as_str() {
                "monthly" | "income" | "investment" => {
                    let Some(m) = month(&cell(0).to_string()) else {
                        continue;
                    };
                    let Ok(d) = Date::new(year, m, 1) else {
                        continue;
                    };
                    let dir = if kind == "income" {
                        Direction::Credit
                    } else {
                        Direction::Debit
                    };
                    let fixed = match kind.as_str() {
                        "income" => Some("Income"),
                        "investment" => Some("Investment"),
                        _ => None,
                    };
                    day_rows(&kind, d, cell(1), cell(2), dir, fixed)
                }
                _ => {
                    let Some(m) = month(&kind) else { break };
                    let Some(day) = whole(cell(0)) else { continue };
                    let Ok(d) = date_checked(year, m, day) else {
                        continue;
                    };
                    day_rows(&kind, d, cell(1), cell(2), Direction::Debit, None)
                }
            };
            for (i, mut t) in rows.into_iter().enumerate() {
                t.id = format!("sheet:{kind}:{year}:{row_no}:{i}");
                out.push(t);
            }
        }
    }
    Ok(out)
}

fn date_checked(y: i16, m: i8, d: i64) -> Result<Date, ()> {
    let d = i8::try_from(d).map_err(|_| ())?;
    Date::new(y, m, d).map_err(|_| ())
}

/// Rows for one sheet line. Parts that don't add up to the stated total become one
/// NeedsReview row with the total, so nothing is lost or guessed.
fn day_rows(
    kind: &str,
    d: Date,
    total: &Data,
    desc: &Data,
    dir: Direction,
    fixed: Option<&str>,
) -> Vec<Txn> {
    let (total, desc) = match (money(total), desc.to_string().trim().to_string()) {
        // "YT(149)" typed into the amount column
        (None, s) if s.is_empty() => (None, total.to_string().trim().to_string()),
        (t, s) => (t, s),
    };
    if desc.is_empty() && total.is_none() {
        return vec![];
    }
    let row = |cat: Option<String>, amount: i64, status| Txn {
        id: String::new(),
        account: ACCOUNT.into(),
        date: d,
        amount_minor: amount,
        currency: "INR".into(),
        direction: dir,
        rrn: None,
        narration: if desc.is_empty() {
            kind.to_string()
        } else {
            desc.clone()
        },
        category: cat,
        notes: None,
        source: Source::Sheet,
        status,
        line_key: None,
    };
    if let Some(cat) = fixed {
        return total
            .map(|t| row(Some(cat.into()), t, Status::Confirmed))
            .into_iter()
            .collect();
    }
    match (entry::parse(&desc), total) {
        (Ok(parts), t) if t.is_none_or(|t| t == parts.iter().map(|p| p.amount_minor).sum()) => {
            parts
                .into_iter()
                .map(|p| row(Some(p.category), p.amount_minor, Status::Confirmed))
                .collect()
        }
        (_, Some(t)) if t != 0 => vec![row(None, t, Status::NeedsReview)],
        _ => vec![],
    }
}

fn money(c: &Data) -> Option<i64> {
    match c {
        Data::Int(i) => i.checked_mul(100),
        // shortcut: spreadsheet cells are f64; round to paise at the import boundary only.
        Data::Float(f) if f.is_finite() && f.abs() < 1e12 => Some((f * 100.0).round() as i64),
        Data::String(s) => entry::to_minor(s.trim()),
        _ => None,
    }
}

fn whole(c: &Data) -> Option<i64> {
    match c {
        Data::Int(i) => Some(*i),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e6 => Some(*f as i64),
        Data::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// "January", "jan", "Augest" -> month number.
fn month(s: &str) -> Option<i8> {
    const M: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let s = s.trim().to_lowercase();
    let p = s.get(..3)?;
    M.iter().position(|m| *m == p).map(|i| i as i8 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn d() -> Date {
        date(2026, 3, 5)
    }

    #[test]
    fn month_names() {
        assert_eq!(month("Augest"), Some(8));
        assert_eq!(month("December"), Some(12));
        assert_eq!(month("Total"), None);
        assert_eq!(month("x"), None);
    }

    #[test]
    fn matching_parts_are_confirmed_splits() {
        let rows = day_rows(
            "march",
            d(),
            &Data::Float(238.0),
            &Data::String("Food(198) + Travel(40)".into()),
            Direction::Debit,
            None,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].category.as_deref(), Some("Food"));
        assert_eq!(rows[1].amount_minor, 4000);
        assert!(
            rows.iter()
                .all(|r| r.status == Status::Confirmed && r.source == Source::Sheet)
        );
    }

    #[test]
    fn mismatch_or_typo_becomes_one_review_row() {
        for desc in ["Food(100)", "Snacks(60"] {
            let rows = day_rows(
                "march",
                d(),
                &Data::Int(60),
                &Data::String(desc.into()),
                Direction::Debit,
                None,
            );
            assert_eq!(rows.len(), 1, "{desc}");
            assert_eq!(
                (rows[0].amount_minor, rows[0].status),
                (6000, Status::NeedsReview)
            );
            assert_eq!(rows[0].narration, desc);
        }
    }

    #[test]
    fn amount_typed_as_text_in_total_column() {
        let rows = day_rows(
            "monthly",
            d(),
            &Data::String("YT(149)".into()),
            &Data::Empty,
            Direction::Debit,
            None,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].category.as_deref(), rows[0].amount_minor),
            (Some("YT"), 14900)
        );
    }

    #[test]
    fn empty_row_is_skipped() {
        assert!(
            day_rows(
                "march",
                d(),
                &Data::Empty,
                &Data::Empty,
                Direction::Debit,
                None
            )
            .is_empty()
        );
    }

    #[test]
    fn garbage_bytes_error() {
        assert!(import(b"not a zip", 2026).is_err());
    }
}
