// Gym page: log sessions (pre-filled from the weekly plan), routines, plan, records + progress.
// Server endpoints: crates/server/src/api/gym.rs. Weights are grams, distances metres, time seconds.
import { api, isoDay } from "./api.js";
import { lineChart } from "./charts.js";
import { weightCards } from "./weight.js";
import { confirmDialog } from "./money-ui.js";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const kg = (g) => `${+(g / 1000).toFixed(2)} kg`;
const num = (v) => Math.max(0, Number.parseFloat(v) || 0);

function el(tag, props = {}, ...kids) {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") n.className = v;
    else if (k.startsWith("on") || k === "value") n[k] = v;
    else if (v !== false && v != null) n.setAttribute(k, v === true ? "" : v);
  }
  n.append(...kids);
  return n;
}
const btn = (text, onclick, cls = "link-btn") => el("button", { type: "button", class: cls, onclick }, text);
const field = (label, input) => el("label", { class: "field" }, el("span", { class: "muted" }, label), input);
const card = (title, ...kids) => el("section", { class: "card card-wide gym-card" }, el("h2", {}, title), ...kids);

const S = { ex: new Map(), templates: [], plan: [], draft: null, editing: null, root: null };

function exSelect(value, onchange) {
  const sel = el("select", { "aria-label": "Exercise", onchange });
  for (const e of S.ex.values()) sel.append(el("option", { value: e.id }, `${e.name} (${e.muscle})`));
  if (value) sel.value = value;
  return sel;
}

function describeSets(sets, kind) {
  if (!sets.length) return "no history";
  return sets
    .map((s) => (kind === "cardio" ? `${Math.round(s.duration_s / 60)} min${s.distance_m ? `, ${+(s.distance_m / 1000).toFixed(2)} km` : ""}` : `${s.weight_g ? kg(s.weight_g) + " × " : ""}${s.reps}`))
    .join(" · ");
}

// ---- Session logger -------------------------------------------------------------------
const blankRow = (kind, last = {}) => ({
  reps: last.reps || "",
  kg: last.weight_g ? String(last.weight_g / 1000) : "",
  min: last.duration_s ? String(Math.round(last.duration_s / 60)) : "",
  km: last.distance_m ? String(last.distance_m / 1000) : "",
});

function newDraft(date = isoDay(new Date())) {
  return { id: null, date, template_id: null, note: "", blocks: [] };
}

async function blockFor(exId, date, target, count, useLast) {
  const ex = S.ex.get(exId);
  const last = useLast ? (await api(`/api/gym/exercises/${encodeURIComponent(exId)}/last?date=${date}`)).sets : [];
  const rows = Array.from({ length: count }, (_, i) => blankRow(ex.kind, last[i] || last[last.length - 1] || { reps: target || 0 }));
  return { exId, target, last: describeSets(last, ex.kind), rows };
}

async function startFrom(templateId) {
  const d = S.draft;
  const q = `date=${d.date}${templateId ? `&template_id=${encodeURIComponent(templateId)}` : ""}`;
  const t = await api(`/api/gym/today?${q}`);
  if (!t.template) throw new Error("no routine planned for that day");
  S.draft = { ...newDraft(d.date), template_id: t.template.id };
  for (const i of t.items) {
    if (!i.exercise) continue;
    const ex = S.ex.get(i.exercise.id);
    const last = i.last;
    const rows = Array.from({ length: i.sets }, (_, n) => blankRow(ex.kind, last[n] || last[last.length - 1] || { reps: i.reps }));
    S.draft.blocks.push({ exId: ex.id, target: `${i.sets} × ${i.reps}`, last: describeSets(last, ex.kind), rows });
  }
}

function rowInputs(block, row, kind, i) {
  const bind = (key, label, step) => el("input", { type: "number", min: "0", step, inputmode: "decimal", "aria-label": `${label}, set ${i + 1}`, placeholder: label, value: row[key], oninput: (e) => (row[key] = e.target.value) });
  return kind === "cardio" ? [bind("min", "min", "1"), bind("km", "km", "0.01")] : [bind("kg", "kg", "0.25"), bind("reps", "reps", "1")];
}

function blockView(block, rerender) {
  const ex = S.ex.get(block.exId);
  const rows = el("div", { class: "set-rows" });
  block.rows.forEach((row, i) => rows.append(el("div", { class: "set-row" }, el("span", { class: "muted" }, `${i + 1}`), ...rowInputs(block, row, ex.kind, i), btn("✕", () => { block.rows.splice(i, 1); rerender(); })))); // ✕
  return el("div", { class: "ex-block" },
    el("h3", {}, ex.name, block.target ? el("span", { class: "muted" }, ` ${block.target}`) : ""),
    el("p", { class: "muted" }, `Last time: ${block.last}`),
    rows,
    btn("+ Add set", () => { block.rows.push({ ...(block.rows[block.rows.length - 1] || blankRow(ex.kind)) }); rerender(); }),
    btn("Remove exercise", () => { S.draft.blocks = S.draft.blocks.filter((b) => b !== block); rerender(); }),
  );
}

function draftSets() {
  const out = [];
  for (const b of S.draft.blocks) {
    const cardio = S.ex.get(b.exId).kind === "cardio";
    for (const r of b.rows) {
      const set = cardio
        ? { duration_s: Math.round(num(r.min) * 60), distance_m: Math.round(num(r.km) * 1000) }
        : { weight_g: Math.round(num(r.kg) * 1000), reps: Math.round(num(r.reps)) };
      if (Object.values(set).some((v) => v > 0)) out.push({ exercise_id: b.exId, ...set });
    }
  }
  return out;
}

function loggerCard() {
  const d = S.draft;
  const err = el("p", { class: "error", role: "alert" });
  const rerender = () => S.root.querySelector("#logger").replaceWith(loggerCard());
  const guard = (fn) => async () => { err.textContent = ""; try { await fn(); } catch (e) { err.textContent = e.message; } };
  const tSel = el("select", { "aria-label": "Routine" }, el("option", { value: "" }, "Today's plan"), ...S.templates.map((t) => el("option", { value: t.id }, t.name)));
  const adder = exSelect(null);
  const card_ = card(d.id ? "Edit session" : "Log a session",
    el("div", { class: "row" },
      field("Date", el("input", { type: "date", value: d.date, onchange: (e) => (d.date = e.target.value) })),
      field("Start from", tSel),
      btn("Start workout", guard(async () => { await startFrom(tSel.value); rerender(); }), "btn")),
    ...d.blocks.map((b) => blockView(b, rerender)),
    el("div", { class: "row" }, field("Add exercise", adder), btn("Add", guard(async () => { d.blocks.push(await blockFor(adder.value, d.date, "", 1, true)); rerender(); }), "btn")),
    field("Note", el("input", { value: d.note, maxlength: "500", oninput: (e) => (d.note = e.target.value) })),
    err,
    el("div", { class: "row" },
      btn(d.id ? "Save changes" : "Save session", guard(async () => {
        const sets = draftSets();
        if (!sets.length) throw new Error("add at least one set with numbers in it");
        await api("/api/gym/sessions", { method: "POST", json: { id: d.id, date: d.date, template_id: d.template_id, note: d.note, sets } });
        S.draft = newDraft(d.date);
        await load();
      }), "btn"),
      d.id ? btn("Cancel edit", () => { S.draft = newDraft(); rerender(); }) : ""));
  card_.id = "logger";
  return card_;
}

// ---- History --------------------------------------------------------------------------
function sessionToDraft(s) {
  const blocks = [];
  for (const set of s.sets) {
    let b = blocks.find((x) => x.exId === set.exercise_id);
    if (!b) blocks.push((b = { exId: set.exercise_id, target: "", last: "not loaded while editing", rows: [] }));
    b.rows.push(blankRow(S.ex.get(set.exercise_id)?.kind, set));
  }
  return { id: s.id, date: s.date, template_id: s.template_id, note: s.note, blocks };
}

function historyCard(sessions) {
  const list = el("ul", { class: "list" });
  for (const s of sessions) {
    const t = S.templates.find((x) => x.id === s.template_id);
    const names = [...new Set(s.sets.map((x) => S.ex.get(x.exercise_id)?.name || "?"))].join(", ");
    const label = `${s.date}${t ? ` · ${t.name}` : ""}`;
    list.append(el("li", {},
      el("span", {}, `${label} — ${s.sets.length} sets`, el("br"), el("span", { class: "muted" }, names)),
      el("span", {},
        btn("Edit", () => { S.draft = sessionToDraft(s); S.root.querySelector("#logger").replaceWith(loggerCard()); scrollTo(0, 0); }),
        btn("Delete", async () => { if (await confirmDialog(`Delete session on ${s.date}?`)) { await api(`/api/gym/sessions/${encodeURIComponent(s.id)}/delete`, { method: "POST", json: {} }); load(); } }))));
  }
  if (!sessions.length) list.append(el("li", {}, "No sessions in the last 90 days"));
  return card("History", list);
}

// ---- Progress -------------------------------------------------------------------------
const PROGRESS = { weight: ["Est. 1RM", (v) => kg(v)], bodyweight: ["Best reps", String], cardio: ["Distance (m) or time (s)", String] };

async function loadProgress(box, id) {
  const st = await api(`/api/gym/exercises/${encodeURIComponent(id)}/stats`);
  const [name, fmt] = PROGRESS[st.exercise.kind];
  const r = st.records;
  const recs = { weight: [`Heaviest ${kg(r.max_weight_g)}`, `Best est. 1RM ${kg(r.best_1rm_g)}`, `Most reps ${r.max_reps}`], bodyweight: [`Most reps ${r.max_reps}`, `Heaviest added ${kg(r.max_weight_g)}`], cardio: [`Longest ${+(r.max_distance_m / 1000).toFixed(2)} km`, `Longest time ${Math.round(r.max_duration_s / 60)} min`] }[st.exercise.kind];
  box.replaceChildren(
    el("ul", { class: "list" }, ...recs.map((t) => el("li", {}, t))),
    el("p", { class: "muted" }, `${name} per session`),
    lineChart(st.progress.map((p) => ({ x: p.date.slice(5), y: p.value })), { label: `${st.exercise.name} ${name} over time`, fmt }));
}

function progressCard() {
  const box = el("div", { class: "stack" });
  const sel = exSelect("ex-bench-press", () => loadProgress(box, sel.value));
  const c = card("Records & progress", field("Exercise", sel), box);
  loadProgress(box, sel.value);
  return c;
}

// ---- Routines + plan ------------------------------------------------------------------
function routineEditor() {
  const err = el("p", { class: "error", role: "alert" });
  const name = el("input", { maxlength: "60", placeholder: "Push / Pull / Legs", "aria-label": "Routine name" });
  const rows = el("div", { class: "stack" });
  const addRow = (it = { exercise_id: S.ex.keys().next().value, sets: 3, reps: 8 }) => {
    const sel = exSelect(it.exercise_id);
    const sets = el("input", { type: "number", min: "1", max: "100", value: it.sets, "aria-label": "Sets" });
    const reps = el("input", { type: "number", min: "0", value: it.reps, "aria-label": "Reps" });
    const row = el("div", { class: "set-row", "data-row": "" }, sel, sets, el("span", {}, "×"), reps, btn("✕", () => row.remove()));
    row.read = () => ({ exercise_id: sel.value, sets: Number(sets.value), reps: Number(reps.value) });
    rows.append(row);
  };
  addRow();
  const form = el("form", { class: "stack", onsubmit: async (e) => {
    e.preventDefault();
    err.textContent = "";
    try {
      await api("/api/gym/templates", { method: "POST", json: { id: form.dataset.id || null, name: name.value, items: [...rows.children].map((r) => r.read()) } });
      load();
    } catch (x) { err.textContent = x.message; }
  } }, field("New routine", name), rows, btn("+ Exercise", () => addRow()), err, el("button", { class: "btn", type: "submit" }, "Save routine"));
  form.edit = (t) => { form.dataset.id = t.id; name.value = t.name; rows.replaceChildren(); t.items.forEach(addRow); };
  return form;
}

function routinesCard() {
  const editor = routineEditor();
  const list = el("ul", { class: "list" });
  for (const t of S.templates) {
    list.append(el("li", {}, el("span", {}, `${t.name} — ${t.items.map((i) => `${S.ex.get(i.exercise_id)?.name || "?"} ${i.sets}×${i.reps}`).join(", ")}`),
      el("span", {}, btn("Edit", () => editor.edit(t)), btn("Delete", async () => { if (await confirmDialog(`Delete routine "${t.name}"?`)) { await api(`/api/gym/templates/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} }); load(); } }))));
  }
  if (!S.templates.length) list.append(el("li", {}, "No routines yet"));

  const planRow = el("div", { class: "plan-grid" });
  DAYS.forEach((d, i) => {
    const sel = el("select", { "aria-label": `${d} routine`, onchange: async () => { await api("/api/gym/plan", { method: "POST", json: { weekday: i, template_id: sel.value || null } }); } },
      el("option", { value: "" }, "Rest"), ...S.templates.map((t) => el("option", { value: t.id }, t.name)));
    sel.value = S.plan[i] || "";
    planRow.append(field(d, sel));
  });
  return card("Routines & weekly plan", list, editor, el("h3", {}, "Weekly plan"), planRow, exerciseForm());
}

function exerciseForm() {
  const err = el("p", { class: "error", role: "alert" });
  const name = el("input", { required: true, maxlength: "60", "aria-label": "Exercise name" });
  const muscle = el("input", { maxlength: "40", placeholder: "Chest", "aria-label": "Muscle group" });
  const kind = el("select", { "aria-label": "Kind" }, ...["weight", "bodyweight", "cardio"].map((k) => el("option", { value: k }, k)));
  return el("form", { class: "stack", onsubmit: async (e) => {
    e.preventDefault();
    err.textContent = "";
    try { await api("/api/gym/exercises", { method: "POST", json: { name: name.value, muscle: muscle.value || "Other", kind: kind.value } }); load(); } catch (x) { err.textContent = x.message; }
  } }, el("h3", {}, "Add an exercise"), el("div", { class: "row" }, name, muscle, kind), err, el("button", { class: "btn", type: "submit" }, "Add exercise"));
}

// ---- Page -----------------------------------------------------------------------------
async function load() {
  const today = isoDay(new Date());
  const from = isoDay(new Date(Date.now() - 90 * 864e5));
  const [exs, templates, plan, sessions, weight] = await Promise.all([
    api("/api/gym/exercises"), api("/api/gym/templates"), api("/api/gym/plan"),
    api(`/api/gym/sessions?from=${from}&to=${today}`), weightBox(today),
  ]);
  S.ex = new Map(exs.map((e) => [e.id, e]));
  S.templates = templates;
  S.plan = plan.days;
  S.draft ||= newDraft();
  S.root.replaceChildren(
    el("header", { class: "topbar" }, el("h1", { class: "brand" }, "Gym")),
    el("div", { class: "grid" }, loggerCard(), historyCard(sessions), progressCard(), routinesCard()),
    weight);
}

// Weight lives in its own grid so changing its date re-renders only that part.
async function weightBox(date, box = el("div", { class: "grid", "aria-label": "Body weight" })) {
  box.replaceChildren(...(await weightCards(date, (d) => weightBox(d, box))));
  return box;
}

export function render(view) {
  S.root = view;
  S.draft = null;
  return load();
}
