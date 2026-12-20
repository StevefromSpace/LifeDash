// Tasks / Notes / Reading page. Server endpoints: crates/server/src/api/tasks.rs.
// All user text goes in via textContent (notes keep line breaks through CSS pre-wrap).
import { $, api, isoDay } from "./api.js";
import { h } from "./goals.js";
import { confirmDialog } from "./money-ui.js";

const TEMPLATE = `
<header class="topbar"><h1 class="brand">Tasks</h1></header>
<div class="page">
<nav class="tabs" aria-label="Sections" id="tabs"></nav>
<p class="error" id="tasks-error" role="alert"></p>
<div id="tab-body" class="stack"></div>
</div>`;

const TABS = { tasks: "Tasks", notes: "Notes", reading: "Reading" };
const today = () => isoDay(new Date());
let tab = "tasks";
let filter = "today";

let busy = false;
async function post(path, json = {}) {
  if (busy) return;
  busy = true;
  try {
    $("tasks-error").textContent = "";
    await api(path, { method: "POST", json });
    await load();
  } catch (e) {
    await load().catch(() => {}); // put a flipped checkbox back
    $("tasks-error").textContent = e.message;
  } finally {
    busy = false;
  }
}

const field = (label, input) => h("label", {}, label, input);
const opts = (xs, sel) => xs.map((x) => h("option", { value: x, selected: x === sel }, x));

// ---- tasks ----
async function tasksTab(body) {
  const title = h("input", { maxlength: 200, required: true, placeholder: "New task", "aria-label": "Task" });
  const due = h("input", { type: "date", "aria-label": "Due date" });
  const prio = h("select", { "aria-label": "Priority" }, ...opts(["low", "normal", "high"], "normal"));
  const recur = h("select", { "aria-label": "Repeat" }, h("option", { value: "" }, "no repeat"), ...opts(["daily", "weekly", "monthly"]));
  const form = h("form", { class: "row", onsubmit: (e) => {
    e.preventDefault();
    post("/api/tasks", { title: title.value, due: due.value || null, priority: prio.value, recur: recur.value || null });
  } }, title, due, prio, recur, h("button", { class: "btn", type: "submit" }, "Add"));
  const filters = h("div", { class: "row" }, ...["today", "upcoming", "all", "done"].map((f) =>
    h("button", { class: "pill", type: "button", "aria-pressed": String(f === filter), onclick: () => { filter = f; load(); } }, f)));
  const tasks = await api(`/api/tasks?date=${today()}&filter=${filter}`);
  const rows = tasks.map((t) => h("li", { class: t.priority === "high" ? "prio-high" : "" },
    h("label", {},
      h("input", { type: "checkbox", checked: t.done, onchange: () => t.done ? post(`/api/tasks/${t.id}/reopen`) : post(`/api/tasks/${t.id}/done`, { date: today() }) }),
      " ", t.title),
    h("span", { class: "muted" }, [t.due, t.recur ? `repeats ${t.recur}` : null].filter(Boolean).join(" · ")),
    h("button", { class: "link-btn", type: "button", "aria-label": `Delete ${t.title}`, onclick: () => post(`/api/tasks/${t.id}/delete`) }, "x")));
  body.replaceChildren(h("section", { class: "card" }, form, filters,
    rows.length ? h("ul", { class: "list" }, ...rows) : h("p", { class: "muted" }, "Nothing here.")));
}

// ---- notes ----
let noteQuery = "";
async function notesTab(body) {
  const title = h("input", { maxlength: 200, required: true, placeholder: "Title", "aria-label": "Note title" });
  const text = h("textarea", { rows: 4, maxlength: 50000, "aria-label": "Note body" });
  const tags = h("input", { maxlength: 500, placeholder: "tags, comma separated", "aria-label": "Tags" });
  const form = h("form", { class: "stack", onsubmit: (e) => {
    e.preventDefault();
    post("/api/notes", { title: title.value, body: text.value, tags: tags.value });
  } }, title, text, tags, h("button", { class: "btn", type: "submit" }, "Add note"));
  const search = h("input", { type: "search", value: noteQuery, placeholder: "Search notes", "aria-label": "Search notes" });
  search.addEventListener("change", () => { noteQuery = search.value; load(); });
  const notes = await api(`/api/notes?q=${encodeURIComponent(noteQuery)}`);
  const cards = notes.map((n) => {
    const edit = () => {
      const t = h("input", { value: n.title, maxlength: 200, "aria-label": "Title" });
      const b = h("textarea", { rows: 8, maxlength: 50000, "aria-label": "Note body" });
      b.value = n.body;
      const dlg = h("dialog", { class: "confirm-dialog", "aria-label": "Edit note" });
      const cancel = h("button", { class: "btn btn-quiet", type: "button" }, "Cancel");
      cancel.addEventListener("click", () => dlg.close());
      dlg.addEventListener("close", () => dlg.remove());
      dlg.append(h("form", { class: "stack", method: "dialog", onsubmit: () =>
        post(`/api/notes/${n.id}`, { title: t.value, body: b.value, tags: n.tags, pinned: n.pinned }) },
        t, b, cancel, h("button", { class: "btn", type: "submit" }, "Save")));
      document.body.append(dlg);
      dlg.showModal();
    };
    return h("article", { class: "card" },
      h("h3", {}, (n.pinned ? "\u{1F4CC} " : "") + n.title),
      h("p", { class: "note-text" }, n.body),
      h("p", { class: "muted" }, [n.tags, n.updated.slice(0, 10)].filter(Boolean).join(" · ")),
      h("div", { class: "row" },
        h("button", { class: "link-btn", type: "button", onclick: () => post(`/api/notes/${n.id}`, { title: n.title, body: n.body, tags: n.tags, pinned: !n.pinned }) }, n.pinned ? "Unpin" : "Pin"),
        h("button", { class: "link-btn", type: "button", onclick: edit }, "Edit"),
        h("button", { class: "link-btn", type: "button", onclick: async () => { if (await confirmDialog("Delete this note?")) post(`/api/notes/${n.id}/delete`); } }, "Delete")));
  });
  body.replaceChildren(h("section", { class: "card" }, form), search, ...cards);
}

// ---- reading ----
async function readingTab(body) {
  const title = h("input", { maxlength: 200, required: true, placeholder: "Title", "aria-label": "Title" });
  const author = h("input", { maxlength: 500, placeholder: "Author", "aria-label": "Author" });
  const kind = h("select", { "aria-label": "Kind" }, ...opts(["book", "article", "course"]));
  const total = h("input", { type: "number", min: 0, placeholder: "Pages total", "aria-label": "Pages total" });
  const form = h("form", { class: "row", onsubmit: (e) => {
    e.preventDefault();
    post("/api/reading", { title: title.value, author: author.value, kind: kind.value, pages_total: Number(total.value) || 0 });
  } }, title, author, kind, total, h("button", { class: "btn", type: "submit" }, "Add"));
  const items = await api("/api/reading");
  const rows = items.map((i) => {
    const save = (patch) => post(`/api/reading/${i.id}`, { ...i, ...patch });
    const status = h("select", { "aria-label": `Status of ${i.title}`, onchange: (e) => save({ status: e.target.value }) }, ...opts(["want", "reading", "done"], i.status));
    const read = h("input", { type: "number", min: 0, value: i.pages_read, "aria-label": "Pages read", onchange: (e) => save({ pages_read: Number(e.target.value) || 0 }) });
    const rate = h("select", { "aria-label": "Rating", onchange: (e) => save({ rating: Number(e.target.value) || null }) },
      h("option", { value: "" }, "rating"), ...[1, 2, 3, 4, 5].map((r) => h("option", { value: r, selected: r === i.rating }, "\u2605".repeat(r))));
    const pct = i.pages_total ? Math.round((i.pages_read * 100) / i.pages_total) : null;
    return h("li", {},
      h("span", {}, `${i.title}${i.author ? " \u2014 " + i.author : ""} (${i.kind})${pct != null ? " " + pct + "%" : ""}`),
      h("span", { class: "row" }, status, i.status === "reading" ? read : null, i.status === "done" ? rate : null,
        h("button", { class: "link-btn", type: "button", "aria-label": `Delete ${i.title}`, onclick: () => post(`/api/reading/${i.id}/delete`) }, "x")));
  });
  body.replaceChildren(h("section", { class: "card" }, form,
    rows.length ? h("ul", { class: "list" }, ...rows) : h("p", { class: "muted" }, "Nothing on the list.")));
}

async function load() {
  for (const b of document.querySelectorAll("#tabs button")) b.setAttribute("aria-pressed", b.dataset.tab === tab);
  try {
    await { tasks: tasksTab, notes: notesTab, reading: readingTab }[tab]($("tab-body"));
  } catch (e) {
    $("tasks-error").textContent = e.message;
  }
}

export function render(view) {
  view.innerHTML = TEMPLATE; // static template, no user data
  $("tabs").replaceChildren(...Object.entries(TABS).map(([k, label]) =>
    h("button", { class: "pill", type: "button", "data-tab": k, onclick: () => { tab = k; load(); } }, label)));
  load();
}
