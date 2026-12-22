-- Added by v0.0.9: a linked fund with NAV history, one typed value and one NAV-built value.
INSERT INTO invest_holding (id, name, kind, status, account, amfi_code) VALUES ('h2','Linked Fund','mutual_fund','active','SBI','100001');
INSERT INTO invest_contrib (id, holding_id, date, amount_minor, units_milli) VALUES ('c4','h2','2027-01-05',100000,5000);
INSERT INTO invest_value (id, holding_id, date, value_minor, from_nav) VALUES ('v2','h2','2027-01-06',101000,0),('v3','h2','2027-01-07',102500,1);
INSERT INTO invest_scheme (amfi_code, name, nav_micro, nav_date) VALUES ('100001','Test Scheme',205000000,'2027-01-07');
INSERT INTO invest_nav (amfi_code, date, nav_micro) VALUES ('100001','2027-01-07',205000000);
