import { test } from "node:test";
import assert from "node:assert/strict";
import { matches, toCsv, balanceVerdict, payeeGuess } from "./money-tools.js";

const food = { date: "2027-01-05", category: "Food", account: "SBI", amount_minor: 19800, credit: false, notes: "swiggy", narration: "", status: "confirmed" };

test("filters by category, account and text", () => {
  assert.equal(matches(food, {}), true);
  assert.equal(matches(food, { category: "Food", account: "SBI", q: "SWIG" }), true);
  assert.equal(matches(food, { category: "Travel" }), false);
  assert.equal(matches(food, { account: "Cash" }), false);
  assert.equal(matches(food, { q: "198" }), true);
  assert.equal(matches({ ...food, category: null }, { category: "Uncategorised" }), true);
});

test("csv: signed rupees, quoting, formula guard", () => {
  const csv = toCsv([food, { ...food, credit: true, category: "Income", amount_minor: 50000, notes: '=HYPERLINK("x"), hi' }]);
  const lines = csv.trimEnd().split("\r\n");
  assert.equal(lines[0], "Date,Category,Account,Amount,Type,Income source,Note,Bank text,Status");
  assert.equal(lines[1], "2027-01-05,Food,SBI,-198.00,out,,swiggy,,confirmed");
  assert.equal(lines[2], `2027-01-05,Income,SBI,500.00,in,,"'=HYPERLINK(""x""), hi",,confirmed`);
});

test("balance verdict", () => {
  const fmt = (p) => String(p / 100);
  assert.equal(balanceVerdict(100, 100, fmt).ok, true);
  assert.match(balanceVerdict(15000, 10000, fmt).text, /50 more/);
  assert.match(balanceVerdict(10000, 15000, fmt).text, /50 less/);
});

test("payeeGuess picks the readable payee out of a bank narration", () => {
  assert.equal(payeeGuess("UPI/DR/634512345678/SWIGGY LTD/YESB/swiggy@ybl"), "SWIGGY");
  assert.equal(payeeGuess("ACH D- Groww Invest Tech-1234567"), "Groww Invest Tech");
  assert.equal(payeeGuess(""), "");
});
