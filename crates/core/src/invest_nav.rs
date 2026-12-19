//! AMFI NAV support: pure parser for `NAVAll.txt`, scheme search cache and linked-NAV storage.
//! NAV is fixed-point `nav_micro` = rupees x 10^6. No floats.

use jiff::civil::Date;
use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

pub const NAV_SCALE: i64 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavRow {
    pub code: String,
    pub isin: String,
    pub name: String,
    pub nav: Option<(Date, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scheme {
    pub code: String,
    pub name: String,
    pub isin: String,
}

/// "12.3456" -> 12345600. Rejects signs, junk and zero.
fn parse_nav(s: &str) -> Option<i64> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(frac) {
        return None;
    }
    let mut frac6: String = frac.chars().take(6).collect();
    while frac6.len() < 6 {
        frac6.push('0');
    }
    let v = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(NAV_SCALE)?
        .checked_add(frac6.parse::<i64>().ok()?)?;
    (v > 0).then_some(v)
}

/// "12-Dec-2026" -> date.
fn parse_amfi_date(s: &str) -> Option<Date> {
    let mut it = s.split('-');
    let (d, m, y) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() {
        return None;
    }
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month = MONTHS.iter().position(|x| x.eq_ignore_ascii_case(m))? as i8 + 1;
    Date::new(y.parse().ok()?, month, d.parse().ok()?).ok()
}

/// Parse the whole NAVAll file. Header, section-title and blank lines are skipped; a row with a
/// bad or `N.A.` NAV is kept (so it is still searchable) with `nav: None`.
pub fn parse_navall(text: &str) -> Vec<NavRow> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(';').map(str::trim).collect();
            if f.len() < 6 || f[0].is_empty() || !f[0].bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let isin = [f[1], f[2]]
                .into_iter()
                .find(|s| s.len() > 1 && *s != "-")
                .unwrap_or("");
            let nav = parse_nav(f[4])
                .zip(parse_amfi_date(f[5]))
                .map(|(n, d)| (d, n));
            Some(NavRow {
                code: f[0].to_string(),
                isin: isin.to_string(),
                name: f[3].to_string(),
                nav,
            })
        })
        .collect()
}

/// units_milli x nav_micro -> paise, rounded half-up (units/1000 x nav/10^6 x 100).
pub fn value_minor(units_milli: i64, nav_micro: i64) -> Option<i64> {
    let v = (units_milli as i128 * nav_micro as i128 + 5_000_000) / 10_000_000;
    i64::try_from(v).ok()
}

impl Store {
    /// Link a holding to an AMFI scheme code (`None` unlinks). Returns false if no such holding.
    pub fn set_amfi_code(&self, holding_id: &str, code: Option<&str>) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "UPDATE invest_holding SET amfi_code=?2 WHERE id=?1 AND deleted=0",
            params![holding_id, code],
        )?;
        Ok(n > 0)
    }

    pub fn linked_codes(&self) -> Result<Vec<String>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT amfi_code FROM invest_holding WHERE deleted=0 AND amfi_code IS NOT NULL",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Replace the search cache and store NAVs for linked schemes only. An empty parse is refused
    /// so a broken download never wipes the cache. Returns the number of NAVs stored.
    pub fn apply_nav_file(&mut self, rows: &[NavRow]) -> Result<usize, StoreError> {
        if rows.is_empty() {
            return Ok(0);
        }
        let linked = self.linked_codes()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM amfi_scheme", [])?;
        let mut stored = 0;
        {
            let mut ins = tx.prepare(
                "INSERT OR REPLACE INTO amfi_scheme(scheme_code,name,isin) VALUES (?1,?2,?3)",
            )?;
            let mut nav = tx.prepare(
                "INSERT OR REPLACE INTO invest_nav(scheme_code,date,nav_micro) VALUES (?1,?2,?3)",
            )?;
            for r in rows {
                ins.execute(params![r.code, r.name, r.isin])?;
                if let (Some((d, n)), true) = (r.nav, linked.contains(&r.code)) {
                    nav.execute(params![r.code, d.to_string(), n])?;
                    stored += 1;
                }
            }
        }
        tx.commit()?;
        Ok(stored)
    }

    /// Case-insensitive search; every word must appear in name, ISIN or code.
    pub fn search_schemes(&self, q: &str, limit: usize) -> Result<Vec<Scheme>, StoreError> {
        let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Ok(vec![]);
        }
        let cond = (1..=words.len())
            .map(|i| format!("instr(lower(name||' '||isin||' '||scheme_code), ?{i}) > 0"))
            .collect::<Vec<_>>()
            .join(" AND ");
        let sql = format!(
            "SELECT scheme_code,name,isin FROM amfi_scheme WHERE {cond} ORDER BY name LIMIT {}",
            limit.min(100)
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(words.iter()), |r| {
            Ok(Scheme {
                code: r.get(0)?,
                name: r.get(1)?,
                isin: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn latest_nav(&self, code: &str) -> Result<Option<(Date, i64)>, StoreError> {
        let r: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT date, nav_micro FROM invest_nav WHERE scheme_code=?1 ORDER BY date DESC LIMIT 1",
                [code],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        r.map(|(d, n)| {
            d.parse::<Date>()
                .map(|d| (d, n))
                .map_err(|_| StoreError::Corrupt(format!("nav date {d}")))
        })
        .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    const FIXTURE: &str = "Scheme Code;ISIN Div Payout/ ISIN Growth;ISIN Div Reinvestment;Scheme Name;Net Asset Value;Date\r\n\
\r\n\
Open Ended Schemes(Equity Scheme - Large Cap Fund)\r\n\
\r\n\
Aditya Birla Sun Life Mutual Fund\r\n\
\r\n\
100033;INF209K01157;-;Aditya Birla Sun Life Frontline Equity Fund - Growth;412.3;12-Dec-2026\r\n\
119551;INF209KA12Z1;INF209KA13Z9;Aditya Birla Sun Life Banking & PSU Debt Fund - Direct Plan;N.A.;12-Dec-2026\r\n\
120503;INF846K01EW2;-;Axis Midcap Fund - Direct Plan - Growth;99.12345678;11-Dec-2026\r\n\
garbage;a;b;c;d;e\r\n\
12345;x;y;Bad Date;10.5;99-Zzz-2026\r\n";

    #[test]
    fn parses_rows_and_skips_junk() {
        let rows = parse_navall(FIXTURE);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].code, "100033");
        assert_eq!(rows[0].isin, "INF209K01157");
        assert_eq!(rows[0].nav, Some((date(2026, 12, 12), 412_300_000)));
        assert_eq!(rows[1].nav, None); // N.A.
        assert_eq!(rows[1].isin, "INF209KA12Z1");
        assert_eq!(rows[2].nav, Some((date(2026, 12, 11), 99_123_456))); // truncated to 6 dp
        assert_eq!(rows[3].nav, None); // bad date
    }

    #[test]
    fn nav_and_value_math() {
        assert_eq!(parse_nav("0"), None);
        assert_eq!(parse_nav("-1.5"), None);
        assert_eq!(parse_nav("10"), Some(10_000_000));
        // 123.456 units x 412.3 = 50,900.9088 -> 5,090,091 paise
        assert_eq!(value_minor(123_456, 412_300_000), Some(5_090_091));
    }

    #[test]
    fn search_link_and_store_only_linked() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("t.db"), "pw").unwrap();
        let rows = parse_navall(FIXTURE);
        assert_eq!(s.apply_nav_file(&[]).unwrap(), 0);
        assert_eq!(s.apply_nav_file(&rows).unwrap(), 0); // nothing linked yet
        assert_eq!(s.latest_nav("120503").unwrap(), None);
        let hits = s.search_schemes("axis MIDCAP", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].code, "120503");
        assert_eq!(s.search_schemes("inf209k01157", 10).unwrap().len(), 1);
        assert!(s.search_schemes("  ", 10).unwrap().is_empty());
        // an empty/failed parse must not wipe the cache
        s.apply_nav_file(&[]).unwrap();
        assert_eq!(s.search_schemes("axis", 10).unwrap().len(), 1);
    }
}
