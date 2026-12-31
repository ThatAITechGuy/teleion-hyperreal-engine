// teleion-queue-rs: Zero-Dependency Durable WAL Multi-Agent Kanban & 1-Heavy-Renderer Baton Queue
// Features:
//   - Append-only JSONL WAL with FIPS 180-4 SHA-256 hash chain (prev_hash -> record_hash)
//   - Atomic O_EXCL (create_new) lockfile with stale-lock detection & automatic recovery
//   - 6 Kanban columns: backlog, claimed, rendering, qa_gate, shipped, failed
//   - Strict Single Heavy-Renderer Baton (heavy_baton: bool): enforces <=1 active heavy renderer
//     lease across Antigravity, Codex, Claude, and Rust Render Workers with TTL lease expiry.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use teleion_core::json::{parse_json, JsonValue};
use teleion_core::sha256::sha256_hex;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";
const DEFAULT_WAL_PATH: &str = "state/kanban_queue.jsonl";
const DEFAULT_TTL_SECS: u64 = 300;
const STALE_LOCK_SECS: u64 = 30;
const VALID_COLUMNS: [&str; 6] = [
    "backlog",
    "claimed",
    "rendering",
    "qa_gate",
    "shipped",
    "failed",
];

// ---------------------------------------------------------------------------
// Time & Atomic File Helpers
// ---------------------------------------------------------------------------

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn utc_iso8601(secs_u64: u64) -> String {
    let secs = secs_u64 as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00", yr, m, d, hh, mm, ss)
}

fn atomic_write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir: {}", e))?;
        }
    }
    let tmp = PathBuf::from(format!("{}.tmp.{}", path.display(), process::id()));
    {
        let mut f = File::create(&tmp).map_err(|e| format!("Failed creating temp file: {}", e))?;
        f.write_all(content.as_bytes())
            .map_err(|e| format!("Failed writing temp file: {}", e))?;
        f.sync_data()
            .map_err(|e| format!("Failed syncing temp file: {}", e))?;
    }
    fs::rename(&tmp, path).map_err(|e| format!("Failed renaming temp file: {}", e))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Atomic O_EXCL Lockfile with Stale Lock Detection
// ---------------------------------------------------------------------------

struct LockGuard {
    path: PathBuf,
}

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn lock_path_for(wal_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.lock", wal_path.display()))
}

fn parse_lock_ts(contents: &str) -> Option<u64> {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("ts=") {
            if let Ok(v) = rest.trim().parse::<u64>() {
                return Some(v);
            }
        }
    }
    None
}

fn acquire_lock(wal_path: &Path, stale_secs: u64) -> Result<LockGuard, String> {
    if let Some(parent) = wal_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating state dir: {}", e))?;
        }
    }
    let lpath = lock_path_for(wal_path);
    let max_attempts = 40usize;
    for _attempt in 0..max_attempts {
        match OpenOptions::new().write(true).create_new(true).open(&lpath) {
            Ok(mut f) => {
                let ts = now_epoch_secs();
                let body = format!("pid={}\nts={}\n", process::id(), ts);
                let _ = f.write_all(body.as_bytes());
                let _ = f.sync_data();
                return Ok(LockGuard { path: lpath });
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                // Check for stale lock via embedded timestamp or file metadata
                let now = now_epoch_secs();
                let mut is_stale = false;
                if let Ok(txt) = fs::read_to_string(&lpath) {
                    if let Some(lock_ts) = parse_lock_ts(&txt) {
                        if now.saturating_sub(lock_ts) >= stale_secs {
                            is_stale = true;
                        }
                    }
                }
                if !is_stale {
                    if let Ok(meta) = fs::metadata(&lpath) {
                        if let Ok(modified) = meta.modified() {
                            if let Ok(age) = SystemTime::now().duration_since(modified) {
                                if age.as_secs() >= stale_secs {
                                    is_stale = true;
                                }
                            }
                        }
                    }
                }
                if is_stale {
                    let _ = fs::remove_file(&lpath);
                    continue;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                return Err(format!("Failed acquiring atomic lockfile: {}", e));
            }
        }
    }
    Err("Lock contention timeout: another process actively holds WAL lock".into())
}

// ---------------------------------------------------------------------------
// SHA-256 Hash-Chained WAL Records
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct WalRecord {
    seq: u64,
    ts: u64,
    op: String,
    task_id: String,
    actor: String,
    payload: BTreeMap<String, JsonValue>,
    prev_hash: String,
    record_hash: String,
}

impl WalRecord {
    fn canonical_body_map(&self) -> BTreeMap<String, JsonValue> {
        let mut m = BTreeMap::new();
        m.insert("seq".into(), JsonValue::Number(self.seq as f64));
        m.insert("ts".into(), JsonValue::Number(self.ts as f64));
        m.insert("op".into(), JsonValue::Str(self.op.clone()));
        m.insert("task_id".into(), JsonValue::Str(self.task_id.clone()));
        m.insert("actor".into(), JsonValue::Str(self.actor.clone()));
        m.insert("payload".into(), JsonValue::Object(self.payload.clone()));
        m.insert("prev_hash".into(), JsonValue::Str(self.prev_hash.clone()));
        m
    }

    fn compute_hash(&self) -> String {
        let body = JsonValue::Object(self.canonical_body_map()).to_json_string();
        sha256_hex(body.as_bytes())
    }

    fn sealed(
        seq: u64,
        ts: u64,
        op: &str,
        task_id: &str,
        actor: &str,
        payload: BTreeMap<String, JsonValue>,
        prev_hash: &str,
    ) -> Self {
        let mut rec = Self {
            seq,
            ts,
            op: op.to_string(),
            task_id: task_id.to_string(),
            actor: actor.to_string(),
            payload,
            prev_hash: prev_hash.to_string(),
            record_hash: String::new(),
        };
        rec.record_hash = rec.compute_hash();
        rec
    }

    fn to_json_line(&self) -> String {
        let mut m = self.canonical_body_map();
        m.insert("record_hash".into(), JsonValue::Str(self.record_hash.clone()));
        JsonValue::Object(m).to_json_string()
    }

    fn from_json_line(line: &str) -> Result<Self, String> {
        let val = parse_json(line)?;
        let obj = val.as_object().ok_or("WAL line is not a JSON object")?;
        let seq = obj
            .get("seq")
            .and_then(|v| v.as_f64())
            .ok_or("Missing seq")? as u64;
        let ts = obj
            .get("ts")
            .and_then(|v| v.as_f64())
            .ok_or("Missing ts")? as u64;
        let op = obj
            .get("op")
            .and_then(|v| v.as_str())
            .ok_or("Missing op")?
            .to_string();
        let task_id = obj
            .get("task_id")
            .and_then(|v| v.as_str())
            .ok_or("Missing task_id")?
            .to_string();
        let actor = obj
            .get("actor")
            .and_then(|v| v.as_str())
            .ok_or("Missing actor")?
            .to_string();
        let payload = obj
            .get("payload")
            .and_then(|v| v.as_object())
            .ok_or("Missing payload")?
            .clone();
        let prev_hash = obj
            .get("prev_hash")
            .and_then(|v| v.as_str())
            .ok_or("Missing prev_hash")?
            .to_string();
        let record_hash = obj
            .get("record_hash")
            .and_then(|v| v.as_str())
            .ok_or("Missing record_hash")?
            .to_string();
        Ok(Self {
            seq,
            ts,
            op,
            task_id,
            actor,
            payload,
            prev_hash,
            record_hash,
        })
    }
}

fn read_and_verify_wal(wal_path: &Path) -> Result<(Vec<WalRecord>, String), String> {
    if !wal_path.exists() {
        return Ok((Vec::new(), GENESIS_HASH.to_string()));
    }
    let content = fs::read_to_string(wal_path)
        .map_err(|e| format!("Failed reading WAL: {}", e))?;
    let mut records = Vec::new();
    let mut expected_prev = GENESIS_HASH.to_string();
    let mut expected_seq = 1u64;

    for (line_idx, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let rec = WalRecord::from_json_line(line)
            .map_err(|e| format!("WAL parse error at line {}: {}", line_idx + 1, e))?;
        if rec.seq != expected_seq {
            return Err(format!(
                "WAL sequence gap at line {}: expected seq {}, got {}",
                line_idx + 1,
                expected_seq,
                rec.seq
            ));
        }
        if rec.prev_hash != expected_prev {
            return Err(format!(
                "WAL prev_hash mismatch at seq {}: expected {}, got {}",
                rec.seq, expected_prev, rec.prev_hash
            ));
        }
        let recomputed = rec.compute_hash();
        if recomputed != rec.record_hash {
            return Err(format!(
                "WAL SHA-256 tamper detected at seq {}: stored {} != computed {}",
                rec.seq, rec.record_hash, recomputed
            ));
        }
        expected_prev = rec.record_hash.clone();
        expected_seq += 1;
        records.push(rec);
    }

    Ok((records, expected_prev))
}

fn append_wal_record(wal_path: &Path, rec: &WalRecord) -> Result<(), String> {
    if let Some(parent) = wal_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating WAL dir: {}", e))?;
        }
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(wal_path)
        .map_err(|e| format!("Failed opening WAL for append: {}", e))?;
    writeln!(f, "{}", rec.to_json_line())
        .map_err(|e| format!("Failed writing WAL record: {}", e))?;
    f.sync_data()
        .map_err(|e| format!("Failed syncing WAL: {}", e))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Materialized Kanban Board & Single Heavy-Renderer Baton Projection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Task {
    id: String,
    title: String,
    owner: String,
    priority: String,
    column: String,
    heavy: bool,
    claimed_by: Option<String>,
    lease_ttl: u64,
    lease_expires_at: u64,
    created_at: u64,
    updated_at: u64,
    notes: Vec<String>,
}

impl Task {
    fn to_json_value(&self, now: u64) -> JsonValue {
        let mut m = BTreeMap::new();
        m.insert("id".into(), JsonValue::Str(self.id.clone()));
        m.insert("title".into(), JsonValue::Str(self.title.clone()));
        m.insert("owner".into(), JsonValue::Str(self.owner.clone()));
        m.insert("priority".into(), JsonValue::Str(self.priority.clone()));
        m.insert("column".into(), JsonValue::Str(self.column.clone()));
        m.insert("heavy".into(), JsonValue::Bool(self.heavy));
        m.insert(
            "claimed_by".into(),
            match &self.claimed_by {
                Some(a) => JsonValue::Str(a.clone()),
                None => JsonValue::Null,
            },
        );
        m.insert("lease_ttl".into(), JsonValue::Number(self.lease_ttl as f64));
        m.insert(
            "lease_expires_at".into(),
            JsonValue::Number(self.lease_expires_at as f64),
        );
        let active_lease = self.lease_expires_at > now;
        m.insert("lease_active".into(), JsonValue::Bool(active_lease));
        m.insert(
            "lease_remaining_secs".into(),
            JsonValue::Number(self.lease_expires_at.saturating_sub(now) as f64),
        );
        m.insert("created_at".into(), JsonValue::Number(self.created_at as f64));
        m.insert("updated_at".into(), JsonValue::Number(self.updated_at as f64));
        m.insert(
            "notes".into(),
            JsonValue::Array(self.notes.iter().map(|s| JsonValue::Str(s.clone())).collect()),
        );
        JsonValue::Object(m)
    }
}

#[derive(Debug, Clone)]
struct BoardState {
    tasks: BTreeMap<String, Task>,
    wal_records: usize,
    wal_head_hash: String,
}

impl BoardState {
    fn replay(records: &[WalRecord], head_hash: String) -> Self {
        let mut tasks: BTreeMap<String, Task> = BTreeMap::new();
        for rec in records {
            match rec.op.as_str() {
                "init" => {}
                "add" => {
                    let title = rec
                        .payload
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let owner = rec
                        .payload
                        .get("owner")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unassigned")
                        .to_string();
                    let priority = rec
                        .payload
                        .get("priority")
                        .and_then(|v| v.as_str())
                        .unwrap_or("P1")
                        .to_string();
                    let heavy = rec
                        .payload
                        .get("heavy")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    tasks.insert(
                        rec.task_id.clone(),
                        Task {
                            id: rec.task_id.clone(),
                            title,
                            owner,
                            priority,
                            column: "backlog".to_string(),
                            heavy,
                            claimed_by: None,
                            lease_ttl: 0,
                            lease_expires_at: 0,
                            created_at: rec.ts,
                            updated_at: rec.ts,
                            notes: Vec::new(),
                        },
                    );
                }
                "claim" => {
                    if let Some(t) = tasks.get_mut(&rec.task_id) {
                        let ttl = rec
                            .payload
                            .get("ttl")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(DEFAULT_TTL_SECS as f64) as u64;
                        let exp = rec
                            .payload
                            .get("lease_expires_at")
                            .and_then(|v| v.as_f64())
                            .unwrap_or((rec.ts + ttl) as f64) as u64;
                        t.claimed_by = Some(rec.actor.clone());
                        t.lease_ttl = ttl;
                        t.lease_expires_at = exp;
                        t.column = "claimed".to_string();
                        t.updated_at = rec.ts;
                    }
                }
                "heartbeat" => {
                    if let Some(t) = tasks.get_mut(&rec.task_id) {
                        let ttl = rec
                            .payload
                            .get("ttl")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(DEFAULT_TTL_SECS as f64) as u64;
                        let exp = rec
                            .payload
                            .get("lease_expires_at")
                            .and_then(|v| v.as_f64())
                            .unwrap_or((rec.ts + ttl) as f64) as u64;
                        t.lease_ttl = ttl;
                        t.lease_expires_at = exp;
                        t.updated_at = rec.ts;
                    }
                }
                "move" => {
                    if let Some(t) = tasks.get_mut(&rec.task_id) {
                        if let Some(col) = rec.payload.get("col").and_then(|v| v.as_str()) {
                            t.column = col.to_string();
                        }
                        if let Some(exp) = rec.payload.get("lease_expires_at").and_then(|v| v.as_f64()) {
                            t.lease_expires_at = exp as u64;
                        }
                        if let Some(ttl) = rec.payload.get("ttl").and_then(|v| v.as_f64()) {
                            t.lease_ttl = ttl as u64;
                        }
                        if t.column == "backlog" {
                            t.claimed_by = None;
                            t.lease_expires_at = 0;
                        } else if t.column == "shipped" || t.column == "failed" {
                            t.lease_expires_at = 0;
                        } else if t.claimed_by.is_none() && !rec.actor.is_empty() && rec.actor != "system" {
                            t.claimed_by = Some(rec.actor.clone());
                        }
                        t.updated_at = rec.ts;
                    }
                }
                "expire_lease" => {
                    if let Some(t) = tasks.get_mut(&rec.task_id) {
                        let reason = rec
                            .payload
                            .get("reason")
                            .and_then(|v| v.as_str())
                            .unwrap_or("lease expired");
                        t.column = "backlog".to_string();
                        t.claimed_by = None;
                        t.lease_expires_at = 0;
                        t.updated_at = rec.ts;
                        t.notes.push(format!("recovered: {}", reason));
                    }
                }
                "complete" => {
                    if let Some(t) = tasks.get_mut(&rec.task_id) {
                        t.column = "shipped".to_string();
                        t.lease_expires_at = 0;
                        t.updated_at = rec.ts;
                        if let Some(note) = rec.payload.get("note").and_then(|v| v.as_str()) {
                            if !note.is_empty() {
                                t.notes.push(note.to_string());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Self {
            tasks,
            wal_records: records.len(),
            wal_head_hash: head_hash,
        }
    }

    /// Returns currently active heavy-renderer baton holder (if non-expired lease in `rendering`).
    fn active_heavy_baton_holder(&self, now: u64) -> Option<&Task> {
        self.tasks.values().find(|t| {
            t.heavy
                && t.column == "rendering"
                && (t.lease_expires_at == 0 || t.lease_expires_at > now)
        })
    }

    /// Returns any expired heavy-renderer task still sitting in `rendering`.
    fn expired_heavy_rendering_ids(&self, now: u64) -> Vec<String> {
        self.tasks
            .values()
            .filter(|t| {
                t.heavy
                    && t.column == "rendering"
                    && t.lease_expires_at > 0
                    && t.lease_expires_at <= now
            })
            .map(|t| t.id.clone())
            .collect()
    }

    fn next_task_id(&self) -> String {
        let mut max_num = 0u64;
        for id in self.tasks.keys() {
            if let Some(rest) = id.strip_prefix("W24-") {
                if let Ok(n) = rest.parse::<u64>() {
                    if n > max_num {
                        max_num = n;
                    }
                }
            }
        }
        format!("W24-{:03}", max_num + 1)
    }

    fn to_json_value(&self, now: u64) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("schema_version".into(), JsonValue::Str("teleion-queue-v1".into()));
        root.insert("generated_utc".into(), JsonValue::Str(utc_iso8601(now)));
        root.insert("wal_records".into(), JsonValue::Number(self.wal_records as f64));
        root.insert("wal_head_hash".into(), JsonValue::Str(self.wal_head_hash.clone()));
        root.insert("total_tasks".into(), JsonValue::Number(self.tasks.len() as f64));
        root.insert("heavy_baton_max_concurrent".into(), JsonValue::Number(1.0));

        let holder_val = match self.active_heavy_baton_holder(now) {
            Some(t) => {
                let mut h = BTreeMap::new();
                h.insert("held".into(), JsonValue::Bool(true));
                h.insert("task_id".into(), JsonValue::Str(t.id.clone()));
                h.insert(
                    "agent".into(),
                    JsonValue::Str(t.claimed_by.clone().unwrap_or_else(|| t.owner.clone())),
                );
                h.insert(
                    "lease_expires_at".into(),
                    JsonValue::Number(t.lease_expires_at as f64),
                );
                h.insert(
                    "seconds_remaining".into(),
                    JsonValue::Number(t.lease_expires_at.saturating_sub(now) as f64),
                );
                JsonValue::Object(h)
            }
            None => {
                let mut h = BTreeMap::new();
                h.insert("held".into(), JsonValue::Bool(false));
                h.insert("task_id".into(), JsonValue::Null);
                h.insert("agent".into(), JsonValue::Null);
                h.insert("lease_expires_at".into(), JsonValue::Number(0.0));
                h.insert("seconds_remaining".into(), JsonValue::Number(0.0));
                JsonValue::Object(h)
            }
        };
        root.insert("heavy_baton".into(), holder_val);

        let mut col_counts = BTreeMap::new();
        let mut columns = BTreeMap::new();
        for &col in &VALID_COLUMNS {
            let mut items = Vec::new();
            for t in self.tasks.values() {
                if t.column == col {
                    items.push(t.to_json_value(now));
                }
            }
            col_counts.insert(col.to_string(), JsonValue::Number(items.len() as f64));
            columns.insert(col.to_string(), JsonValue::Array(items));
        }
        root.insert("column_counts".into(), JsonValue::Object(col_counts));
        root.insert("columns".into(), JsonValue::Object(columns));
        root.insert(
            "tasks".into(),
            JsonValue::Array(self.tasks.values().map(|t| t.to_json_value(now)).collect()),
        );
        JsonValue::Object(root)
    }
}

// ---------------------------------------------------------------------------
// Queue Operations (All Locked & WAL-Chained)
// ---------------------------------------------------------------------------

fn op_init(wal_path: &Path, now: u64) -> Result<BoardState, String> {
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    if records.is_empty() {
        let mut payload = BTreeMap::new();
        payload.insert("heavy_baton_limit".into(), JsonValue::Number(1.0));
        payload.insert("version".into(), JsonValue::Str("0.24.0".into()));
        let rec = WalRecord::sealed(1, now, "init", "", "system", payload, &head);
        append_wal_record(wal_path, &rec)?;
        head = rec.record_hash.clone();
        records.push(rec);
    }
    Ok(BoardState::replay(&records, head))
}

fn op_add(
    wal_path: &Path,
    explicit_id: Option<&str>,
    title: &str,
    owner: &str,
    priority: &str,
    heavy: bool,
    now: u64,
) -> Result<(String, BoardState), String> {
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    let board = BoardState::replay(&records, head.clone());
    let id = match explicit_id {
        Some(eid) => {
            if board.tasks.contains_key(eid) {
                return Err(format!("Task id '{}' already exists", eid));
            }
            eid.to_string()
        }
        None => board.next_task_id(),
    };
    let mut payload = BTreeMap::new();
    payload.insert("title".into(), JsonValue::Str(title.to_string()));
    payload.insert("owner".into(), JsonValue::Str(owner.to_string()));
    payload.insert("priority".into(), JsonValue::Str(priority.to_string()));
    payload.insert("heavy".into(), JsonValue::Bool(heavy));

    let next_seq = (records.len() as u64) + 1;
    let rec = WalRecord::sealed(next_seq, now, "add", &id, owner, payload, &head);
    append_wal_record(wal_path, &rec)?;
    head = rec.record_hash.clone();
    records.push(rec);
    Ok((id, BoardState::replay(&records, head)))
}

fn op_claim(
    wal_path: &Path,
    id: &str,
    agent: &str,
    ttl: u64,
    now: u64,
) -> Result<BoardState, String> {
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    let mut board = BoardState::replay(&records, head.clone());
    let task = board
        .tasks
        .get(id)
        .ok_or_else(|| format!("Task '{}' not found", id))?
        .clone();

    if task.column == "shipped" {
        return Err(format!("Task '{}' is already shipped", id));
    }

    // Check active lease ownership vs expired lease recovery
    if let Some(holder) = &task.claimed_by {
        let expired = task.lease_expires_at > 0 && now >= task.lease_expires_at;
        if holder != agent && !expired && (task.column == "claimed" || task.column == "rendering") {
            return Err(format!(
                "Task '{}' is actively claimed by '{}' ({}s remaining)",
                id,
                holder,
                task.lease_expires_at.saturating_sub(now)
            ));
        }
        if expired {
            let mut ep = BTreeMap::new();
            ep.insert(
                "reason".into(),
                JsonValue::Str(format!("expired lease from {} recovered by {}", holder, agent)),
            );
            let exp_rec = WalRecord::sealed(
                (records.len() as u64) + 1,
                now,
                "expire_lease",
                id,
                "system",
                ep,
                &head,
            );
            append_wal_record(wal_path, &exp_rec)?;
            head = exp_rec.record_hash.clone();
            records.push(exp_rec);
            board = BoardState::replay(&records, head.clone());
        }
    }

    let _ = board;
    let mut payload = BTreeMap::new();
    payload.insert("ttl".into(), JsonValue::Number(ttl as f64));
    payload.insert("lease_expires_at".into(), JsonValue::Number((now + ttl) as f64));
    let rec = WalRecord::sealed(
        (records.len() as u64) + 1,
        now,
        "claim",
        id,
        agent,
        payload,
        &head,
    );
    append_wal_record(wal_path, &rec)?;
    head = rec.record_hash.clone();
    records.push(rec);
    Ok(BoardState::replay(&records, head))
}

fn op_heartbeat(
    wal_path: &Path,
    id: &str,
    agent: &str,
    ttl: u64,
    now: u64,
) -> Result<BoardState, String> {
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    let board = BoardState::replay(&records, head.clone());
    let task = board
        .tasks
        .get(id)
        .ok_or_else(|| format!("Task '{}' not found", id))?;

    match &task.claimed_by {
        Some(holder) if holder == agent => {}
        Some(holder) => {
            return Err(format!(
                "Heartbeat rejected: task '{}' is held by '{}', not '{}'",
                id, holder, agent
            ));
        }
        None => {
            return Err(format!(
                "Heartbeat rejected: task '{}' is not currently claimed",
                id
            ));
        }
    }

    let mut payload = BTreeMap::new();
    payload.insert("ttl".into(), JsonValue::Number(ttl as f64));
    payload.insert("lease_expires_at".into(), JsonValue::Number((now + ttl) as f64));
    let rec = WalRecord::sealed(
        (records.len() as u64) + 1,
        now,
        "heartbeat",
        id,
        agent,
        payload,
        &head,
    );
    append_wal_record(wal_path, &rec)?;
    head = rec.record_hash.clone();
    records.push(rec);
    Ok(BoardState::replay(&records, head))
}

fn op_move(
    wal_path: &Path,
    id: &str,
    col: &str,
    agent: Option<&str>,
    ttl: u64,
    now: u64,
) -> Result<BoardState, String> {
    if !VALID_COLUMNS.contains(&col) {
        return Err(format!(
            "Invalid column '{}'; must be one of {:?}",
            col, VALID_COLUMNS
        ));
    }
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    let mut board = BoardState::replay(&records, head.clone());

    let task = board
        .tasks
        .get(id)
        .ok_or_else(|| format!("Task '{}' not found", id))?
        .clone();

    if col == "rendering" && task.heavy {
        // First auto-recover any expired heavy leases sitting in rendering
        let expired_ids = board.expired_heavy_rendering_ids(now);
        for eid in expired_ids {
            if eid != id {
                let mut ep = BTreeMap::new();
                ep.insert(
                    "reason".into(),
                    JsonValue::Str(format!(
                        "heavy_baton lease expired; released for task {}",
                        id
                    )),
                );
                let exp_rec = WalRecord::sealed(
                    (records.len() as u64) + 1,
                    now,
                    "expire_lease",
                    &eid,
                    "system",
                    ep,
                    &head,
                );
                append_wal_record(wal_path, &exp_rec)?;
                head = exp_rec.record_hash.clone();
                records.push(exp_rec);
            }
        }
        board = BoardState::replay(&records, head.clone());

        // Enforce strict 1-Heavy-Renderer Baton exclusivity
        if let Some(holder) = board.active_heavy_baton_holder(now) {
            if holder.id != id {
                let holder_agent = holder
                    .claimed_by
                    .as_deref()
                    .unwrap_or(holder.owner.as_str());
                return Err(format!(
                    "HEAVY_BATON_DENIED: task '{}' held by '{}' owns the single heavy-renderer baton ({}s remaining)",
                    holder.id,
                    holder_agent,
                    holder.lease_expires_at.saturating_sub(now)
                ));
            }
        }
    }

    let actor = agent
        .map(|s| s.to_string())
        .or_else(|| task.claimed_by.clone())
        .unwrap_or_else(|| task.owner.clone());

    let mut payload = BTreeMap::new();
    payload.insert("col".into(), JsonValue::Str(col.to_string()));
    if col == "rendering" {
        let eff_ttl = if task.lease_ttl > 0 { task.lease_ttl } else { ttl };
        let eff_exp = if task.lease_expires_at > now {
            task.lease_expires_at
        } else {
            now + eff_ttl
        };
        payload.insert("ttl".into(), JsonValue::Number(eff_ttl as f64));
        payload.insert("lease_expires_at".into(), JsonValue::Number(eff_exp as f64));
    }

    let rec = WalRecord::sealed(
        (records.len() as u64) + 1,
        now,
        "move",
        id,
        &actor,
        payload,
        &head,
    );
    append_wal_record(wal_path, &rec)?;
    head = rec.record_hash.clone();
    records.push(rec);
    Ok(BoardState::replay(&records, head))
}

fn op_complete(
    wal_path: &Path,
    id: &str,
    note: Option<&str>,
    now: u64,
) -> Result<BoardState, String> {
    let _lock = acquire_lock(wal_path, STALE_LOCK_SECS)?;
    let (mut records, mut head) = read_and_verify_wal(wal_path)?;
    let board = BoardState::replay(&records, head.clone());
    let task = board
        .tasks
        .get(id)
        .ok_or_else(|| format!("Task '{}' not found", id))?;
    let actor = task
        .claimed_by
        .clone()
        .unwrap_or_else(|| task.owner.clone());

    let mut payload = BTreeMap::new();
    if let Some(n) = note {
        payload.insert("note".into(), JsonValue::Str(n.to_string()));
    }
    let rec = WalRecord::sealed(
        (records.len() as u64) + 1,
        now,
        "complete",
        id,
        &actor,
        payload,
        &head,
    );
    append_wal_record(wal_path, &rec)?;
    head = rec.record_hash.clone();
    records.push(rec);
    Ok(BoardState::replay(&records, head))
}

// ---------------------------------------------------------------------------
// Self-Test Suite (--self-test)
// ---------------------------------------------------------------------------

fn run_self_test() -> Result<(), String> {
    println!("[self-test] Running teleion-queue-rs WAL + Heavy-Baton + Recovery verification...");
    let tmp_dir = env::temp_dir().join(format!("teleion_queue_selftest_{}", process::id()));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed creating temp dir: {}", e))?;

    let res = (|| -> Result<(), String> {
        let wal = tmp_dir.join("test_kanban.jsonl");
        let t0 = 1_798_700_000u64;

        // 1. Init + Add tasks (2 heavy, 1 light)
        let b0 = op_init(&wal, t0)?;
        if b0.wal_records != 1 {
            return Err("Expected 1 WAL record after init".into());
        }
        let (id1, _) = op_add(&wal, None, "Blender Cycles Brutalist Pass", "Antigravity", "P0", true, t0 + 1)?;
        let (id2, _) = op_add(&wal, None, "Chrome WebGL2 Glass Caustic Render", "Codex", "P0", true, t0 + 2)?;
        let (id3, _) = op_add(&wal, None, "Sanitizer & Guard Parity Audit", "Claude", "P1", false, t0 + 3)?;
        assert_eq!(id1, "W24-001");
        assert_eq!(id2, "W24-002");
        assert_eq!(id3, "W24-003");

        // 2. Claim & enter rendering with Task 1 (acquires heavy baton)
        op_claim(&wal, &id1, "Antigravity", 120, t0 + 10)?;
        let b_r1 = op_move(&wal, &id1, "rendering", Some("Antigravity"), 120, t0 + 12)?;
        let holder = b_r1
            .active_heavy_baton_holder(t0 + 12)
            .ok_or("Expected Task 1 to hold heavy baton")?;
        if holder.id != id1 {
            return Err("Wrong heavy baton holder".into());
        }
        println!("  [Baton Acquire] {} holds heavy baton cleanly", holder.id);

        // 3. Second heavy task MUST be refused while Task 1 lease is active
        op_claim(&wal, &id2, "Codex", 120, t0 + 15)?;
        let denied = op_move(&wal, &id2, "rendering", Some("Codex"), 120, t0 + 20);
        match denied {
            Err(msg) if msg.contains("HEAVY_BATON_DENIED") => {
                println!("  [Baton Guard]   2nd heavy task cleanly refused: {}", msg);
            }
            other => {
                return Err(format!("Expected HEAVY_BATON_DENIED, got {:?}", other));
            }
        }

        // 4. Non-heavy task CAN claim and move through rendering/qa_gate without blocking
        op_claim(&wal, &id3, "Claude", 120, t0 + 22)?;
        op_move(&wal, &id3, "rendering", Some("Claude"), 120, t0 + 23)?;
        op_move(&wal, &id3, "qa_gate", Some("Claude"), 120, t0 + 24)?;
        op_complete(&wal, &id3, Some("0 blocks / 0 warns"), t0 + 25)?;

        // 5. Heartbeat extends Task 1 lease cleanly; wrong agent rejected
        if op_heartbeat(&wal, &id1, "Codex", 120, t0 + 30).is_ok() {
            return Err("Heartbeat from wrong agent should fail".into());
        }
        let b_hb = op_heartbeat(&wal, &id1, "Antigravity", 100, t0 + 40)?;
        if b_hb.tasks[&id1].lease_expires_at != t0 + 140 {
            return Err("Heartbeat did not extend lease_expires_at properly".into());
        }
        println!("  [Heartbeat]     Extended {} lease to +140s", id1);

        // 6. Stale lockfile auto-recovery test
        let lpath = lock_path_for(&wal);
        fs::write(&lpath, "pid=999999\nts=100\n").map_err(|e| format!("write stale lock: {}", e))?;
        {
            let _lg = acquire_lock(&wal, 5)?;
            println!("  [Atomic Lock]   Stale lockfile detected and reclaimed atomically");
        }

        // 7. Lease Expiry & Automatic Heavy Baton Recovery (advance time past t0 + 140)
        let b_rec = op_move(&wal, &id2, "rendering", Some("Codex"), 180, t0 + 200)?;
        if b_rec.tasks[&id1].column != "backlog" {
            return Err(format!(
                "Expected expired {} moved to backlog, got {}",
                id1, b_rec.tasks[&id1].column
            ));
        }
        let new_holder = b_rec
            .active_heavy_baton_holder(t0 + 200)
            .ok_or("Expected Task 2 to acquire recovered baton")?;
        if new_holder.id != id2 {
            return Err("Task 2 did not receive recovered heavy baton".into());
        }
        println!(
            "  [Lease Recovery] Expired {} -> backlog; {} acquired heavy baton",
            id1, id2
        );

        // 8. Complete Task 2 -> baton released
        let b_done = op_complete(&wal, &id2, Some("Rendered & verified"), t0 + 250)?;
        if b_done.active_heavy_baton_holder(t0 + 250).is_some() {
            return Err("Heavy baton should be released after completion".into());
        }
        if b_done.tasks[&id2].column != "shipped" {
            return Err("Task 2 should be shipped".into());
        }

        // 9. Verify clean WAL SHA-256 chain
        let (recs, head) = read_and_verify_wal(&wal)?;
        println!(
            "  [WAL Verify]    {} chained records valid, head={}...",
            recs.len(),
            &head[..16]
        );

        // 10. Tamper detection: corrupt 1 character in WAL -> MUST fail verify!
        let tampered_wal = tmp_dir.join("tampered.jsonl");
        let raw = fs::read_to_string(&wal).map_err(|e| e.to_string())?;
        let corrupted = raw.replacen("Brutalist", "BrutalisX", 1);
        fs::write(&tampered_wal, corrupted).map_err(|e| e.to_string())?;
        match read_and_verify_wal(&tampered_wal) {
            Err(msg) if msg.contains("tamper") => {
                println!("  [Tamper Guard]  Corrupted WAL rejected: {}", msg);
            }
            other => {
                return Err(format!("Tamper detection failed: {:?}", other));
            }
        }

        Ok(())
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    res?;
    println!("[self-test] ALL teleion-queue-rs CHECKS PASSED (WAL SHA-256, Atomic Lock, Heavy Baton, Lease Recovery, Tamper Detection).");
    Ok(())
}

// ---------------------------------------------------------------------------
// CLI Entrypoint
// ---------------------------------------------------------------------------

fn print_usage() {
    eprintln!(
        "teleion-queue-rs: Durable SHA-256 WAL Multi-Agent Kanban & Single Heavy-Renderer Baton Queue\n\
         Usage:\n\
           teleion-queue-rs [--wal <file.jsonl>] [--board <file.json>] [--now <epoch>] <subcommand> [args]\n\
         Subcommands:\n\
           init\n\
           add --title <title> --owner <owner> [--priority P1] [--id W24-001] [--heavy]\n\
           claim --id <id> --agent <agent> [--ttl 300]\n\
           heartbeat --id <id> --agent <agent> [--ttl 300]\n\
           move --id <id> --col <backlog|claimed|rendering|qa_gate|shipped|failed> [--agent <agent>] [--ttl 300]\n\
           complete --id <id> [--note <text>]\n\
           verify-wal\n\
           board [--json] [--out <file.json>]\n\
           --self-test"
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        process::exit(1);
    }

    let mut wal_path = PathBuf::from(DEFAULT_WAL_PATH);
    let mut board_sync_path: Option<PathBuf> = None;
    let mut now_override: Option<u64> = None;
    let mut subcmd: Option<String> = None;
    let mut id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut owner: Option<String> = None;
    let mut priority = String::from("P1");
    let mut heavy = false;
    let mut agent: Option<String> = None;
    let mut ttl = DEFAULT_TTL_SECS;
    let mut col: Option<String> = None;
    let mut note: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut json_flag = false;
    let mut self_test = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => {
                self_test = true;
                i += 1;
            }
            "--wal" if i + 1 < args.len() => {
                wal_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--board" if i + 1 < args.len() => {
                board_sync_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--now" if i + 1 < args.len() => {
                now_override = args[i + 1].parse::<u64>().ok();
                i += 2;
            }
            "--id" if i + 1 < args.len() => {
                id = Some(args[i + 1].clone());
                i += 2;
            }
            "--title" if i + 1 < args.len() => {
                title = Some(args[i + 1].clone());
                i += 2;
            }
            "--owner" if i + 1 < args.len() => {
                owner = Some(args[i + 1].clone());
                i += 2;
            }
            "--priority" if i + 1 < args.len() => {
                priority = args[i + 1].clone();
                i += 2;
            }
            "--heavy" => {
                heavy = true;
                i += 1;
            }
            "--agent" if i + 1 < args.len() => {
                agent = Some(args[i + 1].clone());
                i += 2;
            }
            "--ttl" if i + 1 < args.len() => {
                ttl = args[i + 1].parse::<u64>().unwrap_or(DEFAULT_TTL_SECS);
                i += 2;
            }
            "--col" if i + 1 < args.len() => {
                col = Some(args[i + 1].clone());
                i += 2;
            }
            "--note" if i + 1 < args.len() => {
                note = Some(args[i + 1].clone());
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--json" => {
                json_flag = true;
                i += 1;
            }
            "--help" | "-h" => {
                print_usage();
                return;
            }
            tok if !tok.starts_with("--") && subcmd.is_none() => {
                subcmd = Some(tok.to_string());
                i += 1;
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_usage();
                process::exit(1);
            }
        }
    }

    if self_test {
        if let Err(e) = run_self_test() {
            eprintln!("[self-test] FAILED: {}", e);
            process::exit(2);
        }
        return;
    }

    let now = now_override.unwrap_or_else(now_epoch_secs);
    let cmd = match subcmd.as_deref() {
        Some(c) => c,
        None => {
            print_usage();
            process::exit(1);
        }
    };

    let sync_board = |board: &BoardState| {
        if let Some(bp) = &board_sync_path {
            let pretty = board.to_json_value(now).to_json_pretty();
            if let Err(e) = atomic_write_file(bp, &pretty) {
                eprintln!("Failed syncing board JSON: {}", e);
                process::exit(1);
            }
        }
    };

    match cmd {
        "init" => match op_init(&wal_path, now) {
            Ok(board) => {
                sync_board(&board);
                println!(
                    "{{\"ok\":true,\"op\":\"init\",\"wal_records\":{},\"wal_head_hash\":\"{}\"}}",
                    board.wal_records, board.wal_head_hash
                );
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                process::exit(1);
            }
        },
        "add" => {
            let t = title.unwrap_or_else(|| {
                eprintln!("Missing --title");
                process::exit(1);
            });
            let o = owner.unwrap_or_else(|| {
                eprintln!("Missing --owner");
                process::exit(1);
            });
            match op_add(&wal_path, id.as_deref(), &t, &o, &priority, heavy, now) {
                Ok((new_id, board)) => {
                    sync_board(&board);
                    println!(
                        "{{\"ok\":true,\"op\":\"add\",\"id\":\"{}\",\"heavy\":{},\"wal_records\":{},\"wal_head_hash\":\"{}\"}}",
                        new_id, heavy, board.wal_records, board.wal_head_hash
                    );
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(1);
                }
            }
        }
        "claim" => {
            let tid = id.unwrap_or_else(|| {
                eprintln!("Missing --id");
                process::exit(1);
            });
            let ag = agent.unwrap_or_else(|| {
                eprintln!("Missing --agent");
                process::exit(1);
            });
            match op_claim(&wal_path, &tid, &ag, ttl, now) {
                Ok(board) => {
                    sync_board(&board);
                    println!(
                        "{{\"ok\":true,\"op\":\"claim\",\"id\":\"{}\",\"agent\":\"{}\",\"lease_expires_at\":{}}}",
                        tid,
                        ag,
                        now + ttl
                    );
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(2);
                }
            }
        }
        "heartbeat" => {
            let tid = id.unwrap_or_else(|| {
                eprintln!("Missing --id");
                process::exit(1);
            });
            let ag = agent.unwrap_or_else(|| {
                eprintln!("Missing --agent");
                process::exit(1);
            });
            match op_heartbeat(&wal_path, &tid, &ag, ttl, now) {
                Ok(board) => {
                    sync_board(&board);
                    println!(
                        "{{\"ok\":true,\"op\":\"heartbeat\",\"id\":\"{}\",\"agent\":\"{}\",\"lease_expires_at\":{}}}",
                        tid,
                        ag,
                        now + ttl
                    );
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(2);
                }
            }
        }
        "move" => {
            let tid = id.unwrap_or_else(|| {
                eprintln!("Missing --id");
                process::exit(1);
            });
            let c = col.unwrap_or_else(|| {
                eprintln!("Missing --col");
                process::exit(1);
            });
            match op_move(&wal_path, &tid, &c, agent.as_deref(), ttl, now) {
                Ok(board) => {
                    sync_board(&board);
                    println!(
                        "{{\"ok\":true,\"op\":\"move\",\"id\":\"{}\",\"col\":\"{}\",\"wal_records\":{}}}",
                        tid, c, board.wal_records
                    );
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(2);
                }
            }
        }
        "complete" => {
            let tid = id.unwrap_or_else(|| {
                eprintln!("Missing --id");
                process::exit(1);
            });
            match op_complete(&wal_path, &tid, note.as_deref(), now) {
                Ok(board) => {
                    sync_board(&board);
                    println!(
                        "{{\"ok\":true,\"op\":\"complete\",\"id\":\"{}\",\"col\":\"shipped\",\"wal_records\":{}}}",
                        tid, board.wal_records
                    );
                }
                Err(e) => {
                    eprintln!("Error: {}", e);
                    process::exit(2);
                }
            }
        }
        "verify-wal" => match read_and_verify_wal(&wal_path) {
            Ok((recs, head)) => {
                let mut m = BTreeMap::new();
                m.insert("valid".into(), JsonValue::Bool(true));
                m.insert("records".into(), JsonValue::Number(recs.len() as f64));
                m.insert("head_hash".into(), JsonValue::Str(head));
                println!("{}", JsonValue::Object(m).to_json_pretty());
            }
            Err(e) => {
                let mut m = BTreeMap::new();
                m.insert("valid".into(), JsonValue::Bool(false));
                m.insert("error".into(), JsonValue::Str(e));
                println!("{}", JsonValue::Object(m).to_json_pretty());
                process::exit(2);
            }
        },
        "board" => match read_and_verify_wal(&wal_path) {
            Ok((recs, head)) => {
                let board = BoardState::replay(&recs, head);
                let target_out = out_path.or(board_sync_path);
                let pretty = board.to_json_value(now).to_json_pretty();
                if let Some(op) = target_out {
                    if let Err(e) = atomic_write_file(&op, &pretty) {
                        eprintln!("Failed writing board JSON: {}", e);
                        process::exit(1);
                    }
                }
                if json_flag {
                    println!("{}", pretty);
                } else {
                    println!(
                        "=== TELEION KANBAN BOARD ({} tasks, {} WAL records) ===",
                        board.tasks.len(),
                        board.wal_records
                    );
                    if let Some(h) = board.active_heavy_baton_holder(now) {
                        println!(
                            "Heavy Baton: HELD by {} ({}) - {}s remaining",
                            h.id,
                            h.claimed_by.as_deref().unwrap_or(&h.owner),
                            h.lease_expires_at.saturating_sub(now)
                        );
                    } else {
                        println!("Heavy Baton: FREE");
                    }
                    for &c in &VALID_COLUMNS {
                        let items: Vec<&Task> =
                            board.tasks.values().filter(|t| t.column == c).collect();
                        println!("\n[{}] ({})", c.to_uppercase(), items.len());
                        for t in items {
                            let htag = if t.heavy { " [HEAVY]" } else { "" };
                            let cl = t.claimed_by.as_deref().unwrap_or("-");
                            println!(
                                "  {} ({}) {} | owner={} | claimed={}{}",
                                t.id, t.priority, t.title, t.owner, cl, htag
                            );
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("WAL verification failed: {}", e);
                process::exit(2);
            }
        },
        other => {
            eprintln!("Unknown subcommand: {}", other);
            print_usage();
            process::exit(1);
        }
    }
}
