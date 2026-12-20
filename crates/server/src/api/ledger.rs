//! Money extensions: categories/aliases, accounts, transfers, budgets, year summary, entry edit,
//! and the Today-screen summary. Core logic: crates/core/src/ledger.rs.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::{
    entry,
    ledger::{self, EntryUpdate, LedgerError},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/txns/{id}/update", post(update_entry))
        .route("/api/money/categories", get(categories).post(add_category))
        .route("/api/money/categories/rename", post(rename_category))
        .route("/api/money/categories/delete", post(delete_category))
        .route("/api/money/aliases", post(add_alias))
        .route("/api/money/aliases/delete", post(delete_alias))
        .route("/api/money/rules", get(rules).post(add_rule))
        .route("/api/money/rules/delete", post(delete_rule))
        .route("/api/money/income-sources", get(income_sources))
        .route("/api/money/accounts", get(accounts).post(add_account))
        .route("/api/money/accounts/opening", post(set_opening))
        .route("/api/money/accounts/savings", post(set_savings))
        .route("/api/money/accounts/balance", post(set_balance))
        .route("/api/money/accounts/rename", post(rename_account))
        .route("/api/money/accounts/delete", post(delete_account))
        .route("/api/money/transfers", get(transfers).post(add_transfer))
        .route("/api/money/transfers/{id}/delete", post(delete_transfer))
        .route("/api/money/budgets", get(budgets).post(set_budget))
        .route("/api/money/year", get(year).post(set_carry))
        .route("/api/money/summary", get(summary))
}

impl From<LedgerError> for ApiError {
    fn from(e: LedgerError) -> Self {
        match e {
            LedgerError::Bad(m) => Self::new(StatusCode::BAD_REQUEST, m),
            LedgerError::NotFound => Self::new(StatusCode::NOT_FOUND, "no such entry"),
            LedgerError::Store(e) => e.into(),
        }
    }
}

pub(super) fn amount(s: &str) -> Result<i64, ApiError> {
    entry::to_minor(s.trim()).ok_or_else(|| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "amount like 198 or 198.50, no signs",
        )
    })
}

/// "YYYY-MM", validated by parsing its first day.
pub(super) fn month_ok(m: &str) -> Result<(i32, usize), ApiError> {
    let d: Date = format!("{m}-01")
        .parse()
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "month must be YYYY-MM"))?;
    Ok((i32::from(d.year()), usize::try_from(d.month()).unwrap_or(1)))
}

/// Paise as "â‚¹1,23,456" (whole rupees, Indian digit grouping).
pub(super) fn fmt_inr(minor: i64) -> String {
    let rupees = minor.unsigned_abs() / 100;
    let digits = rupees.to_string();
    let (head, last3) = digits.split_at(digits.len().saturating_sub(3));
    let mut out = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i) % 2 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !head.is_empty() {
        out.push(',');
    }
    out.push_str(last3);
    let paise = minor.unsigned_abs() % 100;
    let paise = if paise == 0 {
        String::new()
    } else {
        format!(".{paise:02}")
    };
    format!("{}\u{20B9}{out}{paise}", if minor < 0 { "-" } else { "" })
}

#[derive(Deserialize)]
struct UpdateReq {
    date: Date,
    amount: String,
    category: String,
    account: String,
    note: Option<String>,
    income_source: Option<String>,
}

async fn update_entry(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<UpdateReq>,
) -> Result<Json<Value>, ApiError> {
    let u = EntryUpdate {
        date: r.date,
        amount_minor: amount(&r.amount)?,
        category: r.category,
        account: r.account,
        note: r.note,
        income_source: r.income_source,
    };
    with_store(&st, move |s| {
        s.update_entry(&id, &u)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

async fn categories(State(st): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, |s| {
        Ok(s.categories()?
            .into_iter()
            .map(|c| json!({ "name": c.name, "aliases": c.aliases }))
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct CategoryReq {
    name: String,
}

async fn add_category(
    State(st): State<AppState>,
    Json(r): Json<CategoryReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.add_category(&r.name)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct RenameCatReq {
    old: String,
    new: String,
}

async fn rename_category(
    State(st): State<AppState>,
    Json(r): Json<RenameCatReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.rename_category(&r.old, &r.new)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

async fn delete_category(
    State(st): State<AppState>,
    Json(r): Json<CategoryReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_category(&r.name)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct AliasReq {
    alias: String,
    category: String,
}

async fn add_alias(
    State(st): State<AppState>,
    Json(r): Json<AliasReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.add_alias(&r.alias, &r.category)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct RuleReq {
    pattern: String,
    #[serde(default)]
    category: String,
}

async fn rules(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    with_store(&st, |s| {
        let rows: Vec<Value> = s
            .rules()?
            .into_iter()
            .map(|r| json!({ "pattern": r.pattern, "category": r.category }))
            .collect();
        Ok(json!(rows))
    })
    .await
}

/// Save a payee rule; returns how many uncategorised entries it sorted right away.
async fn add_rule(
    State(st): State<AppState>,
    Json(r): Json<RuleReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        Ok(json!({ "categorised": s.add_rule(&r.pattern, &r.category)? }))
    })
    .await
}

async fn delete_rule(
    State(st): State<AppState>,
    Json(r): Json<RuleReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        Ok(json!({ "ok": s.delete_rule(&r.pattern)? }))
    })
    .await
}

#[derive(Deserialize)]
struct AliasDelReq {
    alias: String,
}

async fn delete_alias(
    State(st): State<AppState>,
    Json(r): Json<AliasDelReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        if s.delete_alias(&r.alias)? {
            Ok(json!({ "ok": true }))
        } else {
            Err(ApiError::new(StatusCode::NOT_FOUND, "no such alias"))
        }
    })
    .await
}

async fn income_sources() -> Json<Vec<&'static str>> {
    Json(ledger::INCOME_SOURCES.to_vec())
}

async fn accounts(State(st): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, |s| {
        Ok(s.accounts()?
            .into_iter()
            .map(|a| {
                json!({ "name": a.name, "kind": a.kind, "opening_minor": a.opening_minor,
                        "opening_date": a.opening_date, "balance_minor": a.balance_minor,
                        "is_savings": a.is_savings })
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct AccountReq {
    name: String,
    kind: String,
    opening: String,
    opening_date: Date,
    #[serde(default)]
    savings: bool,
}

async fn add_account(
    State(st): State<AppState>,
    Json(r): Json<AccountReq>,
) -> Result<Json<Value>, ApiError> {
    let opening = ledger::parse_signed_minor(&r.opening)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "opening balance like 1500.50"))?;
    with_store(&st, move |s| {
        s.add_account(&r.name, &r.kind, opening, r.opening_date)?;
        if r.savings {
            s.set_account_savings(&r.name, true)?;
        }
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct BalanceReq {
    name: String,
    balance: String,
}

async fn set_balance(
    State(st): State<AppState>,
    Json(r): Json<BalanceReq>,
) -> Result<Json<Value>, ApiError> {
    let balance = ledger::parse_signed_minor(&r.balance).ok_or_else(|| {
        ApiError::new(StatusCode::BAD_REQUEST, "balance like 1500.50 (0 is fine)")
    })?;
    with_store(&st, move |s| {
        s.set_balance(&r.name, balance)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct RenameReq {
    old: String,
    new: String,
}

async fn rename_account(
    State(st): State<AppState>,
    Json(r): Json<RenameReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.rename_account(&r.old, &r.new)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct NameReq {
    name: String,
}

async fn delete_account(
    State(st): State<AppState>,
    Json(r): Json<NameReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_account(&r.name)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct SavingsReq {
    name: String,
    savings: bool,
}

async fn set_savings(
    State(st): State<AppState>,
    Json(r): Json<SavingsReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.set_account_savings(&r.name, r.savings)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct OpeningReq {
    name: String,
    opening: String,
    opening_date: Date,
}

async fn set_opening(
    State(st): State<AppState>,
    Json(r): Json<OpeningReq>,
) -> Result<Json<Value>, ApiError> {
    let opening = ledger::parse_signed_minor(&r.opening)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "opening balance like 1500.50"))?;
    with_store(&st, move |s| {
        s.set_opening(&r.name, opening, r.opening_date)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct Range {
    from: Date,
    to: Date,
}

async fn transfers(
    State(st): State<AppState>,
    Query(r): Query<Range>,
) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, move |s| {
        Ok(s.list_transfers(r.from, r.to)?
            .into_iter()
            .map(|t| {
                json!({ "id": t.id, "date": t.date, "from": t.from, "to": t.to,
                        "amount_minor": t.amount_minor, "note": t.note })
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct TransferReq {
    date: Date,
    from: String,
    to: String,
    amount: String,
    note: Option<String>,
}

async fn add_transfer(
    State(st): State<AppState>,
    Json(r): Json<TransferReq>,
) -> Result<Json<Value>, ApiError> {
    let minor = amount(&r.amount)?;
    with_store(&st, move |s| {
        let id = s.add_transfer(
            r.date,
            &r.from,
            &r.to,
            minor,
            r.note.as_deref().unwrap_or(""),
        )?;
        Ok(json!({ "id": id }))
    })
    .await
}

async fn delete_transfer(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        if s.delete_transfer(&id)? {
            Ok(json!({ "ok": true }))
        } else {
            Err(ApiError::new(StatusCode::NOT_FOUND, "no such transfer"))
        }
    })
    .await
}

#[derive(Deserialize)]
struct MonthQ {
    month: String,
}

async fn budgets(
    State(st): State<AppState>,
    Query(q): Query<MonthQ>,
) -> Result<Json<Vec<Value>>, ApiError> {
    month_ok(&q.month)?;
    with_store(&st, move |s| {
        Ok(s.month_budgets(&q.month)?
            .into_iter()
            .map(|b| {
                json!({ "category": b.category, "budget_minor": b.budget_minor,
                        "spent_minor": b.spent_minor })
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct BudgetReq {
    category: String,
    /// "0" removes the budget.
    amount: String,
}

async fn set_budget(
    State(st): State<AppState>,
    Json(r): Json<BudgetReq>,
) -> Result<Json<Value>, ApiError> {
    let minor = amount(&r.amount)?;
    with_store(&st, move |s| {
        s.set_budget(&r.category, minor)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct YearQ {
    year: i32,
}

fn totals_json(t: &ledger::Totals) -> Value {
    json!({ "income_minor": t.income_minor, "own_minor": t.own_minor,
            "spend_minor": t.spend_minor, "invested_minor": t.invested_minor,
            "left_over_minor": t.left_over_minor() })
}

async fn year(State(st): State<AppState>, Query(q): Query<YearQ>) -> Result<Json<Value>, ApiError> {
    if !(1970..=9999).contains(&q.year) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "year must be 1970-9999",
        ));
    }
    with_store(&st, move |s| {
        let y = s.year_summary(q.year)?;
        // Start/closing come from real account balances (opening balance + activity), not a typed carry-over.
        // Only accounts opened by `open_by` count; None (n/a) when there are none.
        let sum_on = |day: String, open_by: String| -> Result<Option<i64>, ApiError> {
            let open: Vec<_> = s
                .accounts_on(&day)?
                .into_iter()
                .filter(|a| a.opening_date <= open_by)
                .collect();
            Ok((!open.is_empty()).then(|| open.iter().map(|a| a.balance_minor).sum()))
        };
        Ok(json!({
            "year": y.year,
            "carry_minor": y.carry_minor, // legacy, kept so old clients keep parsing
            "months": y.months.iter().map(totals_json).collect::<Vec<_>>(),
            "total": totals_json(&y.total),
            "start_minor": sum_on(format!("{:04}-12-31", q.year - 1), format!("{:04}-01-01", q.year))?,
            "closing_minor": sum_on(format!("{:04}-12-31", q.year), format!("{:04}-12-31", q.year))?,
        }))
    })
    .await
}

#[derive(Deserialize)]
struct CarryReq {
    year: i32,
    /// Rupees, may be negative.
    carry: String,
}

async fn set_carry(
    State(st): State<AppState>,
    Json(r): Json<CarryReq>,
) -> Result<Json<Value>, ApiError> {
    let minor = ledger::parse_signed_minor(&r.carry)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "carry-over like 10027 or -500"))?;
    with_store(&st, move |s| {
        s.set_year_carry(r.year, minor)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

/// Cards for the Today screen: `{cards: [{title, value, detail}], due: []}`.
async fn summary(
    State(st): State<AppState>,
    Query(q): Query<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let p = super::plan::plan_json(s, q.date)?;
        let left = p["left_minor"].as_i64().unwrap_or(0);
        let per_day = p["per_day_minor"].as_i64().unwrap_or(0);
        let spend = p["spend_minor"].as_i64().unwrap_or(0);
        let income = p["income_minor"].as_i64().unwrap_or(0);
        let balance: i64 = s.accounts()?.iter().map(|a| a.balance_minor).sum();
        Ok(json!({
            "cards": [
                { "title": "Left this month", "value": fmt_inr(left),
                  "detail": format!("about {} a day for {} days", fmt_inr(per_day), p["days_left"]) },
                { "title": "Spent this month", "value": fmt_inr(spend),
                  "detail": format!("{} in", fmt_inr(income)) },
                { "title": "Total balance", "value": fmt_inr(balance),
                  "detail": "all accounts and wallets" },
            ],
            "due": [],
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use super::fmt_inr;
    use axum::{body::Body, http::Request};
    use serde_json::json;

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    #[test]
    fn indian_grouping() {
        assert_eq!(fmt_inr(0), "\u{20B9}0");
        assert_eq!(fmt_inr(99_900), "\u{20B9}999");
        assert_eq!(fmt_inr(123_456_700), "\u{20B9}12,34,567");
        assert_eq!(fmt_inr(-1_000_000), "-\u{20B9}10,000");
        assert_eq!(fmt_inr(10_000_000), "\u{20B9}1,00,000");
    }

    #[test]
    fn paise_are_shown_when_not_zero() {
        assert_eq!(fmt_inr(9_999), "\u{20B9}99.99");
        assert_eq!(fmt_inr(-50), "-\u{20B9}0.50");
        assert_eq!(fmt_inr(100_005), "\u{20B9}1,000.05");
    }

    #[tokio::test]
    async fn year_rejects_out_of_range() {
        let (_d, st) = test_state();
        let app = routes(st);
        for y in ["-2147483648", "0", "1969", "10000"] {
            let (c, _) = send(&app, get(&format!("/api/money/year?year={y}"))).await;
            assert_eq!(c.as_u16(), 400, "{y}");
        }
        assert_eq!(send(&app, get("/api/money/year?year=2027")).await.0, 200);
    }

    #[tokio::test]
    async fn full_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (c, v) = send(&app, get("/api/money/categories")).await;
        assert_eq!((c.as_u16(), v.as_array().unwrap().len()), (200, 19));

        let add = post(
            "/api/entry",
            json!({ "date": "2027-01-05", "text": "Swiggy(100) + Income(500)", "account": "SBI",
                    "income_source": "Side income" }),
        );
        assert_eq!(send(&app, add).await.1["added"], 2);
        let bad = post(
            "/api/entry",
            json!({ "date": "2027-01-05", "text": "Food(1)", "account": "Nope" }),
        );
        assert_eq!(send(&app, bad).await.0, 400);

        let (_, rows) = send(&app, get("/api/txns?from=2027-01-01&to=2027-01-31")).await;
        let rows = rows.as_array().unwrap();
        let food = rows.iter().find(|r| r["category"] == "Food").unwrap();
        let inc = rows.iter().find(|r| r["category"] == "Income").unwrap();
        assert_eq!(inc["income_source"], "Side income");

        let upd = post(
            &format!("/api/txns/{}/update", food["id"].as_str().unwrap()),
            json!({ "date": "2027-01-06", "amount": "120.50", "category": "kfc",
                    "account": "Cash", "note": "lunch" }),
        );
        assert_eq!(send(&app, upd).await.0, 200);
        let bad = post(
            "/api/txns/zz/update",
            json!({ "date": "2027-01-06", "amount": "1", "category": "Food", "account": "Cash" }),
        );
        assert_eq!(send(&app, bad).await.0, 404);

        let tr = post(
            "/api/money/transfers",
            json!({ "date": "2027-01-07", "from": "SBI", "to": "Cash", "amount": "300", "note": "ATM" }),
        );
        assert_eq!(send(&app, tr).await.0, 200);
        let (_, acc) = send(&app, get("/api/money/accounts")).await;
        let bal = |n: &str| {
            acc.as_array()
                .unwrap()
                .iter()
                .find(|a| a["name"] == n)
                .unwrap()["balance_minor"]
                .as_i64()
                .unwrap()
        };
        assert_eq!(
            (bal("SBI"), bal("Cash")),
            (50_000 - 30_000, 30_000 - 12_050)
        );

        let o = post(
            "/api/money/accounts/opening",
            json!({ "name": "Cash", "opening": "1000", "opening_date": "2027-01-01" }),
        );
        assert_eq!(send(&app, o).await.0, 200);
        let o = post(
            "/api/money/accounts/opening",
            json!({ "name": "Nope", "opening": "1", "opening_date": "2027-01-01" }),
        );
        assert_eq!(send(&app, o).await.0, 400);

        let b = post(
            "/api/money/budgets",
            json!({ "category": "food", "amount": "1000" }),
        );
        assert_eq!(send(&app, b).await.0, 200);
        let (_, bud) = send(&app, get("/api/money/budgets?month=2027-01")).await;
        assert_eq!(bud[0]["spent_minor"], 12_050);
        assert_eq!(
            send(&app, get("/api/money/budgets?month=nope")).await.0,
            400
        );

        let c = post("/api/money/year", json!({ "year": 2027, "carry": "10027" }));
        assert_eq!(send(&app, c).await.0, 200);
        let (_, y) = send(&app, get("/api/money/year?year=2027")).await;
        assert_eq!(y["total"]["spend_minor"], 12_050);
        assert_eq!(y["total"]["own_minor"], 50_000);
        // Closing = real account balances at year end; Cash opened at 1,000 on 2027-01-01.
        let (_, acc) = send(&app, get("/api/money/accounts")).await;
        let sum: i64 = acc
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["balance_minor"].as_i64().unwrap())
            .sum();
        assert_eq!(y["closing_minor"].as_i64().unwrap(), sum);
        assert_eq!(y["start_minor"].as_i64().unwrap(), 100_000);
        let (_, y2) = send(&app, get("/api/money/year?year=1999")).await;
        assert!(
            y2["start_minor"].is_null(),
            "no account was open yet in 1999 (default opening date is 2000-01-01)"
        );

        let (_, sm) = send(&app, get("/api/money/summary?date=2027-01-15")).await;
        assert_eq!(sm["cards"][0]["title"], "Left this month");
        assert!(sm["due"].as_array().unwrap().is_empty());

        let a = post(
            "/api/money/aliases",
            json!({ "alias": "Chai", "category": "Drinks" }),
        );
        assert_eq!(send(&app, a).await.0, 200);
        let a = post("/api/money/aliases/delete", json!({ "alias": "Chai" }));
        assert_eq!(send(&app, a).await.0, 200);
        let a = post("/api/money/aliases/delete", json!({ "alias": "Chai" }));
        assert_eq!(send(&app, a).await.0, 404);

        let r = post("/api/money/categories", json!({ "name": "Pets" }));
        assert_eq!(send(&app, r).await.0, 200);
        let r = post(
            "/api/money/categories/rename",
            json!({ "old": "Pets", "new": "Animals" }),
        );
        assert_eq!(send(&app, r).await.0, 200);
        let r = post(
            "/api/money/categories/rename",
            json!({ "old": "Income", "new": "Pay" }),
        );
        assert_eq!(send(&app, r).await.0, 400);
        let r = post("/api/money/categories/delete", json!({ "name": "Animals" }));
        assert_eq!(send(&app, r).await.0, 200);
        let r = post("/api/money/categories/delete", json!({ "name": "Animals" }));
        assert_eq!(send(&app, r).await.0, 404);
    }
}
