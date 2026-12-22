// Investments page. Server endpoints: crates/server/src/api/invest.rs.
import { $, api, money, isoDay, scaled } from "./api.js";
import { confirmDialog } from "./money-ui.js";
import { growthChart } from "./charts.js";

const KINDS = { mutual_fund: "Mutual fund", stock: "Stock", fd: "FD", rd: "RD", gold: "Gold", other: "Other" };
const STATUSES = ["active", "paused", "stopped"];

const BODY = `
<div class="grid">
  <section class="card card-spend" aria-labelledby="inv-title">
    <h2 id="inv-title">Portfolio</h2>
    <p class="muted">Invested</p>
    <p class="big-number" id="inv-invested"></p>
    <p class="muted" id="inv-gain"></p>
    <p class="muted" id="inv-msg" role="status"></p>
  </section>
  <section class="card card-wide" aria-labelledby="growth-title">
    <h2 id="growth-title">Growth</h2>
    <div class="tabs" id="inv-ranges" role="group" aria-label="Chart range"></div>
    <p class="chart-key">Solid line: value today. Dashed line: money you put in.</p>
    <div id="inv-growth"></div>
    <p class="muted" id="inv-growth-note"></p>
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

  let amfi = h.amfi_code || "";
  let kept = amfi; // what an empty box means: the current link, or none after Unlink
  const linkIn = el("input");
  linkIn.type = "search";
  linkIn.placeholder = amfi ? `Linked: code ${amfi}` : "Type a fund name to link its daily NAV";
  linkIn.setAttribute("list", "amfi-list");
  const linkList = el("datalist");
  linkList.id = "amfi-list";
  const found = new Map();
  linkIn.oninput = async () => {
    const v = linkIn.value.trim();
    if (found.has(v)) { amfi = found.get(v).code; return; }
    if (!v) amfi = kept;
    if (v.length < 3) return;
    try {
      const rows = await api(`/api/invest/schemes?q=${encodeURIComponent(v)}`);
      if (linkIn.value.trim() !== v) return; // a newer search or a pick won
      found.clear();
      linkList.replaceChildren(...rows.map((r) => {
        // The code keeps same-named schemes apart; the date shows a closed one.
        const label = `${r.name} \u00b7 ${r.code} \u00b7 NAV ${r.date}`;
        found.set(label, r);
        const o = el("option");
        o.value = label;
        return o;
      }));
    } catch { /* offline search is optional */ }
  };
  const unlinkBtn = button("Unlink NAV", "Unlink daily NAV", () => { amfi = kept = ""; linkIn.value = ""; linkIn.placeholder = "Not linked"; });

  const errEl = el("p", "", "error");
  errEl.setAttribute("role", "alert");

  const saveBtn = el("button", "Save", "btn");
  saveBtn.type = "submit";
  const cancelBtn = el("button", "Cancel", "btn btn-quiet");
  cancelBtn.type = "button";
  const actions = el("div", undefined, "row");
  actions.append(saveBtn, cancelBtn);

  const totalIn = el("input");
  totalIn.type = "number";
  totalIn.min = "0.001";
  totalIn.step = "0.001";
  totalIn.placeholder = "Total units you hold (optional)";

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
    fieldRow("Daily NAV (mutual funds)", linkIn),
    linkList,
    unlinkBtn,
    fieldRow("Total units held (fills contributions that have no units)", totalIn),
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
        const typed = linkIn.value.trim();
        if (typed && found.get(typed)?.code !== amfi) throw new Error("Pick the fund from the list, or clear the Daily NAV box");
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
            amfi_code: amfi,
          },
        });
        if (totalIn.value) {
          const m = toMilli(totalIn.value);
          if (Number.isNaN(m) || m <= 0) throw new Error("Invalid total units");
          await api(`/api/invest/holdings/${encodeURIComponent(h.id)}/total-units`, { method: "POST", json: { units_milli: m } });
        }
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
  const head = el("span", h.name, "hold-name");
  head.append(el("small", `${KINDS[h.kind] || h.kind}${sipText}`, "muted"));
  li.append(head);
  const nums = el("span", undefined, "hold-nums");
  if (h.value_minor === null) {
    nums.append(el("strong", h.amfi_code ? "Waiting for units/NAV" : "No value yet"), el("small", `${money(h.invested_minor)} invested`, "muted"));
  } else {
    // Compared with the money in on the value's date, so a later SIP is not shown as a loss.
    const base = h.invested_at_value_minor;
    const gain = h.value_minor - base;
    const bp = base > 0 ? Math.round((gain * 10000) / base) : 0;
    nums.append(el("strong", money(h.value_minor)), el("small", `${money(h.invested_minor)} in · ${gain >= 0 ? "+" : "-"}${money(Math.abs(gain))} (${(bp / 100).toFixed(2)}%) · ${h.value_date}${h.amfi_code ? " NAV" : ""}`, "muted"));
  }
  if (h.amfi_code && h.units_missing) nums.append(el("small", "Units missing on a contribution: enter them to update the value", "muted"));
  li.append(nums);
  const sel = el("select");
  sel.setAttribute("aria-label", `Status of ${h.name}`);
  fillSelect(sel, STATUSES.map((s) => [s, s]));
  sel.value = h.status;
  sel.onchange = async () => {
    sel.disabled = true;
    try {
      await act("inv-msg", () => api(`/api/invest/holdings/${encodeURIComponent(h.id)}`, {
        method: "POST",
        json: { name: h.name, kind: h.kind, note: h.note, sip_minor: h.sip_minor, sip_day: h.sip_day, status: sel.value, account: h.account, amfi_code: h.amfi_code },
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
    // Always editable, so a mistyped number can be fixed. Inline: window.prompt is unreliable in the desktop app.
    const u = el("input");
    u.type = "number";
    u.min = "0.001";
    u.step = "0.001";
    u.placeholder = "units";
    if (c.units_milli !== null) u.value = c.units_milli / 1000;
    u.setAttribute("aria-label", `Units for contribution on ${c.date}`);
    li.append(u, button("Save units", `Save units for contribution on ${c.date}`, () => act("c-error", async () => {
      const m = toMilli(u.value);
      if (!u.value || Number.isNaN(m) || m <= 0) throw new Error("Enter the units bought");
      await api(`/api/invest/contributions/${encodeURIComponent(c.id)}/units`, { method: "POST", json: { units_milli: m } });
    })));
    li.append(button("Delete", `Delete contribution of ${money(c.amount_minor)} on ${c.date}`, async () => {
      if (!await confirmDialog("Delete this contribution? Its money entry is removed too.")) return;
      await act("c-error", () => api(`/api/invest/contributions/${encodeURIComponent(c.id)}/delete`, { method: "POST", json: {} }));
    }));
    return li;
  }) : [el("li", "None yet")]));
}

let range = "6M";
const RANGE_DAYS = { "1M": 31, "6M": 183, "1Y": 366, All: Infinity };

// Axis labels: whole rupees with K / L / Cr so they fit the chart margin.
function shortMoney(paise) {
  const r = Math.abs(paise) / 100, sign = paise < 0 ? "-" : "";
  if (r >= 1e7) return `${sign}₹${(r / 1e7).toFixed(1)}Cr`;
  if (r >= 1e5) return `${sign}₹${(r / 1e5).toFixed(1)}L`;
  if (r >= 1e3) return `${sign}₹${(r / 1e3).toFixed(1)}K`;
  return `${sign}₹${Math.round(r)}`;
}

async function loadGrowth() {
  const rows = await api("/api/invest/growth");
  $("inv-ranges").replaceChildren(...Object.keys(RANGE_DAYS).map((r) => {
    const b = el("button", r, "pill");
    b.type = "button";
    b.setAttribute("aria-label", `Show ${r}`);
    b.onclick = () => { range = r; loadGrowth(); };
    if (r === range) b.setAttribute("aria-pressed", "true");
    return b;
  }));
  const cut = RANGE_DAYS[range] === Infinity ? "" : isoDay(new Date(Date.now() - RANGE_DAYS[range] * 864e5));
  const pts = rows.filter((r) => r.date >= cut).map((r) => ({ x: r.date, value: r.value_minor, invested: r.invested_minor }));
  $("inv-growth").replaceChildren(growthChart(pts, { label: "Portfolio value and money invested", fmt: (v) => money(v), axisFmt: shortMoney }));
  const last = rows[rows.length - 1];
  $("inv-growth-note").textContent = last
    ? `Latest value: ${last.date}. NAV history starts the day a fund is linked.`
    : "Link a fund's daily NAV (Edit) and enter its units to see growth here.";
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
  await loadGrowth();
}

export function render(view) {
  view.innerHTML = `<header class="topbar"><h1 class="brand">Invest</h1></header>` + BODY; // static template, no data interpolated
  const today = isoDay(new Date());
  for (const id of ["c-date", "v-date", "p-date"]) $(id).value = today;
  fillSelect($("n-kind"), Object.entries(KINDS));
  fillSelect($("n-status"), STATUSES.map((s) => [s, s]));
  $("c-holding").onchange = loadContribs;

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
        account: $("n-account").value, note: $("n-note").value, amfi_code: "",
      } });
      $("n-name").value = "";
      $("n-note").value = "";
    });
  };
  return load();
}
