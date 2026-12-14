//! Bank statement PDF import (SBI, Bank of Baroda; layout-driven, not bank-specific).
//!
//! 1. [`pdf_words`] decrypts the PDF and returns each text run with its page position.
//! 2. [`parse`] finds the table header (Date / Narration / Debit / Credit / Balance), groups
//!    runs into transactions, and checks every row against the running balance, so a
//!    misread row fails the import instead of silently storing a wrong amount.

use std::collections::BTreeMap;

use jiff::civil::Date;
use lopdf::{Dictionary, Document, Encoding, Object, content::Content};

use crate::entry::to_minor;
use crate::money::{Direction, StatementLine};

const MAX_DECOMPRESSED: usize = 64 * 1024 * 1024;
const MAX_FORM_DEPTH: u8 = 8;
/// Runs closer than this (pt) vertically are on one line.
const SAME_LINE: f64 = 2.0;
/// Narration lines further than this (pt) from their transaction row are page furniture.
const MAX_NARRATION_GAP: f64 = 40.0;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("couldn't open the PDF (wrong password?): {0}")]
    Pdf(String),
    #[error("this doesn't look like a statement table: {0}")]
    Layout(String),
    #[error(
        "row dated {date} doesn't add up: balance moved {moved} paise but the row says {amount}"
    )]
    Mismatch { date: Date, moved: i64, amount: i64 },
}

impl From<lopdf::Error> for ImportError {
    fn from(e: lopdf::Error) -> Self {
        ImportError::Pdf(e.to_string())
    }
}

/// One text run on a page. `y` grows upwards (PDF space).
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// Balance before the first line (from an "Opening Balance" row or worked back from row 1).
    pub opening_minor: i64,
    pub closing_minor: i64,
    pub from: Date,
    pub to: Date,
    pub lines: Vec<StatementLine>,
}

// ---------------------------------------------------------------- PDF → words

type Matrix = [f64; 6];
const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a` then `b` (PDF row-vector convention: p' = p × a × b).
fn mul(a: &Matrix, b: &Matrix) -> Matrix {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn num(o: &Object) -> f64 {
    o.as_float_f64()
        .ok()
        .or_else(|| o.as_i64().ok().map(|i| i as f64))
        .unwrap_or(0.0)
}

fn matrix(ops: &[Object]) -> Option<Matrix> {
    (ops.len() == 6).then(|| {
        let v: Vec<f64> = ops.iter().map(num).collect();
        [v[0], v[1], v[2], v[3], v[4], v[5]]
    })
}

struct Walker<'a> {
    doc: &'a Document,
    page: u32,
    out: Vec<Word>,
    /// True while text shown since the last positioning op should join the previous run.
    joined: bool,
}

impl<'a> Walker<'a> {
    fn dict(&self, o: &'a Object) -> Option<&'a Dictionary> {
        self.doc.dereference(o).ok()?.1.as_dict().ok()
    }

    fn fonts(&self, res: Option<&'a Dictionary>) -> BTreeMap<Vec<u8>, Encoding<'a>> {
        let Some(fonts) = res
            .and_then(|r| r.get(b"Font").ok())
            .and_then(|f| self.dict(f))
        else {
            return BTreeMap::new();
        };
        fonts
            .iter()
            .filter_map(|(name, f)| {
                let enc = self
                    .dict(f)?
                    .get_font_encoding_with_limit(self.doc, MAX_DECOMPRESSED)
                    .ok()?;
                Some((name.clone(), enc))
            })
            .collect()
    }

    fn show(&mut self, enc: Option<&Encoding>, bytes: &[u8], at: (f64, f64)) {
        let text = match enc {
            Some(e) => Document::decode_text(e, bytes).unwrap_or_default(),
            None => String::from_utf8_lossy(bytes).into_owned(),
        };
        if self.joined
            && let Some(last) = self.out.last_mut()
        {
            last.text.push_str(&text);
            return;
        }
        self.joined = true;
        self.out.push(Word {
            page: self.page,
            x: at.0,
            y: at.1,
            text,
        });
    }

    fn run(&mut self, content: &[u8], res: Option<&'a Dictionary>, ctm0: Matrix, depth: u8) {
        let Ok(content) = Content::decode(content) else {
            return;
        };
        let fonts = self.fonts(res);
        let (mut ctm, mut stack) = (ctm0, Vec::new());
        let (mut tm, mut tlm, mut leading) = (IDENTITY, IDENTITY, 0.0);
        let mut font: Option<Vec<u8>> = None;
        for op in &content.operations {
            let o = &op.operands;
            let mut moved = true;
            match op.operator.as_str() {
                "q" => stack.push(ctm),
                "Q" => ctm = stack.pop().unwrap_or(ctm0),
                "cm" => {
                    if let Some(m) = matrix(o) {
                        ctm = mul(&m, &ctm);
                    }
                }
                "BT" => (tm, tlm) = (IDENTITY, IDENTITY),
                "Tm" => {
                    if let Some(m) = matrix(o) {
                        (tm, tlm) = (m, m);
                    }
                }
                "Td" | "TD" if o.len() == 2 => {
                    let (tx, ty) = (num(&o[0]), num(&o[1]));
                    if op.operator == "TD" {
                        leading = -ty;
                    }
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, tx, ty], &tlm);
                    tm = tlm;
                }
                "TL" if o.len() == 1 => leading = num(&o[0]),
                "T*" => {
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &tlm);
                    tm = tlm;
                }
                "Tf" => {
                    font = o.first().and_then(|f| f.as_name().ok()).map(<[u8]>::to_vec);
                    moved = false;
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    if matches!(op.operator.as_str(), "'" | "\"") {
                        tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -leading], &tlm);
                        tm = tlm;
                        self.joined = false;
                    }
                    let p = mul(&tm, &ctm);
                    let enc = font.as_ref().and_then(|f| fonts.get(f));
                    let mut bytes = Vec::new();
                    for item in o.iter().flat_map(|x| {
                        x.as_array()
                            .map(|a| a.iter().collect())
                            .unwrap_or_else(|_| vec![x])
                    }) {
                        match item {
                            Object::String(s, _) => bytes.extend_from_slice(s),
                            // A big negative kern is a visual space between words.
                            n if num(n) < -200.0 => bytes.push(b' '),
                            _ => {}
                        }
                    }
                    self.show(enc, &bytes, (p[4], p[5]));
                    moved = false;
                }
                "Do" if depth < MAX_FORM_DEPTH => {
                    let form = o
                        .first()
                        .and_then(|n| n.as_name().ok())
                        .and_then(|n| {
                            let xo = self.dict(res?.get(b"XObject").ok()?)?;
                            self.doc
                                .dereference(xo.get(n).ok()?)
                                .ok()?
                                .1
                                .as_stream()
                                .ok()
                        })
                        .filter(|s| {
                            s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form")
                        });
                    if let Some(s) = form {
                        let m = s
                            .dict
                            .get(b"Matrix")
                            .ok()
                            .and_then(|m| m.as_array().ok())
                            .and_then(|a| matrix(a))
                            .unwrap_or(IDENTITY);
                        let r = s
                            .dict
                            .get(b"Resources")
                            .ok()
                            .and_then(|r| self.dict(r))
                            .or(res);
                        if let Ok(data) = s
                            .decompressed_content_with_limit(MAX_DECOMPRESSED)
                            .or_else(|_| Ok::<_, ()>(s.content.clone()))
                        {
                            self.joined = false;
                            self.run(&data, r, mul(&m, &ctm), depth + 1);
                        }
                    }
                }
                _ => moved = false,
            }
            if moved {
                self.joined = false;
            }
        }
    }
}

/// Every text run of the document, page by page. `password` may be empty.
pub fn pdf_words(pdf: &[u8], password: &str) -> Result<Vec<Word>, ImportError> {
    let doc = Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password))?;
    let mut w = Walker {
        doc: &doc,
        page: 0,
        out: Vec::new(),
        joined: false,
    };
    for (n, id) in doc.get_pages() {
        w.page = n;
        w.joined = false;
        let content = doc.get_page_content_with_limit(id, MAX_DECOMPRESSED)?;
        let res = doc.get_page_resources(id)?.0;
        w.run(&content, res, IDENTITY, 0);
    }
    let mut out = w.out;
    for word in &mut out {
        word.text = word.text.trim().to_string();
    }
    out.retain(|w| !w.text.is_empty());
    // Some generators (Kerala Gramin Bank) paint every word twice at the same spot.
    let mut seen = std::collections::HashSet::new();
    out.retain(|w| {
        seen.insert((
            w.page,
            (w.x * 10.0) as i64,
            (w.y * 10.0) as i64,
            w.text.clone(),
        ))
    });
    Ok(out)
}

// ---------------------------------------------------------------- words → lines

fn date(s: &str) -> Option<Date> {
    let p: Vec<&str> = s.split(['-', '/']).collect();
    if p.len() != 3 || p[2].len() != 4 {
        return None;
    }
    Date::new(p[2].parse().ok()?, p[1].parse().ok()?, p[0].parse().ok()?).ok()
}

/// "10,700.00" → 1070000. Requires two decimals so branch codes and refs never count.
fn amount(s: &str) -> Option<i64> {
    // BoB glues the balance side on: "4274.51Cr".
    let s = s
        .trim_end_matches(['C', 'D', 'R', 'r'])
        .trim()
        .replace(',', "");
    let (_, frac) = s.split_once('.')?;
    (frac.len() == 2).then(|| to_minor(&s)).flatten()
}

/// First run of exactly 12 digits: the UPI/IMPS reference (RRN).
fn rrn(s: &str) -> Option<String> {
    s.split(|c: char| !c.is_ascii_digit())
        .find(|r| r.len() == 12)
        .map(str::to_string)
}

struct Header {
    debit_x: f64,
    credit_x: f64,
    /// Narration text lies left of this.
    text_end: f64,
}

fn header(row: &[&Word]) -> Option<Header> {
    let find = |keys: &[&str]| {
        row.iter()
            .find(|w| keys.iter().any(|k| w.text.to_uppercase().contains(k)))
            .map(|w| w.x)
    };
    let balance = find(&["BALANCE"])?;
    let debit_x = find(&["DEBIT", "WITHDRAWAL"])?;
    let credit_x = find(&["CREDIT", "DEPOSIT"])?;
    let narr = find(&["DESCRIPTION", "NARRATION", "PARTICULARS"])?;
    let text_end = row
        .iter()
        .map(|w| w.x)
        .filter(|&x| x > narr + 1.0)
        .fold(balance, f64::min);
    Some(Header {
        debit_x,
        credit_x,
        text_end,
    })
}

struct Row {
    page: u32,
    y: f64,
    date: Option<Date>,
    /// (x, paise), left to right.
    amounts: Vec<(f64, i64)>,
    text: Vec<String>,
}

fn rows(words: &[Word]) -> (Option<Header>, Vec<Row>) {
    let mut sorted: Vec<&Word> = words.iter().collect();
    sorted.sort_by(|a, b| a.page.cmp(&b.page).then(b.y.total_cmp(&a.y)));
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in sorted {
        match lines.last_mut() {
            Some(l) if l[0].page == w.page && (l[0].y - w.y).abs() < SAME_LINE => l.push(w),
            _ => lines.push(vec![w]),
        }
    }
    let mut head: Option<Header> = None;
    let mut out = Vec::new();
    let mut table_page = 0;
    for mut line in lines {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        if let Some(h) = header(&line) {
            head = Some(h);
            table_page = line[0].page;
            continue;
        }
        let Some(h) = &head else { continue };
        if line[0].page < table_page {
            continue;
        }
        let mut row = Row {
            page: line[0].page,
            y: line[0].y,
            date: None,
            amounts: Vec::new(),
            text: Vec::new(),
        };
        for w in line {
            if let Some(a) = amount(&w.text) {
                row.amounts.push((w.x, a));
            } else if row.date.is_none() && row.text.is_empty() && date(&w.text).is_some() {
                row.date = date(&w.text);
            } else if date(&w.text).is_some()
                || matches!(w.text.as_str(), "Cr" | "Dr" | "CR" | "DR")
            {
                // value date / balance suffix
            } else if w.x < h.text_end {
                row.text.push(w.text.clone());
            }
        }
        out.push(row);
    }
    (head, out)
}

/// Bank code (first 4 letters of the IFSC) of the statement's own account. The account
/// block sits above the table, so the first IFSC in reading order is ours, not a payee's.
pub fn bank_code(words: &[Word]) -> Option<String> {
    let mut sorted: Vec<&Word> = words.iter().collect();
    sorted.sort_by(|a, b| {
        a.page
            .cmp(&b.page)
            .then(b.y.total_cmp(&a.y))
            .then(a.x.total_cmp(&b.x))
    });
    let ifsc = sorted.iter().find_map(|w| {
        let t = w.text.as_bytes();
        t.windows(11)
            .find(|c| {
                c[..4].iter().all(u8::is_ascii_uppercase)
                    && c[4] == b'0'
                    && c[5..].iter().all(u8::is_ascii_alphanumeric)
            })
            .map(|c| String::from_utf8_lossy(&c[..4]).into_owned())
    });
    // SBI's PDF prints no IFSC, only the bank's name.
    ifsc.or_else(|| {
        sorted.iter().find_map(|w| {
            let t = w.text.to_uppercase();
            [
                ("STATE BANK OF INDIA", "SBIN"),
                ("BANK OF BARODA", "BARB"),
                ("KERALA GRAMIN", "KLGB"),
            ]
            .iter()
            .find(|(name, _)| t.contains(name))
            .map(|(_, code)| (*code).to_string())
        })
    })
}

/// Does an account the owner named `account` plausibly belong to bank `code`?
/// Unknown codes pass: other banks are not blocked, just not checked.
pub fn account_fits_bank(account: &str, code: &str) -> bool {
    let a = account.to_uppercase();
    let names: &[&str] = match code {
        "SBIN" => &["SBI", "STATE BANK"],
        "BARB" => &["BARODA", "BOB"],
        "KLGB" => &["GRAMIN", "KGB", "KERALA"],
        _ => return true,
    };
    names.iter().any(|n| a.contains(n))
}

/// Human name for the bank codes we check.
pub fn bank_name(code: &str) -> &str {
    match code {
        "SBIN" => "SBI",
        "BARB" => "Bank of Baroda",
        "KLGB" => "Kerala Gramin Bank",
        c => c,
    }
}

/// Turn the words of one statement into lines for `account`, checked against the balances.
pub fn parse(words: &[Word], account: &str) -> Result<Statement, ImportError> {
    let (head, rows) = rows(words);
    let h = head.ok_or_else(|| {
        ImportError::Layout("no Date/Narration/Debit/Credit/Balance header".into())
    })?;

    // Transaction rows carry a date and a balance; other rows are narration continuations.
    struct Tx {
        page: u32,
        y: f64,
        date: Date,
        amounts: Vec<(f64, i64)>,
        text: Vec<String>,
        inline_text: bool,
    }
    let mut txs: Vec<Tx> = Vec::new();
    let mut loose: Vec<Row> = Vec::new();
    for r in rows {
        match r.date {
            Some(date) if !r.amounts.is_empty() => txs.push(Tx {
                page: r.page,
                y: r.y,
                date,
                inline_text: !r.text.is_empty(),
                amounts: r.amounts,
                text: r.text,
            }),
            _ if r.amounts.is_empty() && !r.text.is_empty() => loose.push(r),
            _ => {}
        }
    }
    // SBI puts the narration on and below the dated row; BoB wraps it around the row.
    for r in loose {
        let near = txs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.page == r.page)
            .filter(|(_, t)| if t.inline_text { r.y < t.y } else { true })
            .map(|(i, t)| (i, (t.y - r.y).abs()))
            .filter(|&(_, d)| d <= MAX_NARRATION_GAP)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near {
            txs[i].text.push(r.text.join(" "));
        }
    }
    // Rows were built top-down per page, so narration order is kept by y.
    let mut prev: Option<i64> = None;
    let mut opening = None;
    let mut lines = Vec::new();
    for t in txs {
        let narration = t.text.join(" ");
        let &(_, balance) = t
            .amounts
            .last()
            .ok_or_else(|| ImportError::Layout("row without balance".into()))?;
        if t.amounts.len() == 1 {
            if narration.to_lowercase().contains("opening") {
                opening = Some(balance);
                prev = Some(balance);
            }
            continue;
        }
        let (x, amt) = t.amounts[t.amounts.len() - 2];
        let by_column = if (x - h.debit_x).abs() < (x - h.credit_x).abs() {
            Direction::Debit
        } else {
            Direction::Credit
        };
        let direction = match prev {
            Some(p) => {
                let moved = balance - p;
                let d = if moved < 0 {
                    Direction::Debit
                } else {
                    Direction::Credit
                };
                if moved.abs() != amt || d != by_column {
                    return Err(ImportError::Mismatch {
                        date: t.date,
                        moved,
                        amount: amt,
                    });
                }
                d
            }
            None => {
                opening = Some(match by_column {
                    Direction::Debit => balance + amt,
                    Direction::Credit => balance - amt,
                });
                by_column
            }
        };
        prev = Some(balance);
        lines.push(StatementLine {
            account: account.to_string(),
            date: t.date,
            amount_minor: amt,
            currency: "INR".into(),
            direction,
            rrn: rrn(&narration),
            narration,
        });
    }
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return Err(ImportError::Layout("no transactions found".into()));
    };
    Ok(Statement {
        opening_minor: opening.unwrap_or(0),
        closing_minor: prev.unwrap_or(0),
        from: first.date,
        to: last.date,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(page: u32, x: f64, y: f64, t: &str) -> Word {
        Word {
            page,
            x,
            y,
            text: t.into(),
        }
    }

    fn header_row(y: f64) -> Vec<Word> {
        vec![
            w(1, 40.0, y, "Txn Date"),
            w(1, 240.0, y, "Description"),
            w(1, 384.0, y, "Debit"),
            w(1, 447.0, y, "Credit"),
            w(1, 509.0, y, "Balance"),
        ]
    }

    #[test]
    fn bank_code_prefers_own_ifsc_over_payee() {
        // Own account block on top of page 1, a payee's IFSC lower down.
        let ws = vec![
            w(1, 40.0, 700.0, "IFSC: KLGB0040123"),
            w(1, 40.0, 300.0, "UPI/SBIN0001234/x"),
        ];
        assert_eq!(bank_code(&ws).as_deref(), Some("KLGB"));
        assert_eq!(
            bank_code(&[w(
                1,
                40.0,
                700.0,
                "Thank you for banking with State Bank of India"
            )])
            .as_deref(),
            Some("SBIN")
        );
        assert_eq!(bank_code(&[w(1, 40.0, 700.0, "hello")]), None);
        assert!(account_fits_bank("Kerala Gramin Bank", "KLGB"));
        assert!(!account_fits_bank("SBI", "KLGB"));
        assert!(account_fits_bank("BoB savings", "BARB"));
        assert!(account_fits_bank("Anything", "HDFC"));
    }

    /// SBI shape: narration starts on the dated row and continues below it.
    #[test]
    fn sbi_layout_checks_running_balance() {
        let mut ws = header_row(500.0);
        ws.extend([
            w(1, 38.0, 480.0, "01-09-2026"),
            w(1, 103.0, 480.0, "01-09-2026"),
            w(1, 169.0, 480.0, "DEP TFR UPI/CR/123456789012/JIM"),
            w(1, 430.0, 480.0, "10,700.00"),
            w(1, 496.0, 480.0, "17,333.34"),
            w(1, 169.0, 470.0, "JOHN/SBIN"),
            w(1, 38.0, 446.0, "02-09-2026"),
            w(1, 169.0, 446.0, "WDL TFR UPI/DR/999988887777/HOTEL"),
            w(1, 365.0, 446.0, "140.00"),
            w(1, 496.0, 446.0, "17,193.34"),
            w(1, 169.0, 436.0, "AONE"),
            w(1, 300.0, 100.0, "Branch 71118 footer"),
        ]);
        let s = parse(&ws, "SBI").unwrap();
        assert_eq!(s.opening_minor, 663_334);
        assert_eq!(s.closing_minor, 1_719_334);
        assert_eq!(s.lines.len(), 2);
        assert_eq!(s.lines[0].direction, Direction::Credit);
        assert_eq!(s.lines[0].rrn.as_deref(), Some("123456789012"));
        assert_eq!(
            s.lines[0].narration,
            "DEP TFR UPI/CR/123456789012/JIM JOHN/SBIN"
        );
        assert_eq!(s.lines[1].direction, Direction::Debit);
        assert_eq!(
            s.lines[1].narration,
            "WDL TFR UPI/DR/999988887777/HOTEL AONE"
        );
    }

    /// BoB shape: date row has only numbers, narration wraps above and below; opening row.
    #[test]
    fn bob_layout_with_opening_row() {
        let ws = vec![
            w(1, 43.0, 500.0, "DATE"),
            w(1, 141.0, 500.0, "NARRATION"),
            w(1, 252.0, 500.0, "CHQ.NO."),
            w(1, 308.0, 500.0, "WITHDRAWAL (DR)"),
            w(1, 423.0, 500.0, "DEPOSIT (CR)"),
            w(1, 530.0, 500.0, "BALANCE"),
            w(1, 33.0, 487.0, "01-11-2026"),
            w(1, 80.0, 487.0, "Opening Balance"),
            w(1, 527.0, 487.0, "4274.51"),
            w(1, 557.0, 487.0, "Cr"),
            w(1, 80.0, 474.0, "UPI/111122223333/12:11:17/UPI/paytmqr"),
            w(1, 33.0, 469.0, "01-11-2026"),
            w(1, 354.0, 469.0, "203.00"),
            w(1, 527.0, 469.0, "4071.51"),
            w(1, 557.0, 469.0, "Cr"),
            w(1, 80.0, 464.0, "e@ptys/"),
            w(1, 80.0, 454.0, "UPI/444455556666/18:46:37/UPI/johan"),
            w(1, 33.0, 449.0, "04-11-2026"),
            w(1, 439.0, 449.0, "11650.00"),
            w(1, 523.0, 449.0, "15721.51"),
            w(1, 80.0, 444.0, "972006-"),
        ];
        let s = parse(&ws, "BoB").unwrap();
        assert_eq!(s.opening_minor, 427_451);
        assert_eq!(s.lines.len(), 2);
        assert_eq!(
            s.lines[0].narration,
            "UPI/111122223333/12:11:17/UPI/paytmqr e@ptys/"
        );
        assert_eq!(
            (s.lines[0].direction, s.lines[0].amount_minor),
            (Direction::Debit, 20_300)
        );
        assert_eq!(s.lines[1].direction, Direction::Credit);
        assert_eq!(s.closing_minor, 1_572_151);
    }

    #[test]
    fn wrong_balance_fails_instead_of_guessing() {
        let mut ws = header_row(500.0);
        ws.extend([
            w(1, 38.0, 480.0, "01-09-2026"),
            w(1, 169.0, 480.0, "A"),
            w(1, 365.0, 480.0, "100.00"),
            w(1, 496.0, 480.0, "900.00"),
            w(1, 38.0, 460.0, "02-09-2026"),
            w(1, 169.0, 460.0, "B"),
            w(1, 365.0, 460.0, "100.00"),
            w(1, 496.0, 460.0, "850.00"),
        ]);
        assert!(matches!(
            parse(&ws, "SBI"),
            Err(ImportError::Mismatch { .. })
        ));
    }

    #[test]
    fn amounts_need_two_decimals() {
        assert_eq!(amount("1,000.00"), Some(100_000));
        assert_eq!(amount("71118"), None);
        assert_eq!(amount("2.5"), None);
        assert_eq!(amount("4274.51Cr"), Some(427_451));
    }

    /// Real statements live in samples/ (gitignored). Run with:
    /// LIFEDASH_SAMPLE=path LIFEDASH_SAMPLE_PW=pw cargo test -p lifedash-core real_sample -- --ignored --nocapture
    #[test]
    #[ignore = "needs a private statement PDF"]
    fn real_sample() {
        let path = std::env::var("LIFEDASH_SAMPLE").unwrap();
        let pw = std::env::var("LIFEDASH_SAMPLE_PW").unwrap_or_default();
        let words = pdf_words(&std::fs::read(path).unwrap(), &pw).unwrap();
        if std::env::var("LIFEDASH_DEBUG").is_ok() {
            // Shape only: no narration text is printed.
            for w in &words {
                let kind = if amount(&w.text).is_some() {
                    "AMT"
                } else if date(&w.text).is_some() {
                    "DATE"
                } else if header(&[w]).is_some()
                    || [
                        "DEBIT",
                        "CREDIT",
                        "DEPOSIT",
                        "WITHDRAWAL",
                        "BALANCE",
                        "DATE",
                        "NARRATION",
                        "DESCRIPTION",
                    ]
                    .iter()
                    .any(|k| w.text.to_uppercase().contains(k))
                {
                    "HEAD"
                } else {
                    "txt"
                };
                println!("p{} x{:.0} y{:.0} {kind}", w.page, w.x, w.y);
            }
        }
        println!("bank code {:?}", bank_code(&words));
        let s = parse(&words, "X").unwrap();
        let (dr, cr): (Vec<_>, Vec<_>) = s
            .lines
            .iter()
            .partition(|l| l.direction == Direction::Debit);
        println!(
            "{} lines {}..{} opening {} closing {} debits {} credits {} with rrn {}",
            s.lines.len(),
            s.from,
            s.to,
            s.opening_minor,
            s.closing_minor,
            dr.len(),
            cr.len(),
            s.lines.iter().filter(|l| l.rrn.is_some()).count()
        );
    }
}
