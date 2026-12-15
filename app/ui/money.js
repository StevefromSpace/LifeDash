// Money page. Server endpoints: crates/server/src/api/money.rs and api/ledger.rs.
import { $, api, money, isoDay } from "./api.js";
import { h, field, select, guarded, rupees } from "./money-ui.js";
import { renderSetup } from "./money-setup.js";
import { renderYear } from "./money-year.js";
import { matches, toCsv, download, balanceVerdict, payeeGuess } from "./money-tools.js";

const SIDE_INCOME = "Side income";
const ACCOUNT_KEY = "lifedash.money.account";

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
    <h2 id="spend-title">Left this month</h2>
    <p class="big-number" id="safe"></p>
    <p class="muted" id="plan-line"></p>
    <div class="stackbar" id="plan-bar" role="img" aria-label="Where this month's income went"></div>
    <ul class="legend" id="plan-legend"></ul>
    <div class="row">
      <button class="btn" type="button" id="income-open">+ Money arrived</button>
      <button class="btn btn-quiet" type="button" id="import-open">Import statement</button>
      <button class="btn btn-quiet" type="button" id="add-open" aria-label="Add a cash spend">+ Cash</button>
    </div>
    <div class="row">
      <label for="saved-pct">Saved first (% of income)</label>
      <input id="saved-pct" type="number" min="0" max="100" inputmode="numeric" class="narrow">
    </div>
    <p class="error" id="plan-error" role="alert"></p>
  </section>
  <section class="card" id="import-box" hidden aria-labelledby="imp-title">
    <h2 id="imp-title">Import statement</h2>
    <form id="import-form" class="stack">
      <label for="import-account">Account</label>
      <select id="import-account"></select>
      <label for="import-file">Statement PDF (SBI, Bank of Baroda or Kerala Gramin Bank)</label>
      <input id="import-file" type="file" accept="application/pdf" required>
      <label for="import-pw">PDF password (if any)</label>
      <input id="import-pw" type="password" autocomplete="off">
      <button class="btn" type="submit">Import</button>
      <p id="import-result" role="status" aria-live="polite"></p>
    </form>
  </section>
  <section class="card" id="add-box" hidden aria-labelledby="add-title">
    <h2 id="add-title">Cash spend</h2>
    <form id="entry-form" class="stack">
      <label for="entry-text">What did you spend?</label>
      <input id="entry-text" placeholder="Food(198) + Travel(40)" autocomplete="off" list="cat-names" required>
      <datalist id="cat-names"></datalist>
      <label for="entry-account">Account</label>
      <select id="entry-account"></select>
      <div id="source-row" hidden>
        <label for="entry-source">Income source</label>
        <select id="entry-source"></select>
      </div>
      <label for="entry-date">Date</label>
      <input id="entry-date" type="date" required>
      <p class="error" id="entry-error" role="alert"></p>
      <button class="btn" type="submit">Add</button>
      <p class="muted" id="unknown-note" hidden></p>
    </form>
  </section>
  <section class="card" aria-labelledby="bills-title">
    <h2 id="bills-title">Bills still to pay this month</h2>
    <ul class="list" id="bills"></ul>
  </section>
  <section class="card" aria-labelledby="goals-title">
    <h2 id="goals-title">Goals (set aside each month)</h2>
    <ul class="list" id="goals"></ul>
    <form id="goal-form" class="stack">
      <input id="goal-name" placeholder="New phone" autocomplete="off" aria-label="Goal name" required>
      <input id="goal-target" inputmode="decimal" placeholder="Target, e.g. 30000" aria-label="Target in rupees" required>
      <input id="goal-monthly" inputmode="decimal" placeholder="Per month, e.g. 2000" aria-label="Per month in rupees" required>
      <p class="error" id="goal-error" role="alert"></p>
      <button class="btn" type="submit">Add goal</button>
    </form>
  </section>
  <details class="card card-wide" id="more-box"><summary>More: accounts, entries, categories, year</summary>
  <p class="muted"><span id="spend-month"></span> spent this month · <span id="spend-today"></span> spent today · <span id="income-month"></span> in (<span id="own-month"></span> own earnings) · <span id="invest-month"></span> invested</p>
  <div class="grid">
  <section class="card" aria-labelledby="cat-title">
    <h2 id="cat-title">By category</h2>
    <ul class="list" id="categories"></ul>
  </section>
  <section class="card" aria-labelledby="acc-title">
    <h2 id="acc-title">Accounts</h2>
    <ul class="list" id="accounts"></ul>
    <form id="check-form" class="stack check-form">
      <h3 class="sub-title">Balance check</h3>
      <label for="check-account">Account</label>
      <select id="check-account"></select>
      <label for="check-amount">Balance your bank / wallet shows (rupees)</label>
      <input id="check-amount" inputmode="decimal" autocomplete="off" required>
      <button class="btn" type="submit">Check</button>
      <p id="check-result" role="status" aria-live="polite"></p>
    </form>
  </section>
  <section class="card card-wide" aria-labelledby="txn-title">
    <h2 id="txn-title">Entries</h2>
    <p class="muted" id="review-note" hidden></p>
    <div class="row filters">
      <div class="field"><label for="f-q">Search</label><input id="f-q" type="search" autocomplete="off" placeholder="swiggy, 198, rent"></div>
      <div class="field"><label for="f-cat">Category</label><select id="f-cat"></select></div>
      <div class="field"><label for="f-acc">Account</label><select id="f-acc"></select></div>
      <button class="btn btn-quiet" type="button" id="csv-month">Download CSV</button>
    </div>
    <p class="muted" id="filter-total" role="status"></p>
    <ul class="list txn-list" id="txns"></ul>
  </section>
  <details class="card card-wide" id="year-box"><summary>Year summary</summary><div id="year-body"></div></details>
  <details class="card card-wide" id="setup-box"><summary>Categories, accounts, transfers</summary><div id="setup-body"></div></details>
  </div>
  </details>
</div>
<dialog id="edit-dialog" aria-labelledby="edit-title"></dialog>`;

let meta = { categories: [], accounts: [], sources: [] };
let monthTxns = [];

function monthRange() {
  const [y, m] = $("month").value.split("-").map(Number);
  const last = new Date(y, m, 0).getDate();
  const mm = String(m).padStart(2, "0");
  return { from: `${y}-${mm}-01`, to: `${y}-${mm}-${String(last).padStart(2, "0")}` };
}

function li(left, right, cls) {
  const el = h("li", { class: cls || null }, h("span", { text: left }), h("span", { text: right }));
  return el;
}

async function loadMeta() {
  const [categories, accounts, sources] = await Promise.all([
    api("/api/money/categories"),
    api("/api/money/accounts"),
    api("/api/money/income-sources"),
  ]);
  meta = { categories, accounts, sources };
  const names = accounts.map((a) => a.name);
  const sel = $("entry-account");
  sel.replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
  const saved = localStorage.getItem(ACCOUNT_KEY);
  sel.value = names.includes(saved) ? saved : names[0] || "";
  $("entry-source").replaceChildren(...sources.map((n) => h("option", { value: n, text: n })));
  $("cat-names").replaceChildren(...categories.map((c) => h("option", { value: c.name })));
  fillFilter("f-acc", names, "All accounts");
  const chk = $("check-account").value;
  $("check-account").replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
  if (names.includes(chk)) $("check-account").value = chk;
  const imp = $("import-account").value;
  $("import-account").replaceChildren(...names.map((n) => h("option", { value: n, text: n })));
  if (names.includes(imp)) $("import-account").value = imp;
}

/** Replaces a filter <select>'s options, keeping the current choice if it still exists. */
function fillFilter(id, names, allLabel) {
  const v = $(id).value;
  $(id).replaceChildren(h("option", { value: "", text: allLabel }), ...names.map((n) => h("option", { value: n, text: n })));
  $(id).value = names.includes(v) ? v : "";
}

/** Names typed in the entry that are neither categories nor aliases. */
function unknownNames(text) {
  const known = new Set(meta.categories.flatMap((c) => [c.name, ...c.aliases]).map((n) => n.toLowerCase()));
  const names = [...text.matchAll(/(?:^|\+)\s*([^()+][^()]*?)\s*\(/g)].map((m) => m[1].trim());
  return names.filter((n) => n && !known.has(n.toLowerCase()));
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
  if (!names.includes(t.account)) names.push(t.account); // legacy account, e.g. "manual"
  const acc = field("ed-account", "Account", select(names, t.account));
  const src = field("ed-source", "Income source", select(meta.sources, t.income_source || meta.sources[0]));
  const note = field("ed-note", "Note", h("input", { autocomplete: "off" }));
  note.lastChild.value = t.notes || "";
  // "Always": save a payee rule so every past and future entry with this text gets the category.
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
      load();
    });
  };
  dlg.replaceChildren(form);
  dlg.showModal();
  date.lastChild.focus();
}

function txnRow(t) {
  const who = payeeGuess(t.narration) || t.notes || t.category || "Entry";
  const label = `${who} · ${t.category || "Uncategorised"} · ${t.date.slice(8)} · ${t.account}${t.income_source ? " · " + t.income_source : ""}`;
  const el = li(label, `${t.credit ? "+" : "\u2212"}${money(t.amount_minor)}`, t.status === "needs_review" ? "due-soon" : "");
  el.lastChild.className = "amt";
  const edit = h("button", { type: "button", class: "link-btn", text: "Edit", "aria-label": `Edit ${label}`, onclick: () => editDialog(t) });
  const del = h("button", {
    type: "button", class: "link-btn", text: "Delete", "aria-label": `Delete ${label}`,
    onclick: async () => {
      if (!confirm(`Delete "${label}"?`)) return;
      await api(`/api/txns/${encodeURIComponent(t.id)}/delete`, { method: "POST", json: {} });
      load();
    },
  });
  el.append(h("span", { class: "actions" }, edit, del));
  if (t.notes) el.append(h("span", { class: "note", text: t.notes }));
  return el;
}

const PLAN_COLORS = ["#64748b", "#ef6c3b", "#18b368", "#3b82f6", "#a855f7"];

/** Plan date: today for the current month, else the month's last day (days_left = 1). */
function planDate() {
  const { from, to } = monthRange();
  const t = isoDay(new Date());
  return t >= from && t <= to ? t : to;
}

function renderPlan(p) {
  $("safe").textContent = (p.left_minor < 0 ? "\u2212" : "") + money(Math.abs(p.left_minor));
  $("safe").classList.toggle("neg", p.left_minor < 0);
  $("spend-title").textContent = p.left_minor < 0 ? "Over this month by" : "Left this month";
  $("plan-line").textContent =
    `Income ${money(p.income_minor)} \u2212 saved first ${money(Math.max(p.saved_reserve_minor, p.invested_minor))} \u2212 goals ${money(p.goals_minor)} ` +
    `\u2212 bills ${money(p.bills_unpaid_minor)} \u2212 spent ${money(p.spend_minor)}` +
    (p.left_minor > 0 ? ` \u00b7 about ${money(p.per_day_minor)} a day for ${p.days_left} days` : "");
  const parts = [
    ["Saved first", Math.max(p.saved_reserve_minor, p.invested_minor)],
    ["Goals", p.goals_minor], ["Bills", p.bills_unpaid_minor], ["Spent", p.spend_minor],
  ].filter(([, v]) => v > 0);
  const total = Math.max(p.income_minor, parts.reduce((s, [, v]) => s + v, 0)) || 1;
  $("plan-bar").replaceChildren(...parts.map(([n, v], i) =>
    h("i", { style: `width:${(v / total) * 100}%;background:${PLAN_COLORS[i % PLAN_COLORS.length]}`, title: `${n} ${money(v)}` })));
  $("plan-legend").replaceChildren(...parts.map(([n, v], i) =>
    h("li", {}, h("b", { style: `background:${PLAN_COLORS[i % PLAN_COLORS.length]}` }), `${n} ${money(v)}`)));
  if (document.activeElement !== $("saved-pct")) $("saved-pct").value = p.saved_pct;
  $("goals").replaceChildren(...(p.goals.length ? p.goals.map(goalRow) : [li("No goals yet", "")]));
}

function goalRow(g) {
  const el = li(g.name, `${money(g.saved_minor)} of ${money(g.target_minor)}`);
  el.append(
    h("progress", { class: "bar", max: g.target_minor, value: g.saved_minor, "aria-label": `${g.name} saved` }),
    h("span", { class: "muted", text: g.months_left ? `${money(g.this_month_minor)} this month \u00b7 ${g.months_left} months left` : "Reached" }),
    h("button", { type: "button", class: "link-btn", text: "Delete", "aria-label": `Delete goal ${g.name}`, onclick: async () => {
      if (!confirm(`Delete goal "${g.name}"?`)) return;
      await api("/api/money/goals/delete", { method: "POST", json: { id: g.id } });
      load();
    } }));
  return el;
}

async function renderBills() {
  const { to } = monthRange();
  const today = isoDay(new Date());
  const { bills } = await api(`/api/bills?date=${today}`);
  const due = bills.filter((b) => b.active && b.next_due <= to);
  $("bills").replaceChildren(...(due.length ? due.map((b) => {
    const el = li(`${b.name} \u00b7 due ${b.next_due.slice(8)}`, money(b.amount_minor), b.group === "overdue" ? "due-soon" : "");
    el.append(h("button", { type: "button", class: "btn btn-quiet", text: "Paid", "aria-label": `Mark ${b.name} paid`, onclick: () =>
      guarded($("plan-error"), async () => {
        await api(`/api/bills/${encodeURIComponent(b.id)}/pay`, { method: "POST", json: { due: b.next_due, date: today } });
        load();
      }) }));
    return el;
  }) : [li("All paid for this month", "")]));
}

async function load() {
  const { from, to } = monthRange();
  const [txns, p] = await Promise.all([
    api(`/api/txns?from=${from}&to=${to}`),
    api(`/api/money/plan?date=${planDate()}`),
    // refresh balances after any write
    api("/api/money/accounts").then((a) => (meta.accounts = a)),
  ]);
  const today = isoDay(new Date());
  // Investments are savings, not spending.
  const isInvest = (t) => !t.credit && (t.category || "").toLowerCase() === "investment";
  // Own-account transfers move money, they aren't spend or income.
  const isMove = (t) => (t.category || "").toLowerCase() === "transfer";
  const invest = txns.filter(isInvest);
  const spend = txns.filter((t) => !t.credit && !isInvest(t) && !isMove(t));
  const incomes = txns.filter((t) => t.credit && !isMove(t));
  const sum = (xs) => xs.reduce((s, t) => s + t.amount_minor, 0);

  $("spend-month").textContent = money(sum(spend));
  $("spend-today").textContent = money(sum(spend.filter((t) => t.date === today)));
  $("income-month").textContent = money(sum(incomes));
  $("own-month").textContent = money(sum(incomes.filter((t) => t.income_source === SIDE_INCOME)));
  $("invest-month").textContent = money(sum(invest));

  renderPlan(p);
  renderBills();
  $("accounts").replaceChildren(...meta.accounts.map((a) => li(`${a.name} (${a.kind})`, money(a.balance_minor))));

  const byCat = new Map();
  for (const t of spend) {
    const c = t.category || "Uncategorised";
    byCat.set(c, (byCat.get(c) || 0) + t.amount_minor);
  }
  const cats = [...byCat].sort((a, b) => b[1] - a[1]);
  const total = sum(spend) || 1;
  $("categories").replaceChildren(
    ...(cats.length
      ? cats.map(([c, v]) => {
          const el = li(c, money(v));
          el.append(h("progress", { class: "bar", max: total, value: v, "aria-label": `${c} share of spending` }));
          return el;
        })
      : [li("Nothing yet", "")]),
  );

  const review = txns.filter((t) => t.status === "needs_review").length;
  $("review-note").hidden = review === 0;
  $("review-note").textContent = `${review} entr${review === 1 ? "y needs" : "ies need"} a check.`;
  monthTxns = txns;
  // Categories seen this month (typed names that aren't categories yet count too).
  fillFilter("f-cat", [...new Set(txns.map((t) => t.category || "Uncategorised"))].sort(), "All categories");
  renderTxns();
}

function filters() {
  return { q: $("f-q").value, category: $("f-cat").value, account: $("f-acc").value };
}

function renderTxns() {
  const f = filters();
  const shown = monthTxns.filter((t) => matches(t, f));
  const filtered = f.q.trim() || f.category || f.account;
  const net = shown.reduce((s, t) => s + (t.credit ? t.amount_minor : -t.amount_minor), 0);
  $("filter-total").textContent = filtered ? `${shown.length} of ${monthTxns.length} entries · net ${net < 0 ? "\u2212" : "+"}${money(Math.abs(net))}` : "";
  const empty = monthTxns.length ? "Nothing matches these filters" : "No entries this month";
  $("txns").replaceChildren(...(shown.length ? [...shown].reverse().map(txnRow) : [li(empty, "")]));
}

function checkBalance(e) {
  e.preventDefault();
  const out = $("check-result");
  const raw = $("check-amount").value.replace(/[,\s\u20B9]/g, "");
  if (!/^-?\d+(\.\d{1,2})?$/.test(raw)) {
    out.className = "error";
    out.textContent = "Type the balance like 12500 or 12500.50";
    return;
  }
  const [rs, ps = ""] = raw.replace("-", "").split(".");
  const bank = (raw.startsWith("-") ? -1 : 1) * (Number(rs) * 100 + Number(ps.padEnd(2, "0")));
  const acc = meta.accounts.find((a) => a.name === $("check-account").value);
  if (!acc) return;
  const v = balanceVerdict(acc.balance_minor, bank, money);
  out.className = v.ok ? "ok" : "error";
  out.textContent = `${acc.name}: app ${money(acc.balance_minor)}, bank ${money(bank)}. ${v.text}`;
}

async function importStatement(e) {
  e.preventDefault();
  const file = $("import-file").files[0];
  if (file) await runImport(file, $("import-pw").value, $("import-account").value);
}

// After every import the app's balance on the statement's last day must equal the bank's.
async function runImport(file, password, account) {
  const out = $("import-result");
  out.className = "";
  out.textContent = "Reading statement…";
  try {
    const r = await api(`/api/import/statement?account=${encodeURIComponent(account)}`, {
      method: "POST",
      body: file,
      headers: { "content-type": "application/pdf", "x-pdf-password": password },
    });
    $("import-form").reset();
    await load();
    const summary = `${r.account} ${r.from} to ${r.to}: ${r.lines} lines, ${r.added} new, ${r.matched} matched your entries` +
      (r.needs_review ? `, ${r.needs_review} need review` : "") + ".";
    if (r.balance_ok) {
      out.className = "ok";
      out.textContent = `${summary} Balance matches the bank: ${money(r.closing_minor)} on ${r.to}.`;
      return;
    }
    out.className = "error";
    const diff = (r.app_balance_minor ?? 0) - r.closing_minor;
    out.replaceChildren(
      `${summary} BALANCE DOES NOT MATCH on ${r.to}: bank ${money(r.closing_minor)}, app ${money(r.app_balance_minor ?? 0)} (off by ${money(diff)}). `,
      r.account_starts > r.from
        ? `This account starts on ${r.account_starts}, after the statement begins. `
        : "Check hand-typed or 'needs review' entries in this period, or fix the starting balance. ",
      h("button", {
        class: "btn", type: "button",
        text: `Start ${r.account} at ${money(r.opening_minor)} on ${r.from} (from this statement) and re-check`,
        onclick: async () => {
          await api("/api/money/accounts/opening", {
            method: "POST",
            json: { name: r.account, opening: (r.opening_minor / 100).toFixed(2), opening_date: r.from },
          });
          await runImport(file, password, account);
        },
      }),
    );
  } catch (err) {
    out.className = "error";
    out.textContent = err.message;
  }
}

export async function render(view) {
  view.innerHTML = TEMPLATE; // static template, no data interpolated
  const now = new Date();
  $("month").value = isoDay(now).slice(0, 7);
  $("entry-date").value = isoDay(now);
  $("month").onchange = load;
  for (const id of ["f-q", "f-cat", "f-acc"]) $(id).oninput = renderTxns;
  $("check-form").onsubmit = checkBalance;
  $("income-open").onclick = () => {
    $("add-box").hidden = false;
    $("entry-text").value = "Income(";
    $("entry-text").focus();
  };
  $("saved-pct").onchange = () => guarded($("plan-error"), async () => {
    await api("/api/money/plan/saved", { method: "POST", json: { pct: Number($("saved-pct").value) } });
    load();
  });
  $("goal-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("goal-error"), async () => {
      await api("/api/money/goals", { method: "POST", json: {
        name: $("goal-name").value, target: $("goal-target").value, monthly: $("goal-monthly").value,
        start_month: $("month").value } });
      $("goal-form").reset();
      load();
    });
  };
  $("import-open").onclick = () => { $("import-box").hidden = !$("import-box").hidden; };
  $("add-open").onclick = () => { $("add-box").hidden = !$("add-box").hidden; if (!$("add-box").hidden) $("entry-text").focus(); };
  $("import-form").onsubmit = importStatement;
  $("csv-month").onclick = () => download(`lifedash-${$("month").value}.csv`, toCsv(monthTxns.filter((t) => matches(t, filters()))));
  await loadMeta();
  const refreshAll = async () => {
    await loadMeta();
    await load();
  };
  $("entry-account").onchange = () => localStorage.setItem(ACCOUNT_KEY, $("entry-account").value);
  $("entry-text").oninput = () => ($("source-row").hidden = !/(^|\+)\s*income\s*\(/i.test($("entry-text").value));
  $("entry-form").onsubmit = (e) => {
    e.preventDefault();
    guarded($("entry-error"), async () => {
      const text = $("entry-text").value;
      const unknown = unknownNames(text);
      await api("/api/entry", {
        method: "POST",
        json: {
          date: $("entry-date").value,
          text,
          account: $("entry-account").value,
          income_source: $("source-row").hidden ? null : $("entry-source").value,
        },
      });
      $("entry-text").value = "";
      $("source-row").hidden = true;
      $("unknown-note").hidden = unknown.length === 0;
      $("unknown-note").textContent = `Saved as typed: ${unknown.join(", ")}. Add as a category or alias under "Categories, accounts..." to group it.`;
      load();
    });
  };
  $("year-box").ontoggle = () => $("year-box").open && renderYear($("year-body"));
  $("setup-box").ontoggle = () => $("setup-box").open && renderSetup($("setup-body"), refreshAll);
  return load();
}
