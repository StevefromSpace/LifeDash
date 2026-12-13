// Money page. Server endpoints: crates/server/src/api/money.rs.
import { $, api, money, isoDay } from "./api.js";

const TEMPLATE = `
<header class="topbar">
  <h1 class="brand">Money</h1>
  <label class="month-pick">
    <span class="visually-hidden">Month</span>
    <input type="month" id="month">
  </label>
</header>
<div class="grid">
  <section class="card card-spend" aria-labelledby="spend-title">
    <h2 id="spend-title">Spent this month</h2>
    <p class="big-number" id="spend-month"></p>
    <p class="muted"><span id="spend-today"></span> today · <span id="income-month"></span> in · <span id="invest-month"></span> invested</p>
  </section>
  <section class="card" aria-labelledby="add-title">
    <h2 id="add-title">Quick add</h2>
    <form id="entry-form" class="stack">
      <label for="entry-text">What did you spend?</label>
      <input id="entry-text" placeholder="Food(198) + Travel(40)" autocomplete="off" required>
      <label for="entry-date">Date</label>
      <input id="entry-date" type="date" required>
      <p class="error" id="entry-error" role="alert"></p>
      <button class="btn" type="submit">Add</button>
    </form>
  </section>
  <section class="card" aria-labelledby="cat-title">
    <h2 id="cat-title">By category</h2>
    <ul class="list" id="categories"></ul>
  </section>
  <section class="card card-wide" aria-labelledby="txn-title">
    <h2 id="txn-title">Entries</h2>
    <p class="muted" id="review-note" hidden></p>
    <ul class="list txn-list" id="txns"></ul>
  </section>
</div>`;

function monthRange() {
  const [y, m] = $("month").value.split("-").map(Number);
  const last = new Date(y, m, 0).getDate();
  const mm = String(m).padStart(2, "0");
  return { from: `${y}-${mm}-01`, to: `${y}-${mm}-${last}` };
}

function li(left, right, cls) {
  const el = document.createElement("li");
  if (cls) el.className = cls;
  const a = document.createElement("span");
  a.textContent = left;
  const b = document.createElement("span");
  b.textContent = right;
  el.append(a, b);
  return el;
}

async function load() {
  const { from, to } = monthRange();
  const txns = await api(`/api/txns?from=${from}&to=${to}`);
  const today = isoDay(new Date());
  // Investments are savings, not spending; shown separately.
  const invest = txns.filter((t) => !t.credit && t.category === "Investment");
  const spend = txns.filter((t) => !t.credit && t.category !== "Investment");
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);

  $("spend-month").textContent = money(sum(spend));
  $("spend-today").textContent = money(sum(spend.filter((t) => t.date === today)));
  $("income-month").textContent = money(sum(txns.filter((t) => t.credit)));
  $("invest-month").textContent = money(sum(invest));

  const byCat = new Map();
  for (const t of spend) {
    const c = t.category || "Needs review";
    byCat.set(c, (byCat.get(c) || 0) + t.amount_minor);
  }
  const cats = [...byCat].sort((a, b) => b[1] - a[1]);
  const total = sum(spend) || 1;
  $("categories").replaceChildren(
    ...(cats.length
      ? cats.map(([c, v]) => {
          const el = li(c, money(v));
          const bar = document.createElement("progress");
          bar.className = "bar";
          bar.max = total;
          bar.value = v;
          bar.setAttribute("aria-label", `${c} share of spending`);
          el.append(bar);
          return el;
        })
      : [li("Nothing yet", "")]),
  );

  const review = txns.filter((t) => t.status === "needs_review").length;
  $("review-note").hidden = review === 0;
  $("review-note").textContent = `${review} entr${review === 1 ? "y needs" : "ies need"} a check.`;

  $("txns").replaceChildren(
    ...(txns.length
      ? [...txns].reverse().map((t) => {
          const label = `${t.date.slice(8)} · ${t.category || "Needs review"}`;
          const el = li(label, `${t.credit ? "+" : "\u2212"}${money(t.amount_minor)}`, t.status === "needs_review" ? "due-soon" : "");
          el.lastChild.className = "amt";
          const del = document.createElement("button");
          del.type = "button";
          del.className = "link-btn";
          del.textContent = "Delete";
          del.setAttribute("aria-label", `Delete ${label}`);
          del.onclick = async () => {
            if (!confirm(`Delete "${label}"?`)) return;
            await api(`/api/txns/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} });
            load();
          };
          el.append(del);
          return el;
        })
      : [li("No entries this month", "")]),
  );
}

export function render(view) {
  view.innerHTML = TEMPLATE; // static template, no data interpolated
  const now = new Date();
  $("month").value = isoDay(now).slice(0, 7);
  $("entry-date").value = isoDay(now);
  $("month").onchange = load;
  $("entry-form").onsubmit = async (e) => {
    e.preventDefault();
    $("entry-error").textContent = "";
    try {
      await api("/api/entry", { method: "POST", json: { date: $("entry-date").value, text: $("entry-text").value } });
      $("entry-text").value = "";
      load();
    } catch (err) {
      $("entry-error").textContent = err.message;
    }
  };
  return load();
}
