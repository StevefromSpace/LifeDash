//! Investments endpoints. Core logic: crates/core/src/invest.rs.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::invest::{self, Holding, Position};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/invest/summary", get(summary))
        .route("/api/invest/overview", get(overview))
        .route("/api/invest/holdings", post(add_holding))
        .route("/api/invest/holdings/{id}", post(update_holding))
        .route(
            "/api/invest/holdings/{id}/contributions",
            get(contributions),
        )
        .route("/api/invest/contributions", post(add_contribution))
        .route(
            "/api/invest/contributions/{id}/delete",
            post(delete_contribution),
        )
        .route("/api/invest/record-sips", post(record_sips))
        .route("/api/invest/values", post(add_value))
        .route("/api/invest/plans", post(add_plan))
        .route("/api/invest/plans/{id}/done", post(set_done))
        .route("/api/invest/plans/{id}/delete", post(delete_plan))
        .route("/api/invest/schemes", get(search_schemes))
        .route("/api/invest/holdings/{id}/amfi", post(link_amfi))
        .route("/api/invest/nav/refresh", post(refresh_nav))
}

#[derive(Deserialize)]
struct SchemeQ {
    q: String,
}

async fn search_schemes(
    State(st): State<AppState>,
    Query(q): Query<SchemeQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        Ok(json!(
            s.search_schemes(&q.q, 20)?
                .iter()
                .map(|x| json!({ "code": x.code, "name": x.name, "isin": x.isin }))
                .collect::<Vec<_>>()
        ))
    })
    .await
}

#[derive(Deserialize)]
struct AmfiReq {
    /// Empty string unlinks.
    code: String,
}

async fn link_amfi(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AmfiReq>,
) -> Result<Json<Value>, ApiError> {
    let code = req.code.trim().to_string();
    if code.len() > 10 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad("AMFI code must be digits"));
    }
    with_store(&st, move |s| {
        s.set_amfi_code(&id, (!code.is_empty()).then_some(code.as_str()))?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("holding"))
    })
    .await
}

/// Download the whole NAV file (outside the store lock), then store linked NAVs.
async fn refresh_nav(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    let rows = tokio::task::spawn_blocking(crate::nav::fetch_navall)
        .await
        .map_err(|_| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error"))?
        .map_err(|e| {
            eprintln!("{e}");
            ApiError::new(
                StatusCode::BAD_GATEWAY,
                "could not download NAVs from AMFI; try later",
            )
        })?;
    with_store(&st, move |s| {
        Ok(json!({ "stored": s.apply_nav_file(&rows)? }))
    })
    .await
}

fn bad(msg: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn not_found(what: &str) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, format!("no such {what}"))
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

async fn summary(
    State(st): State<AppState>,
    Query(q): Query<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let sum = s.invest_summary(q.date)?;
        Ok(json!({
            "cards": sum.cards.iter()
                .map(|(title, value, detail)| json!({ "title": title, "value": value, "detail": detail }))
                .collect::<Vec<_>>(),
            "due": sum.due.iter()
                .map(|d| json!({ "date": d.date.to_string(), "title": d.title, "kind": "invest" }))
                .collect::<Vec<_>>(),
        }))
    })
    .await
}

fn position_json(p: &Position) -> Value {
    let h = &p.holding;
    json!({
        "id": h.id, "name": h.name, "kind": h.kind, "note": h.note, "sip_minor": h.sip_minor,
        "sip_day": h.sip_day, "status": h.status, "account": h.account,
        "invested_minor": p.invested_minor, "units_milli": p.units_milli,
        "value_minor": p.value.map(|v| v.1), "value_date": p.value.map(|v| v.0.to_string()),
        "value_source": p.value_source, "amfi_code": p.amfi_code,
    })
}

/// Everything the page needs in one call: holdings with totals, portfolio totals, plans.
async fn overview(State(st): State<AppState>) -> Result<Json<Value>, ApiError> {
    with_store(&st, |s| {
        let t = s.totals()?;
        Ok(json!({
            "holdings": s.positions()?.iter().map(position_json).collect::<Vec<_>>(),
            "totals": {
                "invested_minor": t.invested_minor, "value_minor": t.value_minor,
                "valued_invested_minor": t.valued_invested_minor,
                "gain_minor": t.gain_minor, "gain_bp": t.gain_bp,
            },
            "plans": s.list_plans()?.iter().map(|p| json!({
                "id": p.id, "holding_id": p.holding_id, "holding": p.holding_name,
                "date": p.date.to_string(), "note": p.note, "done": p.done,
            })).collect::<Vec<_>>(),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct HoldingReq {
    name: String,
    kind: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    sip_minor: i64,
    #[serde(default = "one")]
    sip_day: u8,
    status: String,
    #[serde(default)]
    account: String,
}

fn one() -> u8 {
    1
}

impl HoldingReq {
    fn into_holding(self, id: String) -> Result<Holding, ApiError> {
        let name = self.name.trim().to_string();
        if name.is_empty() || name.len() > 100 {
            return Err(bad("name is required (max 100 characters)"));
        }
        if !invest::KINDS.contains(&self.kind.as_str()) {
            return Err(bad("unknown type"));
        }
        if !invest::STATUSES.contains(&self.status.as_str()) {
            return Err(bad("unknown status"));
        }
        if !(0..=10_000_000_000).contains(&self.sip_minor) {
            return Err(bad("SIP amount out of range"));
        }
        if !(1..=31).contains(&self.sip_day) {
            return Err(bad("SIP day must be 1 to 31"));
        }
        Ok(Holding {
            id,
            name,
            kind: self.kind,
            note: self.note.trim().chars().take(200).collect(),
            sip_minor: self.sip_minor,
            sip_day: self.sip_day,
            status: self.status,
            account: self.account.trim().chars().take(50).collect(),
        })
    }
}

async fn add_holding(
    State(st): State<AppState>,
    Json(req): Json<HoldingReq>,
) -> Result<Json<Value>, ApiError> {
    let h = req.into_holding(String::new())?;
    with_store(&st, move |s| Ok(json!({ "id": s.add_holding(&h)? }))).await
}

async fn update_holding(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<HoldingReq>,
) -> Result<Json<Value>, ApiError> {
    let h = req.into_holding(id)?;
    with_store(&st, move |s| {
        s.update_holding(&h)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("holding"))
    })
    .await
}

async fn contributions(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        Ok(json!(
            s.list_contributions(&id)?
                .iter()
                .map(|c| json!({
                    "id": c.id, "date": c.date.to_string(),
                    "amount_minor": c.amount_minor, "units_milli": c.units_milli,
                }))
                .collect::<Vec<_>>()
        ))
    })
    .await
}

#[derive(Deserialize)]
struct ContribReq {
    holding_id: String,
    date: Date,
    amount_minor: i64,
    units_milli: Option<i64>,
}

fn positive(v: i64, what: &str) -> Result<(), ApiError> {
    // Cap well below i64::MAX so sums can't overflow.
    if v > 0 && v <= 100_000_000_000_000 {
        Ok(())
    } else {
        Err(bad(&format!("{what} must be a positive amount")))
    }
}

async fn add_contribution(
    State(st): State<AppState>,
    Json(req): Json<ContribReq>,
) -> Result<Json<Value>, ApiError> {
    positive(req.amount_minor, "amount")?;
    if req
        .units_milli
        .is_some_and(|u| u <= 0 || u > 1_000_000_000_000_000)
    {
        return Err(bad("units must be positive"));
    }
    with_store(&st, move |s| {
        s.add_contribution(&req.holding_id, req.date, req.amount_minor, req.units_milli)?
            .map(|id| json!({ "id": id }))
            .ok_or_else(|| not_found("holding"))
    })
    .await
}

async fn delete_contribution(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_contribution(&id)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("contribution"))
    })
    .await
}

async fn record_sips(
    State(st): State<AppState>,
    Json(req): Json<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        Ok(json!({ "added": s.record_month_sips(req.date)? }))
    })
    .await
}

#[derive(Deserialize)]
struct ValueReq {
    holding_id: String,
    date: Date,
    value_minor: i64,
}

async fn add_value(
    State(st): State<AppState>,
    Json(req): Json<ValueReq>,
) -> Result<Json<Value>, ApiError> {
    if !(0..=100_000_000_000_000).contains(&req.value_minor) {
        return Err(bad("value out of range"));
    }
    with_store(&st, move |s| {
        s.add_value(&req.holding_id, req.date, req.value_minor)?
            .map(|id| json!({ "id": id }))
            .ok_or_else(|| not_found("holding"))
    })
    .await
}

#[derive(Deserialize)]
struct PlanReq {
    holding_id: String,
    date: Date,
    note: String,
}

async fn add_plan(
    State(st): State<AppState>,
    Json(req): Json<PlanReq>,
) -> Result<Json<Value>, ApiError> {
    let note = req.note.trim().to_string();
    if note.is_empty() || note.len() > 200 {
        return Err(bad("note is required (max 200 characters)"));
    }
    with_store(&st, move |s| {
        s.add_plan(&req.holding_id, req.date, &note)?
            .map(|id| json!({ "id": id }))
            .ok_or_else(|| not_found("holding"))
    })
    .await
}

#[derive(Deserialize)]
struct DoneReq {
    done: bool,
}

async fn set_done(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<DoneReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.set_plan_done(&id, req.done)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("plan"))
    })
    .await
}

async fn delete_plan(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_plan(&id)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("plan"))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    #[tokio::test]
    async fn link_and_search_schemes() {
        use lifedash_core::invest_nav::parse_navall;
        let (_d, st) = test_state();
        let file = "120503;INF846K01EW2;-;Axis Midcap Fund - Growth;99.5;11-Dec-2026\n";
        st.store
            .lock()
            .unwrap()
            .apply_nav_file(&parse_navall(file))
            .unwrap();
        let app = routes(st.clone());
        let get = |u: &str| Request::get(u).body(Body::empty()).unwrap();
        let (c, v) = send(&app, get("/api/invest/schemes?q=axis%20mid")).await;
        assert_eq!((c.as_u16(), v[0]["code"].as_str()), (200, Some("120503")));
        let new = json!({ "name": "Axis", "kind": "mutual_fund", "status": "active" });
        let (_, h) = send(&app, post("/api/invest/holdings", new)).await;
        let url = format!("/api/invest/holdings/{}/amfi", h["id"].as_str().unwrap());
        assert_eq!(
            send(&app, post(&url, json!({ "code": "12x" }))).await.0,
            400
        );
        assert_eq!(
            send(&app, post(&url, json!({ "code": "120503" }))).await.0,
            200
        );
        let (_, o) = send(&app, get("/api/invest/overview")).await;
        assert_eq!(o["holdings"][0]["amfi_code"], "120503");
        let missing = post("/api/invest/holdings/nope/amfi", json!({ "code": "1" }));
        assert_eq!(send(&app, missing).await.0, 404);
    }

    #[tokio::test]
    async fn fund_sip_value_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (c, v) = send(
            &app,
            post(
                "/api/invest/holdings",
                json!({
                    "name": "HDFC Mid Cap", "kind": "mutual_fund", "sip_minor": 100000,
                    "sip_day": 5, "status": "active", "account": "SBI"
                }),
            ),
        )
        .await;
        assert_eq!(c, 200);
        let id = v["id"].as_str().unwrap().to_string();
        let bad = post(
            "/api/invest/holdings",
            json!({ "name": "x", "kind": "nft", "status": "active" }),
        );
        assert_eq!(send(&app, bad).await.0, 400);

        let rec = || post("/api/invest/record-sips", json!({ "date": "2026-12-13" }));
        assert_eq!(send(&app, rec()).await.1["added"], 1);
        assert_eq!(send(&app, rec()).await.1["added"], 0);

        let money = Request::get("/api/txns?from=2026-12-01&to=2026-12-31")
            .body(Body::empty())
            .unwrap();
        let (_, txns) = send(&app, money).await;
        assert_eq!(txns[0]["category"], "Investment");

        let val = post(
            "/api/invest/values",
            json!({ "holding_id": id, "date": "2026-12-13", "value_minor": 110000 }),
        );
        assert_eq!(send(&app, val).await.0, 200);
        let (_, o) = send(
            &app,
            Request::get("/api/invest/overview")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(o["totals"]["gain_minor"], 10000);
        assert_eq!(o["totals"]["gain_bp"], 1000);

        let plan = post(
            "/api/invest/plans",
            json!({ "holding_id": id, "date": "2026-12-20", "note": "stop SIP" }),
        );
        assert_eq!(send(&app, plan).await.0, 200);
        let (_, s) = send(
            &app,
            Request::get("/api/invest/summary?date=2026-12-13")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s["due"][0]["kind"], "invest");
        assert!(s["cards"].as_array().unwrap().len() >= 2);

        let missing = post(
            "/api/invest/contributions",
            json!({ "holding_id": "zz", "date": "2026-12-13", "amount_minor": 5 }),
        );
        assert_eq!(send(&app, missing).await.0, 404);
        let neg = post(
            "/api/invest/contributions",
            json!({ "holding_id": id, "date": "2026-12-13", "amount_minor": -5 }),
        );
        assert_eq!(send(&app, neg).await.0, 400);
    }
}
