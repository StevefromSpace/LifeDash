-- Synthetic data only. Valid on schema 12 and later; every table gets at least one row.
-- Schema 13 removes the untouched seeded accounts, so add them back where needed.
INSERT OR IGNORE INTO money_account (name, kind) VALUES ('SBI','bank'),('Cash','cash');
UPDATE money_account SET opening_minor = 1000000, opening_date = '2027-01-01' WHERE name = 'SBI';
-- Any bank, any name: spaces, brackets, quotes, symbols and non-Latin text.
INSERT INTO money_account (name, kind, opening_minor, opening_date) VALUES
 ('HDFC Salary (Joint)','bank',70000,'2027-01-01'), ('Amma''s बैंक 100% & Co-op','bank',0,'2027-01-01');
INSERT INTO money_transfer (id, date, from_account, to_account, amount_minor, note, deleted) VALUES
 ('tr2','2027-01-10','HDFC Salary (Joint)','Amma''s बैंक 100% & Co-op',20000,'own',0);
UPDATE money_account SET opening_minor = 50000, opening_date = '2027-01-01' WHERE name = 'Cash';
INSERT INTO money_account (name, kind, opening_minor, opening_date, is_savings) VALUES ('Test Savings','bank',0,'2027-01-01',1);

INSERT INTO txn (id, account, date, amount_minor, currency, direction, source, status, narration, rrn, category, notes, line_key, updated_hlc, deleted) VALUES
 ('t1','SBI','2027-01-02',5000000,'INR','credit','manual','confirmed','Freelance',NULL,'Income','',NULL,'',0),
 ('t2','SBI','2027-01-03',25050,'INR','debit','statement','confirmed','Swiggy ₹ "lunch"','412345678901','Food','two, plates','l1','',0),
 ('t3','SBI','2027-01-04',5000,'INR','credit','manual','confirmed','Food refund',NULL,'Food',NULL,NULL,'',0),
 ('t4','SBI','2027-01-05',200000,'INR','debit','manual','confirmed','SIP',NULL,'Investment',NULL,NULL,'',0),
 ('t5','SBI','2027-01-06',49900,'INR','debit','sheet','confirmed','Netflix',NULL,'Subscriptions',NULL,NULL,'',0),
 ('t6','Cash','2027-01-07',3000,'INR','debit','sms','provisional','Chips',NULL,'Snacks',NULL,NULL,'',0),
 ('t7','SBI','2027-01-08',999999,'INR','debit','manual','needs_review','deleted row',NULL,'Food',NULL,NULL,'',1);
INSERT INTO money_transfer (id, date, from_account, to_account, amount_minor, note, deleted) VALUES ('tr1','2027-01-09','SBI','Cash',100000,'atm',0);
INSERT INTO money_income_source (txn_id, source) VALUES ('t1','Side income');
INSERT INTO money_budget (category, amount_minor) VALUES ('Food',300000);
INSERT INTO money_year (year, carry_minor) VALUES (2027,123400);
INSERT INTO money_pot_move (id, date, from_pot, to_pot, amount_minor, kind) VALUES (1,'2027-01-01',NULL,'Food',200000,'fill'),(2,'2027-01-10','Food','Buffer',1000,'move');
UPDATE money_plan SET saved_pct = 25 WHERE id = 1;
INSERT INTO money_goal (id, name, target_minor, monthly_minor, start_month, deleted) VALUES ('g1','Laptop',6000000,500000,'2027-01',0);

INSERT INTO bill_item (id, name, amount_minor, category, account, cycle, cycle_n, next_due, anchor_day, end_date, remind_days, active, note, deleted) VALUES
 ('b1','Netflix',49900,'Subscriptions','SBI','monthly',1,'2027-02-06',6,NULL,3,1,NULL,0),
 ('b2','Domain',120000,'Tech','SBI','yearly',1,'2027-06-01',1,'2029-06-01',7,1,'renew',0),
 ('b3','Recharge',48000,'Recharge','SBI','days',30,'2027-01-25',25,NULL,3,1,'',0),
 ('b4','Exam fee',70000,'Other','SBI','once',1,'2027-03-01',1,NULL,3,1,NULL,0);
INSERT INTO iou_person (id, name, deleted) VALUES ('p1','Test Friend',0);
INSERT INTO iou_entry (id, person_id, date, kind, amount_minor, note, deleted) VALUES
 ('e1','p1','2027-01-11','lent',50000,'book',0),
 ('e2','p1','2027-01-12','repaid_in',20000,NULL,0);

INSERT INTO invest_holding (id, name, kind, note, sip_minor, sip_day, status, account, deleted) VALUES ('h1','Index Fund','mutual_fund','',200000,5,'active','SBI',0);
INSERT INTO invest_contrib (id, holding_id, date, amount_minor, units_milli, sip_month, deleted) VALUES
 ('c1','h1','2027-01-05',200000,10000,'2027-01',0),
 ('c2','h1','2027-01-20',100000,NULL,NULL,0),
 ('c3','h1','2027-01-21',777,NULL,NULL,1);
INSERT INTO invest_value (id, holding_id, date, value_minor, deleted) VALUES ('v1','h1','2027-01-10',210000,0);
INSERT INTO invest_plan (id, holding_id, date, note, done, deleted) VALUES ('ip1','h1','2027-04-01','step up SIP',0,0);

INSERT INTO gym_template (id, name) VALUES ('gt1','Legs');
INSERT INTO gym_template_item (template_id, pos, exercise_id, sets, reps) VALUES ('gt1',0,'ex-squat',3,8);
INSERT INTO gym_plan (weekday, template_id) VALUES (0,'gt1'),(6,NULL);
INSERT INTO gym_session (id, date, template_id, note) VALUES ('gs1','2027-01-04','gt1','');
INSERT INTO gym_set (session_id, pos, exercise_id, reps, weight_g, duration_s, distance_m) VALUES ('gs1',0,'ex-squat',8,60000,0,0);
INSERT INTO health_log (date, weight_g, sleep_min, water_ml, steps, mood, note) VALUES ('2027-01-04',65000,420,NULL,8000,4,'ok');
INSERT INTO health_target (key, value) VALUES ('water_ml',2500);
INSERT INTO goal_goal (id, title, area, unit, start_value, target_value, start_date, deadline) VALUES ('gg1','Read','study','books',0,12,'2027-01-01',NULL);
INSERT INTO goal_progress (id, goal_id, date, value) VALUES ('gp1','gg1','2027-01-31',1);
INSERT INTO goal_milestone (id, goal_id, title, done) VALUES ('gm1','gg1','first book',1);
INSERT INTO task_task (id, title, due, priority, done, done_on, recur) VALUES ('tk1','Pay fee','2027-03-01','high',0,NULL,NULL);
INSERT INTO note_note (id, title, body, tags, pinned, updated) VALUES ('n1','Note','line one
line two','a,b',1,'2027-01-01');
INSERT INTO reading_item (id, title, author, status, pages_total, pages_read, rating) VALUES ('r1','Book','A','reading',300,40,NULL);
