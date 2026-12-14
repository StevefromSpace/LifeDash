//! Bank statement import: the UI posts the raw PDF; the password travels in a header so it
//! never lands in a URL or log. Nothing is stored unless every row passes the balance check.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use lifedash_core::{
    money::Status,
    reconcile::reconcile,
    statement::{account_fits_bank, bank_code, bank_name, parse, pdf_words},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, AppState, with_store};

/// Bank PDFs of a few months are well under this.
const MAX_PDF: usize = 10 * 1024 * 1024;
pub const PASSWORD_HEADER: &str = "x-pdf-password";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/import/statement", post(import))
        .layer(DefaultBodyLimit::max(MAX_PDF))
}

#[derive(Deserialize)]
struct Target {
    account: String,
}

async fn import(
    State(st): State<AppState>,
    Query(q): Query<Target>,
    headers: HeaderMap,
    pdf: Bytes,
) -> Result<Json<Value>, ApiError> {
    let password = headers
        .get(PASSWORD_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    with_store(&st, move |s| {
        let account = s
            .account_name(&q.account)
            .map_err(|e| ApiError::new(StatusCode::BAD_REQUEST, e.to_string()))?;
        let bad = |e: lifedash_core::statement::ImportError| {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
        };
        let words = pdf_words(&pdf, &password).map_err(bad)?;
        // Importing bank X into account Y silently corrupts both balances, so refuse it.
        if let Some(code) = bank_code(&words)
            && !account_fits_bank(&account, &code)
        {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(
                    "This is a {} statement, but you picked the account \"{account}\". Pick the {} account and import again.",
                    bank_name(&code),
                    bank_name(&code)
                ),
            ));
        }
        let stmt = parse(&words, &account).map_err(bad)?;
        let existing: Vec<_> = s
            .list_between(stmt.from, stmt.to)?
            .into_iter()
            .filter(|t| t.account == account)
            .collect();
        let before: std::collections::HashMap<_, _> =
            existing.iter().map(|t| (t.id.clone(), t.clone())).collect();
        let out = reconcile(&existing, &stmt.lines, (stmt.from, stmt.to));
        let changed: Vec<_> = out
            .into_iter()
            .filter(|t| before.get(&t.id) != Some(t))
            .collect();
        let added = changed
            .iter()
            .filter(|t| !before.contains_key(&t.id))
            .count();
        let review = changed
            .iter()
            .filter(|t| t.status == Status::NeedsReview)
            .count();
        s.upsert_many(&changed)?;
        let categorised = s.auto_categorise()?;
        // The whole point: after import the app must show what the bank shows.
        let acc = s
            .accounts_on(&stmt.to.to_string())?
            .into_iter()
            .find(|a| a.name == account);
        let app_balance = acc.as_ref().map(|a| a.balance_minor);
        let starts = acc.map(|a| a.opening_date).unwrap_or_default();
        Ok(json!({
            "app_balance_minor": app_balance,
            "balance_ok": app_balance == Some(stmt.closing_minor),
            "account_starts": starts,
            "account": account,
            "from": stmt.from.to_string(),
            "to": stmt.to.to_string(),
            "lines": stmt.lines.len(),
            "added": added,
            "matched": changed.len() - added - review,
            "needs_review": review,
            "categorised": categorised,
            "opening_minor": stmt.opening_minor,
            "closing_minor": stmt.closing_minor,
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::super::test_util::*;
    use axum::{body::Body, http::Request};

    #[tokio::test]
    async fn rejects_non_pdf_and_unknown_account() {
        let (_d, st) = test_state();
        let app = super::super::routes(st);
        let req = |acct: &str| {
            Request::post(format!("/api/import/statement?account={acct}"))
                .header(super::super::CSRF_HEADER, "1")
                .body(Body::from("not a pdf"))
                .unwrap()
        };
        let (code, _) = send(&app, req("Nope")).await;
        assert_eq!(code, 400);
        let (code, _) = send(&app, post("/api/money/accounts", serde_json::json!({"name":"TestBank","kind":"bank","opening":"0","opening_date":"2026-01-01"}))).await;
        assert!(code.is_success(), "{code}");
        let (code, body) = send(&app, req("TestBank")).await;
        assert_eq!(code, 422, "{body}");
    }
}
