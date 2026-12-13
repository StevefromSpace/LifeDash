//! Goals endpoints: CRUD, progress log, milestones, dashboard summary.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::goals::{AREAS, Goal, GoalSource, GoalView, Pace, STATUSES, Summary};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 5_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/goals", get(list).post(add))
        .route("/api/goals/summary", get(summary))
        .route("/api/goals/{id}/status", post(set_status))
        .route("/api/goals/{id}/delete", post(delete))
        .route("/api/goals/{id}/progress", post(add_progress))
        .route("/api/goals/{id}/milestones", post(add_milestone))
        .route("/api/milestones/{id}/done", post(milestone_done))
        .route("/api/milestones/{id}/delete", post(milestone_delete))
}

pub(super) fn bad(msg: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

pub(super) fn not_found(what: &str) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, format!("no such {what}"))
}

/// Trimmed, non-empty, length-capped text.
pub(super) fn clean(s: &str, max: usize, what: &str) -> Result<String, ApiError> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(bad(&format!("{what} must be 1-{max} characters")));
    }
    Ok(t.to_string())
}

pub(super) fn one_of(s: &str, allowed: &[&str], what: &str) -> Result<(), ApiError> {
    if allowed.contains(&s) {
        Ok(())
    } else {
        Err(bad(&format!(
            "{what} must be one of {}",
            allowed.join(", ")
        )))
    }
}

pub(super) fn summary_json(s: Summary) -> Value {
    json!({
        "cards": s.cards.iter().map(|c| json!({"title": c.title, "value": c.value, "detail": c.detail})).collect::<Vec<_>>(),
        "due": s.due.iter().map(|d| json!({"date": d.date.to_string(), "title": d.title, "kind": d.kind})).collect::<Vec<_>>(),
    })
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

fn view_json(v: &GoalView) -> Value {
    let g = &v.goal;
    json!({
        "id": g.id, "title": g.title, "area": g.area, "unit": g.unit,
        "start_value": g.start_value, "target_value": g.target_value,
        "start_date": g.start_date.to_string(), "deadline": g.deadline.map(|d| d.to_string()),
        "status": g.status, "why": g.why, "source": g.source.as_str(),
        "current": v.current, "pct": v.pct,
        "pace": v.pace.map(|p| match p { Pace::OnTrack => "on_track", Pace::Behind => "behind" }),
        "progress": v.progress.iter().map(|(d, x)| json!({"date": d.to_string(), "value": x})).collect::<Vec<_>>(),
        "milestones": v.milestones.iter().map(|m| json!({"id": m.id, "title": m.title, "done": m.done})).collect::<Vec<_>>(),
    })
}

async fn list(
    State(st): State<AppState>,
    Query(q): Query<DateQ>,
) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, move |s| {
        Ok(s.list_goals(q.date)?.iter().map(view_json).collect())
    })
    .await
}

async fn summary(
    State(st): State<AppState>,
    Query(q): Query<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| Ok(summary_json(s.goals_summary(q.date)?))).await
}

#[derive(Deserialize)]
struct GoalReq {
    title: String,
    area: String,
    unit: String,
    #[serde(default)]
    start_value: i64,
    #[serde(default)]
    target_value: i64,
    start_date: Date,
    deadline: Option<Date>,
    #[serde(default)]
    why: String,
    #[serde(default = "manual")]
    source: String,
}

fn manual() -> String {
    "manual".into()
}

async fn add(State(st): State<AppState>, Json(r): Json<GoalReq>) -> Result<Json<Value>, ApiError> {
    one_of(&r.area, AREAS, "area")?;
    let source = GoalSource::parse(&r.source).ok_or_else(|| bad("unknown progress source"))?;
    if r.why.chars().count() > MAX_TEXT || r.unit.chars().count() > 20 {
        return Err(bad("text too long"));
    }
    if r.start_value == r.target_value {
        return Err(bad("target must differ from start"));
    }
    let goal = Goal {
        id: uuid::Uuid::now_v7().to_string(),
        title: clean(&r.title, MAX_TITLE, "title")?,
        area: r.area,
        unit: r.unit.trim().into(),
        start_value: r.start_value,
        target_value: r.target_value,
        start_date: r.start_date,
        deadline: r.deadline,
        status: "active".into(),
        why: r.why,
        source,
    };
    with_store(&st, move |s| {
        s.add_goal(&goal)?;
        Ok(json!({ "id": goal.id }))
    })
    .await
}

#[derive(Deserialize)]
struct StatusReq {
    status: String,
}

async fn set_status(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<StatusReq>,
) -> Result<Json<Value>, ApiError> {
    one_of(&r.status, STATUSES, "status")?;
    with_store(&st, move |s| {
        s.set_goal_status(&id, &r.status)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("goal"))
    })
    .await
}

async fn delete(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_goal(&id)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("goal"))
    })
    .await
}

#[derive(Deserialize)]
struct ProgressReq {
    date: Date,
    value: i64,
}

async fn add_progress(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<ProgressReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.add_progress(&id, r.date, r.value)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("goal"))
    })
    .await
}

#[derive(Deserialize)]
struct TitleReq {
    title: String,
}

async fn add_milestone(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<TitleReq>,
) -> Result<Json<Value>, ApiError> {
    let title = clean(&r.title, MAX_TITLE, "title")?;
    with_store(&st, move |s| {
        s.add_milestone(&id, &title)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("goal"))
    })
    .await
}

#[derive(Deserialize)]
struct DoneReq {
    done: bool,
}

async fn milestone_done(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<DoneReq>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.set_milestone_done(&id, r.done)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("milestone"))
    })
    .await
}

async fn milestone_delete(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        s.delete_milestone(&id)?
            .then(|| json!({ "ok": true }))
            .ok_or_else(|| not_found("milestone"))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    #[tokio::test]
    async fn goal_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let body = |extra: serde_json::Value| {
            let mut b = json!({"title":"Read","area":"study","unit":"books","start_value":0,
                "target_value":10,"start_date":"2026-01-01","deadline":"2026-12-31"});
            b.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            b
        };
        let (c, _) = send(&app, post("/api/goals", body(json!({"area":"nope"})))).await;
        assert_eq!(c, 400);
        let (c, _) = send(&app, post("/api/goals", body(json!({"target_value":0})))).await;
        assert_eq!(c, 400);
        let (c, v) = send(&app, post("/api/goals", body(json!({})))).await;
        assert_eq!(c, 200);
        let id = v["id"].as_str().unwrap().to_string();
        let (c, _) = send(
            &app,
            post(
                &format!("/api/goals/{id}/progress"),
                json!({"date":"2026-06-01","value":6}),
            ),
        )
        .await;
        assert_eq!(c, 200);
        let (c, _) = send(
            &app,
            post(
                "/api/goals/zzz/progress",
                json!({"date":"2026-06-01","value":6}),
            ),
        )
        .await;
        assert_eq!(c, 404);
        let get = |u: &str| Request::get(u.to_string()).body(Body::empty()).unwrap();
        let (_, l) = send(&app, get("/api/goals?date=2026-12-01")).await;
        assert_eq!(
            (l[0]["pct"].as_i64(), l[0]["pace"].as_str()),
            (Some(60), Some("behind"))
        );
        let (_, s) = send(&app, get("/api/goals/summary?date=2026-12-01")).await;
        assert_eq!(s["cards"][0]["value"], "60%");
        assert_eq!(s["due"][0]["kind"], "goal");
        let (c, _) = send(
            &app,
            post(&format!("/api/goals/{id}/status"), json!({"status":"bad"})),
        )
        .await;
        assert_eq!(c, 400);
        let (c, _) = send(&app, post(&format!("/api/goals/{id}/delete"), json!({}))).await;
        assert_eq!(c, 200);
    }
}
