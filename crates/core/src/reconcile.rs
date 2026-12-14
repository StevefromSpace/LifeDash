//! Merge statement lines into SMS-derived transactions without double counting.

use std::collections::HashSet;

use jiff::civil::Date;

use crate::money::{Source, StatementLine, Status, Txn};

/// Max days between SMS date and statement value date for a fuzzy match.
pub const MATCH_WINDOW_DAYS: i64 = 2;

/// Returns the new transaction list; the input is not modified.
/// `period` is the inclusive date range the statement covers.
pub fn reconcile(existing: &[Txn], lines: &[StatementLine], period: (Date, Date)) -> Vec<Txn> {
    let mut out = existing.to_vec();
    let mut seen: HashSet<String> = out.iter().filter_map(|t| t.line_key.clone()).collect();
    let accounts: HashSet<&str> = lines.iter().map(|l| l.account.as_str()).collect();

    // Two identical rows in one statement (same-day ATM withdrawals) are two spends;
    // number repeats so the dedupe key only skips rows already imported.
    let mut repeats: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for line in lines {
        let base = line.key();
        let n = repeats.entry(base.clone()).or_default();
        let key = if *n == 0 { base } else { format!("{base}#{n}") };
        *n += 1;
        if !seen.insert(key.clone()) {
            continue; // already imported
        }
        match find_match(&out, line) {
            Some(i) => {
                let t = &mut out[i];
                t.status = Status::Confirmed;
                t.date = line.date;
                // Keep what the owner typed; the bank text only fills SMS rows.
                if t.source != Source::Manual {
                    t.narration = line.narration.clone();
                }
                t.rrn = t.rrn.take().or_else(|| line.rrn.clone());
                t.line_key = Some(key);
            }
            None => out.push(Txn {
                id: uuid::Uuid::now_v7().to_string(),
                account: line.account.clone(),
                date: line.date,
                amount_minor: line.amount_minor,
                currency: line.currency.clone(),
                direction: line.direction,
                rrn: line.rrn.clone(),
                narration: line.narration.clone(),
                category: None,
                notes: None,
                source: Source::Statement,
                status: Status::Confirmed,
                line_key: Some(key),
            }),
        }
    }

    for t in &mut out {
        if t.status == Status::Provisional
            && accounts.contains(t.account.as_str())
            && t.date >= period.0
            && t.date <= period.1
        {
            t.status = Status::NeedsReview;
        }
    }
    out
}

fn find_match(txns: &[Txn], line: &StatementLine) -> Option<usize> {
    // SMS rows, and hand-typed rows no statement line has claimed yet (else imports double count).
    let open = |t: &Txn| {
        (t.status == Status::Provisional || (t.source == Source::Manual && t.line_key.is_none()))
            && t.account == line.account
            && t.amount_minor == line.amount_minor
            && t.direction == line.direction
            && t.currency == line.currency
    };
    if let Some(rrn) = &line.rrn
        && let Some(i) = txns
            .iter()
            .position(|t| open(t) && t.rrn.as_ref() == Some(rrn))
    {
        return Some(i);
    }
    txns.iter()
        .enumerate()
        .filter(|(_, t)| open(t))
        .map(|(i, t)| (i, i64::from((t.date - line.date).get_days()).abs()))
        .filter(|&(_, d)| d <= MATCH_WINDOW_DAYS)
        .min_by_key(|&(_, d)| d)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::Direction;

    fn d(day: u32) -> Date {
        jiff::civil::date(2026, 11, day as i8)
    }
    const NOV: (u32, u32) = (1, 30);
    fn period() -> (Date, Date) {
        (d(NOV.0), d(NOV.1))
    }

    fn sms(day: u32, amt: i64, rrn: Option<&str>) -> Txn {
        Txn {
            id: format!("id-{day}-{amt}"),
            account: "SBI-1234".into(),
            date: d(day),
            amount_minor: amt,
            currency: "INR".into(),
            direction: Direction::Debit,
            rrn: rrn.map(Into::into),
            narration: "sms".into(),
            category: Some("Food".into()),
            notes: None,
            source: Source::Sms,
            status: Status::Provisional,
            line_key: None,
        }
    }

    #[test]
    fn identical_rows_are_both_kept_and_reimport_is_noop() {
        let atm = line(6, 50_000, None);
        let once = reconcile(&[], &[atm.clone(), atm.clone()], period());
        assert_eq!(once.len(), 2);
        let twice = reconcile(&once, &[atm.clone(), atm], period());
        assert_eq!(twice.len(), 2);
    }

    #[test]
    fn statement_claims_manual_entry_instead_of_duplicating() {
        let mut manual = sms(3, 19_800, None);
        manual.source = Source::Manual;
        manual.status = Status::Confirmed;
        manual.narration = "Food 198".into();
        let out = reconcile(
            &[manual],
            &[line(4, 19_800, Some("123456789012"))],
            period(),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].narration, "Food 198");
        assert_eq!(out[0].date, d(4));
        assert!(out[0].line_key.is_some());
        // A second identical purchase that day is a new row, not the same one again.
        let again = reconcile(&out, &[line(5, 19_800, None)], period());
        assert_eq!(again.len(), 2);
    }

    fn line(day: u32, amt: i64, rrn: Option<&str>) -> StatementLine {
        StatementLine {
            account: "SBI-1234".into(),
            date: d(day),
            amount_minor: amt,
            currency: "INR".into(),
            direction: Direction::Debit,
            rrn: rrn.map(Into::into),
            narration: format!("UPI/{day}/{amt}"),
        }
    }

    #[test]
    fn matches_by_rrn_and_keeps_category() {
        let out = reconcile(
            &[sms(3, 500, Some("R1"))],
            &[line(5, 500, Some("R1"))],
            period(),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, Status::Confirmed);
        assert_eq!(out[0].date, d(5));
        assert_eq!(out[0].category.as_deref(), Some("Food"));
    }

    #[test]
    fn fuzzy_match_picks_closest_date() {
        let existing = [sms(3, 500, None), sms(5, 500, None)];
        let out = reconcile(&existing, &[line(5, 500, None)], period());
        assert_eq!(out[1].status, Status::Confirmed);
        assert_eq!(out[0].status, Status::NeedsReview);
    }

    #[test]
    fn outside_window_inserts_new_and_flags_sms() {
        let out = reconcile(&[sms(1, 500, None)], &[line(10, 500, None)], period());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].status, Status::NeedsReview);
        assert_eq!(out[1].source, Source::Statement);
    }

    #[test]
    fn missed_sms_is_inserted() {
        let out = reconcile(&[], &[line(7, 999, None)], period());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, Status::Confirmed);
    }

    #[test]
    fn reimport_is_noop() {
        let lines = [line(5, 500, None), line(6, 200, None)];
        let once = reconcile(&[sms(5, 500, None)], &lines, period());
        let twice = reconcile(&once, &lines, period());
        assert_eq!(once, twice);
    }

    #[test]
    fn sms_outside_period_stays_provisional() {
        let late = Txn {
            date: jiff::civil::date(2026, 12, 2),
            ..sms(1, 1, None)
        };
        let out = reconcile(&[late], &[line(5, 500, None)], period());
        assert_eq!(out[0].status, Status::Provisional);
    }

    #[test]
    fn input_not_mutated() {
        let existing = vec![sms(5, 500, None)];
        let _ = reconcile(&existing, &[line(5, 500, None)], period());
        assert_eq!(existing[0].status, Status::Provisional);
    }
}
