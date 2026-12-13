//! Health endpoints: daily log, water quick-add, targets, summary.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::health::{HealthLog, Targets};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, gym::summary_json, with_store};

type Res = Result<Json<Value>, ApiError>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/health/log", get(logs).post(save_log))
        .route("/api/health/water", post(water))
        .route("/api/health/targets", get(targets).post(set_targets))
        .route("/api/health/summary", get(summary))
}

fn bad(msg: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn log_json(l: &HealthLog) -> Value {
    json!({
        "date": l.date.to_string(), "weight_g": l.weight_g, "sleep_min": l.sleep_min,
        "water_ml": l.water_ml, "steps": l.steps, "mood": l.mood, "note": l.note,
    })
}

fn targets_json(t: &Targets) -> Value {
    json!({ "water_ml": t.water_ml, "steps": t.steps, "sleep_min": t.sleep_min })
}

#[derive(Deserialize)]
struct Range {
    from: Date,
    to: Date,
}

async fn logs(State(st): State<AppState>, Query(r): Query<Range>) -> Res {
    with_store(&st, move |s| {
        Ok(Value::Array(
            s.list_health_logs(r.from, r.to)?
                .iter()
                .map(log_json)
                .collect(),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct LogReq {
    date: Date,
    weight_g: Option<i64>,
    sleep_min: Option<i64>,
    water_ml: Option<i64>,
    steps: Option<i64>,
    mood: Option<i64>,
    #[serde(default)]
    note: String,
}

/// Replaces the whole log for the date: send every field you want to keep.
async fn save_log(State(st): State<AppState>, Json(r): Json<LogReq>) -> Res {
    let log = HealthLog {
        date: r.date,
        weight_g: r.weight_g,
        sleep_min: r.sleep_min,
        water_ml: r.water_ml,
        steps: r.steps,
        mood: r.mood,
        note: r.note.trim().into(),
    };
    log.validate().map_err(bad)?;
    with_store(&st, move |s| {
        s.upsert_health_log(&log)?;
        Ok(log_json(&log))
    })
    .await
}

#[derive(Deserialize)]
struct WaterReq {
    date: Date,
    ml: i64,
}

async fn water(State(st): State<AppState>, Json(r): Json<WaterReq>) -> Res {
    if !(1..=5000).contains(&r.ml) {
        return Err(bad("add between 1 and 5000 ml"));
    }
    with_store(&st, move |s| {
        Ok(json!({ "water_ml": s.add_water(r.date, r.ml)? }))
    })
    .await
}

async fn targets(State(st): State<AppState>) -> Res {
    with_store(&st, |s| Ok(targets_json(&s.targets()?))).await
}

#[derive(Deserialize)]
struct TargetsReq {
    water_ml: i64,
    steps: i64,
    sleep_min: i64,
}

async fn set_targets(State(st): State<AppState>, Json(r): Json<TargetsReq>) -> Res {
    let t = Targets {
        water_ml: r.water_ml,
        steps: r.steps,
        sleep_min: r.sleep_min,
    };
    t.validate().map_err(bad)?;
    with_store(&st, move |s| {
        s.set_targets(&t)?;
        Ok(targets_json(&t))
    })
    .await
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

async fn summary(State(st): State<AppState>, Query(q): Query<DateQ>) -> Res {
    with_store(&st, move |s| Ok(summary_json(&s.health_summary(q.date)?))).await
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
    async fn log_water_targets_summary_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let log =
            json!({ "date": "2026-12-13", "weight_g": 70_400, "sleep_min": 450, "steps": 6000 });
        assert_eq!(send(&app, post("/api/health/log", log)).await.0, 200);
        let bad_mood = json!({ "date": "2026-12-13", "mood": 9 });
        assert_eq!(send(&app, post("/api/health/log", bad_mood)).await.0, 400);

        let w = json!({ "date": "2026-12-13", "ml": 250 });
        let (_, v) = send(&app, post("/api/health/water", w.clone())).await;
        assert_eq!(v["water_ml"], 250);
        let (_, v) = send(&app, post("/api/health/water", w)).await;
        assert_eq!(v["water_ml"], 500);
        let zero = json!({ "date": "2026-12-13", "ml": 0 });
        assert_eq!(send(&app, post("/api/health/water", zero)).await.0, 400);

        let (_, t) = send(&app, get("/api/health/targets")).await;
        assert_eq!(t["water_ml"], 2500);
        let new = json!({ "water_ml": 3000, "steps": 9000, "sleep_min": 450 });
        assert_eq!(send(&app, post("/api/health/targets", new)).await.0, 200);

        let (_, sum) = send(&app, get("/api/health/summary?date=2026-12-13")).await;
        assert_eq!(sum["cards"][0]["value"], "70.4 kg");
        assert_eq!(sum["cards"][2]["detail"], "of 3000 ml");
        let (_, l) = send(&app, get("/api/health/log?from=2026-12-01&to=2026-12-31")).await;
        assert_eq!(l[0]["water_ml"], 500);
    }
}
