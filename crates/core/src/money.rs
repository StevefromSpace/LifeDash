use jiff::civil::Date;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Debit,
    Credit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Sms,
    Statement,
    /// Typed in by the owner (quick entry).
    Manual,
    /// Legacy value kept so old rows still parse; nothing writes it any more.
    Sheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Seen only in an SMS so far.
    Provisional,
    /// Backed by a bank statement line.
    Confirmed,
    /// SMS with no statement match inside a covered period (reversal, failed UPI...).
    NeedsReview,
}

/// Money is always integer minor units (paise) plus an ISO currency code; never floats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Txn {
    /// UUID v7 string; stable across devices for sync.
    pub id: String,
    pub account: String,
    pub date: Date,
    pub amount_minor: i64,
    pub currency: String,
    pub direction: Direction,
    /// UPI reference / RRN when the bank provides one.
    pub rrn: Option<String>,
    pub narration: String,
    pub category: Option<String>,
    pub notes: Option<String>,
    pub source: Source,
    pub status: Status,
    /// Dedupe key of the statement line this txn is backed by.
    pub line_key: Option<String>,
}

/// One parsed line from a bank statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementLine {
    pub account: String,
    pub date: Date,
    pub amount_minor: i64,
    pub currency: String,
    pub direction: Direction,
    pub rrn: Option<String>,
    pub narration: String,
}

impl StatementLine {
    /// Stable key so re-importing the same statement is a no-op.
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}|{:?}|{}",
            self.account, self.date, self.amount_minor, self.direction, self.narration
        )
    }
}
