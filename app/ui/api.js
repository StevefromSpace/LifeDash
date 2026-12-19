// Shared helpers for every module: fetch wrapper + formatters. Text only via textContent.

export const $ = (id) => document.getElementById(id);

const inr = new Intl.NumberFormat("en-IN", { style: "currency", currency: "INR", maximumFractionDigits: 2 });
/** Paise (integer) to "₹1,23,456.00". */
export const money = (paise) => inr.format(paise / 100);
/** "628.35" -> 62835 with digits=2, parsed as text (no float rounding). NaN if not a plain number. */
export function scaled(text, digits) {
  const m = /^(-?)(\d*)(?:\.(\d*))?$/.exec(String(text).trim());
  if (!m || !(m[2] + (m[3] || "")) || (m[3] || "").length > digits) return NaN;
  const n = Number(m[2] || 0) * 10 ** digits + Number((m[3] || "").padEnd(digits, "0") || 0);
  return m[1] ? -n : n;
}
/** Local-time YYYY-MM-DD. */
export const isoDay = (d) => d.toLocaleDateString("en-CA");

/** JSON in/out. Writes get the x-lifedash header the server requires. Throws Error(message). */
export async function api(path, { method = "GET", json, body, headers: extra = {} } = {}) {
  const headers = method === "GET" ? {} : { "x-lifedash": "1", ...extra };
  if (json !== undefined) {
    headers["content-type"] = "application/json";
    body = JSON.stringify(json);
  }
  const res = await fetch(path, { method, headers, body }).catch(() => {
    throw new Error("Can't reach LifeDash. Is it still running?");
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `request failed (${res.status})`);
  return data;
}
