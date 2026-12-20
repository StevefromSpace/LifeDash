# What every number means

Rule: every figure the user sees has ONE definition here and at least one test with a worked example.
Changing a definition means changing this file, the test and the UI label in the same PR. A new figure
without a row here is not done.

Amounts are paise (`*_minor`). "Transfer" = money moved between the user's own accounts; it is never income or spend.

| Figure (where shown) | Definition | Code | Worked example / test |
|---|---|---|---|
| Income (Year, Money) | Credits that are not category Transfer | `ledger.rs year_summary` | `budgets_and_year_summary` |
| Spent (Year, Money) | Debits that are not Investment or Transfer | `ledger.rs year_summary` | `budgets_and_year_summary` |
| Invested (Year) | Debits in category Investment | `ledger.rs year_summary` | `budgets_and_year_summary` |
| **Left over** (Year column) | Income − Spent − Invested. Money still in the accounts; **nothing was set aside**. Was wrongly labelled "Saved" until 2026-12-20. | `Totals::left_over_minor` | `number_meaning_income_alone_is_left_over_not_saved`: income 50,000 and nothing spent gives Left over 50,000, Invested 0 |
| Saved (Money hero) | Invested + goal set-asides this month + net transfers INTO savings accounts (never negative) | `app/ui/money.js savedMonth` | `plan.rs` tests |
| Left this month (Plan) | Income − Invested − goals − unpaid bills − Spent − net savings transfers | `plan.rs plan_month` | `plan.rs` tests (savings_net 300,000 gives left 700,000) |
| Goal "Saved this year" | Income − Spent for the calendar year. Investment debits are **not** spent (they count as saved); Transfers are excluded | `goals.rs savings_year` | `savings_year_counts_investment_as_saved`: income 100,000, Food 30,000, untagged debit 5,000, Investment 20,000 gives 65,000 |
| Invested (Invest) | Sum of all live contributions of all holdings | `invest.rs totals_of` | `value_and_gain_use_integers_on_valued_funds_only`: 300,000 + 300,000 + 999,999 gives 1,599,999 |
| Value (Invest) | Sum of the latest value entry (latest date wins) of holdings that have one | `invest.rs totals_of` | same test: A latest value 650,000 (older-dated 1 ignored) gives 650,000 |
| Invest Gain | Value − contributions dated on or before each holding's value date (holdings without a value are left out); % = gain / that baseline, truncated | `invest.rs positions / totals_of` | `value_and_gain_use_integers_on_valued_funds_only`: baseline 600,000, gain 50,000 = 8.33%. `later_sip_does_not_count_against_an_earlier_value`: invested 1,000,000, valued 1,000,000 on Dec 1, SIP 500,000 on Dec 15 gives gain 0 |
| Account balance | Opening balance + credits − debits since the opening date | `ledger.rs accounts_on` | `set_opening_moves_start_and_ignores_older_activity` |

## Open decisions
- "Saved this year" is still income − spent, i.e. it counts everything not spent, not truly set aside. Making it only
  count savings-account transfers is a product decision for the owner.
