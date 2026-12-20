//! Excel backup: download everything, or add a workbook back (see core `workbook.rs`).

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use lifedash_core::workbook::WorkbookError;
use serde_json::{Value, json};

use super::{ApiError, AppState, run_store};

/// A year of heavy use is well under 1 MiB; 8 MiB leaves room for years.
// shortcut: caps the compressed size only, not the unzipped size; add a zip-entry size check if files come from strangers.
const MAX_WORKBOOK: usize = 8 * 1024 * 1024;
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/backup.xlsx", get(export)).route(
        "/api/restore",
        post(import).layer(DefaultBodyLimit::max(MAX_WORKBOOK)),
    )
}

fn api_err(e: WorkbookError) -> ApiError {
    match e {
        WorkbookError::Bad(m) => ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, m),
        WorkbookError::Store(e) => e.into(),
    }
}

async fn export(State(st): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let bytes = run_store(&st, |s| s.export_workbook().map_err(api_err)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, XLSX),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"lifedash-backup.xlsx\"",
            ),
        ],
        bytes,
    ))
}

async fn import(State(st): State<AppState>, body: Bytes) -> Result<Json<Value>, ApiError> {
    let rows = run_store(&st, move |s| s.import_workbook(&body).map_err(api_err)).await?;
    let added: usize = rows.iter().map(|(_, n)| n).sum();
    Ok(Json(json!({ "added": added, "sheets": rows })))
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn backup_downloads_and_restore_rejects_junk() {
        let (_d, st) = test_state();
        let app = routes(st);
        let res = app
            .clone()
            .oneshot(
                Request::get("/api/backup.xlsx")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        let xlsx = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&xlsx[..2], b"PK"); // zip
        let ok = Request::post("/api/restore")
            .header("x-lifedash", "1")
            .body(Body::from(xlsx))
            .unwrap();
        assert_eq!(send(&app, ok).await.0, 200);
        let junk = Request::post("/api/restore")
            .header("x-lifedash", "1")
            .body(Body::from("nope"))
            .unwrap();
        assert_eq!(send(&app, junk).await.0, 422);
    }
}
