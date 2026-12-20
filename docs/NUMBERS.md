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
| Goal "Saved this year" | Income − Spent − Invested for the calendar year, **excluding Transfers** | `goals.rs savings_year` | `savings_year_counts_investment_as_saved` |
| Account balance | Opening balance + credits − debits since the opening date | `ledger.rs accounts_on` | `set_opening_moves_start_and_ignores_older_activity` |

## Open decisions
- "Saved this year" is still income − spent − invested, i.e. left over, not truly set aside. Making it only
  count savings-account transfers is a product decision for the owner.
