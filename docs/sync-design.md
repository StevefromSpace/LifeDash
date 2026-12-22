# LifeDash Sync Design

Status: proposed. **Read `v0.1.0-plan.md` first: it lists where today's schema and code differ from this design.** Scope: 2 devices (laptop, phone), optional home server later. One user.
Goal: any device can be lost without losing data; sync never creates duplicates.

## 0. Decisions at a glance

| Topic | Decision |
|---|---|
| Merge model | Per-row LWW by HLC; per-field-group LWW for user fields (`category`, `notes`) |
| Change tracking | Diff by `updated_hlc` index, **no op-log** |
| Transport | Noise `KK` over plain TCP (crate `snow`), inside Tailscale/LAN |
| Encoding | Length-prefixed JSON frames (`serde_json`, already a dep) |
| Pairing | QR with one-time PSK, Noise `NNpsk0` to swap static keys |
| Duplicates | Deterministic ids + deterministic post-merge reconcile |

**Deliberately NOT doing:** CRDTs or text merging (notes are LWW whole-field), vector clocks,
an op-log/event sourcing, multi-user/ACLs, partial replication, remote wipe, cloud relay,
schema-down migrations, real-time push (sync is periodic + on app foreground).

## 1. Data model

### 1.1 HLC
String format, fixed width, so **byte-lexicographic order = HLC order**:

```
{wall_ms:012x}-{counter:04x}-{device_id}
e.g. 0193b4c5d6e7-0000-3f9a1c2b4d5e6f70
```
- `wall_ms`: Unix ms, 12 lowercase hex digits (good until year 10889).
- `counter`: 16-bit, 4 hex digits. If it would overflow, bump `wall_ms` by 1 and reset to 0.
- `device_id`: 16 lowercase hex chars (64 random bits) — the tie-breaker.
- Local event: `wall = max(now, last.wall)`; `counter = (wall == last.wall) ? last.counter+1 : 0`.
- Receive: `wall = max(now, last.wall, remote.wall)`, counter per standard HLC rules.
- Persist the last HLC in `sync_meta` on every write (same transaction).
- `''` (the migration default) sorts below every real HLC = "never written".

### 1.2 Diff by `updated_hlc`, not an op-log
**Target, not current state (see `v0.1.0-plan.md`; existing primary keys are kept):** every synced table has a stable key, `updated_hlc TEXT`, `deleted INTEGER`, and an index
on `updated_hlc`. "What changed since X" = `WHERE updated_hlc > ?X ORDER BY updated_hlc`.
Justification: with LWW only the latest row state matters; an op-log grows without bound,
needs its own GC and can diverge from the table. The row *is* the op. Cost: intermediate
states are not replicated — acceptable.

**Rule:** a row received via sync keeps its sender's `updated_hlc` (the local HLC is only
advanced). Otherwise a pulled row would be re-sent forever. Hence `> mark` on the receiver
also catches rows it learned from a third device (future server) — transitive sync for free.

### 1.3 User fields (per-field-group LWW)
Add `user_hlc TEXT NOT NULL DEFAULT ''` to `txn`. It stamps the group `{category, notes}`
(and any future user-editable field). `updated_hlc` stamps everything else (machine group).
- User edit: set both `user_hlc` and `updated_hlc` to a fresh HLC.
- Machine update (reconcile, SMS parse): set only `updated_hlc`; never touch user fields.
- Merge of local L and remote R: machine fields from the side with larger `updated_hlc`;
  user fields from the side with larger `user_hlc`; result `updated_hlc = max`, `user_hlc = max`.
This makes "user wins over machine" automatic, regardless of arrival order.

### 1.4 Tables (new migration, additive)
```
sync_meta  (key TEXT PK, value TEXT)          -- device_id, last_hlc, schema_version
sync_peer  (device_id TEXT PK, name TEXT, static_pubkey BLOB, pull_mark TEXT NOT NULL DEFAULT '',
            revoked INTEGER NOT NULL DEFAULT 0, last_seen TEXT)
sync_extra (tbl TEXT, id TEXT, hlc TEXT, row_json TEXT, PRIMARY KEY (tbl, id))
-- plus on every synced table:  extra_json TEXT NOT NULL DEFAULT '{}'
```
- `device_id` is created once at first run; never reused (a restored phone gets a **new** one).
- `pull_mark` = highest `updated_hlc` received from that peer and committed. Only the
  receiver stores it; the sender is stateless.

## 2. Wire protocol

All messages are JSON objects inside Noise transport frames (`u32` big-endian length, max 1 MiB
plaintext, chunked by Noise's 65535-byte message limit). One TCP connection = one session.
The laptop listens on a fixed port bound to the Tailscale / LAN interface; either side may dial.

```
Hello    {proto: 1, schema: 3, device_id, app_version, gc_horizon, tables: ["txn", ...]}
HelloOk  {proto: 1, schema: 4, device_id}        | Error {code, msg}
Pull     {table, since: "<hlc>", limit: 500}
Rows     {table, rows: [ {col: val, ...} ], more: bool, max_hlc}
Push     {table, rows: [...]}                     -> Ack {table, max_hlc}
Bye
```
Session: `Hello` -> for each table both sides `Pull` until `more=false` -> `Bye`. Pull-only is
enough (each side pulls the other); `Push` exists for one-way peers (future server) and uses
the same apply path.

- **Batching:** sender returns rows `updated_hlc > since` ordered by `updated_hlc`, at most
  `limit`. Receiver applies the batch in **one SQLite transaction** and advances `pull_mark`
  to the batch `max_hlc` in that same transaction, then pulls again with `since = max_hlc`.
- **Idempotency:** apply = merge (section 1.3), which is commutative, associative and
  idempotent. Replaying a batch is a no-op. No request ids needed.
- **Version negotiation:** `proto` must match exactly, else `Error{code:"proto"}` and the UI
  says "update the app on <device>". `schema` may differ; both sides proceed.
- **Unknown columns:** rows are sent as full JSON objects. Columns the receiver does not know
  are folded into that row's `extra_json` (merged key-wise, taken from the winning side).
  When sending, `extra_json` is flattened back into the object. After a migration adds the
  column, a one-time step moves the value out of `extra_json` into the real column.
- **Unknown tables:** rows go into `sync_extra(tbl,id,hlc,row_json)` with plain row-level LWW,
  and are served back on `Pull{table}` for that name. When a migration creates the table, it
  drains matching `sync_extra` rows into it.
- **Never drop:** an old device never deletes or nulls a field it does not understand; tests
  assert round-trip `new -> old -> new` is lossless.
- Additive-only migrations mean a newer device always accepts an older device's rows
  (missing columns take their defaults).

## 3. Conflict rules

General: per row, larger `updated_hlc` wins for machine fields; larger `user_hlc` wins for
user fields; `deleted=1` is just a field in the machine group (with one exception below).

### 3.1 Deterministic ids (first line of duplicate defence)
- **[Superseded 2026-12-15, statement import removed]** Statement rows: `id = UUIDv5(LIFEDASH_NS, "stmt|" + account + "|" + line_key)`. Importing the
  same statement on both devices yields the same ids -> plain LWW, no duplicates.
- SMS rows: `id = UUIDv5(LIFEDASH_NS, "sms|" + sender + "|" + sms_timestamp_ms + "|" + body_sha256)`.
  Re-ingesting the same SMS (re-install, re-scan inbox) is idempotent.
- Everything else (user-created rows) keeps UUIDv7.

### 3.2 SMS row vs statement row (out of order / concurrent reconcile)
**[Superseded 2026-12-15: statement import and `reconcile.rs` were removed; do not build this.]**
Cases: phone logs SMS A; laptop imports the statement before A arrives, creating row S for the
same money movement. Or both devices run reconcile concurrently and pick the same row.
Rule: **after every pull session** (and after every local import) run `reconcile_merge`
over open rows touched since the session started:
1. Find pairs (SMS row, statement row) matching by the existing `reconcile.rs` rules
   (RRN first, then amount + date window).
2. Survivor = the **SMS row** (it is what the user saw first and may have categorised);
   if two candidates tie, survivor = smaller `id`. Deterministic, so both devices pick the same.
3. Survivor takes statement fields (status, narration, rrn, line_key) as a machine update.
   User fields: keep the side with larger `user_hlc` (copy that `user_hlc` too).
4. Loser: `deleted=1`, `extra_json.merged_into = survivor.id`, fresh `updated_hlc`.
Because both devices compute the same survivor and the same loser, concurrent runs converge
via LWW; the worst case is the same merge written twice, which is idempotent.
`reconcile_merge` must be a pure function of row contents (no "now", no iteration-order
dependence) — this is the key property the property tests check.

### 3.3 Edits vs deletes
- Delete = tombstone (`deleted=1`, new HLC). Undelete = `deleted=0`, new HLC. Plain LWW.
- Exception: a user edit later than a **machine** delete (merge loser) does not resurrect
  the loser; the merge step moves user fields to the `merged_into` survivor instead.

### 3.4 Tombstone GC
Purge rows with `deleted=1 AND updated_hlc < min(pull_mark of all non-revoked peers)` **and**
older than 90 days. Purging below every peer's mark guarantees every peer already has the
tombstone. A peer offline > 90 days that reappears: if its `pull_mark` on us is below our
GC horizon, it must do a **full resync** (section 5.3 restore path) instead of an incremental one;
`Hello` exchanges `gc_horizon` so this is detected, not guessed.

## 4. Security

- **Transport:** Noise `Noise_KK_25519_ChaChaPoly_BLAKE2s` via crate **`snow`**. Each device
  has a static X25519 keypair generated on first run (stored in the SQLCipher db, `sync_meta`). **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
  KK = both static keys known beforehand = mutual authentication + forward secrecy, no CA,
  no certificates. Tailscale is defence in depth, not the trust root. Chose Noise over TLS
  with pinned certs because `rustls` pinning needs custom verifiers on both sides and cert
  generation (`rcgen`); `snow` is one crate and one handshake pattern.
- **Pairing (QR):** laptop shows QR = `lifedash://pair?h=<host:port>&k=<laptop_pubkey_b64>&p=<psk_b64>&t=<expiry>`
  (32-byte random PSK, valid 5 minutes, single use). Phone dials and runs
  `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s` with that PSK, sends its static pubkey + device_id
  + name; laptop replies with its own and checks it matches `k`. Both insert `sync_peer` rows.
  Laptop shows a 6-digit code derived from the handshake hash for the user to confirm on both
  screens. PSK is wiped after use.
- **Revoking a lost device:** on the remaining device set `sync_peer.revoked=1` -> its KK
  handshakes are refused. Revoked peers are excluded from the GC min. If the lost phone was
  a pairing hub for a server, the server learns revocation via a synced `sync_peer` row.
  Honest limit: data already on the lost phone stays there, protected only by SQLCipher + **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
  Android device lock. No remote wipe.
- **At rest:** each device's db is SQLCipher. Backups via `VACUUM INTO` from a SQLCipher **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
  connection stay encrypted with the same key. The db key is wrapped by the OS keystore
  (Windows DPAPI / Android Keystore); the user also gets a **recovery key** (printed /
  QR, shown once at setup) that can unwrap it, so a backup is usable on new hardware.

## 5. Failure cases and recovery

### 5.1 Clock skew
HLC already tolerates skew for ordering. Guard against a wild clock: on receive, if
`remote.wall > now + 10 min`, reject the session with `Error{code:"clock"}` and show it to the
user (do not poison local `last_hlc`). A device whose clock goes backwards keeps advancing
via `last_hlc`. A skewed device wins LWW ties while skewed; accepted (single user).

### 5.2 Partial sync
Each batch is one transaction that also moves `pull_mark`. A dropped connection loses at most
the in-flight batch, which is re-pulled next time (idempotent). `reconcile_merge` runs after
the session or on next start if a `needs_merge` flag in `sync_meta` is still set.

### 5.3 Restoring a lost phone from the laptop
New install -> new `device_id` and keypair -> QR pairing -> phone pulls with `since=''`
(full copy). Laptop revokes the old phone's `device_id`. Unsynced data on the lost phone is
gone; this is why the phone syncs whenever it sees the laptop (on foreground and every
15 min via WorkManager when on the tailnet). SMS still in the inbox can be re-ingested;
deterministic SMS ids (3.1) make that safe.

### 5.4 Corrupted database
- Nightly (and before every migration) `VACUUM INTO 'backups/lifedash-YYYYMMDD.db'`; keep 7
  daily + 4 weekly. Check each with `PRAGMA integrity_check` after writing.
- On open: `PRAGMA quick_check`; on failure, move the bad file aside, restore the newest
  backup that passes `integrity_check`, set all `pull_mark = ''`, and full-resync from peers.
  Rows newer than the backup come back from the peer; rows only on this device after the
  backup are lost (bounded to < 1 day, and usually already synced).

## 6. Test plan

- **Property tests (`proptest`):** generate random ops (insert, machine update, user edit,
  delete, SMS ingest, statement import) on 2–3 simulated devices, deliver row batches in
  random order, with duplication and drops-then-retry. Assert after full exchange:
  1. all devices' synced tables are byte-identical (convergence);
  2. no two live `txn` rows reconcile-match each other (no duplicates);
  3. the latest user edit to `category`/`notes` survives any machine update;
  4. `merge(a, merge(a, b)) == merge(a, b)` and `merge(a,b) == merge(b,a)`.
- **HLC unit tests:** string order equals tuple order; overflow; backwards clock; skew reject.
- **Schema skew:** device on schema N+1 with extra column + extra table syncs through a
  device on schema N and back; values intact.
- **Two-device simulation:** two in-memory SQLCipher dbs + real `snow` handshake over a **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
  loopback TCP socket: pair, sync, kill the socket mid-batch, resume, revoke, check refusal.
- **Scenario test:** phone ingests SMS (RRN), laptop imports the statement offline, both
  categorise differently at different times, sync -> one row, latest category, status settled.

## 7. Implementation checklist

1. `hlc.rs`: `Hlc` type, `now()`, `recv()`, `Display`/`FromStr`, unit tests.
2. Migration: `user_hlc`, `extra_json`, `updated_hlc` index, `sync_meta`, `sync_peer`, `sync_extra`.
3. Store: every write stamps HLC (user vs machine group); generate `device_id` on first run.
4. Deterministic UUIDv5 ids for SMS rows (later, with SMS logging).
5. `merge_row(local, remote)` pure function + proptest for commutativity/idempotency.
6. `changes_since(table, hlc, limit)` and `apply_batch(table, rows)` (with unknown col/table handling).
7. ~~`reconcile_merge`~~ superseded: statement import was removed.
8. In-process two-db sync loop (no network) + convergence proptest.
9. Noise KK transport with `snow`, framing, `Hello` negotiation, clock guard.
10. QR pairing (`NNpsk0`) + confirmation code; peer table UI; revoke.
11. Scheduling: laptop listener; phone sync on foreground + periodic WorkManager.
12. Backups (`VACUUM INTO` rotation, integrity check, restore path) + recovery key.
13. Tombstone GC with `gc_horizon` in `Hello` and full-resync fallback.
