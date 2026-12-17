//! Bills, subscriptions and IOUs. Core logic: crates/core/src/{bills,iou}.rs.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::{
    bills::{Bill, BillError, BillInput, Cycle},
    iou::{IouEntry, Kind, Person},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/bills", get(list).post(create))
        .route("/api/bills/summary", get(summary))
        .route("/api/bills/{id}/update", post(update))
        .route("/api/bills/{id}/delete", post(delete))
        .route("/api/bills/{id}/pay", post(pay))
        .route("/api/ious", get(ious))
        .route("/api/ious/people", post(add_person))
        .route("/api/ious/entries", post(add_entry))
        .route("/api/ious/entries/{id}/delete", post(delete_entry))
}

impl From<BillError> for ApiError {
    fn from(e: BillError) -> Self {
        match e {
            BillError::Invalid(m) => ApiError::new(StatusCode::BAD_REQUEST, m),
            BillError::NotFound => ApiError::new(StatusCode::NOT_FOUND, "not found"),
            BillError::Store(e) => e.into(),
        }
    }
}

#[derive(Deserialize)]
struct OnDate {
    date: Date,
}

fn cycle_str(c: Cycle) -> Value {
    json!({ "kind": c.kind(), "n": c.n() })
}

fn bill_json(b: &Bill, today: Date) -> Value {
    let days_left = (b.next_due - today).get_days();
    let group = if !b.active {
        "ended"
    } else if days_left < 0 {
        "overdue"
    } else if days_left <= 7 {
        "week"
    } else {
        "later"
    };
    let ends_in = b.end_date.map(|e| (e - today).get_days());
    json!({
        "id": b.id, "name": b.name, "amount_minor": b.amount_minor, "category": b.category,
        "account": b.account, "cycle": cycle_str(b.cycle), "next_due": b.next_due.to_string(),
        "end_date": b.end_date.map(|d| d.to_string()), "remind_days": b.remind_days,
        "active": b.active, "note": b.note, "group": group, "days_left": days_left,
        "ends_in_days": ends_in,
        "due_soon": b.active && i64::from(days_left) <= b.remind_days,
        "monthly_minor": if b.active { b.cycle.monthly_minor(b.amount_minor) } else { 0 },
    })
}

async fn list(
    State(st): State<AppState>,
    Query(q): Query<OnDate>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let bills = s.list_bills()?;
        let views: Vec<_> = bills.iter().map(|b| bill_json(b, q.date)).collect();
        Ok(json!({ "bills": views, "monthly_minor": s.monthly_bill_cost()? }))
    })
    .await
}

#[derive(Deserialize)]
struct BillReq {
    name: String,
    amount_minor: i64,
    #[serde(default)]
    category: String,
    #[serde(default)]
    account: String,
    cycle: String,
    #[serde(default = "one")]
    cycle_n: i64,
    next_due: Date,
    end_date: Option<Date>,
    #[serde(default = "three")]
    remind_days: i64,
    #[serde(default = "yes")]
    active: bool,
    note: Option<String>,
}

fn one() -> i64 {
    1
}
fn three() -> i64 {
    3
}
fn yes() -> bool {
    true
}

impl BillReq {
    fn into_input(self) -> Result<BillInput, BillError> {
        Ok(BillInput {
            cycle: Cycle::parse(&self.cycle, self.cycle_n)?,
            name: self.name,
            amount_minor: self.amount_minor,
            category: self.category,
            account: self.account,
            next_due: self.next_due,
            end_date: self.end_date,
            remind_days: self.remind_days,
            active: self.active,
            note: self.note,
        })
    }
}

async fn create(
    State(st): State<AppState>,
    Json(r): Json<BillReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let b = s.add_bill(r.into_input()?)?;
        Ok(json!({ "id": b.id }))
    })
    .await
}

async fn update(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<BillReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let b = s.update_bill(&id, r.into_input()?)?;
        Ok(json!({ "id": b.id }))
    })
    .await
}

async fn delete(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_bill(&id)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct PayReq {
    /// The due date being paid (guards against double-clicks and stale pages).
    due: Date,
    /// Day the money left the account.
    date: Date,
}

async fn pay(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<PayReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let p = s.mark_bill_paid(&id, r.due, r.date)?;
        Ok(json!({ "recorded": p.recorded, "next_due": p.next_due.to_string(), "active": p.active }))
    })
    .await
}

async fn summary(
    State(st): State<AppState>,
    Query(q): Query<OnDate>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let cards: Vec<_> = s
            .bill_cards(q.date)?
            .into_iter()
            .map(|c| json!({ "title": c.title, "value": c.value, "detail": c.detail }))
            .collect();
        let due: Vec<_> = s
            .bill_due_items(q.date)?
            .into_iter()
            .map(|d| json!({ "date": d.date.to_string(), "title": d.title, "kind": "bill" }))
            .collect();
        Ok(json!({ "cards": cards, "due": due }))
    })
    .await
}

fn person_json(p: &Person, entries: &[IouEntry]) -> Value {
    let rows: Vec<_> = entries
        .iter()
        .map(|e| {
            json!({ "id": e.id, "date": e.date.to_string(), "kind": e.kind.as_str(),
                    "amount_minor": e.amount_minor, "note": e.note })
        })
        .collect();
    json!({ "id": p.id, "name": p.name, "balance_minor": p.balance_minor, "entries": rows })
}

async fn ious(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let mut out = Vec::new();
        for p in s.people()? {
            let mut entries = s.iou_entries(&p.id)?;
            entries.truncate(20);
            out.push(person_json(&p, &entries));
        }
        Ok(json!({ "people": out }))
    })
    .await
}

#[derive(Deserialize)]
struct PersonReq {
    name: String,
}

async fn add_person(
    State(st): State<AppState>,
    Json(r): Json<PersonReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let p = s.add_person(&r.name)?;
        Ok(json!({ "id": p.id, "name": p.name }))
    })
    .await
}

#[derive(Deserialize)]
struct EntryReq {
    person_id: String,
    date: Date,
    kind: String,
    /// 0 with kind forgave/forgiven means "the whole balance".
    #[serde(default)]
    amount_minor: i64,
    note: Option<String>,
}

async fn add_entry(
    State(st): State<AppState>,
    Json(r): Json<EntryReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let kind = Kind::parse(&r.kind)?;
        let e = s.add_iou_entry(&r.person_id, r.date, kind, r.amount_minor, r.note)?;
        Ok(json!({ "id": e.id, "amount_minor": e.amount_minor }))
    })
    .await
}

async fn delete_entry(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_iou_entry(&id)?;
        Ok(json!({ "ok": true }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    #[tokio::test]
    async fn bill_pay_summary_and_iou_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let bill = json!({ "name": "Gym", "amount_minor": 449900, "cycle": "monthly",
            "next_due": "2026-12-20", "end_date": "2027-01-10", "account": "SBI" });
        let (code, v) = send(&app, post("/api/bills", bill)).await;
        assert_eq!(code, 200);
        let id = v["id"].as_str().unwrap().to_string();

        let get = |uri: &str| Request::get(uri.to_string()).body(Body::empty()).unwrap();
        let (_, s) = send(&app, get("/api/bills/summary?date=2026-12-13")).await;
        let titles: Vec<_> = s["due"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["title"].as_str().unwrap())
            .collect();
        assert_eq!(titles, ["Gym \u{20B9}4,499", "Gym ends"]);
        assert_eq!(s["cards"][0]["value"], "\u{20B9}4,499 / month");

        let pay = || {
            post(
                &format!("/api/bills/{id}/pay"),
                json!({ "due": "2026-12-20", "date": "2026-12-20" }),
            )
        };
        let (code, p) = send(&app, pay()).await;
        assert_eq!(
            (code.as_u16(), p["recorded"].clone(), p["next_due"].clone()),
            (200, json!(true), json!("2027-01-20"))
        );
        // 2027-01-20 is past the 2027-01-10 end date, so the bill closed itself
        assert_eq!(p["active"], false);
        let (_, p2) = send(&app, pay()).await;
        assert_eq!(p2["recorded"], false);
        let (_, t) = send(&app, get("/api/txns?from=2026-12-01&to=2026-12-31")).await;
        assert_eq!(t.as_array().unwrap().len(), 1);
        let (_, l) = send(&app, get("/api/bills?date=2026-12-21")).await;
        assert_eq!(l["bills"][0]["group"], "ended");

        let (_, person) = send(&app, post("/api/ious/people", json!({ "name": "Papa" }))).await;
        let pid = person["id"].as_str().unwrap();
        let entry = |kind: &str, amt: i64| {
            post(
                "/api/ious/entries",
                json!({ "person_id": pid, "date": "2026-12-13", "kind": kind, "amount_minor": amt }),
            )
        };
        assert_eq!(send(&app, entry("lent", 100_000)).await.0, 200);
        assert_eq!(send(&app, entry("bogus", 1)).await.0, 400);
        let (_, i) = send(&app, get("/api/ious")).await;
        assert_eq!(i["people"][0]["balance_minor"], 100_000);
        assert_eq!(send(&app, entry("forgave", 0)).await.0, 200);
        let (_, i) = send(&app, get("/api/ious")).await;
        assert_eq!(i["people"][0]["balance_minor"], 0);
    }
}
