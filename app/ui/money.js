// Money page: Overview (Month/Week/Day), History, Accounts, Bills, Invest.
// Server endpoints: crates/server/src/api/{money,ledger,bills,invest}.rs.
import { $, api, money, isoDay } from "./api.js";
import { h, field, select, guarded, rupees, confirmDialog } from "./money-ui.js";
import { renderYear } from "./money-year.js";
import { matches, toCsv, download, payeeGuess } from "./money-tools.js";
import { render as renderBillsPage } from "./bills.js";
import { render as renderInvestPage } from "./invest.js";

const SIDE_INCOME = "Side income";
const ACCOUNT_KEY = "lifedash.money.account";
const COLORS = ["#18b368", "#2f6bff", "#ff7a1a", "#8b5cf6", "#f5b400", "#ec4899"];

const SHELL = `
<header class="topbar money-head">
  <h1 class="brand">Money</h1>
  <nav class="seg money-tabs" aria-label="Money sections">
    <button type="button" class="seg-btn" data-tab="overview" aria-pressed="true">Overview</button>
    <button type="button" class="seg-btn" data-tab="history" aria-pressed="false">History</button>
    <button type="button" class="seg-btn" data-tab="accounts" aria-pressed="false">Accounts</button>
    <button type="button" class="seg-btn" data-tab="bills" aria-pressed="false">Bills</button>
    <button type="button" class="seg-btn" data-tab="invest" aria-pressed="false">Invest</button>
  </nav>
</header>
<div id="money-tab-body"></div>
<dialog id="edit-dialog" aria-labelledby="edit-title"></dialog>`;

const OVERVIEW = `
<div class="money-toolbar">
  <div class="seg" role="group" aria-label="Period">
    <button type="button" class="seg-btn" id="view-day" aria-pressed="true">Day</button>
    <button type="button" class="seg-btn" id="view-week" aria-pressed="false">Week</button>
    <button type="button" class="seg-btn" id="view-month" aria-pressed="false">Month</button>
  </div>
  <div class="period-nav">
    <button type="button" class="icon-btn icon-sm" id="prev-period" aria-label="Previous period">&lsaquo;</button>
    <h2 class="period-title" id="period-label"></h2>
    <button type="button" class="icon-btn icon-sm" id="next-period" aria-label="Next period">&rsaquo;</button>
  </div>
</div>
<div class="grid">
  <section class="card card-wide money-hero" aria-labelledby="spend-title">
    <div class="hero-top">
      <div class="hero-left">
        <p class="muted" id="spend-title">Spent today</p>
        <p class="big-number" id="safe"></p>
        <p class="muted" id="plan-line"></p>
      </div>
    </div>
    <div class="stackbar" id="plan-bar" role="img" aria-label="Where this period's money went"></div>
    <ul class="legend" id="plan-legend"></ul>
    <div class="wallets-strip" id="wallets-strip"></div>
    <div class="savings-card" id="savings-card" hidden></div>
    <p class="error" id="plan-error" role="alert"></p>
  </section>

  <div class="money-cols card-wide">
    <div class="money-col">
      <section class="card" aria-labelledby="add-title">
        <div class="card-head">
          <h2 id="add-title">Spending</h2>
          <div class="seg seg-sm" role="group" aria-label="Entry mode">
            <button type="button" class="seg-btn" id="mode-expense" aria-pressed="true">Expense</button>
            <button type="button" class="seg-btn" id="mode-transfer" aria-pressed="false">Transfer</button>
          </div>
          <span class="pill-stat" id="spend-badge"></span>
        </div>
        <form id="entry-form" class="stack">
          <div class="row-2">
            <input id="entry-amount" inputmode="text" placeholder="0.00 or Food(98)" autocomplete="off" aria-label="Amount in rupees or quick entry" required>
            <input id="entry-note" placeholder="Note (optional)" autocomplete="off" maxlength="60" aria-label="What for">
          </div>
          <div class="row-2">
            <select id="entry-category" aria-label="Category"></select>
            <select id="entry-account" aria-label="Account"></select>
          </div>
          <input id="entry-date" type="date" required aria-label="Date">
          <datalist id="cat-names"></datalist>
          <p class="error" id="entry-error" role="alert"></p>
          <button class="btn btn-full" type="submit">Add expense</button>
        </form>
        <form id="transfer-form" class="stack" hidden>
          <div class="row-2">
            <input id="tr-amount" inputmode="decimal" placeholder="Amount, e.g. 500" autocomplete="off" aria-label="Transfer amount" required>
            <input id="tr-note" placeholder="Note (e.g. ATM, UPI Lite)" autocomplete="off" maxlength="60" aria-label="Transfer note">
          </div>
          <div class="row-2">
            <select id="tr-from" aria-label="From account"></select>
            <select id="tr-to" aria-label="To account"></select>
          </div>
          <input id="tr-date" type="date" required aria-label="Transfer date">
          <p class="error" id="tr-error" role="alert"></p>
          <button class="btn btn-full" type="submit">Move money</button>
        </form>
        <ul class="list mini-txns" id="recent-txns"></ul>
      </section>
    </div>

    <div class="money-col">
      <section class="card" aria-labelledby="bills-title">
        <div class="card-head">
          <h2 id="bills-title">Monthly bills</h2>
          <span class="muted" id="bills-meta"></span>
          <button type="button" class="icon-btn icon-sm" id="bills-open-tab" aria-label="Manage bills" title="Open Bills tab">+</button>
        </div>
        <ul class="list bill-check-list" id="bills"></ul>
      </section>
    </div>

    <div class="money-col">
      <section class="card" aria-labelledby="inc-title">
        <div class="card-head">
          <h2 id="inc-title">Income</h2>
          <span class="pill-stat" id="income-badge"></span>
          <button type="button" class="icon-btn icon-sm" id="income-toggle" aria-label="Add income" aria-expanded="false">+</button>
        </div>
        <form id="income-form" class="stack inc-form" hidden>
          <div class="row-2">
            <input id="inc-amount" inputmode="decimal" placeholder="Amount, e.g. 5000" autocomplete="off" aria-label="Income amount" required>
            <select id="inc-source" aria-label="Income source"></select>
          </div>
          <div class="row-2">
            <input id="inc-note" placeholder="From / note (optional)" autocomplete="off" maxlength="60" aria-label="Income note">
            <input id="inc-date" type="date" required aria-label="Income date">
          </div>
          <select id="inc-account" aria-label="Income account"></select>
          <p class="error" id="inc-error" role="alert"></p>
          <button class="btn btn-full" type="submit">Add income</button>
        </form>
        <ul class="list inc-list" id="income-list"></ul>
      </section>

      <section class="card" aria-labelledby="cat-title">
        <div class="card-head">
          <h2 id="cat-title">Where it went</h2>
          <button type="button" class="chip" id="open-cats">Categories</button>
        </div>
        <ul class="list" id="categories"></ul>
      </section>
    </div>
  </div>
</div>`;

const HISTORY = `
<div class="grid">
  <section class="card card-wide" aria-labelledby="txn-title">
    <div class="card-head">
      <h2 id="txn-title">All entries</h2>
      <label class="month-pick"><span class="visually-hidden">Month</span><input type="month" id="h-month"></label>
      <button class="btn btn-quiet" type="button" id="csv-month">Download CSV</button>
    </div>
    <p class="muted" id="h-summary"></p>
    <p class="muted" id="review-note" hidden></p>
    <div class="row filters">
      <div class="field"><label for="f-q">Search</label><input id="f-q" type="search" autocomplete="off" placeholder="swiggy, 198, rent"></div>
      <div class="field"><label for="f-cat">Category</label><select id="f-cat"></select></div>
      <div class="field"><label for="f-acc">Account</label><select id="f-acc"></select></div>
    </div>
    <p class="muted" id="filter-total" role="status"></p>
    <ul class="list txn-list" id="txns"></ul>
  </section>
  <details class="card card-wide" id="yr-details">
    <summary>Year summary</summary>
    <div id="year-body"></div>
  </details>
</div>`;

const ACCOUNTS = `
<div class="grid">
  <section class="card" aria-labelledby="acc-title">
    <div class="card-head">
      <h2 id="acc-title">Wallets &amp; accounts</h2>
      <button type="button" class="icon-btn icon-sm" id="acc-add-toggle" aria-label="Add account" aria-expanded="false">+</button>
    </div>
    <form id="acc-add-form" class="stack inc-form" hidden>
      <div class="row-2">
        <input id="acc-name" placeholder="Account name (e.g. HDFC)" autocomplete="off" required>
        <select id="acc-kind" aria-label="Kind">
          <option value="bank">Bank</option>
          <option value="cash">Cash</option>
          <option value="wallet">Wallet</option>
        </select>
      </div>
      <div class="row-2">
        <input id="acc-open" inputmode="decimal" value="0" placeholder="Opening balance" aria-label="Opening balance" required>
        <input id="acc-date" type="date" aria-label="Opening date" required>
      </div>
      <label class="check"><input id="acc-savings" type="checkbox"> Savings account (kept apart from spendable money)</label>
      <p class="error" id="acc-error" role="alert"></p>
      <button class="btn btn-full" type="submit">Add account</button>
    </form>
    <ul class="list" id="accounts"></ul>
  </section>
  <section class="card" aria-labelledby="cat-setup-title">
    <h2 id="cat-setup-title">Categories</h2>
    <div class="chips" id="cat-pills"></div>
    <form id="cat-add-form" class="row" style="margin-top:8px">
      <input id="cat-new" placeholder="New category name" autocomplete="off" required style="flex:1;min-width:140px">
      <button class="btn" type="submit">Add</button>
    </form>
    <p class="error" id="cat-error" role="alert"></p>
  </section>
</div>
<datalist id="cat-names"></datalist>`;

let meta = { categories: [], accounts: [], sources: [] };
let monthTxns = [];
let periodMode = "day"; // "day" | "week" | "month"
let anchorDate = new Date();
let activeTab = "overview";
let currentMonth = isoDay(new Date()).slice(0, 7);

function monthRange(ym = currentMonth) {
  const [y, m] = ym.split("-").map(Number);
  const last = new Date(y, m, 0).getDate();
  const mm = String(m).padStart(2, "0");
  return { from: `${y}-${mm}-01`, to: `${y}-${mm}-${String(last).padStart(2, "0")}` };
}

function weekRange(d) {
  const day = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const offset = (day.getDay() + 6) % 7;
  const start = new Date(day);
  start.setDate(day.getDate() - offset);
  const end = new Date(start);
  end.setDate(start.getDate() + 6);
  return { from: isoDay(start), to: isoDay(end), start, end };
}

function activeRange() {
  if (periodMode === "day") {
    const iso = isoDay(anchorDate);
    return { from: iso, to: iso };
  }
  if (periodMode === "week") return weekRange(anchorDate);
  return monthRange();
}

function updatePeriodHeader() {
  $("view-month").setAttribute("aria-pressed", String(periodMode === "month"));
  $("view-week").setAttribute("aria-pressed", String(periodMode === "week"));
  $("view-day").setAttribute("aria-pressed", String(periodMode === "day"));
  if (periodMode === "month") {
    const [y, m] = currentMonth.split("-").map(Number);
    $("period-label").textContent = new Date(y, m - 1, 1).toLocaleDateString("en-US", { month: "long", year: "numeric" });
  } else if (periodMode === "week") {
    const { start, end } = weekRange(anchorDate);
    const fmt = (d) => d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
    $("period-label").textContent = `${fmt(start)} \u2013 ${fmt(end)}`;
  } else {
    $("period-label").textContent = anchorDate.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric", year: "numeric" });
  }
}

function shiftPeriod(delta) {
  if (periodMode === "month") {
    const [y, m] = currentMonth.split("-").map(Number);
    const dt = new Date(y, m - 1 + delta, 1);
    currentMonth = `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}`;
    anchorDate = dt;
  } else if (periodMode === "week") {
    anchorDate = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() + delta * 7);
    currentMonth = isoDay(anchorDate).slice(0, 7);
  } else {
    anchorDate = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() + delta);
    currentMonth = isoDay(anchorDate).slice(0, 7);
    for (const id of ["entry-date", "inc-date", "tr-date"]) $(id).value = isoDay(anchorDate);
  }
  loadOverview();
}

function li(left, right, cls) {
  return h("li", { class: cls || null }, h("span", { text: left }), h("span", { text: right }));
}

function shortDate(iso) {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

function catColor(cat, cats) {
  const idx = cats.findIndex(([c]) => c === cat);
  return COLORS[(idx >= 0 ? idx : 0) % COLORS.length];
}

async function fetchMeta() {
  const [categories, accounts, sources] = await Promise.all([
    api("/api/money/categories"),
    api("/api/money/accounts"),
    api("/api/money/income-sources"),
  ]);
  meta = { categories, accounts, sources };
  if ($("cat-names")) $("cat-names").replaceChildren(...categories.map((c) => h("option", { value: c.name })));
}

function fillFilter(id, names, allLabel) {
  const v = $(id).value;
  $(id).replaceChildren(h("option", { value: "", text: allLabel }), ...names.map((n) => h("option", { value: n, text: n })));
  $(id).value = names.includes(v) ? v : "";
}

function reloadActive() {
  if (activeTab === "overview") return loadOverview();
  if (activeTab === "history") return loadHistory();
  if (activeTab === "accounts") return loadAccounts();
}

function openingDialog(a) {
  const dlg = $("edit-dialog");
  const err = h("p", { class: "error", role: "alert" });
  const name = field("op-name", "Name", h("input", { required: true, maxlength: 60, autocomplete: "off" }));
  name.lastChild.value = a.name;
  const bal = field("op-bal", "Balance now (rupees, 0 is fine)", h("input", { inputmode: "decimal", required: true }));
  bal.lastChild.value = rupees(a.balance_minor);
  const form = h(
    "form",
    { class: "stack", method: "dialog" },
    h("h2", { id: "edit-title", text: `Edit ${a.name}` }),
    name, bal, err,
    h("div", { class: "row" },
      h("button", { class: "btn", type: "submit", text: "Save" }),
      h("button", { class: "btn btn-quiet", type: "button", text: "Cancel", onclick: () => dlg.close() })),
  );
  form.onsubmit = (e) => {
    e.preventDefault();
    guarded(err, async () => {
      const next = name.lastChild.value.trim();
      if (next !== a.name) await api("/api/money/accounts/rename", { method: "POST", json: { old: a.name, new: next } });
      await api("/api/money/accounts/balance", { method: "POST", json: { name: next, balance: bal.lastChild.value } });
      dlg.close();
      await fetchMeta();
      reloadActive();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  bal.lastChild.focus();
  bal.lastChild.select();
}

async function categoryDialog(name) {
  const dlg = $("edit-dialog");
  const err = h("p", { class: "error", role: "alert" });
  const input = field("cat-rename", "Category name", h("input", { autocomplete: "off", required: true }));
  input.lastChild.value = name;
  const bud = field("cat-budget", "Monthly budget (optional, \u20b9)", h("input", { inputmode: "decimal", placeholder: "No limit (or 0 to clear)", autocomplete: "off" }));
  let origBud = "";
  try {
    const rows = await api(`/api/money/budgets?month=${currentMonth}`);
    const hit = rows.find((b) => b.category === name && b.budget_minor > 0);
    if (hit) {
      origBud = rupees(hit.budget_minor);
      bud.lastChild.value = origBud;
    }
  } catch { /* ignore */ }
  const delBtn = h("button", {
    type: "button",
    class: "btn btn-quiet",
    text: "Delete",
    style: "color:var(--danger)",
    onclick: () =>
      guarded(err, async () => {
        const budNote = origBud ? ` Its monthly budget (\u20b9${origBud}) is removed too.` : "";
        if (!await confirmDialog(`Delete category "${name}"? Past entries keep their label.${budNote}`)) return;
        await api("/api/money/categories/delete", { method: "POST", json: { name } });
        dlg.close();
        reloadActive();
      }),
  });
  const form = h(
    "form",
    { class: "stack", method: "dialog" },
    h("h2", { id: "edit-title", text: "Edit category" }),
    input, bud, err,
    h("div", { class: "row" },
      h("button", { class: "btn", type: "submit", text: "Save" }),
      delBtn,
      h("button", { class: "btn btn-quiet", type: "button", text: "Cancel", onclick: () => dlg.close() })),
  );
  form.onsubmit = (e) => {
    e.preventDefault();
    guarded(err, async () => {
      const next = input.lastChild.value.trim();
      if (next !== name) {
        await api("/api/money/categories/rename", { method: "POST", json: { old: name, new: next } });
      }
      const budVal = bud.lastChild.value.trim();
      if (budVal !== origBud) {
        await api("/api/money/budgets", { method: "POST", json: { category: next, amount: budVal || "0" } });
      }
      dlg.close();
      reloadActive();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  input.lastChild.focus();
  input.lastChild.select();
}

// Savings card: balance of the savings account(s) plus one-click moves in and out (plain transfers).
function paintSavings() {
  const card = $("savings-card");
  const savings = meta.accounts.filter((a) => a.is_savings);
  card.hidden = periodMode !== "month" || savings.length === 0;
  if (card.hidden) return;
  const total = savings.reduce((t, a) => t + a.balance_minor, 0);
  card.replaceChildren(
    h("div", {}, h("span", { class: "muted", text: "Savings" }), h("strong", { class: "num", text: money(total) })),
    h("div", { class: "row" },
      h("button", { type: "button", class: "btn btn-quiet", text: "Add to savings", onclick: () => savingsDialog(savings[0], true) }),
      h("button", { type: "button", class: "btn btn-quiet", text: "Withdraw", onclick: () => savingsDialog(savings[0], false) })),
  );
}

function savingsDialog(sav, into) {
  const dlg = $("edit-dialog");
  const err = h("p", { class: "error", role: "alert" });
  const others = meta.accounts.filter((a) => !a.is_savings);
  const other = field("sv-other", into ? "From account" : "To account", h("select", {}, ...others.map((a) => h("option", { value: a.name, text: a.name }))));
  const amt = field("sv-amount", "Amount (rupees)", h("input", { inputmode: "decimal", required: true }));
  const note = field("sv-note", "Note (optional)", h("input", { placeholder: into ? "" : "what for?" }));
  const form = h(
    "form",
    { class: "stack", method: "dialog" },
    h("h2", { id: "edit-title", text: into ? `Add to ${sav.name}` : `Withdraw from ${sav.name}` }),
    other, amt, note, err,
    h("div", { class: "row" },
      h("button", { class: "btn", type: "submit", text: into ? "Add" : "Withdraw" }),
      h("button", { class: "btn btn-quiet", type: "button", text: "Cancel", onclick: () => dlg.close() })),
  );
  form.onsubmit = (e) => {
    e.preventDefault();
    const o = other.lastChild.value;
    guarded(err, async () => {
      await api("/api/money/transfers", {
        method: "POST",
        json: { date: isoDay(new Date()), from: into ? o : sav.name, to: into ? sav.name : o, amount: amt.lastChild.value.trim(), note: note.lastChild.value.trim() },
      });
      dlg.close();
      reloadActive();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  amt.lastChild.focus();
}

function editDialog(t) {
  const dlg = $("edit-dialog");
  const err = h("p", { class: "error", role: "alert" });
  const date = field("ed-date", "Date", h("input", { type: "date", required: true }));
  date.lastChild.value = t.date;
  const amt = field("ed-amount", "Amount (rupees)", h("input", { inputmode: "decimal", required: true }));
  amt.lastChild.value = rupees(t.amount_minor);
  const cat = field("ed-cat", "Category", h("input", { list: "cat-names", required: true }));
  cat.lastChild.value = t.category || "";
  const names = meta.accounts.map((a) => a.name);
  if (!names.includes(t.account)) names.push(t.account);
  const acc = field("ed-account", "Account", select(names, t.account));
  const src = field("ed-source", "Income source", select(meta.sources, t.income_source || meta.sources[0]));
  const note = field("ed-note", "Note", h("input", { autocomplete: "off" }));
  note.lastChild.value = t.notes || "";
  const always = h("input", { type: "checkbox", id: "ed-always" });
  const pat = field("ed-pattern", "Payee text to match", h("input", { autocomplete: "off" }));
  pat.lastChild.value = payeeGuess(t.narration);
  const rule = h("div", { class: "stack" },
    h("label", {}, always, " Always use this category when the description contains:"), pat);
  rule.hidden = !t.narration;
  const form = h(
    "form",
    { class: "stack", method: "dialog" },
    h("h2", { id: "edit-title", text: "Edit entry" }),
    t.narration ? h("p", { class: "muted", text: t.narration }) : null,
    date, amt, cat, acc, src, note, rule, err,
    h("div", { class: "row" },
      h("button", { class: "btn", type: "submit", text: "Save" }),
      h("button", { class: "btn btn-quiet", type: "button", text: "Cancel", onclick: () => dlg.close() })),
  );
  const syncSrc = () => (src.hidden = cat.lastChild.value.trim().toLowerCase() !== "income");
  cat.lastChild.oninput = syncSrc;
  syncSrc();
  form.onsubmit = (e) => {
    e.preventDefault();
    guarded(err, async () => {
      await api(`/api/txns/${encodeURIComponent(t.id)}/update`, {
        method: "POST",
        json: {
          date: date.lastChild.value,
          amount: amt.lastChild.value,
          category: cat.lastChild.value,
          account: acc.lastChild.value,
          note: note.lastChild.value,
          income_source: src.hidden ? null : src.lastChild.value,
        },
      });
      if (always.checked) {
        await api("/api/money/rules", { method: "POST", json: { pattern: pat.lastChild.value, category: cat.lastChild.value } });
      }
      dlg.close();
      reloadActive();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  date.lastChild.focus();
}

function txnRow(t) {
  const isTransfer = (t.category || "").toLowerCase() === "transfer";
  const who = payeeGuess(t.narration) || t.notes || t.category || "Entry";
  const label = `${who} \u00b7 ${t.category || "Uncategorised"} \u00b7 ${shortDate(t.date)} \u00b7 ${t.account}${t.income_source ? " \u00b7 " + t.income_source : ""}`;
  const amtText = isTransfer ? `\u21c4 ${money(t.amount_minor)}` : `${t.credit ? "+" : "\u2212"}${money(t.amount_minor)}`;
  const el = li(label, amtText, !isTransfer && t.status === "needs_review" ? "due-soon" : "");
  if (isTransfer) el.firstChild.prepend(h("span", { class: "inc-badge", text: "Transfer" }), " ");
  el.lastChild.className = isTransfer ? "amt muted" : "amt";
  const edit = h("button", { type: "button", class: "link-btn", text: "Edit", "aria-label": `Edit ${label}`, onclick: () => editDialog(t) });
  const del = h("button", {
    type: "button", class: "link-btn", text: "Delete", "aria-label": `Delete ${label}`,
    onclick: async () => {
      if (!await confirmDialog(`Delete "${label}"?`)) return;
      await api(`/api/txns/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} });
      reloadActive();
    },
  });
  el.append(h("span", { class: "actions" }, edit, del));
  if (t.notes) el.append(h("span", { class: "note", text: t.notes }));
  return el;
}

function planDate() {
  const { from, to } = monthRange();
  const t = isoDay(new Date());
  return t >= from && t <= to ? t : to;
}

function prevRange() {
  if (periodMode === "month") {
    const [y, m] = currentMonth.split("-").map(Number);
    const dt = new Date(y, m - 2, 1);
    const ym = `${dt.getFullYear()}-${String(dt.getMonth() + 1).padStart(2, "0")}`;
    const last = new Date(dt.getFullYear(), dt.getMonth() + 1, 0).getDate();
    return {
      from: `${ym}-01`,
      to: `${ym}-${String(last).padStart(2, "0")}`,
      label: dt.toLocaleDateString("en-US", { month: "short" }),
    };
  }
  if (periodMode === "week") {
    const { start, end } = weekRange(anchorDate);
    const s = new Date(start.getFullYear(), start.getMonth(), start.getDate() - 7);
    const e = new Date(end.getFullYear(), end.getMonth(), end.getDate() - 7);
    return { from: isoDay(s), to: isoDay(e), label: "last week" };
  }
  const d = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() - 1);
  return { from: isoDay(d), to: isoDay(d), label: "yesterday" };
}

function periodDeltaText(spendMinor, prevSpendMinor, label) {
  if (periodMode === "day" || !spendMinor || !prevSpendMinor) return "";
  const diff = spendMinor - prevSpendMinor;
  if (diff === 0) return `same as ${label}`;
  const pct = Math.round((Math.abs(diff) / prevSpendMinor) * 100);
  return `${diff < 0 ? "\u2193" : "\u2191"} ${pct}% vs ${label}`;
}

function monthLeftBracket(p) {
  const l = p.left_minor;
  return h("small", { class: "month-left", title: "Left this month", text: ` (${l < 0 ? "\u2212" : ""}${money(Math.abs(l))} left this month)` });
}

function renderHero(p, cats, spendMinor, incomeMinor, investPeriod, deltaText) {
  const savedMonth = p.invested_minor + p.goals_minor + Math.max(p.savings_net_minor, 0);
  const suffix = deltaText ? ` \u00b7 ${deltaText}` : "";
  if (periodMode === "day") {
    const isToday = isoDay(anchorDate) === isoDay(new Date());
    $("spend-title").textContent = isToday ? "Spent today" : "Spent on this day";
    $("safe").replaceChildren(money(spendMinor), monthLeftBracket(p));
    $("safe").classList.remove("neg");
    const base = spendMinor > 0 ? `${cats.length} categor${cats.length === 1 ? "y" : "ies"}` : "No spending logged";
    $("plan-line").textContent = `${base}${suffix}`;
  } else if (periodMode === "week") {
    $("spend-title").textContent = "Spent this week";
    $("safe").replaceChildren(money(spendMinor), monthLeftBracket(p));
    $("safe").classList.remove("neg");
    const base = spendMinor > 0 ? `${cats.length} categor${cats.length === 1 ? "y" : "ies"} this week` : "No spending logged";
    $("plan-line").textContent = `${base}${suffix}`;
  } else {
    const left = p.left_minor;
    $("safe").textContent = (left < 0 ? "\u2212" : "") + money(Math.abs(left));
    $("safe").classList.toggle("neg", left < 0);
    $("spend-title").textContent = left < 0 ? "Over this month by" : "Left this month";
    const parts = [`Income ${money(incomeMinor)}`, `spent ${money(spendMinor)}`];
    if (p.bills_unpaid_minor > 0) parts.push(`bills ${money(p.bills_unpaid_minor)}`);
    if (savedMonth > 0) parts.push(`saved ${money(savedMonth)}`);
    if (p.savings_net_minor < 0) parts.push(`from savings ${money(-p.savings_net_minor)}`);
    if (deltaText) parts.push(deltaText);
    $("plan-line").textContent = parts.join(" \u00b7 ");
  }

  const segs = cats.slice(0, 4).map(([n, v], i) => [n, v, COLORS[i % COLORS.length]]);
  const rest = cats.slice(4).reduce((s, [, v]) => s + v, 0);
  if (rest > 0) segs.push(["Other", rest, COLORS[4]]);
  if (periodMode === "month" && p.bills_unpaid_minor > 0) segs.push(["Bills due", p.bills_unpaid_minor, COLORS[5]]);
  if (periodMode === "month" && savedMonth > 0) segs.push(["Saved / Invested", savedMonth, "#0ea5e9"]);
  const segSum = segs.reduce((s, [, v]) => s + v, 0);
  const total = (periodMode === "month" ? Math.max(incomeMinor, segSum) : segSum) || 1;
  $("plan-bar").replaceChildren(
    ...segs.map(([n, v, c]) => h("i", { style: `width:${(v / total) * 100}%;background:${c}`, title: `${n} ${money(v)}` })),
  );
  const leg = [...segs];
  if (periodMode === "month" && p.left_minor > 0) leg.push(["Left", p.left_minor, "transparent"]);
  $("plan-legend").replaceChildren(
    ...(leg.length
      ? leg.map(([n, v, c]) =>
          h("li", {}, h("b", { style: c === "transparent" ? "border:2px solid var(--field)" : `background:${c}` }), `${n} ${money(v)}`))
      : [h("li", { class: "muted", text: periodMode === "month" ? "Add an expense or income to see your breakdown" : "No spending in this period" })]),
  );

  // Compact wallets strip right in the hero
  const sum = (xs) => xs.reduce((t, a) => t + a.balance_minor, 0);
  const spend = meta.accounts.filter((a) => !a.is_savings);
  const saved = meta.accounts.filter((a) => a.is_savings);
  const strip = [
    h("span", { class: "muted", text: saved.length ? `Spendable ${money(sum(spend))} · Savings ${money(sum(saved))}:` : "Wallets:" }),
    ...meta.accounts.map((a) =>
      h("button", {
        type: "button",
        class: "wallet-pill",
        onclick: () => openTab("accounts"),
        title: "Open Accounts & balances",
      }, `${a.name} `, h("strong", { text: money(a.balance_minor) }))),
  ];
  $("wallets-strip").replaceChildren(...strip);
  paintSavings();
}

async function renderBills(txns, plan) {
  const { from, to } = monthRange();
  const today = isoDay(new Date());
  const { bills } = await api(`/api/bills?date=${today}`);
  const due = bills.filter((b) => b.active && b.next_due <= to);
  const paidTxns = txns.filter((t) => (t.id || "").startsWith("bill-") && t.date >= from && t.date <= to);
  const paidCount = paidTxns.length;
  const totalBills = due.length + paidCount;
  $("bills-meta").textContent = `${paidCount}/${totalBills} paid \u00b7 ${money(plan.bills_unpaid_minor)} unpaid`;

  const rows = [
    ...due.map((b) => {
      const circle = h("button", {
        type: "button",
        class: "bill-circle",
        "aria-label": `Mark ${b.name} paid`,
        title: "Mark paid",
        onclick: () =>
          guarded($("plan-error"), async () => {
            await api(`/api/bills/${encodeURIComponent(b.id)}/pay`, { method: "POST", json: { due: b.next_due, date: today } });
            loadOverview();
          }),
      });
      const info = h("div", { class: "bill-info" },
        h("span", { class: "bill-name", text: b.name }),
        h("span", { class: b.group === "overdue" ? "bill-sub due-soon" : "bill-sub", text: `Due ${shortDate(b.next_due)}` }));
      const amt = h("span", { class: "amt", text: money(b.amount_minor) });
      return h("li", { class: "bill-row" }, circle, info, amt);
    }),
    ...paidTxns.map((t) => {
      const name = payeeGuess(t.narration) || t.notes || t.category || "Paid bill";
      const circle = h("button", {
        type: "button",
        class: "bill-circle paid",
        "aria-label": `Undo payment for ${name}`,
        title: "Click to undo payment",
        text: "\u2713",
        onclick: async () => {
          if (!await confirmDialog(`Undo paid status for "${name}"?`, "Undo")) return;
          await api(`/api/txns/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} });
          loadOverview();
        },
      });
      const info = h("div", { class: "bill-info" },
        h("span", { class: "bill-name muted", text: name }),
        h("span", { class: "bill-sub", text: `Paid ${shortDate(t.date)}` }));
      const amt = h("span", { class: "amt muted", text: money(t.amount_minor) });
      return h("li", { class: "bill-row" }, circle, info, amt);
    }),
  ];
  $("bills").replaceChildren(...(rows.length ? rows : [h("li", { class: "empty-hint", text: "No bills due in this period. Click + to add recurring bills." })]));
}

function renderIncome(incomes) {
  const total = incomes.reduce((s, t) => s + t.amount_minor, 0);
  $("income-badge").textContent = money(total);
  if (!incomes.length) {
    $("income-list").replaceChildren(h("li", { class: "empty-hint", text: "No income logged yet. Click + above when money arrives." }));
    return;
  }
  $("income-list").replaceChildren(
    ...[...incomes].reverse().map((t) => {
      const src = t.income_source || "Income";
      const badge = h("span", { class: "inc-badge", text: src.split(" ")[0] });
      const info = h("div", { class: "bill-info" },
        h("span", { class: "bill-name", text: t.notes || payeeGuess(t.narration) || src }),
        h("span", { class: "bill-sub", text: `${shortDate(t.date)} \u00b7 ${t.account}` }));
      const amt = h("span", { class: "amt", text: money(t.amount_minor) });
      return h("li", { class: "bill-row inc-row", ...clickable(() => editDialog(t)) }, badge, info, amt);
    }),
  );
}

/** Props that make a list row keyboard-operable (Enter/Space) as well as clickable. */
function clickable(fn) {
  return { onclick: fn, tabindex: 0, role: "button", title: "Edit",
    onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); fn(); } } };
}

function paintCategorySelect() {
  const sel = $("entry-category");
  if (!sel) return;
  const prev = sel.value;
  const names = meta.categories
    .map((c) => c.name)
    .filter((n) => !["income", "transfer", "investment"].includes(n.toLowerCase()));
  sel.replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
  if (prev && names.includes(prev)) sel.value = prev;
}

async function loadOverview() {
  if (activeTab !== "overview") return;
  updatePeriodHeader();
  const { from, to } = activeRange();
  const mRange = monthRange();
  const prev = prevRange();
  const [txns, mTxns, p, prevTxns, budgets] = await Promise.all([
    api(`/api/txns?from=${from}&to=${to}`),
    periodMode === "month" ? Promise.resolve(null) : api(`/api/txns?from=${mRange.from}&to=${mRange.to}`),
    api(`/api/money/plan?date=${planDate()}`),
    api(`/api/txns?from=${prev.from}&to=${prev.to}`),
    api(`/api/money/budgets?month=${currentMonth}`),
    fetchMeta(),
  ]);
  const monthTxns = mTxns || txns;
  const names = meta.accounts.map((a) => a.name);
  const saved = localStorage.getItem(ACCOUNT_KEY);
  const picked = names.includes(saved) ? saved : names[0] || "";
  for (const id of ["entry-account", "inc-account", "tr-from"]) {
    const sel = $(id);
    sel.replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
    sel.value = picked;
  }
  const trTo = $("tr-to");
  trTo.replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
  trTo.value = names.find((n) => n !== picked) || names[0] || "";
  $("inc-source").replaceChildren(...meta.sources.map((n) => h("option", { value: n, text: n })));
  paintCategorySelect();

  const isInvest = (t) => !t.credit && (t.category || "").toLowerCase() === "investment";
  const isMove = (t) => (t.category || "").toLowerCase() === "transfer";
  const spend = txns.filter((t) => !t.credit && !isInvest(t) && !isMove(t));
  const incomes = txns.filter((t) => t.credit && !isMove(t));
  const invest = txns.filter(isInvest);
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);

  const spendMinor = sum(spend);
  const incomeMinor = sum(incomes);
  const investPeriod = sum(invest);
  const prevSpendMinor = sum(prevTxns.filter((t) => !t.credit && !isInvest(t) && !isMove(t)));
  const deltaText = periodDeltaText(spendMinor, prevSpendMinor, prev.label);
  $("spend-badge").textContent = money(spendMinor);

  const byCat = new Map();
  for (const t of spend) {
    const c = t.category || "Uncategorised";
    byCat.set(c, (byCat.get(c) || 0) + t.amount_minor);
  }
  const cats = [...byCat].sort((a, b) => b[1] - a[1]);

  const monthIncomes = monthTxns.filter((t) => t.credit && !isMove(t));

  renderHero(p, cats, spendMinor, incomeMinor, investPeriod, deltaText);
  renderBills(monthTxns, p);
  renderIncome(monthIncomes);

  const recent = [...spend].reverse().slice(0, 3);
  $("recent-txns").replaceChildren(
    ...(recent.length
      ? recent.map((t) => {
          const cat = t.category || "Uncategorised";
          const title = t.notes || payeeGuess(t.narration) || cat;
          const dot = h("span", { class: "cat-dot", style: `background:${catColor(cat, cats)}` });
          const info = h("div", { class: "bill-info" },
            h("span", { class: "bill-name", text: title }),
            h("span", { class: "bill-sub", text: `${cat} \u00b7 ${t.account} \u00b7 ${shortDate(t.date)}` }));
          const amt = h("span", { class: "amt", text: `\u2212${money(t.amount_minor)}` });
          return h("li", { class: "bill-row mini-txn-row", ...clickable(() => editDialog(t)) }, dot, info, amt);
        })
      : [h("li", { class: "empty-hint", text: "No expenses yet \u2014 pick a category & type an amount above." })]),
  );

  const budgetMap = new Map(budgets.filter((b) => b.budget_minor > 0).map((b) => [b.category, b.budget_minor]));
  const total = spendMinor || 1;
  $("categories").replaceChildren(
    ...(cats.length
      ? cats.map(([c, v]) => {
          const cap = periodMode === "month" ? budgetMap.get(c) : null;
          const pct = Math.round((v / (cap || total)) * 100);
          const right = cap ? `${money(v)} / ${money(cap)}` : money(v);
          const el = li(`${c} \u00b7 ${pct}%`, right, cap && v > cap ? "over-budget" : "");
          el.append(h("progress", {
            class: cap && v > cap ? "bar bar-warn" : "bar",
            max: cap || total,
            value: v,
            "aria-label": `${c} share of spending`,
          }));
          return el;
        })
      : [h("li", { class: "empty-hint", text: "Category breakdown appears here once you log a spend." })]),
  );
}

async function mountOverview(body) {
  body.innerHTML = OVERVIEW;
  const now = new Date();
  anchorDate = now;
  for (const id of ["entry-date", "inc-date", "tr-date"]) $(id).value = isoDay(now);

  $("view-month").onclick = () => { periodMode = "month"; loadOverview(); };
  $("view-week").onclick = () => { periodMode = "week"; loadOverview(); };
  $("view-day").onclick = () => {
    periodMode = "day";
    for (const id of ["entry-date", "inc-date", "tr-date"]) $(id).value = isoDay(anchorDate);
    loadOverview();
  };
  $("prev-period").onclick = () => shiftPeriod(-1);
  $("next-period").onclick = () => shiftPeriod(1);

  $("mode-expense").onclick = () => {
    $("mode-expense").setAttribute("aria-pressed", "true");
    $("mode-transfer").setAttribute("aria-pressed", "false");
    $("entry-form").hidden = false;
    $("transfer-form").hidden = true;
    $("entry-amount").focus();
  };
  $("mode-transfer").onclick = () => {
    $("mode-expense").setAttribute("aria-pressed", "false");
    $("mode-transfer").setAttribute("aria-pressed", "true");
    $("entry-form").hidden = true;
    $("transfer-form").hidden = false;
    $("tr-amount").focus();
  };

  $("bills-open-tab").onclick = () => openTab("bills");
  $("open-cats").onclick = () => openTab("accounts");

  $("income-toggle").onclick = () => {
    const f = $("income-form");
    f.hidden = !f.hidden;
    $("income-toggle").setAttribute("aria-expanded", String(!f.hidden));
    if (!f.hidden) $("inc-amount").focus();
  };

  $("entry-account").onchange = () => localStorage.setItem(ACCOUNT_KEY, $("entry-account").value);
  $("inc-account").onchange = () => localStorage.setItem(ACCOUNT_KEY, $("inc-account").value);

  $("entry-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("entry-error"), async () => {
      const raw = $("entry-amount").value.trim();
      if (!$("entry-account").value) throw new Error("Add an account first (Money \u203a Accounts)");
      if (!raw) throw new Error("Type an amount");
      let text = raw;
      if (!raw.includes("(")) {
        const cat = $("entry-category").value;
        if (!cat) throw new Error("Pick a category");
        text = `${cat}(${raw})`;
      }
      await api("/api/entry", {
        method: "POST",
        json: {
          date: $("entry-date").value,
          text,
          note: $("entry-note").value.trim() || undefined,
          account: $("entry-account").value,
        },
      });
      $("entry-amount").value = "";
      $("entry-note").value = "";
      loadOverview();
    });
  };

  $("transfer-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("tr-error"), async () => {
      await api("/api/money/transfers", {
        method: "POST",
        json: {
          date: $("tr-date").value,
          from: $("tr-from").value,
          to: $("tr-to").value,
          amount: $("tr-amount").value.trim(),
          note: $("tr-note").value.trim(),
        },
      });
      $("tr-amount").value = "";
      $("tr-note").value = "";
      loadOverview();
    });
  };

  $("income-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("inc-error"), async () => {
      const raw = $("inc-amount").value.trim();
      if (!$("inc-account").value) throw new Error("Add an account first (Money \u203a Accounts)");
      if (!raw) throw new Error("Type an amount");
      await api("/api/entry", {
        method: "POST",
        json: {
          date: $("inc-date").value,
          text: `Income(${raw})`,
          note: $("inc-note").value.trim() || undefined,
          account: $("inc-account").value,
          income_source: $("inc-source").value,
        },
      });
      $("inc-amount").value = "";
      $("inc-note").value = "";
      $("income-form").hidden = true;
      $("income-toggle").setAttribute("aria-expanded", "false");
      loadOverview();
    });
  };

  return loadOverview();
}

function filters() {
  return { q: $("f-q").value, category: $("f-cat").value, account: $("f-acc").value };
}

function renderTxns() {
  const f = filters();
  const shown = monthTxns.filter((t) => matches(t, f));
  const filtered = f.q.trim() || f.category || f.account;
  const net = shown.reduce((s, t) => s + (t.credit ? t.amount_minor : -t.amount_minor), 0);
  $("filter-total").textContent = filtered ? `${shown.length} of ${monthTxns.length} entries \u00b7 net ${net < 0 ? "\u2212" : "+"}${money(Math.abs(net))}` : "";
  const empty = monthTxns.length ? "Nothing matches these filters" : "No entries in this month";
  $("txns").replaceChildren(...(shown.length ? [...shown].reverse().map(txnRow) : [h("li", { class: "empty-hint", text: empty })]));
}

async function loadHistory() {
  if (activeTab !== "history") return;
  currentMonth = $("h-month").value;
  const { from, to } = monthRange(currentMonth);
  const [txns] = await Promise.all([api(`/api/txns?from=${from}&to=${to}`), fetchMeta()]);
  monthTxns = txns;

  const isInvest = (t) => !t.credit && (t.category || "").toLowerCase() === "investment";
  const isMove = (t) => (t.category || "").toLowerCase() === "transfer";
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);
  const spend = txns.filter((t) => !t.credit && !isInvest(t) && !isMove(t));
  const incomes = txns.filter((t) => t.credit && !isMove(t));
  const invest = txns.filter(isInvest);
  $("h-summary").textContent = `${money(sum(spend))} spent \u00b7 ${money(sum(incomes))} income (${money(sum(incomes.filter((t) => t.income_source === SIDE_INCOME)))} own) \u00b7 ${money(sum(invest))} invested`;

  const review = txns.filter((t) => t.status === "needs_review").length;
  $("review-note").hidden = review === 0;
  $("review-note").textContent = `${review} entr${review === 1 ? "y needs" : "ies need"} a check.`;

  fillFilter("f-acc", meta.accounts.map((a) => a.name), "All accounts");
  fillFilter("f-cat", [...new Set(txns.map((t) => t.category || "Uncategorised"))].sort(), "All categories");
  renderTxns();
}

async function mountHistory(body) {
  body.innerHTML = HISTORY;
  $("h-month").value = currentMonth;
  $("h-month").onchange = loadHistory;
  for (const id of ["f-q", "f-cat", "f-acc"]) $(id).oninput = renderTxns;
  $("csv-month").onclick = () => download(`lifedash-${$("h-month").value}.csv`, toCsv(monthTxns.filter((t) => matches(t, filters()))));
  await loadHistory();
  let yrLoaded = false;
  $("yr-details").ontoggle = () => {
    if ($("yr-details").open && !yrLoaded) {
      yrLoaded = true;
      renderYear($("year-body"));
    }
  };
}

async function loadAccounts() {
  if (activeTab !== "accounts") return;
  await fetchMeta();
  $("accounts").replaceChildren(
    ...(meta.accounts.length ? [] : [h("li", { class: "muted", text: "No accounts yet. Tap + to add your bank, cash or wallet." })]),
    ...meta.accounts.map((a) =>
      h("li", { class: "acc-row" },
        h("span", { class: "acc-name" }, a.name, a.is_savings ? h("span", { class: "badge-sav", text: "Savings" }) : null,
          h("span", { class: "muted", text: ` ${a.kind}` })),
        h("span", { class: "acc-bal", text: money(a.balance_minor) }),
        h("span", { class: "acc-meta" },
          h("button", {
            type: "button",
            class: "link-btn",
            text: "Edit",
            "aria-label": `Edit ${a.name}`,
            onclick: () => openingDialog(a),
          }),
          h("button", {
            type: "button",
            class: "link-btn",
            text: a.is_savings ? "Not savings" : "Mark as savings",
            "aria-label": `${a.is_savings ? "Unmark" : "Mark"} ${a.name} as savings`,
            onclick: () => guarded($("acc-error"), async () => {
              await api("/api/money/accounts/savings", { method: "POST", json: { name: a.name, savings: !a.is_savings } });
              await loadAccounts();
            }),
          }),
          h("button", {
            type: "button",
            class: "link-btn",
            text: "Delete",
            "aria-label": `Delete ${a.name}`,
            onclick: async () => {
              if (!(await confirmDialog(`Delete ${a.name}? Only works if nothing uses it.`))) return;
              guarded($("acc-error"), async () => {
                await api("/api/money/accounts/delete", { method: "POST", json: { name: a.name } });
                await loadAccounts();
              });
            },
          })))),
  );
  $("cat-pills").replaceChildren(
    ...meta.categories
      .filter((c) => !["income", "transfer", "investment"].includes(c.name.toLowerCase()))
      .map((c) => h("button", {
        type: "button",
        class: "wallet-pill",
        text: c.name,
        title: "Click to rename or delete",
        onclick: () => categoryDialog(c.name),
      })),
  );
}

async function mountAccounts(body) {
  body.innerHTML = ACCOUNTS;
  $("acc-date").value = isoDay(new Date());
  $("acc-add-toggle").onclick = () => {
    const f = $("acc-add-form");
    f.hidden = !f.hidden;
    $("acc-add-toggle").setAttribute("aria-expanded", String(!f.hidden));
    if (!f.hidden) $("acc-name").focus();
  };
  $("acc-add-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("acc-error"), async () => {
      await api("/api/money/accounts", {
        method: "POST",
        json: {
          name: $("acc-name").value.trim(),
          kind: $("acc-kind").value,
          opening: $("acc-open").value.trim(),
          opening_date: $("acc-date").value,
          savings: $("acc-savings").checked,
        },
      });
      $("acc-name").value = "";
      $("acc-open").value = "0";
      $("acc-savings").checked = false;
      $("acc-add-form").hidden = true;
      $("acc-add-toggle").setAttribute("aria-expanded", "false");
      loadAccounts();
    });
  };
  $("cat-add-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("cat-error"), async () => {
      await api("/api/money/categories", {
        method: "POST",
        json: { name: $("cat-new").value.trim() },
      });
      $("cat-new").value = "";
      loadAccounts();
    });
  };
  return loadAccounts();
}

async function openTab(tab) {
  activeTab = tab;
  for (const b of document.querySelectorAll(".money-tabs .seg-btn")) {
    b.setAttribute("aria-pressed", String(b.dataset.tab === tab));
  }
  const body = $("money-tab-body");
  body.replaceChildren();
  if (tab === "bills") return renderBillsPage(body, { embedded: true });
  if (tab === "invest") return renderInvestPage(body, { embedded: true });
  if (tab === "history") return mountHistory(body);
  if (tab === "accounts") return mountAccounts(body);
  return mountOverview(body);
}

export async function render(view) {
  view.innerHTML = SHELL;
  for (const b of view.querySelectorAll(".money-tabs .seg-btn")) {
    b.onclick = () => openTab(b.dataset.tab);
  }
  const initial = location.hash === "#/bills" ? "bills" : location.hash === "#/invest" ? "invest" : "overview";
  return openTab(initial);
}
