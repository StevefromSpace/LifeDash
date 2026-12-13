// Bills, subscriptions and IOUs. Server endpoints: crates/server/src/api/bills.rs.
import { $, api, money, isoDay } from "./api.js";

const TEMPLATE = `
<header class="topbar"><h1 class="brand">Bills</h1></header>
<div class="grid">
  <section class="card card-spend" aria-labelledby="bl-total-title">
    <h2 id="bl-total-title">Subscriptions &amp; bills</h2>
    <p class="big-number" id="bl-total"></p>
    <p class="muted" id="bl-total-note"></p>
    <button class="btn" type="button" id="bl-new">Add bill</button>
  </section>
  <section class="card card-wide" id="bl-form-card" aria-labelledby="bl-form-title" hidden>
    <h2 id="bl-form-title">Bill</h2>
    <form id="bl-form" class="stack">
      <label for="bl-name">Name</label>
      <input id="bl-name" maxlength="100" placeholder="YouTube Premium" required>
      <label for="bl-amount">Amount (\u20B9)</label>
      <input id="bl-amount" type="number" min="0.01" step="0.01" inputmode="decimal" required>
      <label for="bl-cycle">Repeats</label>
      <select id="bl-cycle">
        <option value="monthly">Every month</option>
        <option value="yearly">Every year</option>
        <option value="days">Every N days</option>
        <option value="once">One time</option>
      </select>
      <label for="bl-n" id="bl-n-label" hidden>Number of days</label>
      <input id="bl-n" type="number" min="1" max="3650" value="30" hidden>
      <label for="bl-due">Next due</label>
      <input id="bl-due" type="date" required>
      <label for="bl-end">Ends on (optional, for memberships)</label>
      <input id="bl-end" type="date">
      <label for="bl-category">Category</label>
      <input id="bl-category" maxlength="50" value="Subscriptions">
      <label for="bl-account">Paid from (account)</label>
      <input id="bl-account" maxlength="50" placeholder="SBI">
      <label for="bl-remind">Remind this many days before</label>
      <input id="bl-remind" type="number" min="0" max="365" value="3">
      <label for="bl-note">Note</label>
      <input id="bl-note" maxlength="500">
      <label class="check"><input id="bl-active" type="checkbox" checked> Active</label>
      <p class="error" id="bl-error" role="alert"></p>
      <div class="row">
        <button class="btn" type="submit">Save</button>
        <button class="link-btn" type="button" id="bl-cancel">Cancel</button>
      </div>
    </form>
  </section>
  <section class="card card-wide" aria-labelledby="bl-list-title">
    <h2 id="bl-list-title">Upcoming</h2>
    <div id="bl-groups"></div>
  </section>
  <section class="card" aria-labelledby="iou-title">
    <h2 id="iou-title">People (IOUs)</h2>
    <p class="muted">Lending and repaying here does not touch your spending.</p>
    <ul class="list" id="iou-people"></ul>
  </section>
  <section class="card" aria-labelledby="iou-form-title">
    <h2 id="iou-form-title">Add IOU entry</h2>
    <form id="iou-form" class="stack">
      <label for="iou-person">Person</label>
      <input id="iou-person" list="iou-names" maxlength="60" placeholder="Papa" autocomplete="off" required>
      <datalist id="iou-names"></datalist>
      <label for="iou-kind">What happened</label>
      <select id="iou-kind">
        <option value="lent">I lent them</option>
        <option value="borrowed">I borrowed from them</option>
        <option value="repaid_in">They paid me back</option>
        <option value="repaid_out">I paid them back</option>
        <option value="forgave">I forgave what they owe</option>
        <option value="forgiven">They forgave what I owe</option>
      </select>
      <label for="iou-amount">Amount (\u20B9, blank = whole balance when forgiving)</label>
      <input id="iou-amount" type="number" min="0.01" step="0.01" inputmode="decimal">
      <label for="iou-date">Date</label>
      <input id="iou-date" type="date" required>
      <label for="iou-note">Note</label>
      <input id="iou-note" maxlength="500">
      <p class="error" id="iou-error" role="alert"></p>
      <button class="btn" type="submit">Add</button>
    </form>
  </section>
</div>`;

const GROUPS = [
  ["overdue", "Overdue"],
  ["week", "Due in 7 days"],
  ["later", "Later"],
  ["ended", "Ended"],
];
const KIND_LABEL = {
  lent: "Lent", borrowed: "Borrowed", repaid_in: "Paid you back", repaid_out: "You paid back",
  forgave: "You forgave", forgiven: "They forgave",
};

let editingId = null;
let bills = [];

const txt = (tag, text, cls) => {
  const e = document.createElement(tag);
  e.textContent = text;
  if (cls) e.className = cls;
  return e;
};
const btn = (label, aria, onclick, cls = "link-btn") => {
  const b = txt("button", label, cls);
  b.type = "button";
  b.setAttribute("aria-label", aria);
  b.onclick = onclick;
  return b;
};
const paise = (v) => Math.round(Number(v) * 100);
const rupees = (p) => String(p / 100);

function cycleText(c) {
  return { monthly: "monthly", yearly: "yearly", once: "one time", days: `every ${c.n} days` }[c.kind];
}

function dueText(b) {
  const d = b.days_left;
  const when = d < 0 ? `${-d} day${d === -1 ? "" : "s"} overdue` : d === 0 ? "due today" : `due in ${d} day${d === 1 ? "" : "s"}`;
  let s = `${b.next_due} \u00B7 ${cycleText(b.cycle)} \u00B7 ${b.active ? when : "ended"}`;
  if (b.ends_in_days !== null && b.ends_in_days >= 0) s += ` \u00B7 ends in ${b.ends_in_days} day${b.ends_in_days === 1 ? "" : "s"}`;
  return s;
}

function billRow(b) {
  const li = document.createElement("li");
  if (b.due_soon) li.classList.add("due-soon");
  const left = document.createElement("div");
  left.append(txt("strong", b.name), txt("div", dueText(b), "muted"));
  li.append(left, txt("span", money(b.amount_minor), "amt"));
  const actions = document.createElement("div");
  actions.className = "row";
  if (b.active) {
    actions.append(btn("Mark paid", `Mark ${b.name} paid`, async () => {
      await api(`/api/bills/${encodeURIComponent(b.id)}/pay`, { method: "POST", json: { due: b.next_due, date: isoDay(new Date()) } });
      load();
    }, "btn"));
  }
  actions.append(btn("Edit", `Edit ${b.name}`, () => openForm(b)));
  actions.append(btn("Delete", `Delete ${b.name}`, async () => {
    if (!confirm(`Delete "${b.name}"? Past payments stay in Money.`)) return;
    await api(`/api/bills/${encodeURIComponent(b.id)}/delete`, { method: "POST", json: {} });
    load();
  }));
  li.append(actions);
  return li;
}

function syncCycle() {
  const days = $("bl-cycle").value === "days";
  $("bl-n").hidden = !days;
  $("bl-n-label").hidden = !days;
}

function openForm(b) {
  editingId = b ? b.id : null;
  $("bl-form-title").textContent = b ? "Edit bill" : "Add bill";
  $("bl-name").value = b ? b.name : "";
  $("bl-amount").value = b ? rupees(b.amount_minor) : "";
  $("bl-cycle").value = b ? b.cycle.kind : "monthly";
  $("bl-n").value = b ? b.cycle.n : 30;
  $("bl-due").value = b ? b.next_due : isoDay(new Date());
  $("bl-end").value = b && b.end_date ? b.end_date : "";
  $("bl-category").value = b ? b.category : "Subscriptions";
  $("bl-account").value = b ? b.account : "";
  $("bl-remind").value = b ? b.remind_days : 3;
  $("bl-note").value = b && b.note ? b.note : "";
  $("bl-active").checked = b ? b.active : true;
  $("bl-error").textContent = "";
  syncCycle();
  $("bl-form-card").hidden = false;
  $("bl-name").focus();
}

async function saveBill(e) {
  e.preventDefault();
  $("bl-error").textContent = "";
  const json = {
    name: $("bl-name").value, amount_minor: paise($("bl-amount").value), cycle: $("bl-cycle").value,
    cycle_n: Number($("bl-n").value) || 1, next_due: $("bl-due").value, end_date: $("bl-end").value || null,
    category: $("bl-category").value, account: $("bl-account").value,
    remind_days: Number($("bl-remind").value) || 0, note: $("bl-note").value || null, active: $("bl-active").checked,
  };
  try {
    const path = editingId ? `/api/bills/${encodeURIComponent(editingId)}/update` : "/api/bills";
    await api(path, { method: "POST", json });
    $("bl-form-card").hidden = true;
    load();
  } catch (err) {
    $("bl-error").textContent = err.message;
  }
}

function personRow(p) {
  const li = document.createElement("li");
  const owes = p.balance_minor > 0 ? `owes you ${money(p.balance_minor)}` : p.balance_minor < 0 ? `you owe ${money(-p.balance_minor)}` : "settled";
  const head = document.createElement("div");
  head.append(txt("strong", p.name), txt("div", owes, "muted"));
  li.append(head);
  const quick = document.createElement("div");
  quick.className = "row";
  const fill = (kind) => () => {
    $("iou-person").value = p.name;
    $("iou-kind").value = kind;
    $("iou-amount").focus();
  };
  quick.append(btn("Lend", `Lend to ${p.name}`, fill("lent")));
  quick.append(btn("Repaid", `${p.name} repaid`, fill(p.balance_minor < 0 ? "repaid_out" : "repaid_in")));
  if (p.balance_minor !== 0) {
    quick.append(btn("Forgive", `Forgive balance with ${p.name}`, async () => {
      if (!confirm(`Close the ${p.name} balance as forgiven? No income is recorded.`)) return;
      await api("/api/ious/entries", { method: "POST", json: { person_id: p.id, date: isoDay(new Date()), kind: p.balance_minor > 0 ? "forgave" : "forgiven", amount_minor: 0 } });
      load();
    }));
  }
  li.append(quick);
  if (p.entries.length) {
    const hist = document.createElement("ul");
    hist.className = "list muted hist";
    for (const e of p.entries.slice(0, 5)) {
      const row = document.createElement("li");
      row.append(txt("span", `${e.date} \u00B7 ${KIND_LABEL[e.kind]}${e.note ? ` \u00B7 ${e.note}` : ""}`), txt("span", money(e.amount_minor), "amt"));
      row.append(btn("Delete", `Delete ${KIND_LABEL[e.kind]} entry on ${e.date}`, async () => {
        if (!confirm("Delete this entry?")) return;
        await api(`/api/ious/entries/${encodeURIComponent(e.id)}/delete`, { method: "POST", json: {} });
        load();
      }));
      hist.append(row);
    }
    li.append(hist);
  }
  return li;
}

async function saveIou(e) {
  e.preventDefault();
  $("iou-error").textContent = "";
  try {
    const { id } = await api("/api/ious/people", { method: "POST", json: { name: $("iou-person").value } });
    await api("/api/ious/entries", {
      method: "POST",
      json: { person_id: id, date: $("iou-date").value, kind: $("iou-kind").value, amount_minor: paise($("iou-amount").value || 0), note: $("iou-note").value || null },
    });
    $("iou-amount").value = "";
    $("iou-note").value = "";
    load();
  } catch (err) {
    $("iou-error").textContent = err.message;
  }
}

async function load() {
  const today = isoDay(new Date());
  const [b, i] = await Promise.all([api(`/api/bills?date=${today}`), api("/api/ious")]);
  bills = b.bills;
  $("bl-total").textContent = `${money(b.monthly_minor)} / month`;
  const active = bills.filter((x) => x.active).length;
  $("bl-total-note").textContent = `${active} active bill${active === 1 ? "" : "s"} and subscriptions`;

  const blocks = [];
  for (const [key, label] of GROUPS) {
    const rows = bills.filter((x) => x.group === key);
    if (!rows.length) continue;
    const h = txt("h3", label, key === "overdue" ? "due-soon" : "muted");
    const ul = document.createElement("ul");
    ul.className = "list bill-list";
    ul.setAttribute("aria-label", label);
    ul.append(...rows.map(billRow));
    blocks.push(h, ul);
  }
  $("bl-groups").replaceChildren(...(blocks.length ? blocks : [txt("p", "No bills yet. Add one above.", "muted")]));

  $("iou-people").replaceChildren(...(i.people.length ? i.people.map(personRow) : [txt("li", "Nobody yet")]));
  $("iou-names").replaceChildren(...i.people.map((p) => {
    const o = document.createElement("option");
    o.value = p.name;
    return o;
  }));
}

export function render(view) {
  view.innerHTML = TEMPLATE; // static template, no data interpolated
  $("iou-date").value = isoDay(new Date());
  $("bl-new").onclick = () => openForm(null);
  $("bl-cancel").onclick = () => ($("bl-form-card").hidden = true);
  $("bl-cycle").onchange = syncCycle;
  $("bl-form").onsubmit = saveBill;
  $("iou-form").onsubmit = saveIou;
  return load();
}
