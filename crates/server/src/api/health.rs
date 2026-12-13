//! Health endpoints: weight log and summary.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use jiff::civil::Date;
use lifedash_core::health::HealthLog;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, gym::summary_json, with_store};

type Res = Result<Json<Value>, ApiError>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/health/log", get(logs).post(save_log))
        .route("/api/health/summary", get(summary))
}

fn bad(msg: &'static str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, msg)
}

fn log_json(l: &HealthLog) -> Value {
    json!({ "date": l.date.to_string(), "weight_g": l.weight_g, "note": l.note })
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
    #[serde(default)]
    note: String,
}

/// Replaces weight and note for the date.
async fn save_log(State(st): State<AppState>, Json(r): Json<LogReq>) -> Res {
    let log = HealthLog {
        date: r.date,
        weight_g: r.weight_g,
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
    async fn weight_log_and_summary_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let log = json!({ "date": "2026-12-13", "weight_g": 70_400, "note": "after gym" });
        assert_eq!(send(&app, post("/api/health/log", log)).await.0, 200);
        let bad = json!({ "date": "2026-12-13", "weight_g": -5 });
        assert_eq!(send(&app, post("/api/health/log", bad)).await.0, 400);

        let (_, sum) = send(&app, get("/api/health/summary?date=2026-12-13")).await;
        assert_eq!(sum["cards"][0]["value"], "70.4 kg");
        let (_, l) = send(&app, get("/api/health/log?from=2026-12-01&to=2026-12-31")).await;
        assert_eq!(l[0]["weight_g"], 70_400);
    }
}
