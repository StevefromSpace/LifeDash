// Health page: daily log (upsert per date), targets, 30-day trends.
// Server endpoints: crates/server/src/api/health.rs.
import { api, isoDay } from "./api.js";
import { barChart, lineChart } from "./charts.js";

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
const card = (title, ...kids) => el("section", { class: "card" }, el("h2", {}, title), ...kids);
const hm = (m) => `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
const kg = (g) => `${+(g / 1000).toFixed(1)} kg`;
/** Input text -> integer in `scale` units, or null when blank. */
const toInt = (v, scale = 1) => (v.trim() === "" ? null : Math.round(Number(v) * scale));
const shown = (v, scale = 1) => (v == null ? "" : String(v / scale));

const FIELDS = [
  ["weight_g", "Weight (kg)", 1000, "0.1"],
  ["sleep_min", "Sleep (hours)", 1 / 60, "0.25"],
  ["water_ml", "Water (ml)", 1, "50"],
  ["steps", "Steps", 1, "1"],
  ["mood", "Mood (1-5)", 1, "1"],
];

function logForm(date, log, targets, reload) {
  const err = el("p", { class: "error", role: "alert" });
  const inputs = {};
  const dateIn = el("input", { type: "date", value: date, onchange: (e) => reload(e.target.value) });
  const form = el("form", { class: "stack", onsubmit: async (e) => {
    e.preventDefault();
    err.textContent = "";
    const body = { date, note: note.value };
    for (const [k, , scale] of FIELDS) body[k] = toInt(inputs[k].value, scale);
    try { await api("/api/health/log", { method: "POST", json: body }); reload(date); } catch (x) { err.textContent = x.message; }
  } });
  const note = el("input", { maxlength: "500", value: log?.note || "", "aria-label": "Note" });
  form.append(el("label", { class: "field" }, el("span", { class: "muted" }, "Date"), dateIn));
  for (const [k, label, scale, step] of FIELDS) {
    inputs[k] = el("input", { type: "number", min: "0", step, inputmode: "decimal", value: shown(log?.[k], scale) });
    form.append(el("label", { class: "field" }, el("span", { class: "muted" }, label), inputs[k]));
  }
  const water = el("button", { type: "button", class: "btn", onclick: async () => {
    err.textContent = "";
    try { await api("/api/health/water", { method: "POST", json: { date, ml: 250 } }); reload(date); } catch (x) { err.textContent = x.message; }
  } }, "+250 ml water");
  form.append(el("label", { class: "field" }, el("span", { class: "muted" }, "Note"), note), err,
    el("div", { class: "row" }, el("button", { class: "btn", type: "submit" }, "Save day"), water),
    el("p", { class: "muted" }, "Saving replaces everything logged for this date."));
  return card("Daily log", form);
}

function targetsForm(t, reload, date) {
  const err = el("p", { class: "error", role: "alert" });
  const spec = [["water_ml", "Water (ml)", 1], ["steps", "Steps", 1], ["sleep_min", "Sleep (hours)", 1 / 60]];
  const ins = Object.fromEntries(spec.map(([k, , s]) => [k, el("input", { type: "number", min: "1", step: "any", value: String(t[k] / s) })]));
  const form = el("form", { class: "stack", onsubmit: async (e) => {
    e.preventDefault();
    err.textContent = "";
    const json = Object.fromEntries(spec.map(([k, , s]) => [k, Math.round(Number(ins[k].value) * s)]));
    try { await api("/api/health/targets", { method: "POST", json }); reload(date); } catch (x) { err.textContent = x.message; }
  } }, ...spec.map(([k, label]) => el("label", { class: "field" }, el("span", { class: "muted" }, label), ins[k])), err, el("button", { class: "btn", type: "submit" }, "Save targets"));
  return card("Targets", form);
}

function trends(logs, targets, date) {
  const lbl = (l) => l.date.slice(5);
  const weights = logs.filter((l) => l.weight_g != null).map((l) => ({ x: lbl(l), y: l.weight_g }));
  const sleeps = logs.filter((l) => l.sleep_min != null).map((l) => ({ x: lbl(l), y: l.sleep_min }));
  return [
    card("Weight, last 30 days", lineChart(weights, { label: `Weight to ${date}`, fmt: kg })),
    card("Sleep, last 30 days", barChart(sleeps, { label: `Sleep to ${date}`, fmt: hm, target: targets.sleep_min })),
  ];
}

async function load(view, date) {
  const from = isoDay(new Date(new Date(`${date}T12:00:00`).getTime() - 29 * 864e5));
  const [log, targets, logs, sum] = await Promise.all([
    api(`/api/health/log?from=${date}&to=${date}`), api("/api/health/targets"),
    api(`/api/health/log?from=${from}&to=${date}`), api(`/api/health/summary?date=${date}`),
  ]);
  const reload = (d) => load(view, d);
  const cards = el("section", { class: "card card-wide" }, el("h2", {}, "Today"),
    el("ul", { class: "list" }, ...sum.cards.map((c) => el("li", {}, el("span", {}, c.title), el("span", {}, `${c.value}${c.detail ? ` · ${c.detail}` : ""}`)))));
  view.replaceChildren(
    el("header", { class: "topbar" }, el("h1", { class: "brand" }, "Health")),
    el("div", { class: "grid" }, cards, logForm(date, log[0], targets, reload), targetsForm(targets, reload, date), ...trends(logs, targets, date)));
}

export function render(view) {
  return load(view, isoDay(new Date()));
}
