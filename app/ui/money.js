// Money page: Overview (Month/Week/Day), History, Accounts, Bills, Invest.
// Server endpoints: crates/server/src/api/{money,ledger,bills,invest}.rs.
import { $, api, money, isoDay } from "./api.js";
import { h, field, select, guarded, rupees } from "./money-ui.js";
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
    <button type="button" class="seg-btn" id="view-month" aria-pressed="true">Month</button>
    <button type="button" class="seg-btn" id="view-week" aria-pressed="false">Week</button>
    <button type="button" class="seg-btn" id="view-day" aria-pressed="false">Day</button>
  </div>
  <div class="period-nav">
    <button type="button" class="icon-btn icon-sm" id="prev-period" aria-label="Previous period">&lsaquo;</button>
    <h2 class="period-title" id="period-label"></h2>
    <button type="button" class="icon-btn icon-sm" id="next-period" aria-label="Next period">&rsaquo;</button>
  </div>
  <label class="month-pick">
    <span class="visually-hidden">Jump to month</span>
    <input type="month" id="month">
  </label>
</div>
<div class="grid">
  <section class="card card-wide money-hero" aria-labelledby="spend-title">
    <div class="hero-top">
      <div class="hero-left">
        <p class="muted" id="spend-title">Left this month</p>
        <p class="big-number" id="safe"></p>
        <p class="muted" id="plan-line"></p>
      </div>
      <div class="hero-stats" id="hero-stats"></div>
    </div>
    <div class="stackbar" id="plan-bar" role="img" aria-label="Where this period's money went"></div>
    <ul class="legend" id="plan-legend"></ul>
    <div class="wallets-strip" id="wallets-strip"></div>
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
            <input id="entry-amount" inputmode="text" placeholder="0.00 or Food(198)" autocomplete="off" aria-label="Amount in rupees or quick entry" required>
            <input id="entry-note" placeholder="What for? (optional)" autocomplete="off" maxlength="60" aria-label="What for">
          </div>
          <div class="row-2">
            <input id="entry-date" type="date" required aria-label="Date">
            <select id="entry-account" aria-label="Account"></select>
          </div>
          <div class="chips" id="chips" role="group" aria-label="Category"></div>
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

      <section class="card" aria-labelledby="cat-title">
        <div class="card-head">
          <h2 id="cat-title">Where it went</h2>
          <button type="button" class="chip" id="open-cats">Categories</button>
        </div>
        <ul class="list" id="categories"></ul>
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
  <section class="card card-wide" aria-labelledby="yr-title">
    <h2 id="yr-title">Year summary</h2>
    <div id="year-body"></div>
  </section>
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
let periodMode = "month"; // "month" | "week" | "day"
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
    $("month").value = currentMonth;
    anchorDate = dt;
  } else if (periodMode === "week") {
    anchorDate = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() + delta * 7);
    currentMonth = isoDay(anchorDate).slice(0, 7);
    $("month").value = currentMonth;
  } else {
    anchorDate = new Date(anchorDate.getFullYear(), anchorDate.getMonth(), anchorDate.getDate() + delta);
    currentMonth = isoDay(anchorDate).slice(0, 7);
    $("month").value = currentMonth;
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
  const bal = field("op-bal", `Current balance in ${a.name} (rupees)`, h("input", { inputmode: "decimal", required: true }));
  bal.lastChild.value = rupees(a.balance_minor);
  const dt = field("op-date", "As of date (entries before this date stop counting)", h("input", { type: "date", required: true }));
  dt.lastChild.value = isoDay(new Date());
  const form = h(
    "form",
    { class: "stack", method: "dialog" },
    h("h2", { id: "edit-title", text: `Set ${a.name} balance` }),
    bal, dt, err,
    h("div", { class: "row" },
      h("button", { class: "btn", type: "submit", text: "Save balance" }),
      h("button", { class: "btn btn-quiet", type: "button", text: "Cancel", onclick: () => dlg.close() })),
  );
  form.onsubmit = (e) => {
    e.preventDefault();
    guarded(err, async () => {
      await api("/api/money/accounts/opening", {
        method: "POST",
        json: { name: a.name, opening: bal.lastChild.value, opening_date: dt.lastChild.value },
      });
      dlg.close();
      reloadActive();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  bal.lastChild.focus();
  bal.lastChild.select();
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
  const who = payeeGuess(t.narration) || t.notes || t.category || "Entry";
  const label = `${who} \u00b7 ${t.category || "Uncategorised"} \u00b7 ${shortDate(t.date)} \u00b7 ${t.account}${t.income_source ? " \u00b7 " + t.income_source : ""}`;
  const el = li(label, `${t.credit ? "+" : "\u2212"}${money(t.amount_minor)}`, t.status === "needs_review" ? "due-soon" : "");
  el.lastChild.className = "amt";
  const edit = h("button", { type: "button", class: "link-btn", text: "Edit", "aria-label": `Edit ${label}`, onclick: () => editDialog(t) });
  const del = h("button", {
    type: "button", class: "link-btn", text: "Delete", "aria-label": `Delete ${label}`,
    onclick: async () => {
      if (!confirm(`Delete "${label}"?`)) return;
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

function renderHero(p, cats, spendMinor, incomeMinor, investPeriod) {
  const savedMonth = Math.max(p.saved_reserve_minor, p.invested_minor) + p.goals_minor;
  if (periodMode === "day") {
    if (incomeMinor > 0) {
      const left = incomeMinor - spendMinor;
      $("spend-title").textContent = left < 0 ? "Over today by" : "Net today";
      $("safe").textContent = (left < 0 ? "\u2212" : "") + money(Math.abs(left));
      $("safe").classList.toggle("neg", left < 0);
    } else {
      $("spend-title").textContent = "Spent on this day";
      $("safe").textContent = money(spendMinor);
      $("safe").classList.remove("neg");
    }
    $("plan-line").textContent = `Income ${money(incomeMinor)} \u00b7 spent ${money(spendMinor)}`;
  } else if (periodMode === "week") {
    const left = incomeMinor - spendMinor;
    $("safe").textContent = (left < 0 ? "\u2212" : "") + money(Math.abs(left));
    $("safe").classList.toggle("neg", left < 0);
    $("spend-title").textContent = left < 0 ? "Over this week by" : "Left this week";
    $("plan-line").textContent = `Income ${money(incomeMinor)} \u00b7 spent ${money(spendMinor)}`;
  } else {
    const left = p.left_minor;
    $("safe").textContent = (left < 0 ? "\u2212" : "") + money(Math.abs(left));
    $("safe").classList.toggle("neg", left < 0);
    $("spend-title").textContent = left < 0 ? "Over this month by" : "Left this month";
    const parts = [`Income ${money(incomeMinor)}`, `spent ${money(spendMinor)}`];
    if (p.bills_unpaid_minor > 0) parts.push(`bills ${money(p.bills_unpaid_minor)}`);
    if (savedMonth > 0) parts.push(`saved ${money(savedMonth)}`);
    $("plan-line").textContent = parts.join(" \u00b7 ");
  }

  const boxes = cats.slice(0, 3).map(([name, val]) => ({ name, val }));
  if (periodMode === "month") boxes.push({ name: "Bills due", val: p.bills_unpaid_minor });
  else boxes.push({ name: "Invested", val: investPeriod });
  $("hero-stats").replaceChildren(
    ...boxes.map((b) =>
      h("div", { class: "hero-stat" }, h("span", { class: "muted", text: b.name }), h("strong", { text: money(b.val) }))),
  );

  const segs = cats.slice(0, 4).map(([n, v], i) => [n, v, COLORS[i % COLORS.length]]);
  const rest = cats.slice(4).reduce((s, [, v]) => s + v, 0);
  if (rest > 0) segs.push(["Other", rest, COLORS[4]]);
  if (periodMode === "month" && p.bills_unpaid_minor > 0) segs.push(["Bills due", p.bills_unpaid_minor, COLORS[5]]);
  const total = Math.max(incomeMinor, segs.reduce((s, [, v]) => s + v, 0)) || 1;
  $("plan-bar").replaceChildren(
    ...segs.map(([n, v, c]) => h("i", { style: `width:${(v / total) * 100}%;background:${c}`, title: `${n} ${money(v)}` })),
  );
  const leg = [...segs];
  const leftVal = periodMode === "month" ? p.left_minor : incomeMinor - spendMinor;
  if (leftVal > 0) leg.push(["Left", leftVal, "transparent"]);
  $("plan-legend").replaceChildren(
    ...(leg.length
      ? leg.map(([n, v, c]) =>
          h("li", {}, h("b", { style: c === "transparent" ? "border:2px solid var(--field)" : `background:${c}` }), `${n} ${money(v)}`))
      : [h("li", { class: "muted", text: "Add an expense or income to see your breakdown" })]),
  );

  // Compact wallets strip right in the hero
  $("wallets-strip").replaceChildren(
    h("span", { class: "muted", text: "Wallets:" }),
    ...meta.accounts.map((a) =>
      h("button", {
        type: "button",
        class: "wallet-pill",
        onclick: () => openTab("accounts"),
        title: "Open Accounts & balances",
      }, `${a.name} `, h("strong", { text: money(a.balance_minor) }))),
  );
}

async function renderBills(txns) {
  const { from, to } = activeRange();
  const today = isoDay(new Date());
  const { bills } = await api(`/api/bills?date=${today}`);
  const due = bills.filter((b) => b.active && b.next_due <= to);
  const paidTxns = txns.filter((t) => (t.id || "").startsWith("bill-") && t.date >= from && t.date <= to);
  const paidCount = paidTxns.length;
  const totalBills = due.length + paidCount;
  const dueSum = due.reduce((s, b) => s + b.amount_minor, 0);
  $("bills-meta").textContent = `${paidCount}/${totalBills} paid \u00b7 ${money(dueSum)} due`;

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
          if (!confirm(`Undo paid status for "${name}"?`)) return;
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
      return h("li", { class: "bill-row inc-row", onclick: () => editDialog(t), title: "Click to edit" }, badge, info, amt);
    }),
  );
}

const CHIP_COUNT = 8;
let chip = "";

function pickChip(name) {
  chip = name;
  paintChips();
}

function paintChips() {
  if (!$("chips")) return;
  const names = meta.categories
    .map((c) => c.name)
    .filter((n) => !["income", "transfer", "investment"].includes(n.toLowerCase()))
    .slice(0, CHIP_COUNT);
  if (!chip && names.length) chip = names[0];
  $("chips").replaceChildren(
    ...names.map((n) =>
      h("button", {
        type: "button",
        class: n === chip ? "chip on" : "chip",
        text: n,
        "aria-pressed": String(n === chip),
        onclick: () => pickChip(n),
      })),
  );
}

async function loadOverview() {
  if (activeTab !== "overview") return;
  updatePeriodHeader();
  const { from, to } = activeRange();
  const [txns, p] = await Promise.all([
    api(`/api/txns?from=${from}&to=${to}`),
    api(`/api/money/plan?date=${planDate()}`),
    fetchMeta(),
  ]);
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
  paintChips();

  const isInvest = (t) => !t.credit && (t.category || "").toLowerCase() === "investment";
  const isMove = (t) => (t.category || "").toLowerCase() === "transfer";
  const spend = txns.filter((t) => !t.credit && !isInvest(t) && !isMove(t));
  const incomes = txns.filter((t) => t.credit && !isMove(t));
  const invest = txns.filter(isInvest);
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);

  const spendMinor = sum(spend);
  const incomeMinor = sum(incomes);
  const investPeriod = sum(invest);
  $("spend-badge").textContent = money(spendMinor);

  const byCat = new Map();
  for (const t of spend) {
    const c = t.category || "Uncategorised";
    byCat.set(c, (byCat.get(c) || 0) + t.amount_minor);
  }
  const cats = [...byCat].sort((a, b) => b[1] - a[1]);

  renderHero(p, cats, spendMinor, incomeMinor, investPeriod);
  renderBills(txns);
  renderIncome(incomes);

  const recent = [...spend].reverse().slice(0, 6);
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
          return h("li", { class: "bill-row mini-txn-row", onclick: () => editDialog(t), title: "Click to edit" }, dot, info, amt);
        })
      : [h("li", { class: "empty-hint", text: "No expenses yet \u2014 pick a category & type an amount above." })]),
  );

  const total = spendMinor || 1;
  $("categories").replaceChildren(
    ...(cats.length
      ? cats.map(([c, v]) => {
          const el = li(c, money(v));
          el.append(h("progress", { class: "bar", max: total, value: v, "aria-label": `${c} share of spending` }));
          return el;
        })
      : [h("li", { class: "empty-hint", text: "Category breakdown appears here once you log a spend." })]),
  );
}

async function mountOverview(body) {
  body.innerHTML = OVERVIEW;
  const now = new Date();
  anchorDate = now;
  $("month").value = currentMonth;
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
  $("month").onchange = () => {
    currentMonth = $("month").value;
    const [y, m] = currentMonth.split("-").map(Number);
    anchorDate = new Date(y, m - 1, 1);
    loadOverview();
  };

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
      if (!raw) throw new Error("Type an amount");
      let text = raw;
      if (!raw.includes("(")) {
        if (!chip) throw new Error("Pick a category");
        text = `${chip}(${raw})`;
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
  return renderYear($("year-body"));
}

async function loadAccounts() {
  if (activeTab !== "accounts") return;
  await fetchMeta();
  $("accounts").replaceChildren(
    ...meta.accounts.map((a) => {
      const row = li(`${a.name} (${a.kind})`, money(a.balance_minor));
      row.append(h("button", {
        type: "button",
        class: "link-btn",
        text: "Set balance",
        "aria-label": `Set balance for ${a.name}`,
        onclick: () => openingDialog(a),
      }));
      return row;
    }),
  );
  $("cat-pills").replaceChildren(
    ...meta.categories.map((c) => h("span", { class: "wallet-pill", text: c.name })),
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
        },
      });
      $("acc-name").value = "";
      $("acc-open").value = "0";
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
