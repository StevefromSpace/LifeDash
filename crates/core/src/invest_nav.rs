//! Daily mutual-fund NAV from AMFI (`NAVAll.txt`). No network here: the app downloads the text
//! and hands it to [`parse_amfi`] / [`Store::apply_schemes`]. A holding linked to a scheme
//! (`amfi_code`) gets one `invest_value` row per NAV day = units held that day x NAV, so gain,
//! totals and the growth chart all work off the same value rows as hand-entered values.

use jiff::civil::Date;
use rusqlite::{OptionalExtension, Transaction, params};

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
            out.push(Scheme {
                code: code.into(),
                name: name.into(),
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
fn units_on(tx: &Transaction, holding: &str, date: &str) -> Result<Option<i64>, StoreError> {
    let (n, missing, sum): (i64, i64, i64) = tx.query_row(
        "SELECT COUNT(*), COUNT(*) - COUNT(units_milli), COALESCE(SUM(units_milli),0) \
         FROM invest_contrib WHERE holding_id=?1 AND deleted=0 AND date<=?2",
        params![holding, date],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok((n > 0 && missing == 0 && sum > 0).then_some(sum))
}

/// Rewrites the NAV-derived value rows of one linked holding (a value per stored NAV day).
fn revalue(tx: &Transaction, holding: &str, code: &str) -> Result<usize, StoreError> {
    let navs: Vec<(String, i64)> = tx
        .prepare("SELECT date, nav_micro FROM invest_nav WHERE amfi_code=?1 ORDER BY date")?
        .query_map([code], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for (date, nav) in navs {
        let Some(units) = units_on(tx, holding, &date)? else {
            continue;
        };
        let v = value_minor(units, nav);
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM invest_value WHERE holding_id=?1 AND date=?2 AND deleted=0 \
                 ORDER BY id DESC LIMIT 1",
                params![holding, date],
                |r| r.get(0),
            )
            .optional()?;
        match existing {
            Some(id) => tx.execute(
                "UPDATE invest_value SET value_minor=?2 WHERE id=?1",
                params![id, v],
            )?,
            None => tx.execute(
                "INSERT INTO invest_value (id, holding_id, date, value_minor) VALUES (?1,?2,?3,?4)",
                params![uuid::Uuid::now_v7().to_string(), holding, date, v],
            )?,
        };
        n += 1;
    }
    Ok(n)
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
        for (id, code) in &linked {
            valued += usize::from(revalue(&tx, id, code)? > 0);
        }
        tx.commit()?;
        Ok(valued)
    }

    /// Stores the cached latest NAV of a just-linked scheme and revalues that holding.
    pub fn relink_nav(&mut self, holding_id: &str) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let code: Option<String> = tx
            .query_row(
                "SELECT amfi_code FROM invest_holding WHERE id=?1 AND deleted=0",
                [holding_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(code) = code.filter(|c| !c.is_empty()) {
            store_latest_nav(&tx, &code)?;
            revalue(&tx, holding_id, &code)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Schemes whose name contains every word of `query`, shortest names first; at most `limit`.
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
             ORDER BY length(name), name LIMIT {limit}"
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
            for (h, code) in linked_holdings(&tx)? {
                revalue(&tx, &h, &code)?;
            }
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
        for (h, code) in linked_holdings(&tx)? {
            revalue(&tx, &h, &code)?;
        }
        tx.commit()?;
        Ok(TotalUnits::Set)
    }

    /// Invested vs. value per day, from the value rows (one per day a value exists), for one
    /// holding or, with None, the whole portfolio (each holding's latest value carried forward).
    pub fn growth_series(&self, holding: Option<&str>) -> Result<Vec<GrowthPoint>, StoreError> {
        let like = holding.unwrap_or("%");
        let vals: Vec<(String, String, i64)> = self
            .conn
            .prepare(
                "SELECT date, holding_id, value_minor FROM invest_value \
                 WHERE deleted=0 AND holding_id LIKE ?1 ORDER BY date, id",
            )?
            .query_map([like], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let contribs: Vec<(String, String, i64)> = self
            .conn
            .prepare(
                "SELECT date, holding_id, amount_minor FROM invest_contrib \
                 WHERE deleted=0 AND holding_id LIKE ?1 ORDER BY date",
            )?
            .query_map([like], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut dates: Vec<&str> = vals.iter().map(|v| v.0.as_str()).collect();
        dates.dedup();
        let mut latest: std::collections::HashMap<&str, i64> = Default::default();
        let mut vi = 0;
        let mut out = Vec::new();
        for d in dates {
            while vi < vals.len() && vals[vi].0.as_str() <= d {
                latest.insert(vals[vi].1.as_str(), vals[vi].2);
                vi += 1;
            }
            // invested only in holdings that have a value by `d`, so the lines are comparable
            let invested = contribs
                .iter()
                .filter(|c| c.0.as_str() <= d && latest.contains_key(c.1.as_str()))
                .map(|c| c.2)
                .sum();
            out.push(GrowthPoint {
                date: d
                    .parse()
                    .map_err(|_| StoreError::Corrupt(format!("date {d}")))?,
                invested_minor: invested,
                value_minor: latest.values().sum(),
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
120465;INF846K01DP8;-;Axis Bluechip Fund - Direct Plan - Growth;Direct;Growth;58.4567;18-Dec-2026\n\
120466;INF846K01DQ6;-;Axis Bluechip Fund - Regular Plan - Growth;Regular;Growth;N.A.;18-Dec-2026\n\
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
}
