import { test } from "node:test";
import assert from "node:assert/strict";
import { parseQuick } from "./quick.js";

const T = "2027-01-31";

test("amount first, then category and note", () => {
  assert.deepEqual(parseQuick("198 food swiggy dinner", T), { kind: "money", text: "food(198)", note: "swiggy dinner" });
});

test("category first, commas and decimals", () => {
  assert.deepEqual(parseQuick("Rent 1,200.50", T), { kind: "money", text: "Rent(1200.50)", note: null });
});

test("several parts joined by +", () => {
  assert.deepEqual(parseQuick("198 food + 80 travel bus", T), { kind: "money", text: "food(198) + travel(80)", note: "bus" });
});

test("sheet syntax passes through", () => {
  assert.deepEqual(parseQuick("Food(198) + Travel(80)", T), { kind: "money", text: "Food(198) + Travel(80)", note: null });
});

test("weight in grams without floats", () => {
  assert.deepEqual(parseQuick("70.4kg", T), { kind: "weight", weight_g: 70400 });
  assert.deepEqual(parseQuick("weight 68 kg", T), { kind: "weight", weight_g: 68000 });
  assert.deepEqual(parseQuick("72.35KG", T), { kind: "weight", weight_g: 72350 });
});

test("tasks with optional due day across month end", () => {
  assert.deepEqual(parseQuick("todo call bank", T), { kind: "task", title: "call bank", due: null });
  assert.deepEqual(parseQuick("task pay rent tomorrow", T), { kind: "task", title: "pay rent", due: "2027-02-01" });
});

test("rubbish is an error, not a guess", () => {
  for (const s of ["", "food", "hello there friend", "food swiggy 198", "198"]) {
    assert.equal(parseQuick(s, T).kind, "error", s);
  }
});
