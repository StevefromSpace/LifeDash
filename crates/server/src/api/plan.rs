//! Month plan endpoints: "Left this month", saved-first %, money goals. Core: crates/core/src/plan.rs.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ledger::{amount, month_ok};
use super::{ApiError, AppState, with_store};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/money/plan", get(plan))
        .route("/api/money/plan/saved", post(set_saved))
        .route("/api/money/goals", get(goals).post(add_goal))
        .route("/api/money/goals/delete", post(delete_goal))
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

/// The plan for `date`'s month; `date` also sets days left for the per-day figure.
pub(super) fn plan_json(s: &lifedash_core::store::Store, date: Date) -> Result<Value, ApiError> {
    let ym = format!("{:04}-{:02}", date.year(), date.month());
    let p = s.plan_month(
        i32::from(date.year()),
        usize::try_from(date.month()).unwrap_or(1),
        date,
    )?;
    Ok(json!({
        "month": ym, "income_minor": p.income_minor, "saved_pct": p.saved_pct,
        "saved_fixed_minor": p.saved_fixed_minor,
        "saved_reserve_minor": p.saved_reserve_minor, "invested_minor": p.invested_minor,
        "goals_minor": p.goals_minor, "bills_unpaid_minor": p.bills_unpaid_minor,
        "spend_minor": p.spend_minor, "left_minor": p.left_minor,
        "per_day_minor": p.per_day_minor, "days_left": p.days_left,
        "goals": goals_json(s, &ym)?,
    }))
}

fn goals_json(s: &lifedash_core::store::Store, ym: &str) -> Result<Vec<Value>, ApiError> {
    Ok(s.money_goals(ym)?
        .into_iter()
        .map(|g| {
            json!({
                "id": g.id, "name": g.name, "target_minor": g.target_minor,
                "monthly_minor": g.monthly_minor, "start_month": g.start_month,
                "saved_minor": g.saved_minor, "this_month_minor": g.this_month_minor,
                "months_left": g.months_left,
            })
        })
        .collect())
}

async fn plan(State(st): State<AppState>, Query(q): Query<DateQ>) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| plan_json(s, q.date)).await
}

#[derive(Deserialize)]
struct SavedReq {
    pct: Option<i64>,
    /// Rupees like "5000"; takes precedence over `pct`.
    amount: Option<String>,
}

async fn set_saved(
    State(st): State<AppState>,
    Json(r): Json<SavedReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        match (r.amount, r.pct) {
            (Some(a), _) => s.set_saved_fixed(amount(&a)?)?,
            (None, Some(p)) => s.set_saved_pct(p)?,
            (None, None) => {
                return Err(ApiError::new(StatusCode::BAD_REQUEST, "send pct or amount"));
            }
        }
        Ok(json!({ "ok": true }))
    })
    .await
}

#[derive(Deserialize)]
struct MonthQ {
    month: String,
}

async fn goals(
    State(st): State<AppState>,
    Query(q): Query<MonthQ>,
) -> Result<Json<Vec<Value>>, ApiError> {
    month_ok(&q.month)?;
    with_store(&st, move |s| goals_json(s, &q.month)).await
}

#[derive(Deserialize)]
struct GoalReq {
    name: String,
    target: String,
    monthly: String,
    start_month: String,
}

async fn add_goal(
    State(st): State<AppState>,
    Json(r): Json<GoalReq>,
) -> Result<Json<Value>, ApiError> {
    month_ok(&r.start_month)?;
    let (target, monthly) = (amount(&r.target)?, amount(&r.monthly)?);
    with_store(&st, move |s| {
        let id = s.add_money_goal(&r.name, target, monthly, &r.start_month)?;
        Ok(json!({ "id": id }))
    })
    .await
}

#[derive(Deserialize)]
struct IdReq {
    id: String,
}

async fn delete_goal(
    State(st): State<AppState>,
    Json(r): Json<IdReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_money_goal(&r.id)?;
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
    async fn plan_goals_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let add = post(
            "/api/entry",
            json!({ "date": "2027-01-02", "text": "Income(10000)", "account": "SBI" }),
        );
        assert_eq!(send(&app, add).await.0, 200);
        let g = post(
            "/api/money/goals",
            json!({ "name": "Phone", "target": "30000", "monthly": "2000", "start_month": "2027-01" }),
        );
        assert_eq!(send(&app, g).await.0, 200);
        let bad = post(
            "/api/money/goals",
            json!({ "name": "", "target": "1", "monthly": "1", "start_month": "2027-01" }),
        );
        assert_eq!(send(&app, bad).await.0, 400);
        assert_eq!(
            send(&app, post("/api/money/plan/saved", json!({ "pct": 10 })))
                .await
                .0,
            200
        );
        let (c, v) = send(
            &app,
            Request::get("/api/money/plan?date=2027-01-10")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(c.as_u16(), 200);
        // 10,000 income − 1,000 saved first − 2,000 goal = 7,000.
        assert_eq!(v["left_minor"], 700_000);
        assert_eq!(v["goals"].as_array().unwrap().len(), 1);
        assert_eq!(
            send(&app, post("/api/money/plan/saved", json!({ "pct": 200 })))
                .await
                .0,
            400
        );
        assert_eq!(
            send(&app, post("/api/money/plan/saved", json!({ "pct": 20 })))
                .await
                .0,
            200
        );
        let id = v["goals"][0]["id"].as_str().unwrap();
        assert_eq!(
            send(&app, post("/api/money/goals/delete", json!({ "id": id })))
                .await
                .0,
            200
        );
        assert_eq!(
            send(&app, post("/api/money/goals/delete", json!({ "id": id })))
                .await
                .0,
            404
        );
    }
}
