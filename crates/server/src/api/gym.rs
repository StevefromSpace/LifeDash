//! Gym endpoints: exercise library, routines, weekly plan, sessions, records, summary.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::gym::{
    Exercise, Kind, Records, Session, SetRow, Summary, Template, TemplateItem,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

type Res = Result<Json<Value>, ApiError>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/gym/exercises", get(exercises).post(add_exercise))
        .route("/api/gym/exercises/{id}/stats", get(stats))
        .route("/api/gym/exercises/{id}/last", get(last))
        .route("/api/gym/templates", get(templates).post(save_template))
        .route("/api/gym/templates/{id}/delete", post(delete_template))
        .route("/api/gym/plan", get(plan).post(set_plan))
        .route("/api/gym/today", get(today))
        .route("/api/gym/sessions", get(sessions).post(save_session))
        .route("/api/gym/sessions/{id}/delete", post(delete_session))
        .route("/api/gym/summary", get(summary))
}

fn bad(msg: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn not_found(msg: &'static str) -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, msg)
}

fn exercise_json(e: &Exercise) -> Value {
    json!({ "id": e.id, "name": e.name, "muscle": e.muscle, "kind": e.kind.as_str() })
}

fn template_json(t: &Template) -> Value {
    let items: Vec<Value> = t
        .items
        .iter()
        .map(|i| json!({ "exercise_id": i.exercise_id, "sets": i.sets, "reps": i.reps }))
        .collect();
    json!({ "id": t.id, "name": t.name, "items": items })
}

fn set_json(s: &SetRow) -> Value {
    json!({
        "exercise_id": s.exercise_id, "reps": s.reps, "weight_g": s.weight_g,
        "duration_s": s.duration_s, "distance_m": s.distance_m,
    })
}

fn session_json(s: &Session) -> Value {
    let sets: Vec<Value> = s.sets.iter().map(set_json).collect();
    json!({
        "id": s.id, "date": s.date.to_string(), "template_id": s.template_id,
        "note": s.note, "sets": sets,
    })
}

fn records_json(r: &Records) -> Value {
    json!({
        "max_weight_g": r.max_weight_g, "best_1rm_g": r.best_1rm_g, "max_reps": r.max_reps,
        "max_distance_m": r.max_distance_m, "max_duration_s": r.max_duration_s,
    })
}

pub(super) fn summary_json(s: &Summary) -> Value {
    let cards: Vec<Value> = s
        .cards
        .iter()
        .map(|c| json!({ "title": c.title, "value": c.value, "detail": c.detail }))
        .collect();
    let due: Vec<Value> = s
        .due
        .iter()
        .map(|d| json!({ "date": d.date.to_string(), "title": d.title, "kind": d.kind }))
        .collect();
    json!({ "cards": cards, "due": due })
}

async fn exercises(State(st): State<AppState>) -> Res {
    with_store(&st, |s| {
        Ok(Value::Array(
            s.list_exercises()?.iter().map(exercise_json).collect(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct ExerciseReq {
    name: String,
    muscle: String,
    kind: String,
}

async fn add_exercise(State(st): State<AppState>, Json(r): Json<ExerciseReq>) -> Res {
    let kind =
        Kind::parse(&r.kind).ok_or_else(|| bad("kind must be weight, bodyweight or cardio"))?;
    if r.name.trim().is_empty() || r.name.len() > 60 || r.muscle.len() > 40 {
        return Err(bad("name required (max 60 characters)"));
    }
    with_store(&st, move |s| {
        let e = s
            .add_exercise(&r.name, &r.muscle, kind)?
            .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "that exercise already exists"))?;
        Ok(exercise_json(&e))
    })
    .await
}

async fn stats(State(st): State<AppState>, Path(id): Path<String>) -> Res {
    with_store(&st, move |s| {
        let ex = s
            .get_exercise(&id)?
            .ok_or_else(|| not_found("no such exercise"))?;
        let progress: Vec<Value> = s
            .progress(&id)?
            .iter()
            .map(|(d, v)| json!({ "date": d.to_string(), "value": v }))
            .collect();
        Ok(json!({
            "exercise": exercise_json(&ex),
            "records": records_json(&s.records(&id)?),
            "progress": progress,
        }))
    })
    .await
}

/// Sets of this exercise from the latest session before `date` (for "last time" hints).
async fn last(State(st): State<AppState>, Path(id): Path<String>, Query(q): Query<DateQ>) -> Res {
    with_store(&st, move |s| {
        let sets: Vec<Value> = s.last_sets(&id, q.date)?.iter().map(set_json).collect();
        Ok(json!({ "sets": sets }))
    })
    .await
}

async fn templates(State(st): State<AppState>) -> Res {
    with_store(&st, |s| {
        Ok(Value::Array(
            s.list_templates()?.iter().map(template_json).collect(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct ItemReq {
    exercise_id: String,
    sets: i64,
    reps: i64,
}

#[derive(Deserialize)]
struct TemplateReq {
    id: Option<String>,
    name: String,
    items: Vec<ItemReq>,
}

async fn save_template(State(st): State<AppState>, Json(r): Json<TemplateReq>) -> Res {
    let t = Template {
        id: r
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string()),
        name: r.name.trim().into(),
        items: r
            .items
            .into_iter()
            .map(|i| TemplateItem {
                exercise_id: i.exercise_id,
                sets: i.sets,
                reps: i.reps,
            })
            .collect(),
    };
    t.validate().map_err(bad)?;
    with_store(&st, move |s| {
        if r.id.is_some() && s.get_template(&t.id)?.is_none() {
            return Err(not_found("no such routine"));
        }
        for i in &t.items {
            if s.get_exercise(&i.exercise_id)?.is_none() {
                return Err(bad("unknown exercise in routine"));
            }
        }
        s.save_template(&t)?;
        Ok(template_json(&t))
    })
    .await
}

async fn delete_template(State(st): State<AppState>, Path(id): Path<String>) -> Res {
    with_store(&st, move |s| {
        if s.delete_template(&id)? {
            Ok(json!({ "ok": true }))
        } else {
            Err(not_found("no such routine"))
        }
    })
    .await
}

async fn plan(State(st): State<AppState>) -> Res {
    with_store(&st, |s| Ok(json!({ "days": s.plan()? }))).await
}

#[derive(Deserialize)]
struct PlanReq {
    weekday: u8,
    template_id: Option<String>,
}

async fn set_plan(State(st): State<AppState>, Json(r): Json<PlanReq>) -> Res {
    if r.weekday > 6 {
        return Err(bad("weekday must be 0 (Mon) to 6 (Sun)"));
    }
    with_store(&st, move |s| {
        if let Some(id) = &r.template_id
            && s.get_template(id)?.is_none()
        {
            return Err(not_found("no such routine"));
        }
        s.set_plan_day(r.weekday, r.template_id.as_deref())?;
        Ok(json!({ "days": s.plan()? }))
    })
    .await
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
    /// `today` only: use this routine instead of the weekly plan's.
    template_id: Option<String>,
}

/// Today's planned routine, each exercise with last time's sets for pre-filling.
async fn today(State(st): State<AppState>, Query(q): Query<DateQ>) -> Res {
    with_store(&st, move |s| {
        let planned = match &q.template_id {
            Some(id) => s.get_template(id)?,
            None => s.plan_template_for(q.date)?,
        };
        let Some(t) = planned else {
            return Ok(json!({ "template": null, "items": [] }));
        };
        let mut items = Vec::new();
        for i in &t.items {
            let ex = s.get_exercise(&i.exercise_id)?;
            let last: Vec<Value> = s
                .last_sets(&i.exercise_id, q.date)?
                .iter()
                .map(set_json)
                .collect();
            items.push(json!({
                "exercise": ex.as_ref().map(exercise_json),
                "sets": i.sets, "reps": i.reps, "last": last,
            }));
        }
        Ok(json!({ "template": template_json(&t), "items": items }))
    })
    .await
}

#[derive(Deserialize)]
struct Range {
    from: Date,
    to: Date,
}

async fn sessions(State(st): State<AppState>, Query(r): Query<Range>) -> Res {
    with_store(&st, move |s| {
        Ok(Value::Array(
            s.list_sessions(r.from, r.to)?
                .iter()
                .map(session_json)
                .collect(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct SetReq {
    exercise_id: String,
    #[serde(default)]
    reps: i64,
    #[serde(default)]
    weight_g: i64,
    #[serde(default)]
    duration_s: i64,
    #[serde(default)]
    distance_m: i64,
}

#[derive(Deserialize)]
struct SessionReq {
    id: Option<String>,
    date: Date,
    template_id: Option<String>,
    #[serde(default)]
    note: String,
    sets: Vec<SetReq>,
}

async fn save_session(State(st): State<AppState>, Json(r): Json<SessionReq>) -> Res {
    let session = Session {
        id: r
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string()),
        date: r.date,
        template_id: r.template_id,
        note: r.note.trim().chars().take(500).collect(),
        sets: r
            .sets
            .into_iter()
            .map(|x| SetRow {
                exercise_id: x.exercise_id,
                reps: x.reps,
                weight_g: x.weight_g,
                duration_s: x.duration_s,
                distance_m: x.distance_m,
            })
            .collect(),
    };
    session.validate().map_err(bad)?;
    with_store(&st, move |s| {
        if r.id.is_some() && s.get_session(&session.id)?.is_none() {
            return Err(not_found("no such session"));
        }
        if let Some(t) = &session.template_id
            && s.get_template(t)?.is_none()
        {
            return Err(bad("unknown routine"));
        }
        for x in &session.sets {
            if s.get_exercise(&x.exercise_id)?.is_none() {
                return Err(bad("unknown exercise in session"));
            }
        }
        s.save_session(&session)?;
        Ok(session_json(&session))
    })
    .await
}

async fn delete_session(State(st): State<AppState>, Path(id): Path<String>) -> Res {
    with_store(&st, move |s| {
        if s.delete_session(&id)? {
            Ok(json!({ "ok": true }))
        } else {
            Err(not_found("no such session"))
        }
    })
    .await
}

async fn summary(State(st): State<AppState>, Query(q): Query<DateQ>) -> Res {
    with_store(&st, move |s| Ok(summary_json(&s.gym_summary(q.date)?))).await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn plan_session_stats_summary_flow() {
        let (_d, st) = test_state();
        let app = routes(st);

        let (c, ex) = send(&app, get("/api/gym/exercises")).await;
        assert_eq!(c, 200);
        assert!(ex.as_array().unwrap().len() >= 20);
        let dup = json!({ "name": "squat", "muscle": "Legs", "kind": "weight" });
        assert_eq!(send(&app, post("/api/gym/exercises", dup)).await.0, 409);

        let t = json!({ "name": "Push", "items": [{ "exercise_id": "ex-bench-press", "sets": 3, "reps": 8 }] });
        let (c, t) = send(&app, post("/api/gym/templates", t)).await;
        assert_eq!(c, 200);
        let tid = t["id"].as_str().unwrap().to_string();
        let bad_t =
            json!({ "name": "X", "items": [{ "exercise_id": "nope", "sets": 3, "reps": 8 }] });
        assert_eq!(send(&app, post("/api/gym/templates", bad_t)).await.0, 400);

        // 2026-12-14 is a Monday
        let plan = json!({ "weekday": 0, "template_id": tid });
        assert_eq!(send(&app, post("/api/gym/plan", plan)).await.0, 200);
        assert_eq!(
            send(&app, post("/api/gym/plan", json!({ "weekday": 9 })))
                .await
                .0,
            400
        );

        let sess = |d: &str, w: i64| {
            json!({ "date": d, "template_id": tid,
                    "sets": [{ "exercise_id": "ex-bench-press", "reps": 5, "weight_g": w }] })
        };
        assert_eq!(
            send(&app, post("/api/gym/sessions", sess("2026-12-07", 60_000)))
                .await
                .0,
            200
        );
        let (_, today) = send(&app, get("/api/gym/today?date=2026-12-14")).await;
        assert_eq!(today["template"]["name"], "Push");
        assert_eq!(today["items"][0]["last"][0]["weight_g"], 60_000);

        let (_, s) = send(&app, post("/api/gym/sessions", sess("2026-12-14", 65_000))).await;
        let sid = s["id"].as_str().unwrap().to_string();
        let neg = json!({ "date": "2026-12-14", "sets": [{ "exercise_id": "ex-bench-press", "weight_g": -5 }] });
        assert_eq!(send(&app, post("/api/gym/sessions", neg)).await.0, 400);

        let (_, st) = send(&app, get("/api/gym/exercises/ex-bench-press/stats")).await;
        assert_eq!(st["records"]["max_weight_g"], 65_000);
        assert_eq!(st["progress"].as_array().unwrap().len(), 2);

        let (_, sum) = send(&app, get("/api/gym/summary?date=2026-12-14")).await;
        assert_eq!(sum["cards"].as_array().unwrap().len(), 3);
        assert!(sum["due"].as_array().unwrap().is_empty());

        let del = format!("/api/gym/sessions/{sid}/delete");
        assert_eq!(send(&app, post(&del, json!({}))).await.0, 200);
        assert_eq!(send(&app, post(&del, json!({}))).await.0, 404);
        let (_, list) = send(&app, get("/api/gym/sessions?from=2026-12-01&to=2026-12-31")).await;
        assert_eq!(list.as_array().unwrap().len(), 1);
    }
}
