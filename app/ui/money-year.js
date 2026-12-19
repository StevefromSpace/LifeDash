// Year view: per-month income / spend / invested / left over, totals, and start/end balance of all accounts.
import { api, money, isoDay } from "./api.js";
import { h, field, guarded } from "./money-ui.js";
import { barChart } from "./charts.js";
import { toCsv, download } from "./money-tools.js";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const COLS = [["income_minor", "Income"], ["spend_minor", "Spent"], ["invested_minor", "Invested"], ["left_over_minor", "Left over"]];

function cell(text, cls) {
  return h("td", { class: cls || null, text });
}

function table(y) {
  const head = h("tr", {}, h("th", { scope: "col", text: "Month" }), ...COLS.map(([, l]) => h("th", { scope: "col", class: "num", text: l })));
  const rows = y.months.map((m, i) => h("tr", {}, h("th", { scope: "row", text: MONTHS[i] }),
    ...COLS.map(([k]) => cell(money(m[k]), `num${k === "left_over_minor" && m[k] < 0 ? " neg" : ""}`))));
  const foot = h("tr", {}, h("th", { scope: "row", text: "Total" }), ...COLS.map(([k]) => cell(money(y.total[k]), "num")));
  return h("div", { class: "table-wrap" },
    h("table", { class: "year-table" }, h("caption", { class: "visually-hidden", text: `Money by month, ${y.year}` }),
      h("thead", {}, head), h("tbody", {}, ...rows), h("tfoot", {}, foot)));
}

export async function renderYear(host, year = Number(isoDay(new Date()).slice(0, 4))) {
  const y = await api(`/api/money/year?year=${year}`);
  const err = h("p", { class: "error", role: "alert" });
  const yearIn = field("yr-year", "Year", h("input", { type: "number", min: "1970", max: "9999", value: String(year) }));
  yearIn.lastChild.onchange = () => renderYear(host, Number(yearIn.lastChild.value));
  const spent = y.months.map((m, i) => ({ x: MONTHS[i], y: m.spend_minor / 100 }));
  const rupee = (v) => money(Math.round(v * 100));
  const csv = h("button", {
    class: "btn btn-quiet", type: "button", text: `Download ${year} as CSV`,
    onclick: () => guarded(err, async () =>
      download(`lifedash-${year}.csv`, toCsv(await api(`/api/txns?from=${year}-01-01&to=${year}-12-31`)))),
  });
  const restore = h("input", { type: "file", accept: ".xlsx", class: "visually-hidden", id: "restore-file" });
  restore.onchange = () => guarded(err, async () => {
    const f = restore.files[0];
    if (!f) return;
    const r = await api("/api/restore", { method: "POST", body: f });
    err.textContent = `Restored: ${r.added} rows added.`;
    renderYear(host, year);
  });
  const backup = h("div", { class: "row" },
    h("a", { class: "btn btn-quiet", href: "/api/backup.xlsx", download: "lifedash-backup.xlsx", text: "Backup everything (Excel)" }),
    h("label", { class: "btn btn-quiet", for: "restore-file", text: "Restore from Excel" }), restore);
  host.replaceChildren(
    yearIn,
    h("h3", { class: "sub-title", text: "Spent per month" }),
    barChart(spent.some((p) => p.y) ? spent : [], { label: `Spending per month in ${year}`, fmt: rupee }),
    table(y),
    csv,
    backup,
    err,
    h("p", { class: "muted", text: `Own earnings (side income): ${money(y.total.own_minor)}. Left over = income \u2212 spent \u2212 invested (still in your accounts, not set aside); transfers and investments never count as spend.` }),
    h("p", { class: "big-number", text: y.closing_minor == null ? "n/a" : money(y.closing_minor) }),
    h("p", { class: "muted", text: `All accounts at the end of ${year}. Started the year at ${y.start_minor == null ? "n/a (no account open yet)" : money(y.start_minor)}; the starting point is each account's opening balance (Money \u203a Accounts).` }),
  );
}
