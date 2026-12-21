//! Tasks, notes and reading-list endpoints, plus the tasks dashboard summary.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::{
    notes::Note,
    reading::{KINDS, READING_STATUSES, ReadingItem},
    tasks::{PRIORITIES, RECURRENCES, Task, TaskFilter},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    ApiError, AppState,
    goals::{bad, clean, not_found, one_of, summary_json},
    with_store,
};

const MAX_TITLE: usize = 200;
// Under Excel's 32,767-character cell limit: a longer note would make the whole backup fail.
const MAX_BODY_TEXT: usize = 30_000;
const MAX_SHORT: usize = 500;
const MAX_PAGES: i64 = 1_000_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list_tasks).post(add_task))
        .route("/api/tasks/summary", get(summary))
        .route("/api/tasks/{id}/done", post(done_task))
        .route("/api/tasks/{id}/reopen", post(reopen_task))
        .route("/api/tasks/{id}/delete", post(delete_task))
        .route("/api/notes", get(list_notes).post(add_note))
        .route("/api/notes/{id}", post(update_note))
        .route("/api/notes/{id}/delete", post(delete_note))
        .route("/api/reading", get(list_reading).post(add_reading))
        .route("/api/reading/{id}", post(update_reading))
        .route("/api/reading/{id}/delete", post(delete_reading))
}

fn ok() -> Value {
    json!({ "ok": true })
}

fn hit(found: bool, what: &str) -> Result<Value, ApiError> {
    found.then(ok).ok_or_else(|| not_found(what))
}

#[derive(Deserialize)]
struct DateQ {
    date: Date,
}

async fn summary(
    State(st): State<AppState>,
    Query(q): Query<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| Ok(summary_json(s.tasks_summary(q.date)?))).await
}

// ---- tasks ----

#[derive(Deserialize)]
struct TaskQ {
    date: Date,
    #[serde(default = "today_filter")]
    filter: String,
}

fn today_filter() -> String {
    "today".into()
}

async fn list_tasks(
    State(st): State<AppState>,
    Query(q): Query<TaskQ>,
) -> Result<Json<Vec<Value>>, ApiError> {
    let filter = TaskFilter::parse(&q.filter).ok_or_else(|| bad("unknown filter"))?;
    with_store(&st, move |s| {
        Ok(s.list_tasks(filter, q.date)?
            .iter()
            .map(|t| {
                json!({"id": t.id, "title": t.title, "due": t.due.map(|d| d.to_string()),
                       "priority": t.priority, "done": t.done, "recur": t.recur})
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct TaskReq {
    title: String,
    due: Option<Date>,
    #[serde(default = "normal")]
    priority: String,
    recur: Option<String>,
}

fn normal() -> String {
    "normal".into()
}

async fn add_task(
    State(st): State<AppState>,
    Json(r): Json<TaskReq>,
) -> Result<Json<Value>, ApiError> {
    one_of(&r.priority, PRIORITIES, "priority")?;
    if let Some(rc) = &r.recur {
        one_of(rc, RECURRENCES, "recur")?;
    }
    let task = Task {
        id: uuid::Uuid::now_v7().to_string(),
        title: clean(&r.title, MAX_TITLE, "title")?,
        due: r.due,
        priority: r.priority,
        done: false,
        recur: r.recur,
    };
    with_store(&st, move |s| {
        s.add_task(&task)?;
        Ok(json!({ "id": task.id }))
    })
    .await
}

async fn done_task(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(q): Json<DateQ>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| {
        let r = s
            .complete_task(&id, q.date)?
            .ok_or_else(|| not_found("open task"))?;
        Ok(json!({ "ok": true, "next_id": r }))
    })
    .await
}

async fn reopen_task(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| hit(s.reopen_task(&id)?, "done task")).await
}

async fn delete_task(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| hit(s.delete_task(&id)?, "task")).await
}

// ---- notes ----

#[derive(Deserialize)]
struct NoteQ {
    q: Option<String>,
}

async fn list_notes(
    State(st): State<AppState>,
    Query(q): Query<NoteQ>,
) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, move |s| {
        Ok(s.list_notes(q.q.as_deref())?
            .iter()
            .map(|n| {
                json!({"id": n.id, "title": n.title, "body": n.body, "tags": n.tags,
                       "pinned": n.pinned, "updated": n.updated})
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct NoteReq {
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    pinned: bool,
}

fn note_from(id: String, r: NoteReq) -> Result<Note, ApiError> {
    if r.body.chars().count() > MAX_BODY_TEXT || r.tags.chars().count() > MAX_SHORT {
        return Err(bad("note too long"));
    }
    Ok(Note {
        id,
        title: clean(&r.title, MAX_TITLE, "title")?,
        body: r.body,
        tags: r.tags.trim().into(),
        pinned: r.pinned,
        updated: String::new(),
    })
}

async fn add_note(
    State(st): State<AppState>,
    Json(r): Json<NoteReq>,
) -> Result<Json<Value>, ApiError> {
    let note = note_from(uuid::Uuid::now_v7().to_string(), r)?;
    with_store(&st, move |s| {
        s.add_note(&note)?;
        Ok(json!({ "id": note.id }))
    })
    .await
}

async fn update_note(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<NoteReq>,
) -> Result<Json<Value>, ApiError> {
    let note = note_from(id, r)?;
    with_store(&st, move |s| hit(s.update_note(&note)?, "note")).await
}

async fn delete_note(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| hit(s.delete_note(&id)?, "note")).await
}

// ---- reading ----

async fn list_reading(State(st): State<AppState>) -> Result<Json<Vec<Value>>, ApiError> {
    with_store(&st, move |s| {
        Ok(s.list_reading()?
            .iter()
            .map(|i| {
                json!({"id": i.id, "title": i.title, "author": i.author, "kind": i.kind,
                       "status": i.status, "pages_total": i.pages_total, "pages_read": i.pages_read,
                       "rating": i.rating, "notes": i.notes})
            })
            .collect())
    })
    .await
}

#[derive(Deserialize)]
struct ReadingReq {
    title: String,
    #[serde(default)]
    author: String,
    #[serde(default = "book")]
    kind: String,
    #[serde(default = "want")]
    status: String,
    #[serde(default)]
    pages_total: i64,
    #[serde(default)]
    pages_read: i64,
    rating: Option<i64>,
    #[serde(default)]
    notes: String,
}

fn book() -> String {
    "book".into()
}

fn want() -> String {
    "want".into()
}

fn reading_from(id: String, r: ReadingReq) -> Result<ReadingItem, ApiError> {
    one_of(&r.kind, KINDS, "kind")?;
    one_of(&r.status, READING_STATUSES, "status")?;
    if !(0..=MAX_PAGES).contains(&r.pages_total) || !(0..=MAX_PAGES).contains(&r.pages_read) {
        return Err(bad("pages out of range"));
    }
    if r.rating.is_some_and(|x| !(1..=5).contains(&x)) {
        return Err(bad("rating must be 1-5"));
    }
    if r.author.chars().count() > MAX_SHORT || r.notes.chars().count() > MAX_BODY_TEXT {
        return Err(bad("text too long"));
    }
    Ok(ReadingItem {
        id,
        title: clean(&r.title, MAX_TITLE, "title")?,
        author: r.author.trim().into(),
        kind: r.kind,
        status: r.status,
        pages_total: r.pages_total,
        pages_read: r.pages_read,
        rating: r.rating,
        notes: r.notes,
    })
}

async fn add_reading(
    State(st): State<AppState>,
    Json(r): Json<ReadingReq>,
) -> Result<Json<Value>, ApiError> {
    let item = reading_from(uuid::Uuid::now_v7().to_string(), r)?;
    with_store(&st, move |s| {
        s.add_reading(&item)?;
        Ok(json!({ "id": item.id }))
    })
    .await
}

async fn update_reading(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(r): Json<ReadingReq>,
) -> Result<Json<Value>, ApiError> {
    let item = reading_from(id, r)?;
    with_store(&st, move |s| hit(s.update_reading(&item)?, "item")).await
}

async fn delete_reading(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    with_store(&st, move |s| hit(s.delete_reading(&id)?, "item")).await
}

#[cfg(test)]
mod tests {
    use super::super::{routes, test_util::*};
    use axum::{body::Body, http::Request};
    use serde_json::json;

    fn get(u: &str) -> Request<Body> {
        Request::get(u.to_string()).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn task_recurrence_and_validation() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (c, _) = send(
            &app,
            post("/api/tasks", json!({"title":"x","priority":"urgent"})),
        )
        .await;
        assert_eq!(c, 400);
        let (c, _) = send(&app, post("/api/tasks", json!({"title":"  "}))).await;
        assert_eq!(c, 400);
        let (_, v) = send(
            &app,
            post(
                "/api/tasks",
                json!({"title":"Gym","due":"2026-12-13","recur":"daily"}),
            ),
        )
        .await;
        let id = v["id"].as_str().unwrap().to_string();
        let (_, l) = send(&app, get("/api/tasks?date=2026-12-13&filter=today")).await;
        assert_eq!(l.as_array().unwrap().len(), 1);
        let (c, v) = send(
            &app,
            post(
                &format!("/api/tasks/{id}/done"),
                json!({"date":"2026-12-13"}),
            ),
        )
        .await;
        assert_eq!(c, 200);
        assert!(v["next_id"].is_string());
        let (c, _) = send(
            &app,
            post(
                &format!("/api/tasks/{id}/done"),
                json!({"date":"2026-12-13"}),
            ),
        )
        .await;
        assert_eq!(c, 404);
        let (_, l) = send(&app, get("/api/tasks?date=2026-12-13&filter=upcoming")).await;
        assert_eq!(l[0]["due"], "2026-12-14");
        let (c, _) = send(&app, get("/api/tasks?date=2026-12-13&filter=bogus")).await;
        assert_eq!(c, 400);
        let (_, s) = send(&app, get("/api/tasks/summary?date=2026-12-13")).await;
        assert_eq!(s["cards"][0]["title"], "Tasks");
        assert_eq!(s["due"][0]["kind"], "task");
    }

    #[tokio::test]
    async fn a_note_too_long_for_the_backup_is_refused() {
        let (_d, st) = test_state();
        let app = routes(st);
        let long = |n: usize| json!({"title":"A","body":"x".repeat(n)});
        assert_eq!(
            send(&app, post("/api/notes", long(30_000)))
                .await
                .0
                .as_u16(),
            200
        );
        assert_eq!(
            send(&app, post("/api/notes", long(30_001)))
                .await
                .0
                .as_u16(),
            400
        );
    }

    #[tokio::test]
    async fn notes_and_reading() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (_, v) = send(
            &app,
            post(
                "/api/notes",
                json!({"title":"A","body":"<b>hi</b>\nline","tags":"x"}),
            ),
        )
        .await;
        let id = v["id"].as_str().unwrap().to_string();
        let (_, l) = send(&app, get("/api/notes?q=line")).await;
        assert_eq!(l[0]["body"], "<b>hi</b>\nline"); // stored verbatim; UI uses textContent
        let (c, _) = send(
            &app,
            post(
                &format!("/api/notes/{id}"),
                json!({"title":"B","pinned":true}),
            ),
        )
        .await;
        assert_eq!(c, 200);
        let (_, l) = send(&app, get("/api/notes?q=nomatch")).await;
        assert!(l.as_array().unwrap().is_empty());
        let (c, _) = send(&app, post("/api/reading", json!({"title":"B","rating":9}))).await;
        assert_eq!(c, 400);
        let (c, v) = send(
            &app,
            post(
                "/api/reading",
                json!({"title":"Book","pages_total":100,"pages_read":30,"status":"reading"}),
            ),
        )
        .await;
        assert_eq!(c, 200);
        let rid = v["id"].as_str().unwrap().to_string();
        let (_, s) = send(&app, get("/api/tasks/summary?date=2026-12-13")).await;
        assert_eq!(s["cards"][1]["value"], "1");
        let (c, _) = send(&app, post(&format!("/api/reading/{rid}/delete"), json!({}))).await;
        assert_eq!(c, 200);
        let (c, _) = send(&app, post(&format!("/api/reading/{rid}/delete"), json!({}))).await;
        assert_eq!(c, 404);
    }
}
