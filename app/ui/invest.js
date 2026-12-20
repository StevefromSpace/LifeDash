// Investments page. Server endpoints: crates/server/src/api/invest.rs.
import { $, api, money, isoDay, scaled } from "./api.js";
import { confirmDialog } from "./money-ui.js";

const KINDS = { mutual_fund: "Mutual fund", stock: "Stock", fd: "FD", rd: "RD", gold: "Gold", other: "Other" };
const STATUSES = ["active", "paused", "stopped"];

const BODY = `
<div class="grid">
  <section class="card card-spend" aria-labelledby="inv-title">
    <h2 id="inv-title">Portfolio</h2>
    <p class="big-number" id="inv-invested"></p>
    <p class="muted" id="inv-gain"></p>
    <button class="btn" type="button" id="inv-record">Record this month's SIPs</button>
    <p class="muted" id="inv-msg" role="status"></p>
  </section>
  <section class="card" aria-labelledby="alloc-title">
    <h2 id="alloc-title">Allocation</h2>
    <ul class="list" id="inv-alloc"></ul>
  </section>
  <section class="card card-wide" aria-labelledby="hold-title">
    <h2 id="hold-title">Holdings</h2>
    <ul class="list txn-list" id="inv-holdings"></ul>
  </section>
  <details class="card">
    <summary>Log a contribution</summary>
    <form id="inv-contrib-form" class="stack">
      <label for="c-holding">Fund</label><select id="c-holding" required></select>
      <label for="c-date">Date</label><input id="c-date" type="date" required>
      <label for="c-amount">Amount (₹)</label><input id="c-amount" type="number" min="0.01" step="0.01" inputmode="decimal" required>
      <label for="c-units">Units (optional)</label><input id="c-units" type="number" min="0.001" step="0.001" inputmode="decimal">
      <p class="error" id="c-error" role="alert"></p>
      <button class="btn" type="submit">Add</button>
    </form>
    <h3 class="sub-title">Past contributions</h3>
    <ul class="list txn-list" id="inv-contribs"></ul>
  </details>
  <details class="card">
    <summary>Update current value</summary>
    <form id="inv-value-form" class="stack">
      <label for="v-holding">Fund</label><select id="v-holding" required></select>
      <label for="v-date">As of</label><input id="v-date" type="date" required>
      <label for="v-amount">Value (₹)</label><input id="v-amount" type="number" min="0" step="0.01" inputmode="decimal" required>
      <p class="error" id="v-error" role="alert"></p>
      <button class="btn" type="submit">Save value</button>
    </form>
  </details>
  <details class="card">
    <summary>Plans and reminders</summary>
    <ul class="list txn-list" id="inv-plans"></ul>
    <form id="inv-plan-form" class="stack">
      <label for="p-holding">Fund</label><select id="p-holding" required></select>
      <label for="p-date">Date</label><input id="p-date" type="date" required>
      <label for="p-note">Note</label><input id="p-note" maxlength="200" placeholder="Stop SIP" required>
      <p class="error" id="p-error" role="alert"></p>
      <button class="btn" type="submit">Add plan</button>
    </form>
  </details>
  <details class="card">
    <summary>Add a fund or holding</summary>
    <form id="inv-new-form" class="stack">
      <label for="n-name">Name</label><input id="n-name" maxlength="100" required>
      <label for="n-kind">Type</label><select id="n-kind"></select>
      <label for="n-sip">SIP amount (₹, 0 for none)</label><input id="n-sip" type="number" min="0" step="0.01" value="0" inputmode="decimal">
      <label for="n-day">SIP day of month</label><input id="n-day" type="number" min="1" max="31" value="1">
      <label for="n-status">Status</label><select id="n-status"></select>
      <label for="n-account">Debit account</label><select id="n-account"></select>
      <label for="n-note">Platform / folio note</label><input id="n-note" maxlength="200">
      <p class="error" id="n-error" role="alert"></p>
      <button class="btn" type="submit">Add</button>
    </form>
  </details>
</div>`;

const toPaise = (rupees) => scaled(rupees, 2);
const fromPaise = (p) => String(p / 100);
const toMilli = (units) => scaled(units, 3);
const pct = (bp) => `${bp < 0 ? "-" : "+"}${Math.floor(Math.abs(bp) / 100)}.${String(Math.abs(bp) % 100).padStart(2, "0")}%`;

function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text !== undefined) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function button(text, label, onclick) {
  const b = el("button", text, "link-btn");
  b.type = "button";
  b.setAttribute("aria-label", label);
  b.onclick = onclick;
  return b;
}

function fillSelect(sel, options, keep) {
  const prev = keep ? sel.value : "";
  sel.replaceChildren(...options.map(([v, t]) => {
    const o = el("option", t);
    o.value = v;
    return o;
  }));
  if (prev && options.some(([v]) => v === prev)) sel.value = prev;
}

let accountOptions = [["", "(None)"]];

async function act(errId, fn) {
  $(errId).textContent = "";
  try {
    await fn();
    await load();
    return true;
  } catch (err) {
    $(errId).textContent = err.message;
    return false;
  }
}

function fieldRow(labelText, control) {
  const wrap = el("label", labelText, "field");
  wrap.append(control);
  return wrap;
}

function openEditHolding(h) {
  const dlg = el("dialog", undefined, "edit-dialog");
  dlg.setAttribute("aria-labelledby", "edit-h-title");
  const title = el("h3", `Edit ${h.name}`);
  title.id = "edit-h-title";

  const nameIn = el("input");
  nameIn.maxLength = 100;
  nameIn.required = true;
  nameIn.value = h.name;

  const kindSel = el("select");
  fillSelect(kindSel, Object.entries(KINDS));
  kindSel.value = h.kind;

  const sipIn = el("input");
  sipIn.type = "number";
  sipIn.min = "0";
  sipIn.step = "0.01";
  sipIn.inputMode = "decimal";
  sipIn.value = fromPaise(h.sip_minor);

  const dayIn = el("input");
  dayIn.type = "number";
  dayIn.min = "1";
  dayIn.max = "31";
  dayIn.value = String(h.sip_day || 1);

  const statusSel = el("select");
  fillSelect(statusSel, STATUSES.map((s) => [s, s]));
  statusSel.value = h.status;

  const accOpts = h.account && !accountOptions.some(([v]) => v === h.account)
    ? [...accountOptions, [h.account, h.account]]
    : accountOptions;
  const accSel = el("select");
  fillSelect(accSel, accOpts);
  accSel.value = h.account || "";

  const noteIn = el("input");
  noteIn.maxLength = 200;
  noteIn.value = h.note || "";

  const errEl = el("p", "", "error");
  errEl.setAttribute("role", "alert");

  const saveBtn = el("button", "Save", "btn");
  saveBtn.type = "submit";
  const cancelBtn = el("button", "Cancel", "btn btn-quiet");
  cancelBtn.type = "button";
  const actions = el("div", undefined, "row");
  actions.append(saveBtn, cancelBtn);

  const form = el("form", undefined, "stack");
  form.append(
    title,
    fieldRow("Name", nameIn),
    fieldRow("Type", kindSel),
    fieldRow("SIP amount (₹, 0 for none)", sipIn),
    fieldRow("SIP day of month", dayIn),
    fieldRow("Status", statusSel),
    fieldRow("Debit account", accSel),
    fieldRow("Platform / folio note", noteIn),
    errEl,
    actions,
  );

  const close = () => {
    dlg.close();
    dlg.remove();
  };
  cancelBtn.onclick = close;
  dlg.oncancel = () => dlg.remove();
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (saveBtn.disabled) return;
    saveBtn.disabled = true;
    cancelBtn.disabled = true;
    errEl.textContent = "";
    try {
      const ok = await act("inv-msg", async () => {
        const sipMinor = toPaise(sipIn.value || 0);
        if (Number.isNaN(sipMinor) || sipMinor < 0) throw new Error("Invalid SIP amount");
        await api(`/api/invest/holdings/${encodeURIComponent(h.id)}`, {
          method: "POST",
          json: {
            name: nameIn.value,
            kind: kindSel.value,
            note: noteIn.value,
            sip_minor: sipMinor,
            sip_day: Number(dayIn.value) || 1,
            status: statusSel.value,
            account: accSel.value,
          },
        });
      });
      if (ok) close();
      else errEl.textContent = $("inv-msg").textContent;
    } finally {
      saveBtn.disabled = false;
      cancelBtn.disabled = false;
    }
  };

  dlg.append(form);
  document.body.append(dlg);
  dlg.showModal();
  nameIn.focus();
}

function holdingRow(h) {
  const li = el("li");
  const sipText = h.sip_minor > 0 ? ` · SIP ${money(h.sip_minor)} on day ${h.sip_day}` : "";
  li.append(el("span", `${h.name} (${KINDS[h.kind] || h.kind})${sipText}`));
  const val = h.value_minor === null ? "no value yet" : `${money(h.value_minor)} on ${h.value_date}`;
  li.append(el("span", `${money(h.invested_minor)} in · ${val}`, "amt"));
  const sel = el("select");
  sel.setAttribute("aria-label", `Status of ${h.name}`);
  fillSelect(sel, STATUSES.map((s) => [s, s]));
  sel.value = h.status;
  sel.onchange = async () => {
    sel.disabled = true;
    try {
      await act("inv-msg", () => api(`/api/invest/holdings/${encodeURIComponent(h.id)}`, {
        method: "POST",
        json: { name: h.name, kind: h.kind, note: h.note, sip_minor: h.sip_minor, sip_day: h.sip_day, status: sel.value, account: h.account },
      }));
    } finally {
      sel.disabled = false;
    }
  };
  const editBtn = button("Edit", `Edit ${h.name}`, () => openEditHolding(h));
  const delBtn = button("Delete", `Delete ${h.name}`, async () => {
    if (delBtn.disabled) return;
    if (!await confirmDialog(`Delete ${h.name}? This also removes its contributions, value history, plans and their money entries. Set status to stopped instead to keep history.`)) return;
    delBtn.disabled = true;
    editBtn.disabled = true;
    try {
      await act("inv-msg", () => api(`/api/invest/holdings/${encodeURIComponent(h.id)}/delete`, { method: "POST", json: {} }));
    } finally {
      delBtn.disabled = false;
      editBtn.disabled = false;
    }
  });
  const actions = el("div", undefined, "actions");
  actions.append(sel, editBtn, delBtn);
  li.append(actions);
  if (h.note || h.account) li.append(el("span", [h.account && `Account: ${h.account}`, h.note].filter(Boolean).join(" · "), "note"));
  return li;
}

async function loadContribs() {
  const id = $("c-holding").value;
  const rows = id ? await api(`/api/invest/holdings/${encodeURIComponent(id)}/contributions`) : [];
  $("inv-contribs").replaceChildren(...(rows.length ? rows.map((c) => {
    const li = el("li");
    const units = c.units_milli === null ? "" : ` · ${c.units_milli / 1000} units`;
    li.append(el("span", `${c.date}${units}`), el("span", money(c.amount_minor), "amt"));
    li.append(button("Delete", `Delete contribution of ${money(c.amount_minor)} on ${c.date}`, async () => {
      if (!await confirmDialog("Delete this contribution? Its money entry is removed too.")) return;
      await act("c-error", () => api(`/api/invest/contributions/${encodeURIComponent(c.id)}/delete`, { method: "POST", json: {} }));
    }));
    return li;
  }) : [el("li", "None yet")]));
}

async function load() {
  const [o, accs] = await Promise.all([api("/api/invest/overview"), api("/api/money/accounts")]);
  accountOptions = [["", "(None)"], ...accs.map((a) => [a.name, a.name])];
  fillSelect($("n-account"), accountOptions, true);
  const t = o.totals;
  $("inv-invested").textContent = money(t.invested_minor);
  $("inv-gain").textContent = t.value_minor || t.valued_invested_minor
    ? `Value ${money(t.value_minor)} · gain ${t.gain_minor < 0 ? "-" : "+"}${money(Math.abs(t.gain_minor))}${t.gain_bp === null ? "" : ` (${pct(t.gain_bp)})`}`
    : "Add current values to see gain";

  // Allocation uses latest value, falling back to invested.
  const byKind = new Map();
  for (const h of o.holdings) {
    const v = h.value_minor ?? h.invested_minor;
    byKind.set(h.kind, (byKind.get(h.kind) || 0) + v);
  }
  const total = [...byKind.values()].reduce((a, b) => a + b, 0) || 1;
  $("inv-alloc").replaceChildren(...(byKind.size ? [...byKind].sort((a, b) => b[1] - a[1]).map(([k, v]) => {
    const li = el("li");
    li.append(el("span", KINDS[k] || k), el("span", `${money(v)} · ${Math.round((v * 100) / total)}%`));
    const bar = el("progress", undefined, "bar");
    bar.max = total;
    bar.value = v;
    bar.setAttribute("aria-label", `${KINDS[k] || k} share of portfolio`);
    li.append(bar);
    return li;
  }) : [el("li", "Nothing yet")]));

  $("inv-holdings").replaceChildren(...(o.holdings.length ? o.holdings.map(holdingRow) : [el("li", "No holdings yet. Add one below.")]));

  const opts = o.holdings.map((h) => [h.id, h.name]);
  for (const id of ["c-holding", "v-holding", "p-holding"]) fillSelect($(id), opts, true);

  $("inv-plans").replaceChildren(...(o.plans.length ? o.plans.map((p) => {
    const li = el("li");
    const cb = el("input");
    cb.type = "checkbox";
    cb.checked = p.done;
    cb.setAttribute("aria-label", `Done: ${p.holding} ${p.note}`);
    cb.onchange = () => act("p-error", () => api(`/api/invest/plans/${encodeURIComponent(p.id)}/done`, { method: "POST", json: { done: cb.checked } }));
    const text = el("span", `${p.date} · ${p.holding}: ${p.note}`);
    if (p.done) text.style.textDecoration = "line-through";
    li.append(text, cb, button("Delete", `Delete plan ${p.note}`, () => act("p-error", () => api(`/api/invest/plans/${encodeURIComponent(p.id)}/delete`, { method: "POST", json: {} }))));
    return li;
  }) : [el("li", "No plans")]));

  await loadContribs();
}

export function render(view, { embedded = false } = {}) {
  view.innerHTML = (embedded ? "" : `<header class="topbar"><h1 class="brand">Invest</h1></header>`) + BODY; // static template, no data interpolated
  const today = isoDay(new Date());
  for (const id of ["c-date", "v-date", "p-date"]) $(id).value = today;
  fillSelect($("n-kind"), Object.entries(KINDS));
  fillSelect($("n-status"), STATUSES.map((s) => [s, s]));
  $("c-holding").onchange = loadContribs;

  $("inv-record").onclick = () => act("inv-msg", async () => {
    const r = await api("/api/invest/record-sips", { method: "POST", json: { date: isoDay(new Date()) } });
    $("inv-msg").textContent = r.added ? `Recorded ${r.added} SIP(s).` : "All SIPs for this month are already recorded.";
  });
  $("inv-contrib-form").onsubmit = (e) => {
    e.preventDefault();
    act("c-error", async () => {
      const units = $("c-units").value;
      await api("/api/invest/contributions", { method: "POST", json: {
        holding_id: $("c-holding").value, date: $("c-date").value,
        amount_minor: toPaise($("c-amount").value), units_milli: units ? toMilli(units) : null,
      } });
      $("c-amount").value = "";
      $("c-units").value = "";
    });
  };
  $("inv-value-form").onsubmit = (e) => {
    e.preventDefault();
    act("v-error", async () => {
      await api("/api/invest/values", { method: "POST", json: {
        holding_id: $("v-holding").value, date: $("v-date").value, value_minor: toPaise($("v-amount").value),
      } });
      $("v-amount").value = "";
    });
  };
  $("inv-plan-form").onsubmit = (e) => {
    e.preventDefault();
    act("p-error", async () => {
      await api("/api/invest/plans", { method: "POST", json: { holding_id: $("p-holding").value, date: $("p-date").value, note: $("p-note").value } });
      $("p-note").value = "";
    });
  };
  $("inv-new-form").onsubmit = (e) => {
    e.preventDefault();
    act("n-error", async () => {
      await api("/api/invest/holdings", { method: "POST", json: {
        name: $("n-name").value, kind: $("n-kind").value, sip_minor: toPaise($("n-sip").value || 0),
        sip_day: Number($("n-day").value) || 1, status: $("n-status").value,
        account: $("n-account").value, note: $("n-note").value,
      } });
      $("n-name").value = "";
      $("n-note").value = "";
    });
  };
  return load();
}
