// Money page extras: entry filters, CSV export, balance check. Pure helpers are unit-tested in money-tools.test.mjs.

/** True if entry `t` passes the filters { q, category, account } (empty = any). */
export function matches(t, { q = "", category = "", account = "" }) {
  if (category && (t.category || "Uncategorised") !== category) return false;
  if (account && t.account !== account) return false;
  const needle = q.trim().toLowerCase();
  if (!needle) return true;
  const hay = [t.category, t.account, t.narration, t.notes, t.income_source, String(t.amount_minor / 100)];
  return hay.some((s) => s && String(s).toLowerCase().includes(needle));
}

// Excel runs cells starting with these as formulas; prefix a quote so a note can't become one.
const FORMULA = /^[=+\-@\t\r]/;

function cell(v) {
  let s = v == null ? "" : String(v);
  if (FORMULA.test(s)) s = "'" + s;
  return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

/** CSV text (with header) for entries from GET /api/txns. Amounts in rupees, spend negative. */
export function toCsv(txns) {
  const head = ["Date", "Category", "Account", "Amount", "Type", "Income source", "Note", "Bank text", "Status"];
  const rows = txns.map((t) => [
    t.date, t.category || "", t.account,
    ((t.credit ? 1 : -1) * t.amount_minor / 100).toFixed(2),
    t.credit ? "in" : "out", t.income_source || "", t.notes || "", t.narration || "", t.status,
  ]);
  // Column 3 is a number we built ourselves: keep "-198.00" numeric instead of formula-guarding it.
  return [head, ...rows].map((r) => r.map((v, i) => (i === 3 ? v : cell(v))).join(",")).join("\r\n") + "\r\n";
}

/** Starts a browser download of `text` as `name`. */
export function download(name, text) {
  const url = URL.createObjectURL(new Blob(["﻿" + text], { type: "text/csv;charset=utf-8" })); // BOM: Excel reads ₹/UTF-8
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}

/** Message comparing the app's balance with what the bank shows (both paise). */
export function balanceVerdict(appMinor, bankMinor, fmt) {
  const diff = appMinor - bankMinor;
  if (diff === 0) return { ok: true, text: "Matches the bank." };
  return diff > 0
    ? { ok: false, text: `App shows ${fmt(diff)} more than the bank: a spend is missing here, or an income was added twice.` }
    : { ok: false, text: `App shows ${fmt(-diff)} less than the bank: an income is missing here, or a spend was added twice.` };
}

// Best readable bit of a bank narration, e.g. "UPI/DR/1234/SWIGGY LTD/YESB/..." -> "SWIGGY LTD".
const NOISE = /^(upi|dr|cr|imps|neft|rtgs|ach|nach|to|from|by|transfer|trf|inb|mob|ref|p2a|p2m|payment|pay|paid|via|bank|ltd|yesb|sbin|hdfc|icic|utib|barb|klgb|kkbk|ybl|axl|ibl|okaxis|oksbi|okicici|okhdfcbank|paytm)$/i;
export function payeeGuess(narr = "") {
  for (const part of narr.split(/[\/\-:*@]+/)) {
    const words = part.trim().split(/\s+/).filter((w) => !NOISE.test(w) && !/\d{5}/.test(w));
    const text = words.join(" ");
    if (/[a-z]{3}/i.test(text)) return text.slice(0, 40);
  }
  return "";
}
