// Goals page. Server endpoints: crates/server/src/api/goals.rs. Text only via textContent.
import { $, api, money, isoDay } from "./api.js";
import { confirmDialog } from "./money-ui.js";

const AREAS = ["money", "fitness", "health", "study", "career", "personal"];

/** Tiny element builder: h("p", {class: "x"}, "text", child). */
export function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (v !== false && v != null) el.setAttribute(k, v === true ? "" : v);
  }
  el.append(...kids.filter((k) => k != null));
  return el;
}

const TEMPLATE = `
<header class="topbar"><h1 class="brand">Goals</h1></header>
<div class="grid">
  <section class="card span-2" aria-labelledby="goal-list-title">
    <h2 id="goal-list-title">Your goals</h2>
    <div id="goals" class="stack"></div>
  </section>
  <section class="card card-form" aria-labelledby="goal-add-title">
    <h2 id="goal-add-title">New goal</h2>
    <form id="goal-form" class="stack">
      <label for="g-title">Goal</label>
      <input id="g-title" maxlength="200" required autocomplete="off">
      <label for="g-area">Area</label>
      <select id="g-area"></select>
      <label for="g-source">Progress</label>
      <select id="g-source">
        <option value="manual">Log it myself</option>
        <option value="savings_year">Saved this year (from Money)</option>
      </select>
      <label for="g-unit">Unit</label>
      <input id="g-unit" maxlength="20" placeholder="kg, books, %" autocomplete="off">
      <label for="g-start">Start value</label>
      <input id="g-start" type="number" step="any" value="0" required>
      <label for="g-target">Target value</label>
      <input id="g-target" type="number" step="any" required>
      <label for="g-deadline">Deadline (optional)</label>
      <input id="g-deadline" type="date">
      <label for="g-why">Why</label>
      <textarea id="g-why" rows="2" maxlength="5000"></textarea>
      <p class="error" id="goal-error" role="alert"></p>
      <button class="btn" type="submit">Add goal</button>
    </form>
  </section>
</div>`;

const fmt = (g, v) => (g.source === "savings_year" ? money(v) : `${v} ${g.unit}`.trim());

/** Inline SVG line chart of logged values over time. Built with DOM APIs, no markup strings. */
function chart(g) {
  const pts = g.progress;
  if (pts.length < 2) return null;
  const W = 300, H = 80, P = 6;
  const xs = pts.map((p) => Date.parse(p.date));
  const ys = pts.map((p) => p.value);
  const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  const [y0, y1] = [Math.min(...ys, g.start_value), Math.max(...ys, g.target_value)];
  const sx = (x) => P + ((x - x0) / (x1 - x0 || 1)) * (W - 2 * P);
  const sy = (y) => H - P - ((y - y0) / (y1 - y0 || 1)) * (H - 2 * P);
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", `0 0 ${W} ${H}`);
  svg.setAttribute("class", "goal-chart");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", `Progress chart, ${pts.length} entries`);
  const line = document.createElementNS(ns, "polyline");
  line.setAttribute("points", pts.map((p, i) => `${sx(xs[i]).toFixed(1)},${sy(p.value).toFixed(1)}`).join(" "));
  line.setAttribute("class", "goal-line");
  svg.append(line);
  return svg;
}

async function act(path, json) {
  try {
    await api(path, { method: "POST", json });
    await load();
  } catch (e) {
    $("goal-error").textContent = e.message;
  }
}

function goalCard(g) {
  const pace = g.pace === "behind" ? "behind" : g.pace === "on_track" ? "on track" : "";
  const bar = h("progress", { class: "bar", max: 100, value: Math.max(0, Math.min(100, g.pct)), "aria-label": "Progress" });
  const meta = [g.area, g.deadline ? `by ${g.deadline}` : null, g.status !== "active" ? g.status : null].filter(Boolean);
  const kids = [
    h("h3", {}, g.title),
    h("p", { class: "muted" }, meta.join(" · ")),
    bar,
    h("p", {}, `${fmt(g, g.current)} of ${fmt(g, g.target_value)} · ${g.pct}%`, pace ? ` · ${pace}` : ""),
  ];
  if (g.pace === "behind") kids[3].classList.add("goal-behind");
  if (g.why) kids.push(h("p", { class: "muted note-text" }, g.why));
  const c = chart(g);
  if (c) kids.push(c);
  if (g.source === "manual" && g.status === "active") kids.push(progressForm(g));
  kids.push(milestones(g));
  kids.push(
    h("div", { class: "row" },
      g.status === "active"
        ? h("button", { class: "link-btn", type: "button", onclick: () => act(`/api/goals/${g.id}/status`, { status: "done" }) }, "Mark done")
        : h("button", { class: "link-btn", type: "button", onclick: () => act(`/api/goals/${g.id}/status`, { status: "active" }) }, "Reopen"),
      g.status === "active" ? h("button", { class: "link-btn", type: "button", onclick: () => act(`/api/goals/${g.id}/status`, { status: "dropped" }) }, "Drop") : null,
      h("button", { class: "link-btn", type: "button", onclick: async () => { if (await confirmDialog("Delete this goal?")) act(`/api/goals/${g.id}/delete`, {}); } }, "Delete"),
    ),
  );
  return h("article", { class: "goal" }, ...kids);
}

function progressForm(g) {
  const val = h("input", { type: "number", step: "any", required: true, "aria-label": `New value in ${g.unit}`, placeholder: `Now (${g.unit})` });
  const date = h("input", { type: "date", value: isoDay(new Date()), required: true, "aria-label": "Date" });
  return h("form", { class: "row", onsubmit: (e) => { e.preventDefault(); act(`/api/goals/${g.id}/progress`, { date: date.value, value: Math.round(Number(val.value)) }); } },
    val, date, h("button", { class: "btn", type: "submit" }, "Log"));
}

function milestones(g) {
  const input = h("input", { maxlength: 200, placeholder: "Add milestone", "aria-label": "Milestone", required: true });
  const items = g.milestones.map((m) =>
    h("li", {},
      h("label", {}, h("input", { type: "checkbox", checked: m.done, onchange: (e) => act(`/api/milestones/${m.id}/done`, { done: e.target.checked }) }), " ", m.title),
      h("button", { class: "link-btn", type: "button", "aria-label": `Delete milestone ${m.title}`, onclick: () => act(`/api/milestones/${m.id}/delete`, {}) }, "x")));
  return h("div", {},
    items.length ? h("ul", { class: "list" }, ...items) : null,
    h("form", { class: "row", onsubmit: (e) => { e.preventDefault(); act(`/api/goals/${g.id}/milestones`, { title: input.value }); } },
      input, h("button", { class: "btn", type: "submit" }, "+")));
}

async function load() {
  const goals = await api(`/api/goals?date=${isoDay(new Date())}`);
  $("goals").replaceChildren(...(goals.length ? goals.map(goalCard) : [h("p", { class: "muted" }, "No goals yet.")]));
}

export function render(view) {
  view.innerHTML = TEMPLATE; // static template, no user data
  $("g-area").replaceChildren(...AREAS.map((a) => h("option", { value: a }, a)));
  $("goal-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    $("goal-error").textContent = "";
    const savings = $("g-source").value === "savings_year";
    const scale = savings ? 100 : 1; // savings goals are stored in paise
    try {
      await api("/api/goals", {
        method: "POST",
        json: {
          title: $("g-title").value,
          area: $("g-area").value,
          source: $("g-source").value,
          unit: savings ? "\u20B9" : $("g-unit").value,
          start_value: Math.round(Number($("g-start").value) * scale),
          target_value: Math.round(Number($("g-target").value) * scale),
          start_date: isoDay(new Date()),
          deadline: $("g-deadline").value || null,
          why: $("g-why").value,
        },
      });
      e.target.reset();
      await load();
    } catch (err) {
      $("goal-error").textContent = err.message;
    }
  });
  load().catch((e) => ($("goal-error").textContent = e.message));
}
