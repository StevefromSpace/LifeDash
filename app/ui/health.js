// Health page: weight log and 90-day trend. Server endpoints: crates/server/src/api/health.rs.
import { api, isoDay } from "./api.js";
import { lineChart } from "./charts.js";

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
const kg = (g) => `${+(g / 1000).toFixed(1)} kg`;

function logForm(date, log, reload) {
  const err = el("p", { class: "error", role: "alert" });
  const dateIn = el("input", { type: "date", value: date, onchange: (e) => reload(e.target.value) });
  const weight = el("input", { type: "number", min: "1", step: "0.1", inputmode: "decimal", required: true,
    value: log?.weight_g == null ? "" : String(log.weight_g / 1000) });
  const note = el("input", { maxlength: "500", value: log?.note || "" });
  const form = el("form", { class: "stack", onsubmit: async (e) => {
    e.preventDefault();
    err.textContent = "";
    const json = { date, weight_g: Math.round(Number(weight.value) * 1000), note: note.value };
    try { await api("/api/health/log", { method: "POST", json }); reload(date); } catch (x) { err.textContent = x.message; }
  } },
  el("label", { class: "field" }, el("span", { class: "muted" }, "Date"), dateIn),
  el("label", { class: "field" }, el("span", { class: "muted" }, "Weight (kg)"), weight),
  el("label", { class: "field" }, el("span", { class: "muted" }, "Note"), note),
  err, el("button", { class: "btn", type: "submit" }, "Save"));
  return card("Log weight", form);
}

async function load(view, date) {
  const from = isoDay(new Date(new Date(`${date}T12:00:00`).getTime() - 89 * 864e5));
  const [logs, sum] = await Promise.all([
    api(`/api/health/log?from=${from}&to=${date}`), api(`/api/health/summary?date=${date}`),
  ]);
  const w = sum.cards[0];
  const points = logs.filter((l) => l.weight_g != null).map((l) => ({ x: l.date.slice(5), y: l.weight_g }));
  view.replaceChildren(
    el("header", { class: "topbar" }, el("h1", { class: "brand" }, "Health")),
    el("div", { class: "grid" },
      card("Weight", el("p", { class: "big-number" }, w.value), el("p", { class: "muted" }, w.detail)),
      logForm(date, logs.find((l) => l.date === date), (d) => load(view, d)),
      card("Weight, last 90 days", lineChart(points, { label: `Weight to ${date}`, fmt: kg }))));
}

export function render(view) {
  return load(view, isoDay(new Date()));
}
