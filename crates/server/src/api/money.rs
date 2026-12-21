//! Money endpoints: list, quick-add and delete transactions.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::money::{Direction, Status, Txn};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

use super::{ApiError, AppState, with_store};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/txns", get(list))
        .route("/api/txns/{id}/delete", post(delete))
        .route("/api/entry", post(add_entry))
}

#[derive(Serialize)]
struct TxnView<'a> {
    id: &'a str,
    account: &'a str,
    date: String,
    amount_minor: i64,
    credit: bool,
    category: Option<&'a str>,
    narration: &'a str,
    notes: Option<&'a str>,
    income_source: Option<&'a str>,
    status: &'static str,
}

fn view<'a>(t: &'a Txn, sources: &'a HashMap<String, String>) -> TxnView<'a> {
    TxnView {
        id: &t.id,
        account: &t.account,
        date: t.date.to_string(),
        amount_minor: t.amount_minor,
        credit: t.direction == Direction::Credit,
        category: t.category.as_deref(),
        narration: &t.narration,
        notes: t.notes.as_deref(),
        income_source: sources.get(&t.id).map(String::as_str),
        status: match t.status {
            Status::Provisional => "provisional",
            Status::Confirmed => "confirmed",
            Status::NeedsReview => "needs_review",
        },
    }
}

#[derive(Deserialize)]
struct Range {
    from: Date,
    to: Date,
}

async fn list(
    State(st): State<AppState>,
    Query(r): Query<Range>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    with_store(&st, move |s| {
        let txns = s.list_between(r.from, r.to)?;
        let sources = s.income_sources()?;
        Ok(txns
            .iter()
            .map(|t| serde_json::to_value(view(t, &sources)).unwrap_or_default())
            .collect())
    })
    .await
}

async fn delete(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    with_store(&st, move |s| {
        if s.delete_txn(&id)? {
            Ok(json!({ "ok": true }))
        } else {
            Err(ApiError::new(StatusCode::NOT_FOUND, "no such entry"))
        }
    })
    .await
}

#[derive(Deserialize)]
struct EntryReq {
    date: Date,
    text: String,
    account: Option<String>,
    income_source: Option<String>,
    note: Option<String>,
}

/// Quick entry in the owner's sheet syntax; category names go through aliases (core ledger).
async fn add_entry(
    State(st): State<AppState>,
    Json(req): Json<EntryReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let key = format!(
        "{}|{}|{:?}|{:?}|{:?}",
        req.date, req.text, req.account, req.income_source, req.note
    );
    if st.is_duplicate_entry(key) {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "that exact entry was just added; wait a few seconds to add it again",
        ));
    }
    with_store(&st, move |s| {
        let n = s.add_quick_entry(
            req.date,
            &req.text,
            req.account.as_deref(),
            req.income_source.as_deref(),
            req.note.as_deref(),
        )?;
        Ok(json!({ "added": n }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    #[tokio::test]
    async fn an_identical_entry_twice_in_a_row_is_refused() {
        let (_d, st) = test_state();
        let app = routes(st);
        let body = json!({ "date": "2027-01-05", "text": "Food(100)" });
        assert_eq!(
            send(&app, post("/api/entry", body.clone()))
                .await
                .0
                .as_u16(),
            200
        );
        assert_eq!(send(&app, post("/api/entry", body)).await.0.as_u16(), 409);
        let other = json!({ "date": "2027-01-05", "text": "Food(101)" });
        assert_eq!(send(&app, post("/api/entry", other)).await.0.as_u16(), 200);
    }

    #[tokio::test]
    async fn entry_list_delete_flow() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (code, v) = send(
            &app,
            post(
                "/api/entry",
                json!({ "date": "2026-12-13", "text": "Food(198) + Income(500)" }),
            ),
        )
        .await;
        assert_eq!((code.as_u16(), v["added"].as_u64()), (200, Some(2)));

        let bad = post(
            "/api/entry",
            json!({ "date": "2026-12-13", "text": "Snacks(60" }),
        );
        assert_eq!(send(&app, bad).await.0, 400);

        let get = || {
            Request::get("/api/txns?from=2026-12-01&to=2026-12-31")
                .body(Body::empty())
                .unwrap()
        };
        let (_, rows) = send(&app, get()).await;
        let rows = rows.as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        let income = rows.iter().find(|r| r["category"] == "Income").unwrap();
        assert_eq!(income["credit"], true);

        let id = rows[0]["id"].as_str().unwrap();
        let (code, _) = send(&app, post(&format!("/api/txns/{id}/delete"), json!({}))).await;
        assert_eq!(code, 200);
        assert_eq!(send(&app, get()).await.1.as_array().unwrap().len(), 1);
        let (code, _) = send(&app, post(&format!("/api/txns/{id}/delete"), json!({}))).await;
        assert_eq!(code, 404);
    }
}
