//! Daily mutual-fund NAV from AMFI (`NAVAll.txt`). No network here: the app downloads the text
//! and hands it to [`parse_amfi`] / [`Store::apply_schemes`]. A holding linked to a scheme
//! (`amfi_code`) gets one `invest_value` row per NAV day = units held that day x NAV, so gain,
//! totals and the growth chart all work off the same value rows as hand-entered values.

use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::store::{Store, StoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scheme {
    pub code: String,
    pub name: String,
    /// NAV in millionths of a rupee.
    pub nav_micro: i64,
    pub date: Date,
}

/// Result of [`Store::set_total_units`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotalUnits {
    Set,
    NoHolding,
    /// Every contribution already has units, so there is nothing to fill in.
    NothingMissing,
    /// The total is not larger than the units already entered on other contributions.
    TooSmall,
}

/// One point of the growth chart: money put in vs. value, both on `date`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrowthPoint {
    pub date: Date,
    pub invested_minor: i64,
    pub value_minor: i64,
}

/// "12.3456" -> 12_345_600. Digits only, at most 6 decimals kept; zero or junk -> None.
fn parse_nav_micro(s: &str) -> Option<i64> {
    let (whole, frac) = s.trim().split_once('.').unwrap_or((s.trim(), ""));
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let frac: String = frac.chars().chain("000000".chars()).take(6).collect();
    let n = whole.parse::<i64>().ok()?.checked_mul(1_000_000)? + frac.parse::<i64>().ok()?;
    (n > 0).then_some(n)
}

/// "19-Dec-2026" -> date.
fn parse_amfi_date(s: &str) -> Option<Date> {
    let mut p = s.trim().split('-');
    let (d, m, y) = (p.next()?, p.next()?, p.next()?);
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let m = MONTHS.iter().position(|x| x.eq_ignore_ascii_case(m))? + 1;
    Date::new(y.parse().ok()?, m as i8, d.parse().ok()?).ok()
}

/// Reads an AMFI `NAVAll.txt`. Columns are found by header name (AMFI has added columns before);
/// category/AMC title lines and rows with a missing NAV ("N.A.") are skipped.
pub fn parse_amfi(text: &str) -> Vec<Scheme> {
    let mut cols: Option<[usize; 4]> = None;
    // Newer files keep plan and option out of the name; without them the plans look identical.
    let mut extra: [Option<usize>; 2] = [None, None];
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(';').map(str::trim).collect();
        if f.len() < 4 {
            continue;
        }
        let Some([ic, iname, inav, idate]) = cols else {
            let find = |n: &str| f.iter().position(|h| h.eq_ignore_ascii_case(n));
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                find("Scheme Code"),
                find("Scheme Name"),
                find("Net Asset Value"),
                find("Date"),
            ) {
                cols = Some([a, b, c, d]);
                extra = [find("Plan"), find("Option")];
            }
            continue;
        };
        let get = |i: usize| f.get(i).copied();
        if let (Some(code), Some(name), Some(nav), Some(date)) =
            (get(ic), get(iname), get(inav), get(idate))
            && !code.is_empty()
            && code.bytes().all(|b| b.is_ascii_digit())
            && let (Some(nav_micro), Some(date)) = (parse_nav_micro(nav), parse_amfi_date(date))
        {
            let name = std::iter::once(name)
                .chain(extra.iter().filter_map(|i| get((*i)?)))
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" - ");
            out.push(Scheme {
                code: code.into(),
                name,
                nav_micro,
                date,
            });
        }
    }
    out
}

/// Value in paise of `units_milli` (thousandths of a unit) at `nav_micro`, rounded to the nearest paisa.
pub fn value_minor(units_milli: i64, nav_micro: i64) -> i64 {
    // rupees = milli/1e3 * micro/1e6; paise = x100 => milli*micro/1e7
    let n = i128::from(units_milli) * i128::from(nav_micro);
    ((n + 5_000_000) / 10_000_000) as i64
}

/// Units held on `date` (contributions on or before it), or None when any of those
/// contributions has no units entered (the value would be understated).
fn units_on(tx: &Connection, holding: &str, date: &str) -> Result<Option<i64>, StoreError> {
    let (n, missing, sum): (i64, i64, i64) = tx.query_row(
        "SELECT COUNT(*), COUNT(*) - COUNT(units_milli), COALESCE(SUM(units_milli),0) \
         FROM invest_contrib WHERE holding_id=?1 AND deleted=0 AND date<=?2",
        params![holding, date],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok((n > 0 && missing == 0 && sum > 0).then_some(sum))
}

/// Rebuilds the NAV-derived value rows of one holding from the stored NAVs of its linked scheme
/// (none when unlinked). Values the user typed are never changed and win over a NAV of that day.
pub(crate) fn revalue(conn: &Connection, holding: &str) -> Result<usize, StoreError> {
    // Hard delete is safe: these rows are only a calculation over units and `invest_nav`.
    conn.execute(
        "DELETE FROM invest_value WHERE holding_id=?1 AND from_nav=1",
        [holding],
    )?;
    let navs: Vec<(String, i64)> = conn
        .prepare(
            "SELECT n.date, n.nav_micro FROM invest_nav n \
             JOIN invest_holding h ON h.amfi_code=n.amfi_code \
             WHERE h.id=?1 AND h.deleted=0 AND NOT EXISTS (SELECT 1 FROM invest_value v \
             WHERE v.holding_id=h.id AND v.date=n.date AND v.deleted=0) ORDER BY n.date",
        )?
        .query_map([holding], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for (date, nav) in navs {
        let Some(units) = units_on(conn, holding, &date)? else {
            continue;
        };
        n += conn.execute(
            "INSERT INTO invest_value (id, holding_id, date, value_minor, from_nav) \
             VALUES (?1,?2,?3,?4,1)",
            params![
                uuid::Uuid::now_v7().to_string(),
                holding,
                date,
                value_minor(units, nav)
            ],
        )?;
    }
    Ok(n)
}

/// After a restore: recalculates every holding, so rows from the backup can't double or go stale.
pub(crate) fn revalue_all(conn: &Connection) -> Result<(), StoreError> {
    let ids: Vec<String> = conn
        .prepare("SELECT id FROM invest_holding WHERE deleted=0")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.iter().try_for_each(|id| revalue(conn, id).map(|_| ()))
}

impl Store {
    /// Caches every scheme's latest NAV (older rows never overwrite newer), stores today's NAV
    /// history for linked schemes and revalues those holdings. Returns how many holdings were valued.
    pub fn apply_schemes(&mut self, schemes: &[Scheme]) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        {
            let mut up = tx.prepare(
                "INSERT INTO invest_scheme (amfi_code, name, nav_micro, nav_date) VALUES (?1,?2,?3,?4) \
                 ON CONFLICT(amfi_code) DO UPDATE SET name=?2, nav_micro=?3, nav_date=?4 \
                 WHERE excluded.nav_date >= invest_scheme.nav_date",
            )?;
            for s in schemes {
                up.execute(params![s.code, s.name, s.nav_micro, s.date.to_string()])?;
            }
        }
        let linked = linked_holdings(&tx)?;
        for (_, code) in &linked {
            store_latest_nav(&tx, code)?;
        }
        let mut valued = 0;
        for (id, _) in &linked {
            valued += usize::from(revalue(&tx, id)? > 0);
        }
        tx.commit()?;
        Ok(valued)
    }

    /// After a holding was linked, relinked or unlinked: stores the scheme's cached NAV and revalues.
    pub fn relink_nav(&mut self, holding_id: &str) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let code: Option<String> = tx
            .query_row(
                "SELECT amfi_code FROM invest_holding WHERE id=?1 AND deleted=0",
                [holding_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(code) = code {
            store_latest_nav(&tx, &code)?;
            revalue(&tx, holding_id)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Schemes whose name contains every word of `query`, shortest names first; at most `limit`.
    /// Closed schemes (no NAV in the 30 days before the newest one) come last.
    pub fn search_schemes(&self, query: &str, limit: usize) -> Result<Vec<Scheme>, StoreError> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| {
                let esc = w
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_");
                format!("%{esc}%")
            })
            .collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let cond = vec!["name LIKE ? ESCAPE '\\'"; words.len()].join(" AND ");
        let mut st = self.conn.prepare(&format!(
            "SELECT amfi_code, name, nav_micro, nav_date FROM invest_scheme WHERE {cond} \
             ORDER BY nav_date < (SELECT date(MAX(nav_date), '-30 day') FROM invest_scheme), \
             length(name), name LIMIT {limit}"
        ))?;
        let rows = st.query_map(rusqlite::params_from_iter(words.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?))
        })?;
        rows.map(|r| {
            let (code, name, nav_micro, d) = r?;
            let date = d
                .parse::<Date>()
                .map_err(|_| StoreError::Corrupt(format!("date {d}")))?;
            Ok(Scheme {
                code,
                name,
                nav_micro,
                date,
            })
        })
        .collect()
    }

    /// Latest cached NAV (date, micro) of a scheme.
    pub fn latest_nav(&self, code: &str) -> Result<Option<(Date, i64)>, StoreError> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT nav_date, nav_micro FROM invest_scheme WHERE amfi_code=?1",
                [code],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(d, n)| {
            d.parse::<Date>()
                .map(|d| (d, n))
                .map_err(|_| StoreError::Corrupt(format!("date {d}")))
        })
        .transpose()
    }

    /// Sets (or clears, with None) the units of one contribution, then revalues linked holdings.
    pub fn set_contribution_units(
        &mut self,
        id: &str,
        units_milli: Option<i64>,
    ) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE invest_contrib SET units_milli=?2 WHERE id=?1 AND deleted=0",
            params![id, units_milli],
        )?;
        if n == 1 {
            let holding: String = tx.query_row(
                "SELECT holding_id FROM invest_contrib WHERE id=?1",
                [id],
                |r| r.get(0),
            )?;
            revalue(&tx, &holding)?;
        }
        tx.commit()?;
        Ok(n == 1)
    }

    /// "I hold `total_milli` units in all": gives the contributions that have no units the
    /// remainder (total minus units already entered), split by amount, so the fund can be valued.
    /// Later purchases without units are covered by entering the new total again.
    pub fn set_total_units(
        &mut self,
        holding_id: &str,
        total_milli: i64,
    ) -> Result<TotalUnits, StoreError> {
        let tx = self.conn.transaction()?;
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM invest_holding WHERE id=?1 AND deleted=0",
            [holding_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            return Ok(TotalUnits::NoHolding);
        }
        let rows: Vec<(String, i64, Option<i64>)> = tx
            .prepare(
                "SELECT id, amount_minor, units_milli FROM invest_contrib \
                 WHERE holding_id=?1 AND deleted=0 ORDER BY date, id",
            )?
            .query_map([holding_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let missing: Vec<&(String, i64, Option<i64>)> =
            rows.iter().filter(|r| r.2.is_none()).collect();
        if missing.is_empty() {
            return Ok(TotalUnits::NothingMissing);
        }
        let have: i64 = rows.iter().filter_map(|r| r.2).sum();
        let rest = total_milli - have;
        let weight: i128 = missing.iter().map(|r| i128::from(r.1.max(1))).sum();
        let mut left = rest;
        for (i, (id, amount, _)) in missing.iter().enumerate() {
            let share = if i + 1 == missing.len() {
                left
            } else {
                (i128::from(rest) * i128::from((*amount).max(1)) / weight) as i64
            };
            if share < 1 {
                return Ok(TotalUnits::TooSmall);
            }
            left -= share;
            tx.execute(
                "UPDATE invest_contrib SET units_milli=?2 WHERE id=?1",
                params![id, share],
            )?;
        }
        revalue(&tx, holding_id)?;
        tx.commit()?;
        Ok(TotalUnits::Set)
    }

    /// Invested vs. value per day, from the value rows (one per day a value exists), for one
    /// holding or, with None, the whole portfolio (each holding's latest value carried forward).
    pub fn growth_series(&self, holding: Option<&str>) -> Result<Vec<GrowthPoint>, StoreError> {
        let vals: Vec<(String, String, i64)> = self
            .conn
            .prepare(
                "SELECT date, holding_id, value_minor FROM invest_value \
                 WHERE deleted=0 AND (?1 IS NULL OR holding_id=?1) ORDER BY date, id",
            )?
            .query_map([holding], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let contribs: Vec<(String, String, i64)> = self
            .conn
            .prepare(
                "SELECT date, holding_id, amount_minor FROM invest_contrib \
                 WHERE deleted=0 AND (?1 IS NULL OR holding_id=?1) ORDER BY date",
            )?
            .query_map([holding], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut dates: Vec<&str> = vals.iter().map(|v| v.0.as_str()).collect();
        dates.dedup();
        let mut latest: std::collections::HashMap<&str, (&str, i64)> = Default::default();
        let mut vi = 0;
        let mut out = Vec::new();
        for d in dates {
            while vi < vals.len() && vals[vi].0.as_str() <= d {
                latest.insert(vals[vi].1.as_str(), (vals[vi].0.as_str(), vals[vi].2));
                vi += 1;
            }
            // Only money each holding's latest value already covers, so the lines are comparable.
            let invested = contribs
                .iter()
                .filter(|c| {
                    latest
                        .get(c.1.as_str())
                        .is_some_and(|(vd, _)| c.0.as_str() <= *vd)
                })
                .map(|c| c.2)
                .sum();
            out.push(GrowthPoint {
                date: d
                    .parse()
                    .map_err(|_| StoreError::Corrupt(format!("date {d}")))?,
                invested_minor: invested,
                value_minor: latest.values().map(|v| v.1).sum(),
            });
        }
        Ok(out)
    }
}

fn linked_holdings(tx: &Transaction) -> Result<Vec<(String, String)>, StoreError> {
    Ok(tx
        .prepare("SELECT id, amfi_code FROM invest_holding WHERE deleted=0 AND amfi_code<>''")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

fn store_latest_nav(tx: &Transaction, code: &str) -> Result<(), StoreError> {
    tx.execute(
        "INSERT OR REPLACE INTO invest_nav (amfi_code, date, nav_micro) \
         SELECT amfi_code, nav_date, nav_micro FROM invest_scheme WHERE amfi_code=?1",
        [code],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invest::Holding;
    use jiff::civil::date;

    // Mirrors the real file: title lines, a header, an extra column, N.A. and bad rows.
    const SAMPLE: &str = "Scheme Code;ISIN Div Payout/ ISIN Growth;ISIN Div Reinvestment;Scheme Name;Plan;Option;Net Asset Value;Date\n\
\n\
Open Ended Schemes(Equity Scheme - Large Cap Fund)\n\
\n\
Axis Mutual Fund\n\
\n\
120465;INF846K01DP8;-;Axis Bluechip Fund;Direct Plan;Growth;58.4567;18-Dec-2026\n\
120466;INF846K01DQ6;-;Axis Bluechip Fund;Regular Plan;Growth;N.A.;18-Dec-2026\n\
abc;x;-;Junk Row;Direct;Growth;10.0;18-Dec-2026\n\
100001;x;-;Dated Wrong;Direct;Growth;10.0;99-Foo-2026\n\
100002;x;-;Tiny Fund;Direct;Growth;0.5;19-Dec-2026\n";

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("t.db")).unwrap();
        s.seed_test_accounts();
        (d, s)
    }

    fn linked_fund(s: &Store, code: &str) -> String {
        s.add_holding(&Holding {
            id: String::new(),
            name: "Axis".into(),
            kind: "mutual_fund".into(),
            note: String::new(),
            sip_minor: 0,
            sip_day: 1,
            status: "active".into(),
            account: "SBI".into(),
            amfi_code: code.into(),
        })
        .unwrap()
    }

    #[test]
    fn parses_by_header_name_and_skips_junk() {
        let v = parse_amfi(SAMPLE);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].code, "120465");
        assert_eq!(v[0].name, "Axis Bluechip Fund - Direct Plan - Growth");
        assert_eq!(v[0].nav_micro, 58_456_700);
        assert_eq!(v[0].date, date(2026, 12, 18));
        assert_eq!(v[1].nav_micro, 500_000);
    }

    // Copied from the real file (2026-12-21): the plan and option are only in their own columns.
    #[test]
    fn plan_and_option_columns_are_part_of_the_name() {
        let t = "Scheme Code;ISIN Div Payout/ ISIN Growth;ISIN Div Reinvestment;Scheme Name;Plan;Option;Net Asset Value;Date\n\
122639;INF879O01027;-;Parag Parikh Flexi Cap Fund;Direct Plan;Growth;96.4192;21-Dec-2026\n\
122640;INF879O01019;-;Parag Parikh Flexi Cap Fund;Regular Plan;Growth;87.6921;21-Dec-2026\n\
130947;INF109KA1I84;-;ICICI Prudential Corporate Bond Fund;;;14.9782;24-Apr-2020\n";
        let names: Vec<String> = parse_amfi(t).into_iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "Parag Parikh Flexi Cap Fund - Direct Plan - Growth",
                "Parag Parikh Flexi Cap Fund - Regular Plan - Growth",
                "ICICI Prudential Corporate Bond Fund",
            ]
        );
    }

    #[test]
    fn search_lists_schemes_without_a_recent_nav_last() {
        let (_d, mut s) = store();
        let t = "Scheme Code;Scheme Name;Net Asset Value;Date\n1;Bond Fund;10.0;24-Apr-2020\n2;Bond Fund Direct Plan;11.0;21-Dec-2026\n";
        s.apply_schemes(&parse_amfi(t)).unwrap();
        let hits = s.search_schemes("bond", 10).unwrap();
        assert_eq!(hits[0].code, "2");
        assert_eq!(hits[1].code, "1");
    }

    #[test]
    fn old_four_column_layout_also_parses() {
        let t = "Scheme Code;ISIN;Scheme Name;Net Asset Value;Date\n1;x;Fund A;12.5;01-Jan-2027\n";
        let v = parse_amfi(t);
        assert_eq!((v[0].nav_micro, v[0].date), (12_500_000, date(2027, 1, 1)));
    }

    #[test]
    fn value_is_exact_integer_paise() {
        // 123.456 units x 58.4567 = 7216.83 rupees; no float drift, rounded to a paisa
        assert_eq!(value_minor(123_456, 58_456_700), 721_683);
        assert_eq!(value_minor(1_000, 10_000_000), 1_000);
        assert_eq!(value_minor(0, 58_456_700), 0);
    }

    #[test]
    fn linked_holding_gets_a_value_per_nav_day_and_never_double_rows() {
        let (_d, mut s) = store();
        let h = linked_fund(&s, "120465");
        s.add_contribution(&h, date(2026, 12, 1), 500_000, Some(10_000))
            .unwrap()
            .unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap(); // same day again
        let p = &s.positions().unwrap()[0];
        assert_eq!(
            p.value,
            Some((date(2026, 12, 18), value_minor(10_000, 58_456_700)))
        );
        let g = s.growth_series(Some(&h)).unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].invested_minor, g[0].value_minor), (500_000, 58_457));
    }

    #[test]
    fn no_value_when_a_contribution_has_no_units() {
        let (_d, mut s) = store();
        let h = linked_fund(&s, "120465");
        let c = s
            .add_contribution(&h, date(2026, 12, 1), 500_000, None)
            .unwrap()
            .unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        assert_eq!(s.positions().unwrap()[0].value, None);
        assert!(s.set_contribution_units(&c, Some(10_000)).unwrap());
        assert!(s.positions().unwrap()[0].value.is_some());
    }

    #[test]
    fn total_units_fill_the_contributions_that_have_none() {
        let (_d, mut s) = store();
        let h = linked_fund(&s, "120465");
        let a = s
            .add_contribution(&h, date(2026, 11, 1), 100_000, Some(2_000))
            .unwrap()
            .unwrap();
        s.add_contribution(&h, date(2026, 11, 8), 300_000, None)
            .unwrap();
        s.add_contribution(&h, date(2026, 12, 1), 100_000, None)
            .unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        assert_eq!(s.positions().unwrap()[0].value, None);
        assert_eq!(s.set_total_units(&h, 10_000).unwrap(), TotalUnits::Set);
        // 2.000 already entered; 8.000 split 3:1 by amount.
        assert_eq!(s.positions().unwrap()[0].units_milli, 10_000);
        assert_eq!(s.positions().unwrap()[0].value.unwrap().1, 58_457);
        assert_eq!(
            s.set_total_units(&h, 10_000).unwrap(),
            TotalUnits::NothingMissing
        );
        assert!(s.set_contribution_units(&a, None).unwrap());
        assert_eq!(s.set_total_units(&h, 2_000).unwrap(), TotalUnits::TooSmall);
        assert_eq!(s.set_total_units("nope", 1).unwrap(), TotalUnits::NoHolding);
    }

    #[test]
    fn an_older_file_never_replaces_a_newer_nav_and_search_finds_by_words() {
        let (_d, mut s) = store();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        let old = "Scheme Code;Scheme Name;Net Asset Value;Date\n120465;Axis Bluechip Fund - Direct Plan - Growth;1.0;01-Dec-2026\n";
        s.apply_schemes(&parse_amfi(old)).unwrap();
        assert_eq!(
            s.latest_nav("120465").unwrap(),
            Some((date(2026, 12, 18), 58_456_700))
        );
        let hits = s.search_schemes("axis direct", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(s.search_schemes("   ", 10).unwrap().is_empty());
        assert!(s.search_schemes("100%", 10).unwrap().is_empty());
    }

    #[test]
    fn linking_later_picks_up_the_cached_nav() {
        let (_d, mut s) = store();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        let h = linked_fund(&s, "120465");
        s.add_contribution(&h, date(2026, 12, 1), 500_000, Some(10_000))
            .unwrap();
        s.relink_nav(&h).unwrap();
        assert!(s.positions().unwrap()[0].value.is_some());
    }

    #[test]
    fn growth_series_carries_values_forward_across_holdings() {
        let (_d, s) = store();
        let a = linked_fund(&s, "");
        let b = linked_fund(&s, "");
        s.add_value(&a, date(2026, 1, 1), 100).unwrap();
        s.add_value(&b, date(2026, 2, 1), 50).unwrap();
        let g = s.growth_series(None).unwrap();
        assert_eq!((g[0].value_minor, g[1].value_minor), (100, 150));
    }

    /// Fund linked to 120465 with 10 units bought on 1 Dec and the 18 Dec NAV applied.
    fn valued_fund(s: &mut Store) -> (String, String) {
        let h = linked_fund(s, "120465");
        let c = s
            .add_contribution(&h, date(2026, 12, 1), 500_000, Some(10_000))
            .unwrap()
            .unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        (h, c)
    }

    fn link(s: &mut Store, id: &str, code: &str) {
        let mut h = s.list_holdings().unwrap().remove(0);
        assert_eq!(h.id, id);
        h.amfi_code = code.into();
        s.update_holding(&h).unwrap();
        s.relink_nav(id).unwrap();
    }

    #[test]
    fn a_typed_value_is_never_overwritten_by_a_nav() {
        let (_d, mut s) = store();
        let (h, _) = valued_fund(&mut s);
        // typed after the NAV row exists, then the same file arrives again
        s.add_value(&h, date(2026, 12, 18), 77_777).unwrap();
        s.apply_schemes(&parse_amfi(SAMPLE)).unwrap();
        s.relink_nav(&h).unwrap();
        let typed = Some((date(2026, 12, 18), 77_777));
        assert_eq!(s.positions().unwrap()[0].value, typed);
        link(&mut s, &h, "");
        assert_eq!(s.positions().unwrap()[0].value, typed);
    }

    #[test]
    fn relinking_or_unlinking_drops_the_old_schemes_values() {
        let (_d, mut s) = store();
        let (h, _) = valued_fund(&mut s);
        link(&mut s, &h, "100002");
        let g = s.growth_series(Some(&h)).unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].date, g[0].value_minor), (date(2026, 12, 19), 500));
        link(&mut s, &h, "");
        assert_eq!(s.positions().unwrap()[0].value, None);
    }

    #[test]
    fn contribution_changes_revalue_at_once() {
        let (_d, mut s) = store();
        let (h, first) = valued_fund(&mut s);
        let second = s
            .add_contribution(&h, date(2026, 12, 2), 500_000, Some(10_000))
            .unwrap()
            .unwrap();
        assert_eq!(s.positions().unwrap()[0].value.unwrap().1, 116_913);
        s.delete_contribution(&second).unwrap();
        assert_eq!(s.positions().unwrap()[0].value.unwrap().1, 58_457);
        // Back-dated without units: the value is unknown, not a false loss.
        let third = s
            .add_contribution(&h, date(2026, 12, 3), 900_000, None)
            .unwrap()
            .unwrap();
        assert_eq!(s.positions().unwrap()[0].value, None);
        s.delete_contribution(&third).unwrap();
        s.delete_contribution(&first).unwrap();
        assert_eq!(s.positions().unwrap()[0].value, None);
    }

    #[test]
    fn growth_ignores_money_added_after_a_funds_last_value() {
        let (_d, mut s) = store();
        let (h, _) = valued_fund(&mut s);
        s.add_contribution(&h, date(2026, 12, 20), 900_000, None)
            .unwrap();
        let other = linked_fund(&s, "");
        s.add_value(&other, date(2026, 12, 21), 100).unwrap();
        let last = s.growth_series(None).unwrap().pop().unwrap();
        assert_eq!(last.invested_minor, 500_000);
    }

    #[test]
    fn restoring_a_backup_does_not_double_nav_values() {
        let (_d, mut s) = store();
        let (h, _) = valued_fund(&mut s);
        let bytes = s.export_workbook().unwrap();
        s.import_workbook(&bytes).unwrap();
        let n: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM invest_value WHERE holding_id=?1 AND deleted=0",
                [&h],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        let (_d2, mut fresh) = store();
        fresh.import_workbook(&bytes).unwrap();
        assert_eq!(fresh.positions().unwrap()[0].value.unwrap().1, 58_457);
        link(&mut fresh, &h, "");
        assert_eq!(fresh.positions().unwrap()[0].value, None);
    }
}
