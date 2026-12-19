-- Default Save % is now 0: Left this month must not silently deduct a hidden reserve.
UPDATE money_plan SET saved_pct = 0 WHERE id = 1 AND saved_pct = 10;
