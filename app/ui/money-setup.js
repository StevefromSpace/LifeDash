// Money setup panel: categories + aliases, accounts, transfers, budgets.
// Endpoints: crates/server/src/api/ledger.rs. `onChange` reloads the main money page.
import { api, money, isoDay } from "./api.js";
import { h, field, select, guarded } from "./money-ui.js";

const post = (path, json) => api(path, { method: "POST", json });

/** A small form: fields + submit button + error line; `run()` does the work. */
function form(title, fields, run, onChange) {
  const err = h("p", { class: "error", role: "alert" });
  const f = h("form", { class: "stack" }, h("h3", { class: "sub-title", text: title }), ...fields, err,
    h("button", { class: "btn", type: "submit", text: "Save" }));
  f.onsubmit = (e) => {
    e.preventDefault();
    guarded(err, async () => {
      await run();
      await onChange();
    });
  };
  return f;
}

function categoriesPart(cats, onChange) {
  const list = h("ul", { class: "list" });
  for (const c of cats) {
    const aliases = h("span", { class: "aliases" });
    for (const a of c.aliases) {
      aliases.append(
        h("button", {
          type: "button", class: "chip", text: `${a} \u00D7`, "aria-label": `Remove alias ${a} of ${c.name}`,
          onclick: async () => {
            await post("/api/money/aliases/delete", { alias: a });
            onChange();
          },
        }),
      );
    }
    list.append(h("li", { class: "cat-row" }, h("strong", { text: c.name }), aliases));
  }
  const name = field("su-cat", "New category", h("input", { autocomplete: "off", required: true }));
  const alias = field("su-alias", "Alias (another spelling)", h("input", { autocomplete: "off", required: true }));
  const target = field("su-alias-cat", "means category", select(cats.map((c) => c.name)));
  return h("div", { class: "stack" },
    h("h3", { class: "sub-title", text: "Categories and aliases" }), list,
    form("Add a category", [name], () => post("/api/money/categories", { name: name.lastChild.value }), onChange),
    form("Add an alias", [alias, target],
      () => post("/api/money/aliases", { alias: alias.lastChild.value, category: target.lastChild.value }), onChange));
}

function accountsPart(accounts, onChange) {
  const list = h("ul", { class: "list" }, ...accounts.map((a) =>
    h("li", {}, h("span", { text: `${a.name} (${a.kind}), opened ${a.opening_date}` }), h("span", { text: money(a.balance_minor) }))));
  const name = field("su-acc", "Account name", h("input", { autocomplete: "off", required: true }));
  const kind = field("su-acc-kind", "Kind", select(["bank", "cash", "wallet"]));
  const opening = field("su-acc-open", "Opening balance (rupees)", h("input", { inputmode: "decimal", value: "0", required: true }));
  const date = field("su-acc-date", "Opening date", h("input", { type: "date", required: true }));
  date.lastChild.value = isoDay(new Date());
  const which = field("su-start-acc", "Account", select(accounts.map((a) => a.name)));
  const startAmt = field("su-start-amt", "Balance at the start of that day (rupees)", h("input", { inputmode: "decimal", required: true }));
  const startDay = field("su-start-date", "From date", h("input", { type: "date", required: true }));
  const now = new Date(); // in December, default to the coming 1 January
  startDay.lastChild.value = now.getMonth() === 11 ? `${now.getFullYear() + 1}-01-01` : isoDay(now);
  return h("div", { class: "stack" }, h("h3", { class: "sub-title", text: "Accounts and wallets" }), list,
    form("Set starting balance (entries before the date stop counting)", [which, startAmt, startDay],
      () => post("/api/money/accounts/opening", {
        name: which.lastChild.value, opening: startAmt.lastChild.value, opening_date: startDay.lastChild.value,
      }), onChange),
    form("Add an account", [name, kind, opening, date], () => post("/api/money/accounts", {
      name: name.lastChild.value, kind: kind.lastChild.value,
      opening: opening.lastChild.value, opening_date: date.lastChild.value,
    }), onChange));
}

async function transfersPart(accounts, onChange) {
  const today = isoDay(new Date());
  const from = `${today.slice(0, 7)}-01`;
  const rows = await api(`/api/money/transfers?from=${from}&to=${today.slice(0, 7)}-31`);
  const names = accounts.map((a) => a.name);
  const list = h("ul", { class: "list" }, ...(rows.length ? rows.map((t) => {
    const label = `${t.date.slice(5)} ${t.from} \u2192 ${t.to}${t.note ? ` (${t.note})` : ""}`;
    return h("li", {}, h("span", { text: label }), h("span", { text: money(t.amount_minor) }),
      h("button", {
        type: "button", class: "link-btn", text: "Delete", "aria-label": `Delete transfer ${label}`,
        onclick: async () => {
          if (!confirm(`Delete transfer "${label}"?`)) return;
          await post(`/api/money/transfers/${encodeURIComponent(t.id)}/delete`, {});
          onChange();
        },
      }));
  }) : [h("li", { text: "No transfers this month" })]));
  const date = field("su-tr-date", "Date", h("input", { type: "date", required: true }));
  date.lastChild.value = today;
  const src = field("su-tr-from", "From", select(names));
  const dst = field("su-tr-to", "To", select(names, names[1]));
  const amt = field("su-tr-amt", "Amount (rupees)", h("input", { inputmode: "decimal", required: true }));
  const note = field("su-tr-note", "Note", h("input", { autocomplete: "off", placeholder: "ATM, UPI Lite top-up..." }));
  return h("div", { class: "stack" },
    h("h3", { class: "sub-title", text: "Transfers (not spend, not income)" }), list,
    form("Record a transfer", [date, src, dst, amt, note], () => post("/api/money/transfers", {
      date: date.lastChild.value, from: src.lastChild.value, to: dst.lastChild.value,
      amount: amt.lastChild.value, note: note.lastChild.value,
    }), onChange));
}

function budgetsPart(cats, budgets, onChange) {
  const list = h("ul", { class: "list" }, ...(budgets.length
    ? budgets.map((b) => h("li", {}, h("span", { text: b.category }), h("span", { text: money(b.budget_minor) })))
    : [h("li", { text: "No budgets yet" })]));
  const cat = field("su-bud-cat", "Category", select(cats.map((c) => c.name)));
  const amt = field("su-bud-amt", "Monthly budget (rupees, 0 removes)", h("input", { inputmode: "decimal", required: true }));
  return h("div", { class: "stack" }, h("h3", { class: "sub-title", text: "Monthly budgets" }), list,
    form("Set a budget", [cat, amt],
      () => post("/api/money/budgets", { category: cat.lastChild.value, amount: amt.lastChild.value }), onChange));
}

export async function renderSetup(host, onChange) {
  const refresh = async () => {
    await onChange(); // main page reloads categories/accounts/budgets first
    await renderSetup(host, onChange);
  };
  const month = isoDay(new Date()).slice(0, 7);
  const [cats, accounts, budgets] = await Promise.all([
    api("/api/money/categories"),
    api("/api/money/accounts"),
    api(`/api/money/budgets?month=${month}`),
  ]);
  host.replaceChildren(
    categoriesPart(cats, refresh),
    accountsPart(accounts, refresh),
    await transfersPart(accounts, refresh),
    budgetsPart(cats, budgets, refresh),
  );
}
