//! Money endpoints: list, quick-add and delete transactions.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::{
    entry,
    money::{Direction, Source, Status, Txn},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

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
    status: &'static str,
}

fn view(t: &Txn) -> TxnView<'_> {
    TxnView {
        id: &t.id,
        account: &t.account,
        date: t.date.to_string(),
        amount_minor: t.amount_minor,
        credit: t.direction == Direction::Credit,
        category: t.category.as_deref(),
        narration: &t.narration,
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
        Ok(txns
            .iter()
            .map(|t| serde_json::to_value(view(t)).unwrap_or_default())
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
}

/// Quick entry in the owner's sheet syntax. Category "Income" is money in; the rest is spending.
fn entry_txns(req: &EntryReq) -> Result<Vec<Txn>, entry::EntryError> {
    Ok(entry::parse(&req.text)?
        .into_iter()
        .map(|p| Txn {
            id: uuid::Uuid::now_v7().to_string(),
            account: entry::ACCOUNT.into(),
            date: req.date,
            amount_minor: p.amount_minor,
            currency: "INR".into(),
            direction: if p.category.eq_ignore_ascii_case("income") {
                Direction::Credit
            } else {
                Direction::Debit
            },
            rrn: None,
            narration: req.text.trim().into(),
            category: Some(p.category),
            notes: None,
            source: Source::Manual,
            status: Status::Confirmed,
            line_key: None,
        })
        .collect())
}

async fn add_entry(
    State(st): State<AppState>,
    Json(req): Json<EntryReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let txns = entry_txns(&req).map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "use the form Food(198) + Travel(40)",
        )
    })?;
    with_store(&st, move |s| Ok(json!({ "added": s.insert_new(&txns)? }))).await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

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
