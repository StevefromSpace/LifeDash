// Bills & subscriptions. Server endpoints: crates/server/src/api/bills.rs.
import { $, api, money, isoDay } from "./api.js";
import { confirmDialog } from "./money-ui.js";

const BODY = `
<div class="grid">
  <section class="card card-spend" aria-labelledby="bl-total-title">
    <h2 id="bl-total-title">Subscriptions &amp; bills</h2>
    <p class="big-number" id="bl-total"></p>
    <p class="muted" id="bl-total-note"></p>
    <button class="btn" type="button" id="bl-new">+ Add bill</button>
  </section>
  <section class="card card-wide" id="bl-form-card" aria-labelledby="bl-form-title" hidden>
    <h2 id="bl-form-title">Bill</h2>
    <form id="bl-form" class="stack">
      <div class="row-2">
        <div class="field"><label for="bl-name">Name</label><input id="bl-name" maxlength="100" placeholder="YouTube Premium" required></div>
        <div class="field"><label for="bl-amount">Amount (\u20B9)</label><input id="bl-amount" type="number" min="0.01" step="0.01" inputmode="decimal" required></div>
      </div>
      <div class="row-2">
        <div class="field"><label for="bl-cycle">Repeats</label>
          <select id="bl-cycle">
            <option value="monthly">Every month</option>
            <option value="yearly">Every year</option>
            <option value="days">Every N days</option>
            <option value="once">One time</option>
          </select>
        </div>
        <div class="field"><label for="bl-due">Next due</label><input id="bl-due" type="date" required></div>
      </div>
      <div class="field" id="bl-n-wrap" hidden><label for="bl-n" id="bl-n-label">Number of days</label><input id="bl-n" type="number" min="1" max="3650" value="30"></div>
      <div class="row-2">
        <div class="field"><label for="bl-category">Category</label><select id="bl-category"></select></div>
        <div class="field"><label for="bl-account">Paid from (account)</label><select id="bl-account"></select></div>
      </div>
      <div class="row-2">
        <div class="field"><label for="bl-end">Ends on (optional)</label><input id="bl-end" type="date"></div>
        <div class="field"><label for="bl-remind">Remind days before</label><input id="bl-remind" type="number" min="0" max="365" value="3"></div>
      </div>
      <div class="field"><label for="bl-note">Note</label><input id="bl-note" maxlength="500"></div>
      <label class="check"><input id="bl-active" type="checkbox" checked> Active</label>
      <p class="error" id="bl-error" role="alert"></p>
      <div class="row">
        <button class="btn" type="submit">Save bill</button>
        <button class="btn btn-quiet" type="button" id="bl-cancel">Cancel</button>
      </div>
    </form>
  </section>
  <section class="card card-wide" aria-labelledby="bl-list-title">
    <h2 id="bl-list-title">Upcoming</h2>
    <div id="bl-groups"></div>
  </section>
</div>`;

const GROUPS = [
  ["overdue", "Overdue"],
  ["week", "Due in 7 days"],
  ["later", "Later"],
  ["ended", "Ended"],
];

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
  if (b.active && (b.group === "overdue" || b.group === "week" || b.days_left <= b.remind_days)) {
    actions.append(btn("Mark paid", `Mark ${b.name} paid`, async () => {
      await api(`/api/bills/${encodeURIComponent(b.id)}/pay`, { method: "POST", json: { due: b.next_due, date: isoDay(new Date()) } });
      load();
    }, "btn"));
  }
  actions.append(btn("Edit", `Edit ${b.name}`, () => openForm(b)));
  actions.append(btn("Delete", `Delete ${b.name}`, async () => {
    if (!await confirmDialog(`Delete "${b.name}"? Past payments stay in Money.`)) return;
    await api(`/api/bills/${encodeURIComponent(b.id)}/delete`, { method: "POST", json: {} });
    load();
  }));
  li.append(actions);
  return li;
}

function syncCycle() {
  const days = $("bl-cycle").value === "days";
  $("bl-n-wrap").hidden = !days;
}

function fillOptions(sel, items, fallback) {
  const list = [...items];
  if (fallback && !list.includes(fallback)) list.unshift(fallback);
  sel.replaceChildren(...list.map((v) => {
    const o = document.createElement("option");
    o.value = v;
    o.textContent = v || "(None)";
    return o;
  }));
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
  if (b && b.category && ![...$("bl-category").options].some((o) => o.value === b.category)) {
    fillOptions($("bl-category"), [...$("bl-category").options].map((o) => o.value), b.category);
  }
  $("bl-category").value = b ? b.category : ([...$("bl-category").options].some((o) => o.value === "Subscriptions") ? "Subscriptions" : $("bl-category").options[0]?.value || "");
  if (b && b.account && ![...$("bl-account").options].some((o) => o.value === b.account)) {
    fillOptions($("bl-account"), [...$("bl-account").options].map((o) => o.value), b.account);
  }
  $("bl-account").value = b ? b.account : ($("bl-account").options[0]?.value || "");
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

async function load() {
  const today = isoDay(new Date());
  const [b, cats, accs] = await Promise.all([
    api(`/api/bills?date=${today}`),
    api("/api/money/categories"),
    api("/api/money/accounts"),
  ]);
  fillOptions($("bl-category"), cats.map((c) => c.name));
  fillOptions($("bl-account"), ["", ...accs.map((a) => a.name)]);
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
  $("bl-groups").replaceChildren(...(blocks.length ? blocks : [txt("p", "No bills yet. Click \"+ Add bill\" above to track your subscriptions and monthly bills.", "muted")]));
}

export function render(view, { embedded = false } = {}) {
  view.innerHTML = (embedded ? "" : `<header class="topbar"><h1 class="brand">Bills</h1></header>`) + BODY;
  $("bl-new").onclick = () => openForm(null);
  $("bl-cancel").onclick = () => ($("bl-form-card").hidden = true);
  $("bl-cycle").onchange = syncCycle;
  $("bl-form").onsubmit = saveBill;
  return load();
}
