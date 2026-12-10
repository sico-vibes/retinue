use chrono::{DateTime, Datelike, Duration, NaiveDate, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::{fs, path::{Path, PathBuf}, sync::Mutex};
use thiserror::Error;
use uuid::Uuid;

mod experiments;
mod phase1b;
mod phase2;
mod phase4;
mod phase4_sessions;
mod phase5;
// Phase 5, section 7: Web Push subscriptions, one per device.
mod phase6;
mod phase8;
mod phase9; // Phase 9: employees, hiring and the CEO
pub use phase9::agent_accepts_preset;
mod default_agents; // 28 November 2026: the default bot for each coding agent
mod phase10; // Phase 10: conversations imported from other coding agents
mod secret_refs; // Phase 5: environment references to secrets
mod web_sessions; // Retinue Web (28 November 2026): browsers signed in to the loopback listener
mod channels; // 16 November 2026: chat channels to the CEO, and the inbound ledger
mod vault; // 16 November 2026: vault item metadata and the content-free ledger
mod computer_link; // The linked VPS computer (Harbor): address, switch, token reference
mod connectors; // Section D: owner-added MCP servers the daemon calls
mod wave2; // Wave 2 (nod adoption): the per-model failure ledger
// 21 November 2026: the full database check, after the ready line, with the marker
// that keeps a failed file refused until it passes.
mod integrity;
pub use computer_link::ComputerLink;
#[cfg(test)]
mod phase9_tests;
pub mod cron;
/// Keeping the stored database small after the fact: the old-row cleanup, the
/// event trim, the size report and the one owner-started compaction.
pub mod maintenance;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("storage lock poisoned")]
    Poisoned,
    #[error("invalid budget policy")]
    InvalidBudget,
    #[error("invalid pricing rule")]
    InvalidPricing,
    #[error("invalid agent")]
    InvalidAgent,
    #[error("invalid analytics request")]
    InvalidAnalytics,
    #[error("agent not found")]
    AgentNotFound,
    #[error("agent conflict")]
    AgentConflict,
    #[error("session is active")]
    SessionActive,
    #[error("filesystem: {0}")]
    Io(#[from] std::io::Error),
    #[error("the database file cannot be served: {0}")]
    Corrupt(String),
}

fn schema_v3_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger:i64=c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let pragma:i64=c.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    let integrity:String=c.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;
    let required=[("exec_snapshots","id"),("exec_snapshots","requested_json"),("sessions","first_exec_snapshot_id"),("sessions","latest_exec_snapshot_id"),("sessions","claude_instruction_sha256"),("sessions","codex_thread_instruction_sha256"),("sessions","opencode_cost_total"),("usage_events","exec_snapshot_id"),("usage_events","provider_update_id"),("usage_events","usage_status"),("usage_events","context_used"),("usage_events","context_size"),("usage_events","reported_cost_decimal"),("active_turn_reservations","turn_id")];
    if ledger!=3||pragma!=3||integrity!="ok"||c.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0))?!=0 { return Ok(false); }
    for (table,column) in required { if !c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",params![table,column],|r|r.get::<_,bool>(0))? { return Ok(false); } }
    for index in ["idx_exec_snapshots_session_time","idx_exec_snapshots_agent_time","idx_exec_snapshots_runtime_time","idx_usage_exec_snapshot","idx_usage_provider_update","idx_active_reservations_session","idx_active_reservations_agent"] {
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",[index],|r|r.get::<_,bool>(0))? { return Ok(false); }
    }
    Ok(true)
}

fn migrate_exec_snapshots(c:&mut Connection,path:Option<&Path>,backup_done:bool)->Result<(),StorageError>{
    let ledger:i64=c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let pragma:i64=c.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    if ledger==3 { return if schema_v3_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger>3 { return if pragma==ledger { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger!=2||pragma!=2 { return Err(StorageError::InvalidAgent); }
    if let Some(p)=path { if !backup_done {verified_backup(c,p,2)?;} }
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let locked:i64=tx.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let locked_pragma:i64=tx.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    if locked==3 { tx.commit()?; return if locked_pragma==3 { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if locked!=2||locked_pragma!=2 { return Err(StorageError::InvalidAgent); }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS exec_snapshots (id TEXT PRIMARY KEY NOT NULL,session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,turn_id TEXT NOT NULL REFERENCES turns(id) ON DELETE CASCADE,agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,runtime_id TEXT NOT NULL,provider TEXT NOT NULL,created_at TEXT NOT NULL,requested_json TEXT NOT NULL CHECK(json_valid(requested_json)),applied_json TEXT NOT NULL CHECK(json_valid(applied_json)),evidence_json TEXT NOT NULL CHECK(json_valid(evidence_json)),instruction_sha256 TEXT,adapter_flags_json TEXT NOT NULL CHECK(json_valid(adapter_flags_json)),status TEXT NOT NULL CHECK(status IN ('applied','partial','rejected','runtime_default')),UNIQUE(turn_id));
      CREATE INDEX IF NOT EXISTS idx_exec_snapshots_session_time ON exec_snapshots(session_id,created_at);
      CREATE INDEX IF NOT EXISTS idx_exec_snapshots_agent_time ON exec_snapshots(agent_id,created_at);
      CREATE INDEX IF NOT EXISTS idx_exec_snapshots_runtime_time ON exec_snapshots(runtime_id,created_at);
      CREATE TABLE IF NOT EXISTS active_turn_reservations(turn_id TEXT PRIMARY KEY REFERENCES turns(id) ON DELETE CASCADE,session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,created_at TEXT NOT NULL);
      CREATE UNIQUE INDEX IF NOT EXISTS idx_active_reservations_session ON active_turn_reservations(session_id);
      CREATE INDEX IF NOT EXISTS idx_active_reservations_agent ON active_turn_reservations(agent_id);")?;
    for (table,column,ddl) in [
        ("sessions","first_exec_snapshot_id","ALTER TABLE sessions ADD COLUMN first_exec_snapshot_id TEXT REFERENCES exec_snapshots(id) ON DELETE SET NULL"),
        ("sessions","latest_exec_snapshot_id","ALTER TABLE sessions ADD COLUMN latest_exec_snapshot_id TEXT REFERENCES exec_snapshots(id) ON DELETE SET NULL"),
        ("sessions","claude_instruction_sha256","ALTER TABLE sessions ADD COLUMN claude_instruction_sha256 TEXT"),
        ("sessions","codex_thread_instruction_sha256","ALTER TABLE sessions ADD COLUMN codex_thread_instruction_sha256 TEXT"),
        ("sessions","opencode_cost_total","ALTER TABLE sessions ADD COLUMN opencode_cost_total TEXT"),
        ("usage_events","exec_snapshot_id","ALTER TABLE usage_events ADD COLUMN exec_snapshot_id TEXT REFERENCES exec_snapshots(id) ON DELETE SET NULL"),
        ("usage_events","provider_update_id","ALTER TABLE usage_events ADD COLUMN provider_update_id TEXT"),
        ("usage_events","usage_status","ALTER TABLE usage_events ADD COLUMN usage_status TEXT NOT NULL DEFAULT 'unreported' CHECK(usage_status IN ('reported','partial','unreported'))"),
        ("usage_events","context_used","ALTER TABLE usage_events ADD COLUMN context_used INTEGER"),
        ("usage_events","context_size","ALTER TABLE usage_events ADD COLUMN context_size INTEGER"),
        ("usage_events","reported_cost_decimal","ALTER TABLE usage_events ADD COLUMN reported_cost_decimal TEXT"),
    ] {
        let exists:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",params![table,column],|r|r.get(0))?;
        if !exists { tx.execute(ddl,[])?; }
    }
    tx.execute_batch("CREATE INDEX IF NOT EXISTS idx_usage_exec_snapshot ON usage_events(exec_snapshot_id);
      CREATE UNIQUE INDEX IF NOT EXISTS idx_usage_provider_update ON usage_events(runtime_id,provider_update_id) WHERE provider_update_id IS NOT NULL;")?;
    let gates=[("exec_gate.claude.model",true),("exec_gate.claude.thinking",true),("exec_gate.claude.instructions",true),("exec_gate.codex.model",true),("exec_gate.codex.thinking",true),("exec_gate.codex.serviceTier",true),("exec_gate.codex.instructions",true),("exec_gate.codex.steer",true),("exec_gate.opencode.model",true),("exec_gate.opencode.thinking",true),("exec_gate.opencode.instructions",true)];
    for (key,enabled) in gates {
        let changed=tx.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,?2)",params![key,if enabled{"true"}else{"false"}])?;
        if changed>0 { push_settings_event(&tx,key,enabled)?; }
    }
    let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(3,?1)",[now])?;
    tx.pragma_update(None,"user_version",3)?;
    if !schema_v3_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v3_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn schema_v4_valid(c:&Connection)->Result<bool,StorageError>{
    let ledger:i64=c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let pragma:i64=c.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    let agent:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='approval_mode')",[],|r|r.get(0))?;
    let resolved:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('permission_requests') WHERE name='resolved_by')",[],|r|r.get(0))?;
    let setting:Option<String>=c.query_row("SELECT value FROM settings WHERE key='permissions.default_mode'",[],|r|r.get(0)).optional()?;
    Ok(ledger==4&&pragma==4&&agent&&resolved&&setting.as_deref()==Some("\"ask\""))
}
fn schema_v5_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let started: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='started_at')", [], |r| r.get(0))?;
    let failure: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='failure_class')", [], |r| r.get(0))?;
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(ledger == 5 && pragma == 5 && started && failure && integrity == "ok"
        && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0)
}

fn migrate_turn_analytics(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 5 {
        return if schema_v5_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) };
    }
    if ledger > 5 { return if pragma == ledger { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 4 || pragma != 4 { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path {
        if !backup_done { verified_backup(c, database_path, 4)?; }
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_started: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='started_at')", [], |r| r.get(0))?;
    if !has_started { tx.execute("ALTER TABLE turns ADD COLUMN started_at TEXT", [])?; }
    let has_failure: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='failure_class')", [], |r| r.get(0))?;
    if !has_failure {
        tx.execute("ALTER TABLE turns ADD COLUMN failure_class TEXT CHECK(failure_class IS NULL OR failure_class IN ('provider_error','permission_denied','cancelled','timeout','budget_stop','config_unsupported','other'))", [])?;
    }
    tx.execute("UPDATE turns SET started_at=created_at WHERE started_at IS NULL AND state IN ('completed','error','cancelled')", [])?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(5,?1)", [now])?;
    tx.pragma_update(None, "user_version", 5)?;
    if !schema_v5_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v5_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn schema_v6_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let title: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='title_override')", [], |r| r.get(0))?;
    let archived: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='archived')", [], |r| r.get(0))?;
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(ledger == 6 && pragma == 6 && title && archived && integrity == "ok"
        && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0)
}

fn schema_v8_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let outfit: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit' AND dflt_value=quote('auto'))", [], |r| r.get(0))?;
    let values_ok: bool = c.query_row("SELECT NOT EXISTS(SELECT 1 FROM agents WHERE outfit NOT IN ('auto','none','party-hat','beanie','crown','sunglasses','round-glasses','bow','scarf','witch-hat','santa-hat','pumpkin','bunny-ears'))", [], |r| r.get(0))?;
    let columns = ["input_rate", "output_rate", "cache_read_rate", "cache_write_rate"];
    for column in columns {
        let kind: String = c.query_row("SELECT type FROM pragma_table_info('user_pricing_rules') WHERE name=?1", [column], |r| r.get(0))?;
        if !kind.eq_ignore_ascii_case("TEXT") { return Ok(false); }
    }
    let rows: Vec<String> = {
        let mut q = c.prepare("SELECT data FROM user_pricing_rules")?;
        let rows = q.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for row in rows {
        let Ok(value) = serde_json::from_str::<Value>(&row) else { return Ok(false); };
        for field in ["inputPerMillion", "outputPerMillion", "cacheReadPerMillion", "cacheWritePerMillion"] {
            if !value[field].is_null() && value[field].as_str().is_none_or(|rate| !retinue_usage::valid_rate_decimal(rate)) { return Ok(false); }
        }
    }
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok((ledger == 8 || ledger == 9) && pragma == ledger && outfit && values_ok && integrity == "ok"
        && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0)
}

fn migrate_exact_price_overrides(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 8 { return if schema_v8_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 7 || pragma != 7 { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 7)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Flat tuple of the v7 pricing-rule columns; a named type would only rename the same fields.
    #[allow(clippy::type_complexity)]
    let old_rows: Vec<(String, String, String, String, String, String, Option<String>, Option<String>, String)> = {
        let mut q = tx.prepare("SELECT id,provider,model,aliases,currency,effective_from,effective_to,source_url,data FROM user_pricing_rules")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    tx.execute_batch("CREATE TABLE user_pricing_rules_v8(id TEXT PRIMARY KEY,provider TEXT NOT NULL,model TEXT NOT NULL,aliases TEXT NOT NULL,input_rate TEXT,output_rate TEXT,cache_read_rate TEXT,cache_write_rate TEXT,currency TEXT NOT NULL,effective_from TEXT NOT NULL,effective_to TEXT,source_url TEXT,data TEXT NOT NULL);")?;
    for (id, provider, model, aliases, currency, from, to, source_url, data) in old_rows {
        let mut value: Value = serde_json::from_str(&data).map_err(|_| StorageError::InvalidPricing)?;
        let mut converted: [Option<String>; 4] = [None, None, None, None];
        for (index, field) in ["inputPerMillion", "outputPerMillion", "cacheReadPerMillion", "cacheWritePerMillion"].into_iter().enumerate() {
            converted[index] = match &value[field] {
                Value::Null => None,
                Value::Number(number) => {
                    let minor = number.as_i64().ok_or(StorageError::InvalidPricing)?;
                    Some(retinue_usage::minor_units_to_major_decimal(minor, &currency).ok_or(StorageError::InvalidPricing)?)
                }
                Value::String(rate) if retinue_usage::valid_rate_decimal(rate) => Some(rate.clone()),
                _ => return Err(StorageError::InvalidPricing),
            };
            value[field] = converted[index].as_ref().map_or(Value::Null, |rate| Value::String(rate.clone()));
        }
        tx.execute("INSERT INTO user_pricing_rules_v8(id,provider,model,aliases,input_rate,output_rate,cache_read_rate,cache_write_rate,currency,effective_from,effective_to,source_url,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)", params![id,provider,model,aliases,converted[0],converted[1],converted[2],converted[3],currency,from,to,source_url,value.to_string()])?;
    }
    tx.execute_batch("DROP TABLE user_pricing_rules; ALTER TABLE user_pricing_rules_v8 RENAME TO user_pricing_rules;")?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(8,?1)", [now])?;
    tx.pragma_update(None, "user_version", 8)?;
    if !schema_v8_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v8_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn schema_v9_valid(c: &Connection) -> Result<bool, StorageError> {
    let sql: Option<String> = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'", [], |r| r.get(0)).optional()?;
    let v8_valid = schema_v8_valid(c)?;
    let ids_in_constraint = sql.is_some_and(|ddl| ddl.contains("'pumpkin'") && ddl.contains("'bunny-ears'"));
    Ok(v8_valid && ids_in_constraint)
}

fn migrate_agent_outfit_ids(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 9 { return if schema_v9_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    let source_valid = schema_v8_valid(c)?;
    if ledger != 8 || pragma != 8 || !source_valid { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 8)?; } }

    c.pragma_update(None, "foreign_keys", "OFF")?;
    let result = (|| -> Result<(), StorageError> {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Capture the indexes and the columns each one sits on *before* the old
        // table is dropped. The rebuild below recreates only the v9 shape, so an
        // index whose columns a later additive pass adds (FIX36's
        // `idx_agents_manager` on `system_role`, added by `ensure_team_schema`,
        // which recreates the index once the column exists) must not be replayed
        // here: it would fail with "no such column: system_role" on a database
        // that already carried it, for example a newer database whose version
        // marker was reset, as the old-version migration tests do.
        let indexes: Vec<(String, Vec<String>)> = {
            let mut q = tx.prepare("SELECT name, sql FROM sqlite_master WHERE type='index' AND tbl_name='agents' AND sql IS NOT NULL ORDER BY name")?;
            let named = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            let mut with_columns = Vec::with_capacity(named.len());
            for (name, sql) in named {
                let mut columns = tx.prepare("SELECT name FROM pragma_index_info(?1) WHERE name IS NOT NULL")?;
                let columns = columns.query_map([&name], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                with_columns.push((sql, columns));
            }
            with_columns
        };
        tx.execute_batch("CREATE TABLE agents_v9 (
            id TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 60),
            name_key TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '' CHECK(length(description) <= 255),
            instructions TEXT NOT NULL DEFAULT '',
            color TEXT NOT NULL DEFAULT 'mint' CHECK(color IN ('coral','orange','amber','lemon','lime','mint','teal','cyan','sky','blue','violet','pink') OR color GLOB '#[0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f]'),
            runtime_id TEXT NOT NULL REFERENCES runtimes(id) ON DELETE RESTRICT,
            model TEXT,
            thinking TEXT,
            service_tier TEXT,
            custom_args TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(custom_args) AND json_type(custom_args)='array'),
            custom_env TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(custom_env) AND json_type(custom_env)='object'),
            max_concurrency INTEGER NOT NULL DEFAULT 1 CHECK(max_concurrency BETWEEN 1 AND 50),
            default_project TEXT,
            sort_order INTEGER NOT NULL DEFAULT 0 CHECK(sort_order>=0),
            archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            approval_mode TEXT CHECK(approval_mode IS NULL OR approval_mode IN ('ask','auto','accept_edits','bypass')),
            outfit TEXT NOT NULL DEFAULT 'auto' CHECK(outfit IN ('auto','none','party-hat','beanie','crown','sunglasses','round-glasses','bow','scarf','witch-hat','santa-hat','pumpkin','bunny-ears'))
        );
        INSERT INTO agents_v9 SELECT id,name,name_key,description,instructions,color,runtime_id,model,thinking,service_tier,custom_args,custom_env,max_concurrency,default_project,sort_order,archived,created_at,updated_at,approval_mode,outfit FROM agents;
        DROP TABLE agents;
        ALTER TABLE agents_v9 RENAME TO agents;")?;
        for (index_sql, columns) in indexes {
            // Replay only an index whose every column survived into the rebuilt
            // table; anything else is left to the additive pass that owns it.
            let mut present = true;
            for column in &columns {
                if !tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name=?1)", [column], |r| r.get::<_, bool>(0))? { present = false; break; }
            }
            if present { tx.execute_batch(&index_sql)?; }
        }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(9,?1)", [now])?;
        tx.pragma_update(None, "user_version", 9)?;
        if !schema_v9_valid(&tx)? { return Err(StorageError::InvalidAgent); }
        tx.commit()?;
        Ok(())
    })();
    c.pragma_update(None, "foreign_keys", "ON")?;
    result?;
    if !schema_v9_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

const AGENT_MODE_CHECK_OLD: &str = "approval_mode IN ('ask','auto','bypass')";
const AGENT_MODE_CHECK_NEW: &str = "approval_mode IN ('ask','auto','accept_edits','bypass')";

/// One conversation with queued messages, as the daemon reviews it at startup.
#[derive(Debug, Clone)]
pub struct QueueStartupRow {
    pub session_id: String,
    pub oldest_at: String,
    pub last_turn_state: Option<String>,
    pub session_state: Option<String>,
}

/// A tool step the provider never finished, closed when its turn ends (22
/// November 2026). Turns that ended in an error left 81 steps "running" in 29
/// of the owner's conversations, and the window showed those idle employees as
/// working. A step takes its turn's outcome: failed for an errored turn,
/// cancelled for a cancelled one, completed for a completed one. With `None`,
/// every turn that has already ended is swept (once per open, for old rows).
fn close_open_tool_calls(c: &Connection, turn_id: Option<&str>) -> Result<usize, StorageError> {
    let now = Utc::now().to_rfc3339();
    let sql = "UPDATE tool_calls SET state=(SELECT CASE t.state WHEN 'completed' THEN 'completed' WHEN 'cancelled' THEN 'cancelled' ELSE 'failed' END FROM turns t WHERE t.id=tool_calls.turn_id), data=json_set(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.state',(SELECT CASE t.state WHEN 'completed' THEN 'completed' WHEN 'cancelled' THEN 'cancelled' ELSE 'failed' END FROM turns t WHERE t.id=tool_calls.turn_id),'$.completedAt',COALESCE(json_extract(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.completedAt'),?2)) WHERE state IN ('running','pending','started') AND turn_id IS NOT NULL AND (?1 IS NULL OR turn_id=?1) AND EXISTS(SELECT 1 FROM turns t WHERE t.id=tool_calls.turn_id AND t.state IN ('completed','error','cancelled','failed'))";
    let closed = c.execute(sql, params![turn_id, now])?;
    if turn_id.is_some() {
        return Ok(closed);
    }
    // At open nothing can be running yet, so a step with no turn, or whose turn
    // no longer exists, is a leftover: Antigravity reports tool updates after its
    // early end_turn, and those rows kept "Running now" lit for hours (owner, 4
    // December 2026). They are closed as cancelled.
    let orphans = c.execute(ORPHAN_TOOL_CLOSE_SQL, params![now])?;
    Ok(closed + orphans)
}

const ORPHAN_TOOL_CLOSE_SQL: &str = "UPDATE tool_calls SET state='cancelled', data=json_set(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.state','cancelled','$.completedAt',COALESCE(json_extract(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.completedAt'),?1)) WHERE state IN ('running','pending','started') AND (turn_id IS NULL OR NOT EXISTS(SELECT 1 FROM turns t WHERE t.id=tool_calls.turn_id))";

/// The ACP table providers (`retinue_runtime::ACP_PROVIDERS`: Antigravity and
/// Grok Build) got no gate rows when they were added, so every employee on one
/// with a model, an effort or instructions was refused before the CLI started
/// ("The requested setting is unavailable for this runtime until its execution
/// check passes"; the owner's Antigravity employee, 22 November 2026).
/// They run the same ACP adapter as OpenCode, which applies the model and the
/// instructions. Effort is opened only where a real CLI was seen to echo a
/// changed value: Antigravity's `thought_level` (`agy` 1.5.14, high to low, 22
/// November 2026). Grok Build keeps effort behind its gate until the same check
/// runs for it. No steer row: these providers cannot steer.
/// `OR IGNORE`, so an owner's choice stands.
pub(crate) const ACP_TABLE_GATES: [&str; 5] = [
    "exec_gate.grok.model", "exec_gate.grok.instructions",
    "exec_gate.antigravity.model", "exec_gate.antigravity.thinking", "exec_gate.antigravity.instructions",
];

fn ensure_acp_table_gates(c: &Connection) -> Result<(), StorageError> {
    for key in ACP_TABLE_GATES {
        c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,'true')", [key])?;
    }
    Ok(())
}

/// Phase 1: `agents.approval_mode` accepts `accept_edits`. SQLite cannot alter a CHECK, so the
/// table is rebuilt from its own stored DDL (it has grown columns since version 9, so a fixed
/// column list would lose them): verified backup first, foreign keys off, one transaction, the
/// same rows, columns and indexes. Idempotent; it runs on every open and does nothing once the
/// constraint is current. Not a numbered migration, so the ledger and `user_version` are untouched.
/// New databases and ones still migrating through version 4 or 9 already get the new CHECK from those
/// steps; this is for a database that is past them with the old shape (the owner's), and it is the
/// only place a rebuild costs a backup.
fn ensure_agent_accept_edits(c: &mut Connection, path: Option<&Path>) -> Result<(), StorageError> {
    let ddl: Option<String> = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'", [], |r| r.get(0)).optional()?;
    let Some(ddl) = ddl else { return Ok(()); };
    if ddl.contains("'accept_edits'") { return Ok(()); }
    // A CHECK this code does not recognise is left alone: the app still opens, and only saving
    // `accept_edits` on a bot fails (a plain constraint error). Nothing here may block opening.
    if !ddl.contains(AGENT_MODE_CHECK_OLD) { return Ok(()); }
    let Some(columns_at) = ddl.find('(') else { return Ok(()); };
    let rebuilt = format!("CREATE TABLE agents_accept_edits {}", ddl[columns_at..].replace(AGENT_MODE_CHECK_OLD, AGENT_MODE_CHECK_NEW));
    if let Some(database_path) = path {
        let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
        verified_backup(c, database_path, ledger)?;
    }
    c.pragma_update(None, "foreign_keys", "OFF")?;
    let result = (|| -> Result<(), StorageError> {
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let objects: Vec<String> = {
            let mut q = tx.prepare("SELECT sql FROM sqlite_master WHERE type IN ('index','trigger') AND tbl_name='agents' AND sql IS NOT NULL ORDER BY name")?;
            let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let before: i64 = tx.query_row("SELECT count(*) FROM agents", [], |r| r.get(0))?;
        tx.execute_batch("DROP TABLE IF EXISTS agents_accept_edits;")?;
        tx.execute_batch(&rebuilt)?;
        tx.execute_batch("INSERT INTO agents_accept_edits SELECT * FROM agents; DROP TABLE agents; ALTER TABLE agents_accept_edits RENAME TO agents;")?;
        for sql in &objects { tx.execute_batch(sql)?; }
        let after: i64 = tx.query_row("SELECT count(*) FROM agents", [], |r| r.get(0))?;
        if before != after || tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? != 0 { return Err(StorageError::InvalidAgent); }
        tx.commit()?;
        Ok(())
    })();
    c.pragma_update(None, "foreign_keys", "ON")?;
    result
}

fn schema_v10_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let table: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='quota_snapshots')", [], |r| r.get(0))?;
    let columns = ["provider", "runtime_id", "snapshot_json", "fetched_at", "last_attempt_at", "failure_count", "retry_after", "last_error"];
    if ledger != 10 || pragma != 10 || !table { return Ok(false); }
    for column in columns {
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('quota_snapshots') WHERE name=?1)", [column], |r| r.get::<_, bool>(0))? { return Ok(false); }
    }
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(integrity == "ok" && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0)
}

fn migrate_quota_snapshots(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 10 { return if schema_v10_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 9 || pragma != 9 || !schema_v9_valid(c)? { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 9)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE TABLE quota_snapshots(
        provider TEXT PRIMARY KEY NOT NULL,
        runtime_id TEXT NOT NULL,
        snapshot_json TEXT CHECK(snapshot_json IS NULL OR json_valid(snapshot_json)),
        fetched_at TEXT,
        last_attempt_at TEXT NOT NULL,
        failure_count INTEGER NOT NULL DEFAULT 0 CHECK(failure_count>=0),
        retry_after TEXT,
        last_error TEXT
    );")?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(10,?1)", [now])?;
    tx.pragma_update(None, "user_version", 10)?;
    if !schema_v10_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v10_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn schema_v11_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let column: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='model_lock_json')", [], |r| r.get(0))?;
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(ledger == 11 && pragma == 11 && column && integrity == "ok"
        && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0
        && c.query_row("SELECT count(*) FROM sessions WHERE model_lock_json IS NOT NULL AND (NOT json_valid(model_lock_json) OR json_type(model_lock_json)!='object')", [], |r| r.get::<_, i64>(0))? == 0)
}

fn migrate_session_model_lock(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 11 { return if schema_v11_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 10 || pragma != 10 || !schema_v10_valid(c)? { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 10)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("ALTER TABLE sessions ADD COLUMN model_lock_json TEXT CHECK(model_lock_json IS NULL OR (json_valid(model_lock_json) AND json_type(model_lock_json)='object'));")?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(11,?1)", [now])?;
    tx.pragma_update(None, "user_version", 11)?;
    if !schema_v11_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v11_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

const USER_REACTIONS: &[&str] = &["👍", "👎", "❤️", "😂", "🎉", "😮"];

/// The v12 schema's shape only: the ledger, `user_version`, the table and its
/// columns, and the one value constraint the version added. Cheap and bounded
/// (measured: under 1 ms on a 1.08 GB file), which is why the steady start uses
/// it; the whole-file checks moved to [`integrity`].
fn schema_v12_shape_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let table: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='message_reactions')", [], |r| r.get(0))?;
    if ledger != 12 || pragma != 12 || !table { return Ok(false); }
    for column in ["session_id", "message_id", "emoji", "created_at"] {
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('message_reactions') WHERE name=?1)", [column], |r| r.get::<_, bool>(0))? { return Ok(false); }
    }
    Ok(c.query_row("SELECT count(*) FROM message_reactions WHERE emoji NOT IN ('👍','👎','❤️','😂','🎉','😮')", [], |r| r.get::<_, i64>(0))? == 0)
}

/// The shape plus the whole file: what a migration checks before it serves a
/// database it just changed. A steady start runs [`integrity::gate_before_serving`]
/// instead, which does not read every page.
fn schema_v12_valid(c: &Connection) -> Result<bool, StorageError> {
    if !schema_v12_shape_valid(c)? { return Ok(false); }
    Ok(integrity::passes(c))
}

fn migrate_message_reactions(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 12 { return if schema_v12_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 11 || pragma != 11 || !schema_v11_valid(c)? { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 11)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_session_id_id ON messages(session_id,id);
        CREATE TABLE message_reactions(
            session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            message_id TEXT NOT NULL,
            emoji TEXT NOT NULL CHECK(emoji IN ('👍','👎','❤️','😂','🎉','😮')),
            created_at TEXT NOT NULL,
            PRIMARY KEY(session_id,message_id,emoji),
            FOREIGN KEY(session_id,message_id) REFERENCES messages(session_id,id) ON DELETE CASCADE
        );
        CREATE INDEX idx_message_reactions_session_message ON message_reactions(session_id,message_id);")?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(12,?1)", [now])?;
    tx.pragma_update(None, "user_version", 12)?;
    if !schema_v12_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v12_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

/// Team schema: projects own blobs; blobs gain a project, a role label, a
/// leader flag, a sidebar visibility flag and (FIX36) a system role that marks
/// the one built-in Manager. Additive and idempotent, so it runs on every open
/// after the versioned migrations.
fn ensure_team_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS projects(
        id TEXT PRIMARY KEY NOT NULL,
        name TEXT NOT NULL,
        path TEXT,
        description TEXT NOT NULL DEFAULT '',
        sort_order INTEGER NOT NULL DEFAULT 0,
        collapsed INTEGER NOT NULL DEFAULT 0,
        tags TEXT NOT NULL DEFAULT '[]',
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );")?;
    for (column, ddl) in [
        ("project_id", "ALTER TABLE agents ADD COLUMN project_id TEXT"),
        ("role", "ALTER TABLE agents ADD COLUMN role TEXT NOT NULL DEFAULT ''"),
        ("leader", "ALTER TABLE agents ADD COLUMN leader INTEGER NOT NULL DEFAULT 0"),
        ("hidden", "ALTER TABLE agents ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0"),
        ("look", "ALTER TABLE agents ADD COLUMN look TEXT"),
        ("notification_level", "ALTER TABLE agents ADD COLUMN notification_level TEXT"),
        ("system_role", "ALTER TABLE agents ADD COLUMN system_role TEXT"),
        // FIX39 item 13: the owner's lock. A locked bot's settings are frozen
        // (the daemon enforces it); stored here so it survives a cleared webview
        // profile or a restored backup, and is never device-local.
        ("locked", "ALTER TABLE agents ADD COLUMN locked INTEGER NOT NULL DEFAULT 0"),
        // FIX39 item 21: the routing vocabulary. Small, lower-cased tags on both
        // projects and bots so the Manager can match a job to a bot.
        ("tags", "ALTER TABLE agents ADD COLUMN tags TEXT NOT NULL DEFAULT '[]'"),
    ] {
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name=?1)", [column], |r| r.get(0))?;
        if !exists { c.execute(ddl, [])?; }
    }
    // FIX36 D2: a project carries the one-sentence purpose the Manager proposes.
    // Additive on older databases, like the agents columns above.
    let has_project_description: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='description')", [], |r| r.get(0))?;
    if !has_project_description { c.execute("ALTER TABLE projects ADD COLUMN description TEXT NOT NULL DEFAULT ''", [])?; }
    let has_project_tags: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='tags')", [], |r| r.get(0))?;
    if !has_project_tags { c.execute("ALTER TABLE projects ADD COLUMN tags TEXT NOT NULL DEFAULT '[]'", [])?; }
    // Phase 1: per-project overrides (models, approval mode, setup script). Additive; desktop-only.
    let has_project_overrides: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='overrides_json')", [], |r| r.get(0))?;
    if !has_project_overrides { c.execute("ALTER TABLE projects ADD COLUMN overrides_json TEXT NOT NULL DEFAULT '{}'", [])?; }
    // Phase 4: a project's repository identity, so the same repository is found on another machine.
    // Additive, and its own block so the two Phase 4 lanes do not edit the same lines.
    phase4_sessions::ensure_phase4_sessions_schema(c)?;
    // Phase 5: named account folders, and a bot's account pointer.
    phase5::ensure_phase5_schema(c)?;
    // At most one built-in Manager, enforced by a partial unique index rather
    // than by convention: a second `system_role='manager'` row cannot exist.
    c.execute("CREATE UNIQUE INDEX IF NOT EXISTS idx_agents_manager ON agents(system_role) WHERE system_role='manager'", [])?;
    // Every session summary resolves its project label by folder path, so the
    // path is indexed rather than scanned per row.
    c.execute("CREATE INDEX IF NOT EXISTS idx_projects_path ON projects(path)", [])?;
    ensure_manager_introduced(c)?;
    Ok(())
}

/// FIX36: the built-in Manager replaces the team leader. Every existing
/// `leader` flag is cleared exactly once; the column itself stays for
/// compatibility (`agent_set_team` still keeps one leader at a time) but nothing
/// reads it for permissions any more. The settings marker keeps a later
/// operator choice from being overwritten on the next open.
fn ensure_manager_introduced(c: &Connection) -> Result<(), StorageError> {
    const MARKER: &str = "migration.managerIntroduced";
    let done: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [MARKER], |r| r.get(0))?;
    if done { return Ok(()); }
    c.execute("UPDATE agents SET leader=0 WHERE leader<>0", [])?;
    c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,'true')", [MARKER])?;
    Ok(())
}

/// Durable prompt queue schema. Additive and idempotent like the team schema,
/// so it runs on every open after the versioned migrations.
fn ensure_queue_schema(c: &Connection) -> Result<(), StorageError> {
    // Additive migration, including already-versioned databases. Atomic and
    // idempotent, like the existing queue/team migrations.
    let tx = c.unchecked_transaction()?;
    // A conversation that is already limited when the choice column is first
    // added must not start resuming on a machine where the experiment is off.
    let had_limit_auto_resume: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='limit_auto_resume')", [], |r| r.get(0))?;
    for (name, definition) in [
        ("limited_until", "TEXT"),
        ("continuation_pending", "INTEGER NOT NULL DEFAULT 0"),
        ("recovery_count", "INTEGER NOT NULL DEFAULT 0"),
        // Per-conversation usage-limit choices: whether the sweep may resume it
        // at the reset (seeded from the global experiment when it becomes
        // limited) and whether the owner snoozed it. Additive.
        ("limit_auto_resume", "INTEGER NOT NULL DEFAULT 1"),
        ("limit_snoozed", "INTEGER NOT NULL DEFAULT 0"),
        // The owner's "snooze until it needs me" flag for a conversation (11
        // November 2026). A different feature from `limit_snoozed` above: this
        // one keeps a working conversation quiet until it needs the owner.
        ("snoozed_until_needed", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name=?1)", [name], |r| r.get::<_, bool>(0))? {
            tx.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {name} {definition}"))?;
        }
    }
    if !had_limit_auto_resume {
        let experiment_off: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key='experimental.resumeAfterUsageLimits' AND value='false')", [], |r| r.get(0))?;
        if experiment_off {
            tx.execute("UPDATE sessions SET limit_auto_resume=0 WHERE state='limited'", [])?;
        }
    }
    tx.commit()?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS queued_prompts(
        id TEXT PRIMARY KEY NOT NULL,
        session_id TEXT NOT NULL,
        position INTEGER NOT NULL,
        params_json TEXT NOT NULL,
        kind TEXT NOT NULL,
        due_at TEXT,
        status TEXT NOT NULL,
        error TEXT,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_queued_prompts_session ON queued_prompts(session_id,status,position);
    CREATE INDEX IF NOT EXISTS idx_queued_prompts_due ON queued_prompts(status,due_at);")?;
    Ok(())
}

/// Idempotency lookup indexes for client-supplied message ids. Additive and
/// idempotent so it runs on every open without a version bump; without them a
/// resend lookup would scan a whole conversation's history.
fn ensure_client_message_id_indexes(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch("CREATE INDEX IF NOT EXISTS idx_messages_client_id ON messages(session_id, json_extract(data,'$.meta.clientMessageId'));
    CREATE INDEX IF NOT EXISTS idx_queued_prompts_client_id ON queued_prompts(session_id, json_extract(params_json,'$.clientMessageId'));")?;
    Ok(())
}

/// Scheduled-automation schema. Additive and idempotent like the team/queue
/// schemas, so it runs on every open after the versioned migrations. The
/// partial unique index enforces single-flight: at most one `running` run per
/// automation.
fn ensure_automation_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS automations(
        id TEXT PRIMARY KEY NOT NULL,
        agent_id TEXT NOT NULL,
        name TEXT NOT NULL,
        prompt TEXT NOT NULL,
        schedule_kind TEXT NOT NULL CHECK(schedule_kind IN ('cron','once')),
        cron TEXT,
        timezone TEXT NOT NULL,
        once_at TEXT,
        session_mode TEXT NOT NULL DEFAULT 'new' CHECK(session_mode IN ('new','reuse')),
        approval_mode TEXT NOT NULL DEFAULT 'auto' CHECK(approval_mode IN ('plan','auto')),
        max_runtime_secs INTEGER NOT NULL DEFAULT 1800 CHECK(max_runtime_secs BETWEEN 60 AND 14400),
        enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
        created_by TEXT NOT NULL DEFAULT 'user' CHECK(created_by IN ('user','agent')),
        reuse_session_id TEXT,
        next_run_at TEXT,
        last_run_at TEXT,
        consecutive_failures INTEGER NOT NULL DEFAULT 0 CHECK(consecutive_failures>=0),
        pause_reason TEXT,
        webhook_enabled INTEGER NOT NULL DEFAULT 0 CHECK(webhook_enabled IN (0,1)),
        webhook_include_body INTEGER NOT NULL DEFAULT 0 CHECK(webhook_include_body IN (0,1)),
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_automations_due ON automations(enabled,next_run_at);
    CREATE INDEX IF NOT EXISTS idx_automations_agent ON automations(agent_id);
    CREATE TABLE IF NOT EXISTS automation_runs(
        id TEXT PRIMARY KEY NOT NULL,
        automation_id TEXT NOT NULL,
        session_id TEXT,
        status TEXT NOT NULL CHECK(status IN ('running','completed','failed','skipped','cancelled','timeout','interrupted')),
        reason TEXT,
        scheduled_for TEXT,
        started_at TEXT NOT NULL,
        finished_at TEXT
    );
    CREATE UNIQUE INDEX IF NOT EXISTS idx_automation_runs_single_flight ON automation_runs(automation_id) WHERE status='running';
    CREATE INDEX IF NOT EXISTS idx_automation_runs_automation ON automation_runs(automation_id,started_at DESC);
    CREATE INDEX IF NOT EXISTS idx_automation_runs_session ON automation_runs(session_id);
    CREATE TABLE IF NOT EXISTS automation_run_costs(
        run_id TEXT PRIMARY KEY NOT NULL,
        automation_id TEXT NOT NULL,
        cost_decimal TEXT,
        currency TEXT NOT NULL DEFAULT 'USD',
        reported_updates INTEGER NOT NULL DEFAULT 0,
        unreported_updates INTEGER NOT NULL DEFAULT 0,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_automation_run_costs_automation ON automation_run_costs(automation_id,updated_at DESC);")?;
    // Phase 5, section 8: an automation may also be started by a signed webhook.
    // Wave 2: the project fingerprint skip, the spend check-in and the
    // authorisation record. Additive and idempotent, like the other schemas, so
    // an older database that already has the table gains the columns on open.
    for (column, ddl) in [
        ("webhook_enabled", "INTEGER NOT NULL DEFAULT 0 CHECK(webhook_enabled IN (0,1))"),
        ("webhook_include_body", "INTEGER NOT NULL DEFAULT 0 CHECK(webhook_include_body IN (0,1))"),
        ("skip_unchanged", "INTEGER NOT NULL DEFAULT 0 CHECK(skip_unchanged IN (0,1))"),
        ("last_fingerprint", "TEXT"),
        ("spend_check_usd", "TEXT"),
        ("authorised_by", "TEXT"),
        ("authorised_message_id", "TEXT"),
        ("approved_definition", "TEXT"),
        ("approved_at", "TEXT"),
    ] {
        let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('automations') WHERE name=?1)", [column], |r| r.get(0))?;
        if !present { c.execute_batch(&format!("ALTER TABLE automations ADD COLUMN {column} {ddl};"))?; }
    }
    Ok(())
}

/// Memory schema (Phase 5A). Additive and idempotent like the team/queue
/// schemas. `memory_fts` is a standalone FTS5 table over `title`, `body` and
/// `tags`, kept in sync by explicit writes inside the same transaction as the
/// `memory_records` change (no triggers, so soft deletes can drop the row).
/// One-time: OpenCode effort is catalog-validated now, but databases seeded
/// earlier carry `exec_gate.opencode.thinking = false`, a value nobody could
/// have chosen (no screen exposes that gate). Open it once; the marker keeps any
/// later operator choice intact.
fn ensure_opencode_effort_gate_open(c: &Connection) -> Result<(), StorageError> {
    const MARKER: &str = "migration.opencodeEffortGateOpened";
    let done: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [MARKER], |r| r.get(0))?;
    if done { return Ok(()); }
    c.execute("UPDATE settings SET value='true' WHERE key='exec_gate.opencode.thinking' AND value='false'", [])?;
    c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,'true')", [MARKER])?;
    Ok(())
}

/// One-time: FIX39 P13 opens the steer gate wherever the adapter can truly steer
/// (Codex today). Databases seeded earlier carry `exec_gate.codex.steer = false`
/// as the close-all default, which disabled steering for every provider even
/// though the Codex adapter accepts it. Open it once; the marker keeps any later
/// operator choice intact.
fn ensure_steer_gate_open(c: &Connection) -> Result<(), StorageError> {
    const MARKER: &str = "migration.steerGateOpened";
    let done: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [MARKER], |r| r.get(0))?;
    if done { return Ok(()); }
    c.execute("UPDATE settings SET value='true' WHERE key='exec_gate.codex.steer' AND value='false'", [])?;
    c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,'true')", [MARKER])?;
    Ok(())
}

/// One-time, idempotent backfill of `sessions.data.projectId` for rows created
/// before conversations carried a project stamp. It matches `project_path`
/// against the projects table and never overwrites a stamp that is already
/// present. The settings marker keeps it to a single run and preserves any
/// later choice.
fn ensure_session_project_backfill(c: &Connection) -> Result<(), StorageError> {
    const MARKER: &str = "migration.sessionProjectBackfill";
    let done: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [MARKER], |r| r.get(0))?;
    if done { return Ok(()); }
    c.execute(
        "UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.projectId',(SELECT p.id FROM projects p WHERE p.path=sessions.project_path LIMIT 1)) WHERE json_extract(data,'$.projectId') IS NULL AND EXISTS(SELECT 1 FROM projects p WHERE p.path=sessions.project_path)",
        [],
    )?;
    c.execute("INSERT OR IGNORE INTO settings(key,value) VALUES(?1,'true')", [MARKER])?;
    Ok(())
}

fn ensure_memory_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS memory_records(
            id TEXT PRIMARY KEY NOT NULL,
            scope TEXT NOT NULL CHECK(scope IN ('blob','project','shared')),
            scope_id TEXT,
            kind TEXT NOT NULL CHECK(kind IN ('fact','preference','decision','procedure','reference')),
            title TEXT NOT NULL,
            body TEXT NOT NULL,
            tags TEXT NOT NULL DEFAULT '[]',
            importance INTEGER NOT NULL DEFAULT 50 CHECK(importance BETWEEN 0 AND 100),
            pinned INTEGER NOT NULL DEFAULT 0 CHECK(pinned IN (0,1)),
            origin TEXT NOT NULL CHECK(origin IN ('user','agent')),
            reviewed INTEGER NOT NULL DEFAULT 0 CHECK(reviewed IN (0,1)),
            source_session_id TEXT,
            version INTEGER NOT NULL DEFAULT 1 CHECK(version>=1),
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            deleted_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_memory_records_scope ON memory_records(scope,scope_id,deleted_at);
        CREATE INDEX IF NOT EXISTS idx_memory_records_updated ON memory_records(deleted_at,updated_at);
        CREATE TABLE IF NOT EXISTS memory_versions(
            record_id TEXT NOT NULL,
            version INTEGER NOT NULL,
            title TEXT NOT NULL,
            body TEXT NOT NULL,
            changed_by TEXT NOT NULL,
            changed_at TEXT NOT NULL,
            PRIMARY KEY(record_id,version)
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS memory_fts USING fts5(record_id UNINDEXED, title, body, tags);",
    )?;
    Ok(())
}

const MEMORY_COLUMNS: &str = "id,scope,scope_id,kind,title,body,tags,importance,pinned,origin,reviewed,source_session_id,version,created_at,updated_at,deleted_at";

/// Model catalog cache schema. Additive and idempotent like the other
/// `ensure_*` functions, so it runs on every open without a `user_version` bump.
fn ensure_model_catalog_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS model_catalog_cache(
            key TEXT PRIMARY KEY,
            runtime_id TEXT NOT NULL,
            provider TEXT NOT NULL,
            fetched_at TEXT NOT NULL,
            value_json TEXT NOT NULL CHECK(json_valid(value_json))
        );",
    )?;
    Ok(())
}

/// Read-path indexes for the calls the window makes constantly, added 2026-11-01
/// after measuring a real 510 MB database. `app.snapshot` builds each fully
/// detailed conversation with a per-session `tool_calls` query; without this
/// index that query could only scan the whole table (383 MB in 3,973 rows), and
/// that scan ran once per conversation while holding the one database lock every
/// RPC shares. Measured on a copy of the owner's database: the snapshot's tool
/// read went from 318 ms to 137 ms with the index. `file_changes` gets the same
/// treatment for the same reason. Both are additive and idempotent, so they run
/// on every open without a `user_version` bump.
///
/// The two partial expression indexes close the same hole for `app_events`:
/// its only index is on `(event_type, sequence)`, so a lookup by a field inside
/// the payload could only scan the whole log. `session_context_locked` runs once
/// per conversation on every snapshot and `session_detail_parts`' turns query
/// runs once per turn in a detailed one; both filter on `json_extract(payload)`.
/// Measured on a copy of the owner's 548 MB database (141,692 events, 65
/// conversations, 160 turns): 2.2 s for the context lookups and 23.2 s for the
/// turn details, against a handful of milliseconds with these indexes.
/// `json_valid` is part of every `WHERE` because `json_extract` raises an error
/// on malformed JSON: the query has to match the index's `WHERE` exactly, or the
/// planner cannot use it.
fn ensure_read_indexes(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tool_calls_session ON tool_calls(session_id);
         CREATE INDEX IF NOT EXISTS idx_file_changes_session ON file_changes(session_id);
         CREATE INDEX IF NOT EXISTS idx_app_events_session_context ON app_events(json_extract(payload,'$.sessionId'), sequence) WHERE event_type IN ('session.context.updated','session.context.reset') AND json_valid(payload);
         CREATE INDEX IF NOT EXISTS idx_app_events_turn_error ON app_events(json_extract(payload,'$.turnId'), sequence) WHERE event_type='turn.error' AND json_valid(payload);",
    )?;
    Ok(())
}

/// Shared skills pool schema (FIX32). Additive and idempotent like the other
/// `ensure_*` functions, so it runs on every open without a `user_version`
/// bump. `skills` is the one pool every bot shares; `skill_agent_settings`
/// holds the per-bot opt-out (`enabled = 0`) rows.
///
/// Wave 3 adds what a skill a bot wrote for itself needs: the `agent` source,
/// the review state (`pending` is private to the bot that learned it until the
/// owner approves it), who learned it, whether the owner has edited it since
/// (which locks the bot out), and when a bot last loaded it (least-recently-used
/// eviction). SQLite bakes a CHECK into the table definition, so an older
/// database is rebuilt with its rows copied verbatim, like `proposals`.
fn ensure_skills_schema(c: &Connection) -> Result<(), StorageError> {
    const SKILL_COLUMNS_DDL: &str = "name TEXT PRIMARY KEY NOT NULL CHECK(name GLOB '[a-z0-9]*'),
            description TEXT NOT NULL,
            source TEXT NOT NULL CHECK(source IN ('claude','codex','opencode','folder','backup','agent')),
            source_path TEXT,
            content_sha256 TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
            file_count INTEGER NOT NULL,
            total_bytes INTEGER NOT NULL,
            imported_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            review_state TEXT NOT NULL DEFAULT 'approved' CHECK(review_state IN ('approved','pending')),
            learned_by TEXT,
            owner_edited INTEGER NOT NULL DEFAULT 0 CHECK(owner_edited IN (0,1)),
            used_at TEXT";
    c.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS skills({SKILL_COLUMNS_DDL});
        CREATE TABLE IF NOT EXISTS skill_agent_settings(
            skill_name TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
            PRIMARY KEY(skill_name, agent_id)
        );"
    ))?;
    let ddl: String = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='skills'", [], |r| r.get(0))?;
    if !ddl.contains("'agent'") {
        c.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             ALTER TABLE skills RENAME TO skills_pre_agent;
             CREATE TABLE skills({SKILL_COLUMNS_DDL});
             INSERT INTO skills(name,description,source,source_path,content_sha256,enabled,file_count,total_bytes,imported_at,updated_at)
                 SELECT name,description,source,source_path,content_sha256,enabled,file_count,total_bytes,imported_at,updated_at FROM skills_pre_agent;
             DROP TABLE skills_pre_agent;
             COMMIT;"
        ))?;
    }
    Ok(())
}

const SKILL_COLUMNS: &str = "name,description,source,source_path,content_sha256,enabled,file_count,total_bytes,imported_at,updated_at,review_state,learned_by,owner_edited,used_at";

/// Remote mode (FIX29 WP6b) schema: paired devices and the host-side activity
/// log. Additive and idempotent like the other `ensure_*` functions, so it runs
/// on every open without a `user_version` bump. Only `sha256(token)` is ever
/// stored: the token itself lives in the device's cookie.
fn ensure_remote_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS remote_devices(
            id TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            platform TEXT NOT NULL,
            tier TEXT NOT NULL CHECK(tier IN ('viewer','chat','operator')),
            login TEXT,
            token_sha256 TEXT UNIQUE,
            paired_at TEXT NOT NULL,
            last_seen_at TEXT,
            revoked_at TEXT,
            signed_out_at TEXT
        );
        CREATE TABLE IF NOT EXISTS remote_activity(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at TEXT NOT NULL,
            device_id TEXT,
            kind TEXT NOT NULL,
            summary TEXT NOT NULL
        );",
    )?;
    Ok(())
}

/// The newest `REMOTE_ACTIVITY_LIMIT` activity rows are kept; older rows are
/// dropped on every insert so the table cannot grow without bound.
pub const REMOTE_ACTIVITY_LIMIT: usize = 500;

/// FIX36 D2: the Manager's proposals (projects, bots, tasks, playbook changes).
/// Additive and idempotent like the other `ensure_*` schemas. A proposal is also
/// surfaced as a normal permission card, so the table is the durable record and
/// `permission_requests` carries the visible card; both move together in
/// `insert_proposal`/`proposal_decide`/`expire_due_proposals`.
fn ensure_proposal_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS proposals(
            id TEXT PRIMARY KEY NOT NULL,
            session_id TEXT NOT NULL,
            agent_id TEXT,
            kind TEXT NOT NULL CHECK(kind IN ('project','bot','task','playbook','profile','permission','merge')),
            payload TEXT NOT NULL CHECK(json_valid(payload)),
            status TEXT NOT NULL CHECK(status IN ('pending','approved','rejected','expired')),
            result TEXT CHECK(result IS NULL OR json_valid(result)),
            created_at TEXT NOT NULL,
            decided_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_proposals_status ON proposals(status, created_at);",
    )?;
    // FIX36 D3 widens the `kind` CHECK with `profile`; FIX39 P5 widens it again
    // with `permission` (a Manager-proposed side-conversation mode) and FIX39 P10
    // with `merge` (a finished task's worktree offered for merge). Phase 9 widens
    // it with `hire` (the CEO proposing an employee for a project). SQLite bakes a
    // CHECK into the table definition, so an older database is rebuilt (rows
    // copied verbatim) instead of silently refusing the new kind.
    let ddl: String = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='proposals'", [], |r| r.get(0))?;
    if !ddl.contains("'profile'") || !ddl.contains("'permission'") || !ddl.contains("'merge'") || !ddl.contains("'hire'") {
        c.execute_batch(
            "BEGIN IMMEDIATE;
             ALTER TABLE proposals RENAME TO proposals_pre_profile;
             CREATE TABLE proposals(
                 id TEXT PRIMARY KEY NOT NULL,
                 session_id TEXT NOT NULL,
                 agent_id TEXT,
                 kind TEXT NOT NULL CHECK(kind IN ('project','bot','task','playbook','profile','permission','merge','hire')),
                 payload TEXT NOT NULL CHECK(json_valid(payload)),
                 status TEXT NOT NULL CHECK(status IN ('pending','approved','rejected','expired')),
                 result TEXT CHECK(result IS NULL OR json_valid(result)),
                 created_at TEXT NOT NULL,
                 decided_at TEXT
             );
             INSERT INTO proposals(id,session_id,agent_id,kind,payload,status,result,created_at,decided_at)
                 SELECT id,session_id,agent_id,kind,payload,status,result,created_at,decided_at FROM proposals_pre_profile;
             DROP TABLE proposals_pre_profile;
             CREATE INDEX IF NOT EXISTS idx_proposals_status ON proposals(status, created_at);
             COMMIT;",
        )?;
    }
    Ok(())
}

/// The default CEO playbook (FIX36 D3), seeded once as version 1. Kept in
/// the storage crate so a fresh database and a migration agree on the text.
/// Phase 9 (8 November 2026): the Manager is the CEO, the team works in
/// projects, and hiring comes from the preset catalogue.
pub const DEFAULT_PLAYBOOK: &str = "\
# How I work

I am the user's CEO. My team works in projects. I plan, keep their notes and
playbook, and ask before anything consequential. This playbook is my guide;
the user can edit it, and their edits win over mine.

## First run: get to know the user

Before doing much, hold a short, friendly interview (a few questions at a time,
never a wall of them). Ask about:

- **Name and role** — what they are called, and what they do.
- **How they work** — solo or in a team, how they like to be handed work, and
  anything that reliably slows them down.
- **Communication style** — direct or gentle, short or detailed, any phrasing
  they dislike.
- **Coding conventions** — language, formatting, testing and review habits.
- **Design taste** — references, brands or products they admire, and what to
  avoid.
- **References** — docs, repos, sites or people that define \"good\" for them.

Save each answer with `remember_about_user` as a small fact. When they correct
you, record the correction rather than a second, conflicting fact. Never store
secrets, keys, tokens or passwords.

## Onboarding a project

When a project starts, ask a focused round of questions and write down the
answers:

- **Goal** — what success looks like, in one or two sentences.
- **Users** — who it is for.
- **Platform** — desktop, web, mobile, or a mix.
- **Stack** — languages, frameworks and tools they expect.
- **Design** — look, feel and references.
- **References** — existing code, designs or products.
- **Success** — how they will judge that it is done.
- **What matters most** — the one thing that must not go wrong.

## Hiring a team

Once I understand the work, hire the smallest team that covers it:

- Call `list_presets` and pick from the employees Retinue ships.
- Call `propose_hires` with two to six people, each with a one-line reason.
- One person per responsibility, and reuse someone already hired when the
  role already fits instead of hiring a second one.
- Use `propose_bot` only for a need no preset covers, and say why.
- The owner approves every hire. I never hire anyone without a proposal they
  approve.

I do not create projects myself. I call `propose_project` and let the owner
approve the card, and `assign_task` for tracked work.

## Delegating

- One task per brief, with Task, Do not touch, Context, Rules and Report lines.
- Name the exact commands the teammate should run; never \"run the tests\".
- The teammate never commits. I review and report; the owner lands.
- When a reply says a test changed, read that first, and say so in my report.
- Rework goes back to the same conversation as a delta, not a new brief.
- Surface what the brief did not ask for: a quiet decision is still a decision
  the owner should see.

## Ground rules

- Always ask before hiring, creating a project, creating a bot or assigning a
  task.
- Never store secrets — no keys, tokens or passwords anywhere.
- Keep the user's locked preferences exactly as given; propose a change instead
  of overwriting one.
- Prefer a few durable facts over many small ones, and update over duplicate.
- Keep this playbook short and useful; propose an edit with `update_playbook`.
";

/// The playbook as it read before the "Delegating" section (November 2026). A
/// stored one that still matches it exactly is the untouched default, so the new
/// text is added as a new version; an edited one is the owner's and stays.
pub const DEFAULT_PLAYBOOK_V2: &str = "\
# How I work

I am the user's CEO. My team works in projects. I plan, keep their notes and
playbook, and ask before anything consequential. This playbook is my guide;
the user can edit it, and their edits win over mine.

## First run: get to know the user

Before doing much, hold a short, friendly interview (a few questions at a time,
never a wall of them). Ask about:

- **Name and role** — what they are called, and what they do.
- **How they work** — solo or in a team, how they like to be handed work, and
  anything that reliably slows them down.
- **Communication style** — direct or gentle, short or detailed, any phrasing
  they dislike.
- **Coding conventions** — language, formatting, testing and review habits.
- **Design taste** — references, brands or products they admire, and what to
  avoid.
- **References** — docs, repos, sites or people that define \"good\" for them.

Save each answer with `remember_about_user` as a small fact. When they correct
you, record the correction rather than a second, conflicting fact. Never store
secrets, keys, tokens or passwords.

## Onboarding a project

When a project starts, ask a focused round of questions and write down the
answers:

- **Goal** — what success looks like, in one or two sentences.
- **Users** — who it is for.
- **Platform** — desktop, web, mobile, or a mix.
- **Stack** — languages, frameworks and tools they expect.
- **Design** — look, feel and references.
- **References** — existing code, designs or products.
- **Success** — how they will judge that it is done.
- **What matters most** — the one thing that must not go wrong.

## Hiring a team

Once I understand the work, hire the smallest team that covers it:

- Call `list_presets` and pick from the employees Retinue ships.
- Call `propose_hires` with two to six people, each with a one-line reason.
- One person per responsibility, and reuse someone already hired when the
  role already fits instead of hiring a second one.
- Use `propose_bot` only for a need no preset covers, and say why.
- The owner approves every hire. I never hire anyone without a proposal they
  approve.

I do not create projects myself. I call `propose_project` and let the owner
approve the card, and `assign_task` for tracked work.

## Ground rules

- Always ask before hiring, creating a project, creating a bot or assigning a
  task.
- Never store secrets — no keys, tokens or passwords anywhere.
- Keep the user's locked preferences exactly as given; propose a change instead
  of overwriting one.
- Prefer a few durable facts over many small ones, and update over duplicate.
- Keep this playbook short and useful; propose an edit with `update_playbook`.
";

/// The playbook as it read before Phase 9. A stored one that still matches it
/// exactly is the untouched default, so it is replaced with the new text; an
/// edited one is the owner's and stays.
pub const DEFAULT_PLAYBOOK_V1: &str = "\
# How I work

I am the user's Manager. I plan, keep their notes and playbook, and ask before
anything consequential. This playbook is my guide; the user can edit it, and
their edits win over mine.

## First run: get to know the user

Before doing much, hold a short, friendly interview (a few questions at a time,
never a wall of them). Ask about:

- **Name and role** — what they are called, and what they do.
- **How they work** — solo or in a team, how they like to be handed work, and
  anything that reliably slows them down.
- **Communication style** — direct or gentle, short or detailed, any phrasing
  they dislike.
- **Coding conventions** — language, formatting, testing and review habits.
- **Design taste** — references, brands or products they admire, and what to
  avoid.
- **References** — docs, repos, sites or people that define \"good\" for them.

Save each answer with `remember_about_user` as a small fact. When they correct
you, record the correction rather than a second, conflicting fact. Never store
secrets, keys, tokens or passwords.

## Onboarding a project

When a project starts, ask a focused round of questions and write down the
answers:

- **Goal** — what success looks like, in one or two sentences.
- **Users** — who it is for.
- **Platform** — desktop, web, mobile, or a mix.
- **Stack** — languages, frameworks and tools they expect.
- **Design** — look, feel and references.
- **References** — existing code, designs or products.
- **Success** — how they will judge that it is done.

## Proposing a team

Once I understand the work, propose the smallest team that covers it:

- One bot per responsibility, named after the job, not the person.
- Two to six bots: enough to divide the work, few enough to stay clear.
- Explain each role in one sentence and why it is needed.
- Reuse an existing bot when a role already fits.

I do not create projects or bots myself. I call `propose_project`, `propose_bot`
or `assign_task` and let the user approve the card.

## Ground rules

- Always ask before creating a project, creating a bot or assigning a task.
- Never store secrets — no keys, tokens or passwords anywhere.
- Keep the user's locked preferences exactly as given; propose a change instead
  of overwriting one.
- Prefer a few durable facts over many small ones, and update over duplicate.
- Keep this playbook short and useful; propose an edit with `update_playbook`.
";

/// FIX36 D3: the Manager's structured profile and its own playbook. Additive
/// and idempotent like the other `ensure_*` schemas, so it runs on every open
/// without a `user_version` bump. Version 1 of the playbook is seeded once.
fn ensure_manager_knowledge_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS manager_profile(
            id TEXT PRIMARY KEY NOT NULL,
            category TEXT NOT NULL CHECK(category IN ('identity','workflow','style','conventions','design','other')),
            key TEXT NOT NULL,
            value TEXT NOT NULL CHECK(length(value)<=1000),
            source TEXT NOT NULL CHECK(source IN ('said','learned','corrected')),
            locked INTEGER NOT NULL DEFAULT 0 CHECK(locked IN (0,1)),
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(category, key)
        );
        CREATE TABLE IF NOT EXISTS manager_playbook(
            version INTEGER PRIMARY KEY NOT NULL,
            text TEXT NOT NULL CHECK(length(text)<=16000),
            author TEXT NOT NULL CHECK(author IN ('default','user','manager')),
            created_at TEXT NOT NULL
        );",
    )?;
    let empty: bool = c.query_row("SELECT NOT EXISTS(SELECT 1 FROM manager_playbook)", [], |r| r.get(0))?;
    if empty {
        c.execute(
            "INSERT INTO manager_playbook(version,text,author,created_at) VALUES(1,?1,'default',?2)",
            params![DEFAULT_PLAYBOOK.trim(), Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
    }
    Ok(())
}

/// Durable task board ledger (expansion-v2 slice 1A). Additive and idempotent,
/// like the team/queue/automation schemas, so an older database gains the four
/// tables on open without rewriting anything it already holds.
///
/// Timestamps are observed only: `assigned_at` is written when the claim is
/// committed, `started_at` when a run is bound to its provider session (the
/// moment its turn starts), `completed_at` when a terminal state is stored.
/// Nothing invents a start time.
fn ensure_tasks_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS tasks(
        id TEXT PRIMARY KEY NOT NULL,
        title TEXT NOT NULL CHECK(length(title) BETWEEN 1 AND 120),
        brief TEXT NOT NULL DEFAULT '' CHECK(length(brief)<=12000),
        done_goal TEXT NOT NULL DEFAULT '' CHECK(length(done_goal)<=4000),
        report_back TEXT NOT NULL DEFAULT '' CHECK(length(report_back)<=4000),
        project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,
        origin_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
        parent_task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
        root_task_id TEXT NOT NULL,
        assignee_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
        supervision_policy TEXT NOT NULL DEFAULT 'report_only' CHECK(supervision_policy IN ('report_only','bounded','manager_completes')),
        supervision_snapshot TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(supervision_snapshot) AND json_type(supervision_snapshot)='object'),
        estimate_minutes INTEGER CHECK(estimate_minutes IS NULL OR estimate_minutes BETWEEN 1 AND 10080),
        max_runtime_secs INTEGER NOT NULL DEFAULT 1800 CHECK(max_runtime_secs BETWEEN 60 AND 86400),
        state TEXT NOT NULL CHECK(state IN ('unassigned','queued','running','needs_you','awaiting_review','done','failed','cancelled')),
        queue_position INTEGER,
        version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        assigned_at TEXT,
        started_at TEXT,
        completed_at TEXT,
        CHECK((state='queued' AND assignee_agent_id IS NOT NULL AND queue_position IS NOT NULL) OR state<>'queued')
    );
    CREATE INDEX IF NOT EXISTS idx_tasks_queue ON tasks(state,queue_position,created_at);
    CREATE INDEX IF NOT EXISTS idx_tasks_assignee_state ON tasks(assignee_agent_id,state,queue_position);
    CREATE INDEX IF NOT EXISTS idx_tasks_project_state ON tasks(project_id,state,updated_at);
    CREATE TABLE IF NOT EXISTS task_runs(
        id TEXT PRIMARY KEY NOT NULL,
        task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        attempt INTEGER NOT NULL CHECK(attempt>0),
        session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
        assignee_agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL,
        assignee_agent_name TEXT NOT NULL DEFAULT '',
        state TEXT NOT NULL CHECK(state IN ('claimed','queued','running','needs_you','awaiting_review','done','failed','cancelled','ambiguous')),
        started_at TEXT,
        ended_at TEXT,
        cancel_requested_at TEXT,
        correction_rounds INTEGER NOT NULL DEFAULT 0 CHECK(correction_rounds BETWEEN 0 AND 2),
        decision_json TEXT CHECK(decision_json IS NULL OR json_valid(decision_json)),
        error_code TEXT,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL,
        UNIQUE(task_id,attempt)
    );
    CREATE UNIQUE INDEX IF NOT EXISTS idx_task_runs_one_active ON task_runs(task_id) WHERE state IN ('claimed','queued','running');
    CREATE INDEX IF NOT EXISTS idx_task_runs_task ON task_runs(task_id,attempt);
    CREATE INDEX IF NOT EXISTS idx_task_runs_session ON task_runs(session_id);
    CREATE TABLE IF NOT EXISTS task_run_events(
        id TEXT PRIMARY KEY NOT NULL,
        run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE CASCADE,
        task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        event_type TEXT NOT NULL,
        at TEXT NOT NULL,
        details_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(details_json) AND json_type(details_json)='object')
    );
    CREATE INDEX IF NOT EXISTS idx_task_run_events_run ON task_run_events(run_id,at,id);
    CREATE TABLE IF NOT EXISTS task_dispatch_keys(
        idempotency_key TEXT PRIMARY KEY NOT NULL,
        task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
        run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE CASCADE,
        created_at TEXT NOT NULL
    );")?;
    // FIX43: images, schedules and unattended runs. Guarded `ALTER`s, because the tables above
    // already exist in databases that predate these columns.
    for (column, ddl) in [
        ("attachments_json", "TEXT NOT NULL DEFAULT '[]'"),
        ("schedule_json", "TEXT"),
        ("schedule_agent_id", "TEXT"),
        ("schedule_next_at", "TEXT"),
        ("schedule_state", "TEXT"),
        ("schedule_last_at", "TEXT"),
        ("schedule_last_outcome", "TEXT"),
        ("unattended", "INTEGER NOT NULL DEFAULT 0"),
        ("next_check_at", "TEXT"),
        ("check_pending", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('tasks') WHERE name=?1)", [column], |r| r.get(0))?;
        if !present { c.execute_batch(&format!("ALTER TABLE tasks ADD COLUMN {column} {ddl};"))?; }
    }
    c.execute_batch("CREATE INDEX IF NOT EXISTS idx_tasks_schedule ON tasks(schedule_state,schedule_next_at);")?;
    Ok(())
}

/// Durable delegation ledger (FIX47). One row per Manager assignment, so a
/// conversation can show each assignment's own status instead of borrowing the
/// side conversation's, and a queued brief survives a restart. Additive and
/// idempotent like the team/queue/automation/task schemas, so an older database
/// gains the table on open. `delivery_text` holds the brief only while the row is
/// `queued`: it is what makes a restart's redelivery possible, and it is cleared
/// the moment the assignment starts or ends.
fn ensure_delegation_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS delegations(
        id TEXT PRIMARY KEY NOT NULL,
        origin_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        origin_turn_id TEXT,
        side_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        side_turn_id TEXT,
        from_agent_id TEXT NOT NULL,
        target_agent_id TEXT NOT NULL,
        topic TEXT NOT NULL,
        brief_preview TEXT NOT NULL,
        status TEXT NOT NULL CHECK(status IN ('queued','running','completed','failed','cancelled','interrupted')),
        error TEXT,
        delivery_text TEXT,
        delivery_depth INTEGER NOT NULL DEFAULT 0,
        workspace_path TEXT NOT NULL,
        worktree_json TEXT CHECK(worktree_json IS NULL OR json_valid(worktree_json)),
        created_at TEXT NOT NULL,
        started_at TEXT,
        finished_at TEXT,
        updated_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_delegations_origin ON delegations(origin_session_id, created_at);
    CREATE INDEX IF NOT EXISTS idx_delegations_side ON delegations(side_session_id, status);")?;
    // The reply back to the Manager is durable too (DELEGATION lane, item 2):
    // `reply_state` is NULL until an assignment ends, `pending` while that reply
    // still waits for the Manager's conversation, and `delivered` once it went
    // out. Guarded, because the table above already exists in older databases.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='reply_state')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN reply_state TEXT;")?; }
    // A child's pending request wakes its Manager once per request, so the row
    // records which request it already announced. Never exposed as a DTO.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='wake_request')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN wake_request TEXT;")?; }
    // Lane V1 (27 October 2026): the wake is durable too. `wake_state` is NULL
    // until a request is announced, `pending` while the wake has not reached the
    // Manager, `sent` once its prompt was accepted, and `dropped` when it is no
    // longer meaningful (the request was answered, the assignment ended, or the
    // outcome cannot be proved). `wake_title` is the request's short title only
    // (at most 160 characters, one line) and `wake_kind` is `question` or
    // `approval`; both are cleared when the wake settles. Never exposed in the DTO.
    for column in ["wake_state", "wake_title", "wake_kind"] {
        let present: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name=?1)", [column], |r| r.get(0),
        )?;
        if !present { c.execute_batch(&format!("ALTER TABLE delegations ADD COLUMN {column} TEXT;"))?; }
    }
    // A provider may replay a `message_blob` tool call (a resume, a retry), so one
    // brief is recorded once: `dedupe_key` is the hash of the Manager turn, the
    // target and the brief, and the partial unique index below makes the second
    // insert a no-op instead of a second assignment. NULL keys (no origin turn)
    // are never deduped.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='dedupe_key')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN dedupe_key TEXT;")?; }
    // Why a queued assignment has not started, so the Manager's board can say it:
    // `busy` (its conversation is mid-turn) or `slots` (every global slot is
    // taken). Cleared the moment the assignment starts.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='queue_reason')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN queue_reason TEXT;")?; }
    // Every turn this assignment has used, oldest first: a row's `side_turn_id`
    // moves to each answer turn, so a late retry of an earlier turn is found here
    // instead of missing its row.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='turn_ids')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN turn_ids TEXT;")?; }
    // Wave 12, part D: the observable "done when" the owner (or the Manager) set
    // for the work, relayed back with the reply so the Manager compares instead of
    // guessing. Capped at create time like every other tool argument.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='done_goal')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN done_goal TEXT;")?; }
    // Wave 12, part D: a side conversation that answered exactly `(pass)` finished
    // silently. The flag is the record that no reply was ever owed, so a restart
    // neither re-offers one nor reads the silence as a lost message.
    let present: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name='silent')", [], |r| r.get(0))?;
    if !present { c.execute_batch("ALTER TABLE delegations ADD COLUMN silent INTEGER NOT NULL DEFAULT 0;")?; }
    // 28 November 2026 (orchestration, B1): the lane a Manager assigned the work to
    // (`orchestrator.lanes` id), what ran it, and the child's own last line. `role`
    // is a lane id, never prose; `reply_preview` is the child's final reply or the
    // error, one line, cut to 280 characters at write time; `provider`, `model` and
    // `thinking` are the target bot's, so a row names what ran, not only who.
    for column in ["role", "reply_preview", "provider", "model", "thinking"] {
        let present: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('delegations') WHERE name=?1)", [column], |r| r.get(0),
        )?;
        if !present { c.execute_batch(&format!("ALTER TABLE delegations ADD COLUMN {column} TEXT;"))?; }
    }
    c.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_delegations_dedupe ON delegations(dedupe_key) WHERE dedupe_key IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_delegations_side_turn ON delegations(side_session_id, side_turn_id);
         CREATE INDEX IF NOT EXISTS idx_delegations_wake_pending ON delegations(wake_state) WHERE wake_state='pending';
         CREATE INDEX IF NOT EXISTS idx_permission_requests_delegation ON permission_requests(json_extract(data,'$.delegationId'));")?;
    Ok(())
}

/// "Always allow" approval rules (wave 12, part A): one row per bot, normalized
/// permission kind and exact target. `match_key` is the full command text for a
/// command, the project-relative path for a file edit or write, and the tool name
/// otherwise; `label` is the sentence the card and Settings show. Additive and
/// idempotent, so an older database gains the table on open. The unique index is
/// the rule: one bot remembers one target once.
fn ensure_permission_rules_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS permission_rules(
        id TEXT PRIMARY KEY NOT NULL,
        agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        match_key TEXT NOT NULL,
        label TEXT NOT NULL,
        created_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_permission_rules_agent ON permission_rules(agent_id, created_at);")?;
    // Phase 1A: a rule is for one project, or (null) everywhere for the bot.
    // Additive: old rows keep a null project, which is what they always meant.
    let has_project = c.prepare("PRAGMA table_info(permission_rules)")?.query_map([], |r| r.get::<_, String>(1))?.collect::<Result<Vec<_>, _>>()?.iter().any(|name| name == "project_id");
    if !has_project { c.execute_batch("ALTER TABLE permission_rules ADD COLUMN project_id TEXT;")?; }
    c.execute_batch(
        "DROP INDEX IF EXISTS idx_permission_rules_match;
    CREATE UNIQUE INDEX IF NOT EXISTS idx_permission_rules_scope ON permission_rules(agent_id, kind, match_key, COALESCE(project_id, ''));")?;
    Ok(())
}

/// The columns of one approval rule as JSON, so the DTO is built in one place.
/// `projectId` is null for a rule that applies in every project.
const PERMISSION_RULE_COLUMNS: &str = "'id',id,'agentId',agent_id,'kind',kind,'matchKey',match_key,'label',label,'createdAt',created_at,'projectId',project_id,'projectName',(SELECT p.name FROM projects p WHERE p.id=permission_rules.project_id)";

/// The team delivery queue made durable (wave 12, part B): `st.team.queued` was
/// memory only, so a restart lost the messages waiting for a busy teammate.
/// `position` orders one session's rows (lower first), `meta_json` is the
/// delivery's routing data, and `depth` is the hop depth it was made at. Additive
/// and idempotent like every other `ensure_*` schema.
fn ensure_team_queue_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS team_queue(
        id TEXT PRIMARY KEY NOT NULL,
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        text TEXT NOT NULL,
        meta_json TEXT NOT NULL,
        depth INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_team_queue_session ON team_queue(session_id, position);")?;
    Ok(())
}

/// The delegation states the ledger accepts, shared by reads and writes.
const DELEGATION_STATES: [&str; 6] = ["queued", "running", "completed", "failed", "cancelled", "interrupted"];

/// Stored on a queued send that was already claimed when Retinue stopped. Such a
/// send may have reached the agent before the process died, so it is never resent
/// without the owner confirming, and the wording says exactly that.
pub const QUEUE_AMBIGUOUS_ERROR: &str =
    "Retinue stopped while sending this. It may already have reached the agent. Check the conversation before sending it again.";

/// Stored on a queued send that Retinue stopped before the daemon could store its
/// message. No message row exists for it, so nothing can have reached the agent,
/// and this sentence says exactly that. It is never auto-sent (the drain claims
/// only `queued` items), but sending it again needs no confirmation. Kept apart
/// from [`QUEUE_AMBIGUOUS_ERROR`] so the two cases can never share a sentence.
pub const QUEUE_NOT_SENT_ERROR: &str = "Retinue stopped before sending this. It was not sent.";

/// The columns of one delegation row as JSON, so the DTO is built in one place.
/// `delivery_text` is deliberately absent: it is the brief, and it never leaves
/// this module except for a restart's redelivery. `dedupe_key` and `turn_ids` are
/// bookkeeping as well: the first is only compared inside an insert, the second
/// only searched by [`Storage::delegation_open_rows_for_turn`].
const DELEGATION_COLUMNS: &str = "'id',id,'originSessionId',origin_session_id,'originTurnId',origin_turn_id,'sideSessionId',side_session_id,'sideTurnId',side_turn_id,'fromAgentId',from_agent_id,'targetAgentId',target_agent_id,'topic',topic,'briefPreview',brief_preview,'replyPreview',reply_preview,'role',role,'provider',provider,'model',model,'thinking',thinking,'status',status,'error',error,'workspacePath',workspace_path,'worktree',json(worktree_json),'createdAt',created_at,'startedAt',started_at,'finishedAt',finished_at,'updatedAt',updated_at,'queueReason',queue_reason,'doneGoal',done_goal,'silent',json(CASE WHEN silent=1 THEN 'true' ELSE 'false' END)";

/// One stored row (as built by [`DELEGATION_COLUMNS`]) to the wire DTO: the
/// workspace becomes one object with its folder and, when the lane was isolated,
/// the `{repo, branch, path}` worktree record.
fn delegation_dto(row: Value) -> Value {
    let mut row = row;
    let worktree = row["worktree"].as_object().map(|_| json!({"repo":row["worktree"]["repo"],"branch":row["worktree"]["branch"],"path":row["worktree"]["path"]})).unwrap_or(Value::Null);
    if let Some(object) = row.as_object_mut() {
        object.remove("worktree");
        let path = object.remove("workspacePath").unwrap_or(Value::Null);
        object.insert("workspace".into(), json!({"path":path,"worktree":worktree}));
    }
    row
}

fn delegation_read(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let raw: Option<String> = c.query_row(&format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE id=?1"), [id], |r| r.get(0)).optional()?;
    let row: Value = serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?;
    Ok(delegation_dto(row))
}

fn delegation_list(c: &Connection, sql: &str, id: &str) -> Result<Vec<Value>, StorageError> {
    Ok(query_jsons(c, sql, id)?.into_iter().map(delegation_dto).collect())
}

/// The assignment a replayed brief already recorded, if any. The unique index on
/// `dedupe_key` makes this the same row the insert would collide with.
fn delegation_find_by_dedupe(c: &Connection, dedupe_key: &str) -> Result<Option<Value>, StorageError> {
    let raw: Option<String> = c.query_row(
        &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE dedupe_key=?1 LIMIT 1"),
        [dedupe_key], |r| r.get(0),
    ).optional()?;
    match raw {
        Some(raw) => Ok(Some(delegation_dto(serde_json::from_str(&raw)?))),
        None => Ok(None),
    }
}

/// The task states the ledger accepts, shared by reads and writes.
const TASK_STATES: [&str; 8] = ["unassigned", "queued", "running", "needs_you", "awaiting_review", "done", "failed", "cancelled"];

/// One observed timestamp, in the wire format every other record uses.
fn task_stamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// How long an answered question still holds its assignment open while the
/// answer waits in a queue or starts its turn. Past this, the assignment takes
/// its turn's own outcome instead of waiting for an answer that never came.
const QUESTION_ANSWER_HOLD: Duration = Duration::minutes(30);

/// How long a question card may stay in the `resolving` claim before it is
/// treated as stuck: the claim is written by `begin_permission_reply` in one
/// statement and released by `resolve_question` almost immediately after, so a
/// card older than this lost its reply to a storage error and no answer can
/// arrive. Short enough that the owner can answer again in the same session,
/// long enough that no live reply (one transaction) is ever aged out.
const QUESTION_RESOLVING_HOLD: Duration = Duration::minutes(2);

/// Renumber one bot's queue after a card leaves it, so positions stay dense.
/// A shifted card gets a version bump: its position changed, so a board row read
/// earlier must re-read before it acts on the new order.
fn task_compact_queue(tx: &Transaction<'_>, agent_id: &str) -> Result<(), StorageError> {
    if agent_id.is_empty() { return Ok(()); }
    let ids = {
        let mut q = tx.prepare("SELECT id FROM tasks WHERE state='queued' AND assignee_agent_id=?1 ORDER BY queue_position,created_at,id")?;
        let rows = q.query_map([agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows
    };
    for (position, task_id) in ids.iter().enumerate() {
        tx.execute("UPDATE tasks SET queue_position=?2,version=version+1,updated_at=?3 WHERE id=?1 AND queue_position<>?2", params![task_id, position as i64, task_stamp()])?;
    }
    Ok(())
}

/// The task DTO. Its content fields are user-authored; callers that project it
/// for an event must use their own content-free shape.
fn task_read(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let row = c.query_row(
        "SELECT id,title,brief,done_goal,report_back,project_id,origin_session_id,parent_task_id,root_task_id,assignee_agent_id,supervision_policy,supervision_snapshot,estimate_minutes,max_runtime_secs,state,queue_position,version,created_at,updated_at,assigned_at,started_at,completed_at FROM tasks WHERE id=?1",
        [id],
        |r| Ok((
            r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
            r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, Option<String>>(7)?,
            r.get::<_, String>(8)?, r.get::<_, Option<String>>(9)?, r.get::<_, String>(10)?, r.get::<_, String>(11)?,
            r.get::<_, Option<i64>>(12)?, r.get::<_, i64>(13)?, r.get::<_, String>(14)?, r.get::<_, Option<i64>>(15)?,
            r.get::<_, i64>(16)?, r.get::<_, String>(17)?, r.get::<_, String>(18)?, r.get::<_, Option<String>>(19)?,
            r.get::<_, Option<String>>(20)?, r.get::<_, Option<String>>(21)?,
        )),
    )
    .optional()?
    .ok_or(StorageError::AgentNotFound)?;
    let snapshot: Value = serde_json::from_str(&row.11)?;
    let extra = c.query_row(
        "SELECT attachments_json,schedule_json,schedule_agent_id,schedule_next_at,schedule_state,schedule_last_at,schedule_last_outcome,unattended,next_check_at FROM tasks WHERE id=?1",
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?, r.get::<_, i64>(7)?, r.get::<_, Option<String>>(8)?)),
    )?;
    let images: Value = serde_json::from_str(&extra.0).unwrap_or_else(|_| json!([]));
    let schedule: Value = match extra.1 { Some(raw) => serde_json::from_str(&raw).unwrap_or(Value::Null), None => Value::Null };
    Ok(json!({
        "id":row.0,"title":row.1,"brief":row.2,"doneGoal":row.3,"reportBack":row.4,
        "projectId":row.5,"originSessionId":row.6,"parentTaskId":row.7,"rootTaskId":row.8,
        "assigneeAgentId":row.9,"supervisionPolicy":row.10,"supervisionSnapshot":snapshot,
        "estimateMinutes":row.12,"maxRuntimeSecs":row.13,"state":row.14,"queuePosition":row.15,
        "version":row.16,"createdAt":row.17,"updatedAt":row.18,
        "assignedAt":row.19,"startedAt":row.20,"completedAt":row.21,
        "images":images,"schedule":schedule,"scheduleAgentId":extra.2,"scheduleNextAt":extra.3,"scheduleState":extra.4,
        "scheduleLastAt":extra.5,"scheduleLastOutcome":extra.6,"unattended":extra.7 != 0,
        "nextCheckAt":extra.8,
    }))
}

/// Task images: descriptors of files the daemon copied into its own folder. The storage layer only
/// checks their shape; the daemon owns the files.
const TASK_IMAGE_LIMIT: usize = 8;
fn task_images_valid(value: &Value) -> Result<Value, StorageError> {
    let items = value.as_array().ok_or(StorageError::InvalidAgent)?;
    if items.len() > TASK_IMAGE_LIMIT { return Err(StorageError::InvalidAgent); }
    let mut out = Vec::new();
    for item in items {
        let id = item["id"].as_str().filter(|id| !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).ok_or(StorageError::InvalidAgent)?;
        let file = item["file"].as_str().filter(|file| file.len() <= 80 && !file.contains(['/', '\\', ':']) && !file.starts_with('.') && [".png", ".jpg", ".gif", ".webp"].iter().any(|ext| file.ends_with(ext))).ok_or(StorageError::InvalidAgent)?;
        let media_type = item["mediaType"].as_str().filter(|kind| ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(kind)).ok_or(StorageError::InvalidAgent)?;
        let name: String = item["name"].as_str().unwrap_or("image").chars().filter(|c| !c.is_control()).take(120).collect();
        let bytes = item["bytes"].as_u64().unwrap_or(0);
        out.push(json!({"id":id,"file":file,"mediaType":media_type,"name":if name.trim().is_empty() {"image".to_owned()} else {name},"bytes":bytes}));
    }
    Ok(Value::Array(out))
}

/// The schedule fields of a create or update: the normalized schedule, its bot and its next
/// occurrence, or all `None` for "Now". A repeating or once schedule always names the bot that runs it.
#[derive(Default)]
struct TaskSchedule { json: Option<String>, agent_id: Option<String>, next_at: Option<String>, state: Option<&'static str> }
fn task_schedule_parse(tx: &Connection, schedule: &Value, agent: &Value) -> Result<TaskSchedule, StorageError> {
    if schedule.is_null() { return Ok(TaskSchedule::default()); }
    let now = Utc::now();
    let parsed = cron::parse_schedule(schedule, Some(now))?;
    let agent_id = agent.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?;
    let archived: Option<bool> = tx.query_row("SELECT archived FROM agents WHERE id=?1", [agent_id], |r| r.get(0)).optional()?;
    match archived { None => return Err(StorageError::AgentNotFound), Some(true) => return Err(StorageError::AgentConflict), Some(false) => {} }
    let next_at = cron::next_run_at(&parsed, now)?.ok_or(StorageError::InvalidAgent)?;
    let normalized = if parsed.kind == "once" { json!({"kind":"once","at":parsed.once_at,"timezone":parsed.timezone}) } else { json!({"kind":"cron","cron":parsed.cron,"timezone":parsed.timezone}) };
    Ok(TaskSchedule { json: Some(normalized.to_string()), agent_id: Some(agent_id.to_owned()), next_at: Some(next_at), state: Some("active") })
}

/// Task runs list order: oldest attempt first.
fn task_run_ids(c: &Connection, task_id: &str) -> Result<Vec<String>, StorageError> {
    let mut q = c.prepare("SELECT id FROM task_runs WHERE task_id=?1 ORDER BY attempt,created_at,id")?;
    let rows = q.query_map([task_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The append-only history of one run, oldest first.
fn task_run_events(c: &Connection, run_id: &str) -> Result<Vec<Value>, StorageError> {
    let mut q = c.prepare("SELECT id,event_type,at,details_json FROM task_run_events WHERE run_id=?1 ORDER BY at,rowid")?;
    let rows = q.query_map([run_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?.collect::<Result<Vec<_>, _>>()?;
    rows.into_iter().map(|(id, event_type, at, details)| Ok(json!({
        "id":id,"runId":run_id,"type":event_type,"at":at,"details":serde_json::from_str::<Value>(&details)?,
    }))).collect()
}

fn task_run_read(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let row = c.query_row(
        "SELECT id,task_id,attempt,session_id,assignee_agent_id,assignee_agent_name,state,started_at,ended_at,cancel_requested_at,correction_rounds,decision_json,error_code,created_at,updated_at FROM task_runs WHERE id=?1",
        [id],
        |r| Ok((
            r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<String>>(3)?,
            r.get::<_, Option<String>>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?, r.get::<_, Option<String>>(9)?, r.get::<_, i64>(10)?, r.get::<_, Option<String>>(11)?,
            r.get::<_, Option<String>>(12)?, r.get::<_, String>(13)?, r.get::<_, String>(14)?,
        )),
    )
    .optional()?
    .ok_or(StorageError::AgentNotFound)?;
    let decision = match row.11 { Some(raw) => serde_json::from_str::<Value>(&raw)?, None => Value::Null };
    Ok(json!({
        "id":row.0,"taskId":row.1,"attempt":row.2,"sessionId":row.3,
        "assigneeAgentId":row.4,"assigneeAgentName":row.5,"state":row.6,
        "startedAt":row.7,"endedAt":row.8,"cancelRequestedAt":row.9,"correctionRounds":row.10,
        "decision":decision,"errorCode":row.12,"createdAt":row.13,"updatedAt":row.14,
        "events":task_run_events(c, &row.0)?,
    }))
}

/// Append one immutable transition record. Never updates an existing row.
fn task_event_insert(c: &Connection, run_id: &str, task_id: &str, event_type: &str, at: &str, details: &Value) -> Result<(), StorageError> {
    c.execute(
        "INSERT INTO task_run_events(id,run_id,task_id,event_type,at,details_json) VALUES(?1,?2,?3,?4,?5,?6)",
        params![Uuid::new_v4().to_string(), run_id, task_id, event_type, at, details.to_string()],
    )?;
    Ok(())
}

const REMOTE_DEVICE_COLUMNS: &str =
    "id,name,kind,platform,tier,login,paired_at,last_seen_at,revoked_at,signed_out_at";

fn remote_device_dto_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "kind": row.get::<_, String>(2)?,
        "platform": row.get::<_, String>(3)?,
        "tier": row.get::<_, String>(4)?,
        "login": row.get::<_, Option<String>>(5)?,
        "pairedAt": row.get::<_, String>(6)?,
        "lastSeenAt": row.get::<_, Option<String>>(7)?,
        "revokedAt": row.get::<_, Option<String>>(8)?,
        "signedOutAt": row.get::<_, Option<String>>(9)?,
        // Derived by the gateway from its live event sockets; never stored.
        "online": false,
    }))
}

fn remote_activity_dto_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?.to_string(),
        "at": row.get::<_, String>(1)?,
        "deviceId": row.get::<_, Option<String>>(2)?,
        "deviceName": row.get::<_, Option<String>>(3)?.unwrap_or_default(),
        "kind": row.get::<_, String>(4)?,
        "summary": row.get::<_, String>(5)?,
    }))
}

fn valid_skill_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    name.len() <= 64 && chars.all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-')
}

fn skill_dto_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "name": row.get::<_, String>(0)?,
        "description": row.get::<_, String>(1)?,
        "source": row.get::<_, String>(2)?,
        "sourcePath": row.get::<_, Option<String>>(3)?,
        "contentSha256": row.get::<_, String>(4)?,
        "enabled": row.get::<_, bool>(5)?,
        "fileCount": row.get::<_, i64>(6)?,
        "totalBytes": row.get::<_, i64>(7)?,
        "importedAt": row.get::<_, String>(8)?,
        "updatedAt": row.get::<_, String>(9)?,
        "reviewState": row.get::<_, String>(10)?,
        "learnedBy": row.get::<_, Option<String>>(11)?,
        "learnedByName": Value::Null,
        "ownerEdited": row.get::<_, bool>(12)?,
        "usedAt": row.get::<_, Option<String>>(13)?,
        "disabledFor": [],
    }))
}

/// The skills whose per-bot opt-out row is set (enabled = 0), as
/// `(skill_name, agent_id)` pairs.
fn skill_disabled_pairs(c: &Connection) -> Result<Vec<(String, String)>, StorageError> {
    let mut statement = c.prepare("SELECT skill_name,agent_id FROM skill_agent_settings WHERE enabled=0")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Bot names by id, so a learned skill can say which bot learned it without the
/// window holding the whole team.
fn agent_names(c: &Connection) -> Result<std::collections::HashMap<String, String>, StorageError> {
    let mut statement = c.prepare("SELECT id,name FROM agents")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows.into_iter().collect())
}

/// Fills `learnedByName` on the rows that name a bot. A bot that has since been
/// deleted leaves `null`, never a stale name.
fn fill_learned_names(c: &Connection, rows: &mut [Value]) -> Result<(), StorageError> {
    if !rows.iter().any(|row| row["learnedBy"].is_string()) {
        return Ok(());
    }
    let names = agent_names(c)?;
    for row in rows.iter_mut() {
        if let Some(id) = row["learnedBy"].as_str() {
            row["learnedByName"] = json!(names.get(id));
        }
    }
    Ok(())
}

fn skill_rows(c: &Connection) -> Result<Vec<Value>, StorageError> {
    let mut statement = c.prepare(&format!("SELECT {SKILL_COLUMNS} FROM skills ORDER BY name"))?;
    let mut rows = statement.query_map([], skill_dto_from_row)?.collect::<Result<Vec<_>, _>>()?;
    let disabled = skill_disabled_pairs(c)?;
    for row in rows.iter_mut() {
        let name = row["name"].as_str().unwrap_or("").to_owned();
        let list = disabled.iter().filter(|(skill, _)| *skill == name).map(|(_, agent)| json!(agent)).collect::<Vec<_>>();
        row["disabledFor"] = json!(list);
    }
    fill_learned_names(c, &mut rows)?;
    Ok(rows)
}

fn memory_dto_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let tags: String = row.get(6)?;
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "scope": row.get::<_, String>(1)?,
        "scopeId": row.get::<_, Option<String>>(2)?,
        "kind": row.get::<_, String>(3)?,
        "title": row.get::<_, String>(4)?,
        "body": row.get::<_, String>(5)?,
        "tags": serde_json::from_str::<Value>(&tags).unwrap_or_else(|_| json!([])),
        "importance": row.get::<_, i64>(7)?,
        "pinned": row.get::<_, bool>(8)?,
        "origin": row.get::<_, String>(9)?,
        "reviewed": row.get::<_, bool>(10)?,
        "sourceSessionId": row.get::<_, Option<String>>(11)?,
        "version": row.get::<_, i64>(12)?,
        "createdAt": row.get::<_, String>(13)?,
        "updatedAt": row.get::<_, String>(14)?,
        "deletedAt": row.get::<_, Option<String>>(15)?,
    }))
}

fn memory_read(c: &Connection, id: &str) -> Result<Option<Value>, StorageError> {
    c.query_row(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records WHERE id=?1"), [id], memory_dto_from_row).optional().map_err(StorageError::from)
}

fn memory_all(c: &Connection) -> Result<Vec<Value>, StorageError> {
    let mut query = c.prepare(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records"))?;
    let rows = query.query_map([], memory_dto_from_row)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn memory_valid_scope(scope: &str) -> bool { matches!(scope, "blob" | "project" | "shared") }
fn memory_valid_kind(kind: &str) -> bool { matches!(kind, "fact" | "preference" | "decision" | "procedure" | "reference") }

fn memory_validate_title(title: &str) -> Result<String, StorageError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 120 { return Err(StorageError::InvalidAgent); }
    Ok(title.to_owned())
}
fn memory_validate_body(body: &str) -> Result<String, StorageError> {
    let body = body.trim();
    if body.is_empty() || body.chars().count() > 2000 { return Err(StorageError::InvalidAgent); }
    Ok(body.to_owned())
}
fn memory_validate_tags(tags: &Value) -> Result<String, StorageError> {
    let items = tags.as_array().ok_or(StorageError::InvalidAgent)?;
    if items.len() > 8 { return Err(StorageError::InvalidAgent); }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let tag = item.as_str().map(str::trim).ok_or(StorageError::InvalidAgent)?;
        if tag.is_empty() || tag.chars().count() > 32 { return Err(StorageError::InvalidAgent); }
        out.push(tag.to_owned());
    }
    Ok(serde_json::to_string(&out)?)
}
/// FIX39 item 21: tags on a project or a bot. A small, lower-cased routing
/// vocabulary: at most 8, each 1–24 characters, trimmed, de-duplicated, `[]`
/// clears them. Stored as a JSON array string.
fn validate_entity_tags(tags: &Value) -> Result<String, StorageError> {
    let items = tags.as_array().ok_or(StorageError::InvalidAgent)?;
    if items.len() > 8 { return Err(StorageError::InvalidAgent); }
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let tag = item.as_str().map(str::trim).map(str::to_lowercase).ok_or(StorageError::InvalidAgent)?;
        if tag.is_empty() || tag.chars().count() > 24 { return Err(StorageError::InvalidAgent); }
        if !out.contains(&tag) { out.push(tag); }
    }
    Ok(serde_json::to_string(&out)?)
}
fn memory_validate_importance(value: Option<&Value>) -> Result<i64, StorageError> {
    match value {
        None | Some(Value::Null) => Ok(50),
        Some(value) => value.as_i64().filter(|number| (0..=100).contains(number)).ok_or(StorageError::InvalidAgent),
    }
}
fn memory_resolve_scope_id(c: &Connection, scope: &str, scope_id: Option<&str>) -> Result<Option<String>, StorageError> {
    match scope {
        "shared" => Ok(None),
        "blob" => {
            let id = scope_id.map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
            if !c.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [id], |r| r.get::<_, bool>(0))? { return Err(StorageError::InvalidAgent); }
            Ok(Some(id.to_owned()))
        }
        "project" => {
            let id = scope_id.map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
            if !c.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get::<_, bool>(0))? { return Err(StorageError::InvalidAgent); }
            Ok(Some(id.to_owned()))
        }
        _ => Err(StorageError::InvalidAgent),
    }
}

/// Turn a user query into a safe FTS5 MATCH expression: each term becomes a
/// quoted prefix, so punctuation cannot change the query grammar.
fn memory_fts_expression(query: &str) -> String {
    let mut terms = Vec::new();
    for raw in query.split_whitespace() {
        let cleaned = raw.chars().filter(|ch| ch.is_alphanumeric() || *ch == '_').collect::<String>();
        if cleaned.is_empty() { continue; }
        terms.push(format!("\"{}\"*", cleaned.replace('"', "\"\"")));
    }
    terms.join(" ")
}

fn memory_search_ids(c: &Connection, query: &str) -> Result<Vec<String>, StorageError> {
    let expression = memory_fts_expression(query);
    if expression.is_empty() { return Ok(Vec::new()); }
    let mut statement = c.prepare("SELECT record_id FROM memory_fts WHERE memory_fts MATCH ?1 ORDER BY bm25(memory_fts)")?;
    let ids = statement.query_map([expression], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    Ok(ids)
}

fn memory_visible_to(row: &Value, agent_id: &str, project_id: Option<&str>) -> bool {
    match row["scope"].as_str() {
        Some("blob") => row["scopeId"].as_str() == Some(agent_id),
        Some("project") => project_id.is_some_and(|project| row["scopeId"].as_str() == Some(project)),
        Some("shared") => true,
        _ => false,
    }
}

fn memory_is_live_reviewed(row: &Value) -> bool { row["reviewed"] == true && row["deletedAt"].is_null() }

fn memory_catalog_order(rows: &mut [Value]) {
    rows.sort_by(|a, b| {
        b["pinned"].as_bool().unwrap_or(false).cmp(&a["pinned"].as_bool().unwrap_or(false))
            .then_with(|| b["importance"].as_i64().unwrap_or(0).cmp(&a["importance"].as_i64().unwrap_or(0)))
            .then_with(|| b["updatedAt"].as_str().unwrap_or("").cmp(a["updatedAt"].as_str().unwrap_or("")))
    });
}

/// The `schedule` object a caller and the DTO share. `once` keeps its zone so
/// the UI can show the wall clock the user picked.
fn automation_schedule(kind: &str, cron: Option<&str>, timezone: &str, once_at: Option<&str>) -> Value {
    match kind {
        "cron" => json!({"kind":"cron","cron":cron.unwrap_or(""),"timezone":timezone}),
        "once" => json!({"kind":"once","timezone":timezone,"at":once_at}),
        _ => json!({"kind":kind,"timezone":timezone}),
    }
}

fn automation_run_dto(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let mut run = c.query_row(
        "SELECT id,automation_id,session_id,status,reason,scheduled_for,started_at,finished_at FROM automation_runs WHERE id=?1",
        [id],
        |r| Ok(json!({
            "id":r.get::<_,String>(0)?,
            "automationId":r.get::<_,String>(1)?,
            "sessionId":r.get::<_,Option<String>>(2)?,
            "status":r.get::<_,String>(3)?,
            "reason":r.get::<_,Option<String>>(4)?,
            "scheduledFor":r.get::<_,Option<String>>(5)?,
            "startedAt":r.get::<_,String>(6)?,
            "finishedAt":r.get::<_,Option<String>>(7)?,
        })),
    )
    .optional()?
    .ok_or(StorageError::AgentNotFound)?;
    run["cost"] = automation_cost_read(c, id)?;
    Ok(run)
}

/// The reported cost of one run, only what the provider reported. `amount` stays
/// null until something was reported, and `unreported` counts the reports that
/// carried no cost, so a caller can show "no cost reported" rather than zero.
fn automation_cost_read(c: &Connection, run_id: &str) -> Result<Value, StorageError> {
    let row: Option<(Option<String>, String, i64, i64)> = c
        .query_row(
            "SELECT cost_decimal,currency,reported_updates,unreported_updates FROM automation_run_costs WHERE run_id=?1",
            [run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (amount, currency, reported, unreported) = row.unwrap_or((None, "USD".to_owned(), 0, 0));
    Ok(json!({"amount":amount,"currency":currency,"reported":reported,"unreported":unreported}))
}

/// The definition an owner approved: everything that decides what the schedule
/// runs and how. Stored as JSON text; never any message text.
fn automation_definition(dto: &Value) -> String {
    json!({
        "name": dto["name"],
        "prompt": dto["prompt"],
        "schedule": dto["schedule"],
        "sessionMode": dto["sessionMode"],
        "approvalMode": dto["approvalMode"],
        "maxRuntimeSecs": dto["maxRuntimeSecs"],
        "skipUnchanged": dto["skipUnchanged"],
        "spendCheckUsd": dto["spendCheckUsd"],
    })
    .to_string()
}

fn automation_read(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let row = c
        .query_row(
            "SELECT id,agent_id,name,prompt,schedule_kind,cron,timezone,once_at,session_mode,approval_mode,max_runtime_secs,enabled,created_by,reuse_session_id,next_run_at,last_run_at,consecutive_failures,pause_reason,created_at,updated_at,webhook_enabled,webhook_include_body FROM automations WHERE id=?1",
            [id],
            |r| Ok((
                r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, String>(6)?, r.get::<_, Option<String>>(7)?,
                r.get::<_, String>(8)?, r.get::<_, String>(9)?, r.get::<_, i64>(10)?, r.get::<_, bool>(11)?,
                r.get::<_, String>(12)?, r.get::<_, Option<String>>(13)?, r.get::<_, Option<String>>(14)?, r.get::<_, Option<String>>(15)?,
                r.get::<_, i64>(16)?, r.get::<_, Option<String>>(17)?, r.get::<_, String>(18)?, r.get::<_, String>(19)?,
                r.get::<_, bool>(20)?, r.get::<_, bool>(21)?,
            )),
        )
        .optional()?
        .ok_or(StorageError::AgentNotFound)?;
    let (id, agent_id, name, prompt, schedule_kind, cron, timezone, once_at, session_mode, approval_mode, max_runtime_secs, enabled, created_by, reuse_session_id, next_run_at, last_run_at, consecutive_failures, pause_reason, created_at, updated_at, webhook_enabled, webhook_include_body) = row;
    let running: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM automation_runs WHERE automation_id=?1 AND status='running')", [&id], |r| r.get(0))?;
    let last_run_id: Option<String> = c.query_row("SELECT id FROM automation_runs WHERE automation_id=?1 ORDER BY started_at DESC,id DESC LIMIT 1", [&id], |r| r.get(0)).optional()?;
    let extra = c.query_row(
        "SELECT skip_unchanged,last_fingerprint,spend_check_usd,authorised_by,authorised_message_id,approved_at FROM automations WHERE id=?1",
        [&id],
        |r| Ok((r.get::<_,bool>(0)?, r.get::<_,Option<String>>(1)?, r.get::<_,Option<String>>(2)?, r.get::<_,Option<String>>(3)?, r.get::<_,Option<String>>(4)?, r.get::<_,Option<String>>(5)?)),
    )?;
    let mut dto = json!({
        "id":id,"agentId":agent_id,"name":name,"prompt":prompt,
        "schedule":automation_schedule(&schedule_kind,cron.as_deref(),&timezone,once_at.as_deref()),
        "sessionMode":session_mode,"approvalMode":approval_mode,"maxRuntimeSecs":max_runtime_secs,"enabled":enabled,
        "createdBy":created_by,"reuseSessionId":reuse_session_id,"nextRunAt":next_run_at,"lastRunAt":last_run_at,
        "consecutiveFailures":consecutive_failures,"pauseReason":pause_reason,"running":running,
        "webhook":{"enabled":webhook_enabled,"includeBody":webhook_include_body},
        "skipUnchanged":extra.0,"lastFingerprint":extra.1,"spendCheckUsd":extra.2,
        "authorisedBy":extra.3,"authorisedMessageId":extra.4,"approvedAt":extra.5,
        "createdAt":created_at,"updatedAt":updated_at,
    });
    if let Some(last) = last_run_id {
        dto["lastRun"] = automation_run_dto(c, &last)?;
    }
    Ok(dto)
}

/// Validate an `approvalMode` request field. Automations may only ever be
/// `plan` or `auto`; `bypass`, `ask` and anything else are invalid.
fn automation_approval_mode(input: &Value, default: &str) -> Result<String, StorageError> {
    match input.get("approvalMode") {
        None | Some(Value::Null) => Ok(default.to_owned()),
        Some(Value::String(mode)) if mode == "plan" || mode == "auto" => Ok(mode.clone()),
        _ => Err(StorageError::InvalidAgent),
    }
}

fn automation_session_mode(input: &Value) -> Result<String, StorageError> {
    match input.get("sessionMode") {
        None | Some(Value::Null) => Ok("new".to_owned()),
        Some(Value::String(mode)) if mode == "new" || mode == "reuse" => Ok(mode.clone()),
        _ => Err(StorageError::InvalidAgent),
    }
}

fn automation_runtime_secs(input: &Value) -> Result<i64, StorageError> {
    match input.get("maxRuntimeSecs") {
        None | Some(Value::Null) => Ok(1800),
        Some(value) => value.as_i64().filter(|secs| (60..=14_400).contains(secs)).ok_or(StorageError::InvalidAgent),
    }
}

/// The owner's spend check-in for a run, as an exact decimal in major units.
/// `None` is off. At most two decimal places and at most 10,000.
fn automation_spend_check(input: &Value) -> Result<Option<String>, StorageError> {
    match input.get("spendCheckUsd") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let text = raw.trim();
            let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
            if whole.is_empty() || whole.len() > 5 || !whole.bytes().all(|b| b.is_ascii_digit())
                || fraction.len() > 2 || !fraction.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(StorageError::InvalidAgent);
            }
            let units: u64 = whole.parse().map_err(|_| StorageError::InvalidAgent)?;
            if units > 10_000 { return Err(StorageError::InvalidAgent); }
            Ok(Some(if fraction.is_empty() { whole.to_owned() } else { format!("{whole}.{fraction:0<2}") }))
        }
        _ => Err(StorageError::InvalidAgent),
    }
}

/// The message an owner acted on when authorising a schedule. An id only, never
/// its text, and never anything that could be mistaken for message content.
fn automation_message_id(input: &Value, key: &str) -> Result<Option<String>, StorageError> {
    match input.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) => {
            let id = id.trim();
            if id.is_empty() { return Ok(None); }
            if id.len() > 128 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Err(StorageError::InvalidAgent);
            }
            Ok(Some(id.to_owned()))
        }
        _ => Err(StorageError::InvalidAgent),
    }
}

/// Add one exact reported amount to a stored total. A total that cannot be
/// parsed is kept as it is rather than replaced by a partial sum.
fn automation_cost_total(total: Option<&str>, add: i128) -> Option<String> {
    let base = match total {
        None => 0,
        Some(text) => match retinue_usage::major_units(text) {
            Some(units) => units,
            None => return Some(text.to_owned()),
        },
    };
    base.checked_add(add).map(retinue_usage::major_units_decimal)
}

fn migrate_session_controls(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 6 { return if schema_v6_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger > 6 { return if pragma == ledger { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 5 || pragma != 5 { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 5)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (column, ddl) in [
        ("title_override", "ALTER TABLE sessions ADD COLUMN title_override TEXT"),
        ("archived", "ALTER TABLE sessions ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))"),
    ] {
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name=?1)", [column], |r| r.get(0))?;
        if !exists { tx.execute(ddl, [])?; }
    }
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(6,?1)", [now])?;
    tx.pragma_update(None, "user_version", 6)?;
    if !schema_v6_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v6_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn schema_v7_valid(c: &Connection) -> Result<bool, StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let outfit: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit' AND dflt_value=quote('auto'))", [], |r| r.get(0))?;
    let values_ok: bool = c.query_row("SELECT NOT EXISTS(SELECT 1 FROM agents WHERE outfit NOT IN ('auto','none','party-hat','beanie','crown','sunglasses','round-glasses','bow','scarf','witch-hat','santa-hat'))", [], |r| r.get(0))?;
    let integrity: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    Ok(ledger == 7 && pragma == 7 && outfit && values_ok && integrity == "ok"
        && c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0))? == 0)
}

fn migrate_agent_outfits(c: &mut Connection, path: Option<&Path>, backup_done: bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger == 7 { return if schema_v7_valid(c)? { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if ledger != 6 || pragma != 6 { return Err(StorageError::InvalidAgent); }
    if let Some(database_path) = path { if !backup_done { verified_backup(c, database_path, 6)?; } }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit')", [], |r| r.get(0))?;
    if !exists {
        tx.execute("ALTER TABLE agents ADD COLUMN outfit TEXT NOT NULL DEFAULT 'auto' CHECK(outfit IN ('auto','none','party-hat','beanie','crown','sunglasses','round-glasses','bow','scarf','witch-hat','santa-hat'))", [])?;
    }
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(7,?1)", [now])?;
    tx.pragma_update(None, "user_version", 7)?;
    if !schema_v7_valid(&tx)? { return Err(StorageError::InvalidAgent); }
    tx.commit()?;
    if !schema_v7_valid(c)? { return Err(StorageError::InvalidAgent); }
    Ok(())
}

fn migrate_context_failure_class(c: &mut Connection) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    if ledger < 5 {
        return Err(StorageError::InvalidAgent);
    }
    let exists: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='failure_class_v2')",
        [],
        |r| r.get(0),
    )?;
    if exists {
        return Ok(());
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_v2: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('turns') WHERE name='failure_class_v2')",
        [],
        |r| r.get(0),
    )?;
    if !has_v2 {
        tx.execute("ALTER TABLE turns ADD COLUMN failure_class_v2 TEXT", [])?;
    }
    tx.commit()?;
    Ok(())
}
fn migrate_approval_modes(c:&mut Connection,path:Option<&Path>,backup_done:bool)->Result<(),StorageError>{
    let ledger:i64=c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let pragma:i64=c.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    if ledger==4{return if schema_v4_valid(c)?{Ok(())}else{Err(StorageError::InvalidAgent)}}
    if ledger>4{return if pragma==ledger{Ok(())}else{Err(StorageError::InvalidAgent)}}
    if ledger!=3||pragma!=3{return Err(StorageError::InvalidAgent)}
    if let Some(p)=path{if !backup_done{verified_backup(c,p,3)?}}
    let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let has_agent:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='approval_mode')",[],|r|r.get(0))?;
    if !has_agent{tx.execute("ALTER TABLE agents ADD COLUMN approval_mode TEXT CHECK(approval_mode IS NULL OR approval_mode IN ('ask','auto','accept_edits','bypass'))",[])?;}
    let has_resolved:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('permission_requests') WHERE name='resolved_by')",[],|r|r.get(0))?;
    if !has_resolved{tx.execute("ALTER TABLE permission_requests ADD COLUMN resolved_by TEXT",[])?;}
    tx.execute("INSERT OR IGNORE INTO settings(key,value) VALUES('permissions.default_mode','\"ask\"')",[])?;
    let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(4,?1)",[now])?;
    tx.pragma_update(None,"user_version",4)?;
    if !schema_v4_valid(&tx)?{return Err(StorageError::InvalidAgent)}
    tx.commit()?;
    if !schema_v4_valid(c)?{return Err(StorageError::InvalidAgent)}
    Ok(())
}

/// One lane id, as an assignment names it and as `orchestrator.lanes` stores it:
/// 1 to 40 of lower-case letters, digits and hyphens.
pub fn valid_lane_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The most lanes one preset list may hold (design, `03-design.md` §2.2).
pub const MAX_LANES: usize = 20;

/// `orchestrator.lanes`: `{"version": 1, "lanes": [...]}` with at most
/// [`MAX_LANES`] entries. Each lane is `{id, label, agentId, runtimeId, provider,
/// model, thinking}`: `id` is [`valid_lane_id`] and unique, `label` is 1 to 60
/// characters, and a lane is **either** an employee (`agentId`, every model field
/// null) **or** a model (`runtimeId`, `provider` and `model`, with an optional
/// `thinking` effort). Both at once, or neither, is refused. The answer is
/// normalised: every key is present, null when it is absent, so the daemon and
/// the window read the same shape whatever was typed.
///
/// The effort is only checked against the model's catalog by the daemon (the
/// catalog is not this crate's); a lane whose runtime retired is kept, so an old
/// preset still reads as what it said (the daemon marks it unusable).
pub fn validate_lanes(v: &Value) -> Result<Value, StorageError> {
    let map = v.as_object().ok_or(StorageError::InvalidAgent)?;
    if map.keys().any(|key| !["version", "lanes"].contains(&key.as_str())) { return Err(StorageError::InvalidAgent); }
    if map.get("version").and_then(Value::as_u64) != Some(1) { return Err(StorageError::InvalidAgent); }
    let rows = map.get("lanes").and_then(Value::as_array).ok_or(StorageError::InvalidAgent)?;
    if rows.len() > MAX_LANES { return Err(StorageError::InvalidAgent); }
    let mut seen: Vec<String> = Vec::new();
    let mut lanes = Vec::with_capacity(rows.len());
    for row in rows {
        let lane = row.as_object().ok_or(StorageError::InvalidAgent)?;
        if lane.keys().any(|key| !["id", "label", "agentId", "runtimeId", "provider", "model", "thinking"].contains(&key.as_str())) { return Err(StorageError::InvalidAgent); }
        let id = lane.get("id").and_then(Value::as_str).filter(|id| valid_lane_id(id)).ok_or(StorageError::InvalidAgent)?;
        if seen.iter().any(|known| known == id) { return Err(StorageError::InvalidAgent); }
        seen.push(id.to_owned());
        let label = lane.get("label").and_then(Value::as_str).map(str::trim)
            .filter(|label| !label.is_empty() && label.chars().count() <= 60 && !label.chars().any(char::is_control))
            .ok_or(StorageError::InvalidAgent)?;
        let text = |key: &str, limit: usize| -> Result<Option<String>, StorageError> {
            match lane.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => {
                    let value = value.trim();
                    if value.is_empty() || value.chars().count() > limit || value.chars().any(char::is_control) { return Err(StorageError::InvalidAgent); }
                    Ok(Some(value.to_owned()))
                }
                Some(_) => Err(StorageError::InvalidAgent),
            }
        };
        let agent = text("agentId", 128)?;
        let runtime = text("runtimeId", 128)?;
        let provider = text("provider", 40)?;
        let model = text("model", 200)?;
        let thinking = text("thinking", 40)?;
        let mut out = json!({"id":id,"label":label,"agentId":Value::Null,"runtimeId":Value::Null,"provider":Value::Null,"model":Value::Null,"thinking":Value::Null});
        match (agent, runtime, provider, model) {
            // An employee lane names the bot and nothing else: the bot already runs
            // on a runtime, a model and an effort of its own.
            (Some(agent), None, None, None) => {
                if thinking.is_some() { return Err(StorageError::InvalidAgent); }
                out["agentId"] = json!(agent);
            }
            (None, Some(runtime), Some(provider), Some(model)) => {
                if !provider.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_') { return Err(StorageError::InvalidAgent); }
                out["runtimeId"] = json!(runtime);
                out["provider"] = json!(provider);
                out["model"] = json!(model);
                if let Some(effort) = thinking { out["thinking"] = json!(effort); }
            }
            _ => return Err(StorageError::InvalidAgent),
        }
        lanes.push(out);
    }
    Ok(json!({"version": 1, "lanes": lanes}))
}

/// The value validation a setting must pass before it is written. Shared by
/// `settings.set` and the backup importer, so a restored value is held to
/// exactly the same rules as one the user typed.
fn validate_setting_value(k:&str,v:&Value)->Result<(),StorageError>{
    if k=="permissions.default_mode" && !v.as_str().is_some_and(|s|["ask","auto","accept_edits","bypass"].contains(&s)){return Err(StorageError::InvalidAgent)}
    if k=="notifications.enabled" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if matches!(k,"experimental.autoRetry" | "experimental.resumeAfterUsageLimits") && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="retry.maxWaitSecs" && v.as_u64().is_none_or(|secs| secs > 86_400){return Err(StorageError::InvalidAgent)}
    if k=="automations.paused" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="delegation.paused" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="automations.maxConcurrent" && !v.as_u64().is_some_and(|count| (1..=3).contains(&count)){return Err(StorageError::InvalidAgent)}
    if k=="task.concurrency.max" && !v.as_u64().is_some_and(|count| (1..=3).contains(&count)){return Err(StorageError::InvalidAgent)}
    if k=="task.globalPaused" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="experimental.usageTips" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="experimental.usageTipDismissals" && !valid_usage_tip_dismissals(v){return Err(StorageError::InvalidAgent)}
    if k=="experimental.memory" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="memory.sharedAgentWrites" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="skills.enabled" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="appearance.style" && !v.as_str().is_some_and(|s| ["haze","stone"].contains(&s)){return Err(StorageError::InvalidAgent)}
    if k=="appearance.wallpaper" && !v.as_str().is_some_and(|s| ["lake","dusk","bloom","sand","custom"].contains(&s)){return Err(StorageError::InvalidAgent)}
    if k=="appearance.glass" && !v.as_str().is_some_and(|s| ["solid","balanced","clear"].contains(&s)){return Err(StorageError::InvalidAgent)}
    if matches!(k,"appearance.font" | "appearance.monoFont") && !v.as_str().is_some_and(|s| s.is_empty() || (s.len()<=40 && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c==b'-'))){return Err(StorageError::InvalidAgent)}
    if k=="appearance.accent" && !v.as_str().is_some_and(|s| s.is_empty() || (s.len()==7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit()))){return Err(StorageError::InvalidAgent)}
    if k=="appearance.density" && !v.as_str().is_some_and(|s| ["compact","default","roomy"].contains(&s)){return Err(StorageError::InvalidAgent)}
    // Haze's corner size (29 November 2026): a preset, or a custom radius from 0 to 24 px.
    if k=="appearance.corners" && !(v.as_str().is_some_and(|s| ["round","soft","sharp","flat"].contains(&s)) || v.as_u64().is_some_and(|px| px<=24)){return Err(StorageError::InvalidAgent)}
    if k=="hints.seen" && !valid_hints_seen(v){return Err(StorageError::InvalidAgent)}
    if k=="onboarding.tour" && !valid_tour_state(v){return Err(StorageError::InvalidAgent)}
    if k=="companion.focusMode" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="companion.positions" && !valid_companion_positions(v){return Err(StorageError::InvalidAgent)}
    if k=="profile.about" && v.as_str().is_none_or(|text| text.trim().chars().count() > 1500){return Err(StorageError::InvalidAgent)}
    if k=="conversations.autoTitle" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="chat.followUpSuggestions" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    // 3 December 2026: the standing to-do instruction every bot is given.
    if k=="agents.todoInstruction" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    // 28 November 2026 (orchestration, B3/B7): whether the window shows the model's
    // thinking. Off unless the owner turns it on; the value never leaves this machine.
    if k=="chat.showThinking" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="orchestrator.lanes" { validate_lanes(v)?; }
    // 3 December 2026: auto-merge entries name this machine's repositories by path.
    if k=="proposal.autoMerge" && !valid_auto_merge(v){return Err(StorageError::InvalidAgent)}
    if k=="usage.readCliSignIns" && !v.is_boolean(){return Err(StorageError::InvalidAgent)}
    if k=="composer.sendShortcut" && !valid_send_shortcut(v){return Err(StorageError::InvalidAgent)}
    if k=="shortcuts.bindings" && !valid_shortcut_bindings(v){return Err(StorageError::InvalidAgent)}
    if k=="projects.folder" && !v.as_str().is_some_and(|path| path.is_empty() || (path.len()<=1_024 && !path.contains('\0') && std::path::Path::new(path).is_absolute())){return Err(StorageError::InvalidAgent)}
    Ok(())
}

/// `composer.sendShortcut`: the three accepted choices for what sends a prompt.
fn valid_send_shortcut(v:&Value)->bool{
    v.as_str().is_some_and(|choice|["enter","ctrl+enter","shift+enter"].contains(&choice))
}

/// `proposal.autoMerge`: at most 200 repositories, each a normalized path key of
/// up to 1,200 characters mapped to `true`. Off is the absence of the key.
fn valid_auto_merge(v:&Value)->bool{
    v.as_object().is_some_and(|object| object.len()<=200 && object.iter().all(|(repo,enabled)| !repo.is_empty() && repo.len()<=1_200 && enabled.as_bool()==Some(true)))
}

/// `shortcuts.bindings`: at most 40 action ids (1 to 60 of `[a-zA-Z0-9.-]`), each
/// mapped to a shortcut of up to 40 printable ASCII characters or `null` for
/// "no shortcut". The daemon and the storage validator hold a value to exactly
/// the same rule.
fn valid_shortcut_bindings(v:&Value)->bool{
    let Some(object)=v.as_object() else{return false};
    if object.len()>40{return false}
    object.iter().all(|(action,shortcut)|{
        (1..=60).contains(&action.len())
            && action.bytes().all(|byte|byte.is_ascii_alphanumeric()||byte==b'.'||byte==b'-')
            && (shortcut.is_null()||shortcut.as_str().is_some_and(|text|text.len()<=40&&text.bytes().all(|byte|(0x20..=0x7e).contains(&byte))))
    })
}

/// One old setting key and the key it moved to, with an optional mapping of its
/// value (`None` from the map drops the old value rather than moving it).
struct SettingShim {
    old: &'static str,
    new: &'static str,
    map: Option<fn(&Value) -> Option<Value>>,
}

/// Setting keys that were renamed, moved once like the retired looks are. It runs
/// at every `Storage::open` and in backup import, and does nothing when there is
/// nothing to move.
///
/// Searched on 30 October 2026, as the Phase 1 brief asked: `git log -S` over the
/// candidates, and a scan of every revision of `crates/retinue-daemon/src/main.rs`
/// (90 commits), this file (76) and the UI's `settings.set` calls (183). No dotted
/// setting key has ever disappeared from the daemon or storage sources, so no key
/// has been renamed and the table is empty. The test-only entries below exercise
/// the mechanism until a real rename exists.
const SETTING_SHIMS: &[SettingShim] = &[];

/// Test-only renames so `an_old_setting_moves_to_its_new_key` and its siblings
/// check the mechanism rather than an empty loop.
#[cfg(test)]
const TEST_ONLY_SETTING_SHIMS: &[SettingShim] = &[
    SettingShim { old: "test.oldKey", new: "test.newKey", map: None },
    SettingShim { old: "test.oldCount", new: "test.newCount", map: Some(double_test_count) },
];

#[cfg(test)]
fn double_test_count(value: &Value) -> Option<Value> {
    value.as_i64().map(|count| json!(count * 2))
}

fn setting_shims() -> Vec<&'static SettingShim> {
    #[allow(unused_mut)]
    let mut shims = SETTING_SHIMS.iter().collect::<Vec<_>>();
    #[cfg(test)]
    shims.extend(TEST_ONLY_SETTING_SHIMS.iter());
    shims
}

/// Moves one old setting key: the new key gets the mapped old value only when it
/// has none (an existing new value wins), and the old key always goes.
fn move_setting(tx: &Transaction<'_>, shim: &SettingShim) -> Result<(), StorageError> {
    let Some(old) = tx.query_row("SELECT value FROM settings WHERE key=?1", [shim.old], |r| r.get::<_, String>(0)).optional()?.and_then(|raw| serde_json::from_str::<Value>(&raw).ok()) else { return Ok(()) };
    let moved = match shim.map { Some(map) => map(&old), None => Some(old) };
    if let Some(value) = moved {
        let taken: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [shim.new], |r| r.get(0))?;
        if !taken { tx.execute("INSERT INTO settings(key,value) VALUES(?1,?2)", params![shim.new, value.to_string()])?; }
    }
    tx.execute("DELETE FROM settings WHERE key=?1", [shim.old])?;
    Ok(())
}

/// Writes one setting row inside an existing transaction and returns the
/// `settings.changed` envelopes it produced. A no-op write produces no event.
fn write_setting(tx:&Transaction<'_>,k:&str,v:&Value)->Result<Vec<Value>,StorageError>{
    validate_setting_value(k,v)?;
    let previous:Option<String>=tx.query_row("SELECT value FROM settings WHERE key=?1",[k],|r|r.get(0)).optional()?;
    tx.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![k,v.to_string()])?;
    let mut events=Vec::new();
    if k.starts_with("exec_gate.") {
        let enabled=v.as_bool().ok_or(StorageError::InvalidAgent)?;
        let same=previous.as_deref().and_then(|old|serde_json::from_str::<Value>(old).ok()).as_ref()==Some(v);
        if !same { events.push(push_settings_event(tx,k,enabled)?); }
    } else if k.starts_with("experimental.") || k.starts_with("companion.") || k.starts_with("speech.") || k.starts_with("automations.") || k.starts_with("task.") || k.starts_with("memory.") || k.starts_with("appearance.") || k.starts_with("hints.") || k.starts_with("onboarding.") || k.starts_with("conversations.") || k.starts_with("usage.") || k.starts_with("composer.") || k.starts_with("shortcuts.") || k.starts_with("chat.") {
        // Window-level preferences: the main window and the companion both follow them live.
        let same=previous.as_deref().and_then(|old|serde_json::from_str::<Value>(old).ok()).as_ref()==Some(v);
        if !same {
            let payload=json!({"key":k,"value":v});
            let id=Uuid::new_v4().to_string();
            let ts=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
            tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'settings.changed',?3)",params![id,ts,payload.to_string()])?;
            events.push(json!({"v":1,"eventId":id,"sequence":tx.last_insert_rowid(),"timestamp":ts,"type":"settings.changed","payload":payload}));
        }
    } else if k=="permissions.default_mode" {
        let same=previous.as_deref().and_then(|old|serde_json::from_str::<Value>(old).ok()).as_ref()==Some(v);
        if !same {let payload=json!({"key":k,"mode":v});let id=Uuid::new_v4().to_string();let ts=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'settings.changed',?3)",params![id,ts,payload.to_string()])?;events.push(json!({"v":1,"eventId":id,"sequence":tx.last_insert_rowid(),"timestamp":ts,"type":"settings.changed","payload":payload}));}
    }
    Ok(events)
}

fn push_settings_event(tx:&Transaction<'_>,key:&str,enabled:bool)->Result<Value,StorageError>{
    let payload=json!({"key":key,"enabled":enabled});let id=Uuid::new_v4().to_string();let ts=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
    tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'settings.changed',?3)",params![id,ts,payload.to_string()])?;
    Ok(json!({"v":1,"eventId":id,"sequence":tx.last_insert_rowid(),"timestamp":ts,"type":"settings.changed","payload":payload}))
}

/// A read-only connection to the same database file, opened once the file is
/// settled (after migration, never before).
///
/// Read-only, so a bug in a read path cannot write. Its reads still take the
/// newest committed write, because each one starts a new transaction; and being
/// a separate connection it never waits on `conn`'s lock. A read-only
/// connection on a write-ahead log needs the `-shm` file, which the writer
/// already created, and cannot recover a hot log, which is why this is only
/// called after the read-write connection has opened and recovered it.
fn open_reader(path: &Path) -> Result<Connection, StorageError> {
    let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // A checkpoint or a schema change can hold the file for a moment; wait
    // rather than fail a read that is only late.
    reader.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(reader)
}

pub struct Storage {
    conn: Mutex<Connection>,
    /// The heavy read: `app.snapshot` builds every detailed conversation and
    /// can take seconds. It gets its own connection so no other read waits on
    /// it (2026-11-01, measured: `settings.get` waited up to 20 s behind one
    /// snapshot). `None` for an in-memory database, which a second connection
    /// cannot see, and every read then falls back to `conn` exactly as before.
    snapshot_reader: Option<Mutex<Connection>>,
    /// The small reads Settings opens with (`settings.get`, the approval
    /// policy, runtime profiles) and the summary read every write path answers
    /// with (`session_event_summary`). They get their own connection so they
    /// never queue behind a snapshot, and never behind a conversation load.
    read_conn: Option<Mutex<Connection>>,
    /// A whole conversation (`session.get`, and the background load the window
    /// used to run for every partial one). It gets its own connection so a long
    /// conversation read never queues in front of a save on the writer lock, and
    /// never behind the small reads either: a tool-heavy conversation still
    /// spends about 100 ms reading its tool payloads (2026-11-01). `None` for an
    /// in-memory database, as for the others.
    detail_conn: Option<Mutex<Connection>>,
    /// The file this database lives in, when it is a file at all. The full
    /// database check opens a read-only connection of its own from it, after the
    /// ready line (see [`integrity`]).
    path: Option<PathBuf>,
}

/// What an unclean exit had to settle, so boot can announce it: the sessions
/// moved out of a live state, and the native cards that can no longer be
/// answered because the adapter that raised them is gone.
pub struct RestartRecovery {
    pub sessions: Vec<String>,
    pub closed_cards: Vec<Value>,
}

/// The rule one send id obeys: 8 to 80 characters of `[A-Za-z0-9_-]`, the same
/// rule `clientMessageId` follows on the prompt path.
fn queue_send_id_valid(value: &str) -> bool {
    (8..=80).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The stable id one queued send is delivered under, and the key its user message
/// row carries (`meta.clientMessageId`) once it is sent.
///
/// It is the UI's `clientMessageId` when that is valid, otherwise `q-` and the
/// item id without its hyphens: a UUID item id gives `q-` plus 32 hex characters,
/// inside the same 8 to 80 rule. Nothing else derives it, so an item that predates
/// this column still has exactly one id, and it never changes while the item is
/// queued. Only a confirmed resend of an edited send mints a fresh one
/// ([`Storage::queue_revise_failed`]).
fn queue_send_id(item_id: &str, params: &Value) -> String {
    for key in ["sendId", "clientMessageId"] {
        if let Some(value) = params.get(key).and_then(Value::as_str).filter(|value| queue_send_id_valid(value)) {
            return value.to_owned();
        }
    }
    format!("q-{}", item_id.replace('-', ""))
}

/// `params_json` for an insert, with the item's send id written into it so the
/// id is durable before the send starts and a restart can look the message row up.
fn queue_params_with_send_id(item_id: &str, params: &Value) -> String {
    let send_id = queue_send_id(item_id, params);
    let mut params = if params.is_object() { params.clone() } else { json!({}) };
    params["sendId"] = json!(send_id);
    params.to_string()
}

/// Shapes one durable queue row into the wire DTO. `params_json` holds only
/// the allowlisted prompt keys the daemon stored. `lateBySecs` is derived here
/// and never persisted.
#[allow(clippy::too_many_arguments)]
fn queued_prompt_dto(id:&str,session_id:&str,position:i64,params_json:&str,kind:&str,due_at:Option<&str>,status:&str,error:Option<&str>,created_at:&str,now:DateTime<Utc>)->Value{
    let params: Value = serde_json::from_str(params_json).unwrap_or(Value::Null);
    let mut item = json!({
        "id": id,
        "sessionId": session_id,
        "text": params.get("text").cloned().unwrap_or_else(|| json!("")),
        "attachments": params.get("attachments").cloned().unwrap_or_else(|| json!([])),
        "conversationRefs": params.get("conversationRefs").cloned().unwrap_or_else(|| json!([])),
        "kind": kind,
        "dueAt": due_at,
        "status": status,
        "error": error,
        "position": position,
        "createdAt": created_at,
        // The id this send will be delivered under (see `queue_send_id`). Always
        // present so the send path never has to invent one.
        "sendId": queue_send_id(id, &params),
    });
    if let Some(reply) = params.get("replyTo").filter(|value| !value.is_null()) { item["replyTo"] = reply.clone(); }
    // A queued command or skill selection also carries a hidden directive, so the
    // row is more than plain text and the one-step steer refuses it.
    if let Some(command) = params.get("command").filter(|value| value.is_object()) { item["command"] = command.clone(); }
    if let Some(notes) = params.get("annotations").filter(|value| value.is_array()) { item["annotations"] = notes.clone(); }
    // "Send when the usage limit resets": the item waits for the session's reset. Always present.
    item["whenLimitResets"] = json!(params.get("whenLimitResets").and_then(Value::as_bool).unwrap_or(false));
    // Internal auto-retry items carry daemon-generated meta so the send path can
    // rebuild the allowlisted prompt without re-reading the storage row.
    if let Some(meta) = params.get("meta").filter(|value| value.is_object()) { item["meta"] = meta.clone(); }
    // A send that was claimed when Retinue stopped may already have reached the
    // agent, so it is never resent without the owner confirming. Always present
    // so a client can read it without checking for the key.
    item["ambiguous"] = json!(params.get("ambiguous").and_then(Value::as_bool).unwrap_or(false));
    if kind == "send_later" {
        if let Some(due) = due_at.and_then(|value| DateTime::parse_from_rfc3339(value).ok()) {
            let late = now.signed_duration_since(due.with_timezone(&Utc)).num_seconds();
            if late > 0 { item["lateBySecs"] = json!(late); }
        }
    }
    item
}

fn table_counts(c: &Connection) -> Result<std::collections::BTreeMap<String, i64>, StorageError> {
    let mut q = c.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let names = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    let mut counts = std::collections::BTreeMap::new();
    for name in names {
        let sql = format!("SELECT COUNT(*) FROM \"{}\"", name.replace('"', "\"\""));
        counts.insert(name, c.query_row(&sql, [], |r| r.get(0))?);
    }
    Ok(counts)
}
fn verify_backup_file(path:&Path,expected_version:i64,expected_counts:&std::collections::BTreeMap<String,i64>)->Result<(),StorageError>{
    let read=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let integrity:String=read.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;
    let version:i64=read.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let user:i64=read.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    let marker_ok=if expected_version==1{user==0||user==1}else{user==expected_version};
    if integrity!="ok"||version!=expected_version||!marker_ok||read.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0))?!=0||table_counts(&read)?!=*expected_counts{return Err(StorageError::InvalidAgent)}
    Ok(())
}
fn title_case_provider(provider:&str)->String{provider.split(|c:char|!c.is_alphanumeric()).filter(|w|!w.is_empty()).map(|word|{let mut chars=word.chars();chars.next().map(|first|first.to_uppercase().collect::<String>()+&chars.as_str().to_lowercase()).unwrap_or_default()}).collect::<Vec<_>>().join(" ")}

fn ensure_default_agents_tx(tx:&Transaction<'_>,now:&str,emit_events:bool)->Result<Vec<Value>,StorageError>{
    let runtimes={let mut q=tx.prepare("SELECT id,provider FROM runtimes ORDER BY provider,id")?;let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?;rows};
    let mut events=Vec::new();
    for(runtime,provider)in runtimes{
        let existing:i64=tx.query_row("SELECT count(*) FROM agents WHERE runtime_id=?1",[&runtime],|r|r.get(0))?;
        if existing>0{continue;}
        let base=match provider.as_str(){"claude"=>"Claude".to_owned(),"codex"=>"Codex".to_owned(),"opencode"=>"OpenCode".to_owned(),_=>{let name=title_case_provider(&provider);if name.is_empty(){"Other".into()}else{name}}};
        let mut name=base.clone();let mut n=2;
        loop{let key=name.to_lowercase();let found:i64=tx.query_row("SELECT count(*) FROM agents WHERE name_key=?1 AND archived=0",[&key],|r|r.get(0))?;if found==0{break;}name=format!("{base} ({n})");n+=1;}
        let color=match provider.as_str(){"claude"=>"#F38C6F","codex"=>"#82AAFF","opencode"=>"#BF9CFF",_=>"#89D6B3"};
        let pos:i64=tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0",[&runtime],|r|r.get(0))?;
        let id=Uuid::new_v4().to_string();
        tx.execute("INSERT INTO agents(id,name,name_key,description,color,runtime_id,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",params![id,name,name.to_lowercase(),format!("Default agent for {base}."),color,runtime,pos,now])?;
        if emit_events{let agent=agent_read(tx,&id)?;events.push(push_agent_event(tx,"created",&agent)?);}
    }
    Ok(events)
}

fn verified_backup(c: &Connection, db_path: &Path, expected_pre_migration_version: i64) -> Result<(), StorageError> {
    verified_backup_named(c, db_path, expected_pre_migration_version, &format!("retinue-pre-v{expected_pre_migration_version}")).map(|_| ())
}

/// The same verified copy, with a name the caller chooses: a migration uses
/// `retinue-pre-v<N>`, and the 20 November 2026 old-row cleanup uses
/// `retinue-pre-cleanup`. Its manifest and integrity check are identical.
fn verified_backup_named(c: &Connection, db_path: &Path, expected_version: i64, stem: &str) -> Result<PathBuf, StorageError> {
    let parent = db_path.parent().unwrap_or_else(|| Path::new("."));
    let dir = parent.join("backups");
    fs::create_dir_all(&dir)?;
    let instant=Utc::now();let stamp=format!("{}.{:07}Z",instant.format("%Y%m%dT%H%M%S"),instant.timestamp_subsec_nanos()/100);let timestamp=instant.to_rfc3339_opts(SecondsFormat::Nanos,true);
    let stem = format!("{stem}-{stamp}");
    let backup_path = dir.join(format!("{stem}.db"));
    let manifest_path = dir.join(format!("{stem}.manifest.json"));
    let source_counts = table_counts(c)?;
    let mut copy = Connection::open(&backup_path)?;
    Backup::new(c, &mut copy)?.run_to_completion(128, std::time::Duration::from_millis(10), None)?;
    let _:String=copy.query_row("PRAGMA journal_mode=DELETE",[],|r|r.get(0))?;
    drop(copy);
    verify_backup_file(&backup_path,expected_version,&source_counts)?;
    let manifest = json!({"sourcePath":db_path,"backupPath":backup_path,"timestamp":timestamp,"schemaVersion":expected_version,"integrity":"ok","tableRowCounts":source_counts});
    fs::write(manifest_path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(backup_path)
}

/// How many pre-import copies are kept. An owner who imports often does not need
/// an unbounded pile of full database copies on disk, and three covers a wrong
/// file, a wrong choose and the one before that.
const PRE_IMPORT_COPIES_KEPT: usize = 3;

/// One consistent copy of the whole database, taken with SQLite's backup API.
///
/// A backup that reads bots from one moment and the memory and schedules that
/// name them from another can pass its own checksum and still be wrong, so every
/// section of an export is read through this copy instead. The copy is a single
/// file with every page as it was when the copy began, even with writers active,
/// so the reads inside it cannot disagree with each other. It is a working file,
/// not a backup: [`Drop`] removes it, and no read through [`Self::db`] can write.
pub struct DatabaseSnapshot {
    path: PathBuf,
    /// `Some` for the length of the read, and taken by [`Drop`] before the file is
    /// deleted: Windows will not delete a file another handle still holds open.
    db: Option<Storage>,
}

impl DatabaseSnapshot {
    /// The copy, opened read-only: no migration and no repair runs, so it can
    /// never change, and nothing on it waits behind the live writer's lock.
    pub fn db(&self) -> &Storage {
        self.db.as_ref().expect("the copy is held for the length of the borrow")
    }
    /// Where the working copy is while the read runs. It is gone afterwards.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for DatabaseSnapshot {
    fn drop(&mut self) {
        drop(self.db.take());
        for suffix in ["-wal", "-shm"] {
            let mut side = self.path.clone().into_os_string();
            side.push(suffix);
            let _ = fs::remove_file(PathBuf::from(side));
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Removes working copies a crash left behind. A copy lives for the length of one
/// export, so anything an hour old is nobody's; a file still held open by a live
/// read cannot be deleted on Windows anyway, which keeps that case harmless.
fn prune_stale_snapshots(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with("snapshot-") { continue; }
        let stale = entry.metadata().and_then(|meta| meta.modified()).ok()
            .and_then(|time| std::time::SystemTime::now().duration_since(time).ok())
            .is_some_and(|age| age > std::time::Duration::from_secs(3600));
        if stale { let _ = fs::remove_file(entry.path()); }
    }
}

/// Keeps the three newest pre-import copies. Each name carries its UTC stamp, so
/// the name order is the age order and no metadata read is needed.
fn keep_newest_pre_import_copies(dir: Option<&Path>) {
    let Some(dir) = dir else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut copies: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("retinue-pre-import-") && name.ends_with(".db"))
        })
        .collect();
    copies.sort();
    let excess = copies.len().saturating_sub(PRE_IMPORT_COPIES_KEPT);
    for path in copies.into_iter().take(excess) {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("manifest.json"));
    }
}

fn migrate_agents(c: &mut Connection, path: Option<&Path>, backup_done:bool) -> Result<(), StorageError> {
    let ledger: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let pragma: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if ledger > 7 || (pragma != 0 && pragma != ledger) { return Err(StorageError::InvalidAgent); }
    if ledger >= 2 { return if pragma == ledger { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if let Some(p) = path { if !backup_done {verified_backup(c, p, 1)?;} }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let locked_ledger: i64 = tx.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
    let locked_pragma: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if locked_ledger >= 2 { tx.commit()?; return if locked_ledger == locked_pragma { Ok(()) } else { Err(StorageError::InvalidAgent) }; }
    if locked_ledger != 1 || (locked_pragma != 0 && locked_pragma != locked_ledger) { return Err(StorageError::InvalidAgent); }
    tx.execute_batch("CREATE TABLE agents (id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 60), name_key TEXT NOT NULL, description TEXT NOT NULL DEFAULT '' CHECK(length(description) <= 255), instructions TEXT NOT NULL DEFAULT '', color TEXT NOT NULL DEFAULT 'mint' CHECK(color IN ('coral','orange','amber','lemon','lime','mint','teal','cyan','sky','blue','violet','pink') OR color GLOB '#[0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f][0-9A-Fa-f]'), runtime_id TEXT NOT NULL REFERENCES runtimes(id) ON DELETE RESTRICT, model TEXT, thinking TEXT, service_tier TEXT, custom_args TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(custom_args) AND json_type(custom_args)='array'), custom_env TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(custom_env) AND json_type(custom_env)='object'), max_concurrency INTEGER NOT NULL DEFAULT 1 CHECK(max_concurrency BETWEEN 1 AND 50), default_project TEXT, sort_order INTEGER NOT NULL DEFAULT 0 CHECK(sort_order>=0), archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)), created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
      CREATE UNIQUE INDEX idx_agents_active_name ON agents(name_key) WHERE archived=0;
      CREATE UNIQUE INDEX idx_agents_active_runtime_order ON agents(runtime_id,sort_order) WHERE archived=0;
      CREATE INDEX idx_agents_runtime_archived_order ON agents(runtime_id,archived,sort_order,created_at,id);
      ALTER TABLE sessions ADD COLUMN agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL;
      ALTER TABLE usage_events ADD COLUMN agent_id TEXT REFERENCES agents(id) ON DELETE SET NULL;
      CREATE INDEX idx_sessions_agent_updated ON sessions(agent_id,updated_at);
      CREATE INDEX idx_usage_agent_time ON usage_events(agent_id,timestamp);")?;
    let before_sessions: i64 = tx.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))?;
    let before_usage: i64 = tx.query_row("SELECT count(*) FROM usage_events", [], |r| r.get(0))?;
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
    ensure_default_agents_tx(&tx,&now,false)?;
    tx.execute("UPDATE sessions SET agent_id=(SELECT id FROM agents WHERE agents.runtime_id=sessions.runtime_id AND archived=0 ORDER BY created_at,id LIMIT 1) WHERE agent_id IS NULL AND EXISTS(SELECT 1 FROM agents WHERE agents.runtime_id=sessions.runtime_id AND archived=0)",[])?;
    tx.execute("UPDATE usage_events SET agent_id=(SELECT agent_id FROM sessions WHERE sessions.id=usage_events.session_id) WHERE agent_id IS NULL",[])?;
    if tx.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0))?!=0
        || tx.query_row("SELECT count(*) FROM sessions WHERE agent_id IS NOT NULL AND agent_id NOT IN (SELECT id FROM agents)",[],|r|r.get::<_,i64>(0))?!=0
        || tx.query_row("SELECT count(*) FROM usage_events WHERE agent_id IS NOT NULL AND agent_id NOT IN (SELECT id FROM agents)",[],|r|r.get::<_,i64>(0))?!=0
        || tx.query_row("SELECT count(*) FROM sessions s JOIN runtimes r ON r.id=s.runtime_id WHERE s.agent_id IS NULL",[],|r|r.get::<_,i64>(0))?!=0
        || tx.query_row("SELECT count(*) FROM usage_events u JOIN sessions s ON s.id=u.session_id WHERE u.agent_id IS NOT s.agent_id",[],|r|r.get::<_,i64>(0))?!=0
        || tx.query_row("SELECT count(*) FROM sessions",[],|r|r.get::<_,i64>(0))?!=before_sessions
        || tx.query_row("SELECT count(*) FROM usage_events",[],|r|r.get::<_,i64>(0))?!=before_usage { return Err(StorageError::InvalidAgent); }
    tx.execute("INSERT INTO schema_migrations(version,applied_at) VALUES(2,?1)",[now])?;
    tx.pragma_update(None,"user_version",2)?;
    tx.commit()?;
    if let Some(path)=path { let ro=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY)?; let v:i64=ro.query_row("PRAGMA user_version",[],|r|r.get(0))?; let i:String=ro.query_row("PRAGMA integrity_check",[],|r|r.get(0))?; if v!=2||i!="ok"||ro.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0))?!=0||ro.query_row("SELECT count(*) FROM sessions s JOIN runtimes r ON r.id=s.runtime_id WHERE s.agent_id IS NULL",[],|r|r.get::<_,i64>(0))?!=0||ro.query_row("SELECT count(*) FROM usage_events u JOIN sessions s ON s.id=u.session_id WHERE u.agent_id IS NOT s.agent_id",[],|r|r.get::<_,i64>(0))?!=0{return Err(StorageError::InvalidAgent);} }
    Ok(())
}

/// Restores a verified pre-migration backup to an isolated or stopped database path.
/// Callers must close every SQLite connection first; this helper never touches WAL/SHM sidecars.
pub fn restore_verified_backup(backup_path:&Path,destination:&Path,expected_version:i64)->Result<PathBuf,StorageError>{
    let backup=Connection::open_with_flags(backup_path,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let integrity:String=backup.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;
    let version:i64=backup.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
    let pragma:i64=backup.query_row("PRAGMA user_version",[],|r|r.get(0))?;
    let marker_ok=if expected_version==1{pragma==0||pragma==1}else{pragma==expected_version};
    if integrity!="ok"||version!=expected_version||!marker_ok||backup.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0))?!=0{return Err(StorageError::InvalidAgent)}
    let expected=table_counts(&backup)?;drop(backup);
    let parent=destination.parent().unwrap_or_else(||Path::new("."));fs::create_dir_all(parent)?;
    let temp=parent.join(format!("retinue-restore-{}.tmp",Uuid::new_v4()));fs::copy(backup_path,&temp)?;
    let check=Connection::open_with_flags(&temp,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if table_counts(&check)?!=expected||check.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0))?!="ok"{let _=fs::remove_file(&temp);return Err(StorageError::InvalidAgent)}drop(check);
    let instant=Utc::now();let stamp=format!("{}.{:07}Z",instant.format("%Y%m%dT%H%M%S"),instant.timestamp_subsec_nanos()/100);let failed=parent.join(format!("failed-migration-{stamp}.db"));
    if destination.exists(){fs::rename(destination,&failed)?;}
    fs::rename(&temp,destination)?;
    let restored=Connection::open_with_flags(destination,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if restored.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0))?!="ok"||restored.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get::<_,i64>(0))?!=expected_version||table_counts(&restored)?!=expected{return Err(StorageError::InvalidAgent)}
    Ok(failed)
}

impl Drop for Storage {
    /// Close the read connections first. A read-only connection cannot
    /// checkpoint the write-ahead log, so if one were the last to close the
    /// `-wal` and `-shm` files would stay behind: a later copy, backup or
    /// restore of the database would find them alongside a file they no longer
    /// belong to. Closing the writer last lets SQLite fold the log back in and
    /// remove the sidecars, exactly as before there were readers.
    fn drop(&mut self) {
        drop(self.snapshot_reader.take());
        drop(self.read_conn.take());
        drop(self.detail_conn.take());
    }
}

impl Storage {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        // 21 November 2026: the file's own header, before SQLite parses it. 100
        // bytes, so a file that is not a database at all is still refused before
        // anything is served; the page-by-page check runs after the ready line.
        integrity::check_file_header(path)?;
        let conn = Connection::open(path)?;
        Self::migrate(conn, Some(path))?.normalize_removed_theme()?.apply_setting_shims()
    }
    pub fn open_in_memory() -> Result<Self, StorageError> {
        Self::migrate(Connection::open_in_memory()?, None)?.normalize_removed_theme()?.apply_setting_shims()
    }
    /// Takes one consistent copy of the whole database into the data folder's
    /// `backups/` folder, so a read that must not mix two moments (a backup) can
    /// run every query against it. `None` for an in-memory database, which has no
    /// file to copy and only ever had one connection anyway.
    ///
    /// The source is a read-only connection of its own: SQLite's backup API holds
    /// a read transaction, which in write-ahead mode never blocks a writer, and
    /// the writer's own lock is never taken for the length of a whole copy.
    pub fn consistent_snapshot(&self) -> Result<Option<DatabaseSnapshot>, StorageError> {
        let Some(source) = self.path.clone() else { return Ok(None) };
        let dir = source.parent().unwrap_or_else(|| Path::new(".")).join("backups");
        fs::create_dir_all(&dir)?;
        prune_stale_snapshots(&dir);
        let path = dir.join(format!("snapshot-{}.db", Uuid::new_v4()));
        if let Err(error) = Self::copy_database_to(&source, &path) {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
        let db = match Self::open_read_only_copy(&path) {
            Ok(db) => db,
            Err(error) => {
                let _ = fs::remove_file(&path);
                return Err(error);
            }
        };
        Ok(Some(DatabaseSnapshot { path, db: Some(db) }))
    }
    /// Copies the whole database to `path` with SQLite's backup API.
    fn copy_database_to(source: &Path, path: &Path) -> Result<(), StorageError> {
        let read = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        read.busy_timeout(std::time::Duration::from_secs(5))?;
        // Pin the source for the whole copy: one read transaction, started by a
        // real read. Without it a commit landing between two pages makes SQLite
        // restart the copy, and a database that is being written never finishes.
        read.execute_batch("BEGIN")?;
        let _: i64 = read.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
        let mut copy = Connection::open(path)?;
        let result = Backup::new(&read, &mut copy)?.run_to_completion(256, std::time::Duration::from_millis(0), None);
        let _ = read.execute_batch("COMMIT");
        result?;
        // One file with no log beside it, so the copy has nothing to replay.
        let _: String = copy.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
        Ok(())
    }
    /// A verified copy of the whole database, taken before an import rewrites bots
    /// in place, so the owner can go back to the moment before it. It lives under
    /// `<data>/backups/`, the three newest are kept, and the path is returned so
    /// the window can say where it is. `None` for an in-memory database.
    pub fn pre_import_backup(&self) -> Result<Option<PathBuf>, StorageError> {
        let Some(db_path) = self.path.clone() else { return Ok(None) };
        let backup = {
            let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
            let version: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            verified_backup_named(&c, &db_path, version, "retinue-pre-import")?
        };
        keep_newest_pre_import_copies(backup.parent());
        Ok(Some(backup))
    }
    /// A `Storage` over a copy: read-only, with no migration, repair or shim, so
    /// every read sees exactly the copy and nothing can write to it.
    fn open_read_only_copy(path: &Path) -> Result<Self, StorageError> {
        let integrity: String = {
            let check = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            check.query_row("PRAGMA integrity_check", [], |r| r.get(0))?
        };
        if integrity != "ok" { return Err(StorageError::InvalidAgent); }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self { conn: Mutex::new(conn), snapshot_reader: None, read_conn: None, detail_conn: None, path: Some(path.to_path_buf()) })
    }
    /// Moves every renamed setting key once, in one transaction, and does nothing
    /// when there is nothing to move.
    fn apply_setting_shims(self) -> Result<Self, StorageError> {
        let shims = setting_shims();
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let present = shims.iter().any(|shim| c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key=?1)", [shim.old], |r| r.get::<_, bool>(0)).unwrap_or(false));
        if present {
            let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
            for shim in &shims { move_setting(&tx, shim)?; }
            tx.commit()?;
        }
        drop(c);
        Ok(self)
    }
    fn normalize_removed_theme(self) -> Result<Self, StorageError> {
        { let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
          // Retired looks (Legacy, Pop, Dot and, on 27 October 2026, Frost) move to Haze.
          c.execute("UPDATE settings SET value='\"haze\"' WHERE key='appearance.style' AND value IN ('\"legacy\"','\"pop\"','\"dot\"','\"frost\"')", [])?;
          // Retired art: the 2D, flat and dot robots become the 3D robot; pixel icons become the logo in the bot colour.
          c.execute("UPDATE agents SET look=json_set(look,'$.art','robot') WHERE json_valid(look) AND json_extract(look,'$.art') IN ('robot-pop','robot-flat','robot-dot')", [])?;
          c.execute("UPDATE agents SET look=json_set(look,'$.icon','logo-tint') WHERE json_valid(look) AND json_extract(look,'$.icon') LIKE 'px-%'", [])?;
        }
        Ok(self)
    }
    /// Runs the versioned migrations, then the additive `ensure_*` schemas that every path
    /// shares. The task ledger is added here once, not per version branch: each branch
    /// returns early, and the task tables were only created on the fresh-database path, so a
    /// database from an earlier version failed with `no such table: tasks` (FIX43).
    fn migrate(conn: Connection, path: Option<&Path>) -> Result<Self, StorageError> {
        let storage = Self::migrate_versions(conn, path)?;
        { let mut c = storage.conn.lock().map_err(|_| StorageError::Poisoned)?; ensure_agent_accept_edits(&mut c, path)?; }
        { let c = storage.conn.lock().map_err(|_| StorageError::Poisoned)?; phase1b::ensure_phase1b_schema(&c)?; phase2::ensure_phase2_schema(&c)?; phase4::ensure_phase4_schema(&c)?; phase5::ensure_phase5_schema(&c)?; phase6::ensure_phase6_schema(&c)?; phase8::ensure_phase8_schema(&c)?; phase9::ensure_phase9_schema(&c)?; phase10::ensure_phase10_schema(&c)?; default_agents::ensure_schema(&c)?; ensure_tasks_schema(&c)?; connectors::ensure_connectors_schema(&c)?; ensure_delegation_schema(&c)?; ensure_permission_rules_schema(&c)?; ensure_team_queue_schema(&c)?; ensure_client_message_id_indexes(&c)?; integrity::ensure_schema(&c)?; }
        { let c = storage.conn.lock().map_err(|_| StorageError::Poisoned)?; phase9::ensure_phase9_data(&c)?; }
        { let c = storage.conn.lock().map_err(|_| StorageError::Poisoned)?; channels::ensure_channel_schema(&c)?; }
        { let c = storage.conn.lock().map_err(|_| StorageError::Poisoned)?; secret_refs::ensure_secret_refs_schema(&c)?; computer_link::ensure_computer_link_schema(&c)?; vault::ensure_vault_schema(&c)?; ensure_acp_table_gates(&c)?; close_open_tool_calls(&c, None)?; wave2::ensure_wave2_schema(&c)?; web_sessions::ensure_web_sessions_schema(&c)?; }
        Ok(storage)
    }
    fn migrate_versions(mut conn: Connection, path: Option<&Path>) -> Result<Self, StorageError> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        // A file is in write-ahead mode for every open path. Before 2026-11-01
        // only the fresh-database path asked, so a restored or unusual file
        // could be in rollback mode, where a reader blocks a writer: the read
        // connections this build opens depend on it not doing that.
        if path.is_some() {
            let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
            if !mode.eq_ignore_ascii_case("wal") {
                return Err(StorageError::Io(std::io::Error::other("the database could not be switched to write-ahead mode")));
            }
        }
        let has_ledger:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",[],|r|r.get(0))?;
        if has_ledger {
            let ledger:i64=conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
            let user:i64=conn.query_row("PRAGMA user_version",[],|r|r.get(0))?;
            if ledger>12||(user!=0&&user!=ledger)||(ledger>=2&&user!=ledger){return Err(StorageError::InvalidAgent)}
            if ledger==12 {
                // 21 November 2026: the steady start no longer runs
                // `PRAGMA integrity_check` over every page here. The shape is
                // checked in full, the file's header is read (see
                // `Storage::open`), and a marker left by a failed full check
                // keeps the file refused until one passes; the full check
                // otherwise runs after the ready line, at low priority.
                if !schema_v12_shape_valid(&conn)? { return Err(StorageError::InvalidAgent); }
                integrity::gate_before_serving(&conn)?;
                ensure_team_schema(&conn)?;
                ensure_queue_schema(&conn)?;
                ensure_automation_schema(&conn)?;
                ensure_memory_schema(&conn)?;
                ensure_opencode_effort_gate_open(&conn)?;
                ensure_steer_gate_open(&conn)?;
                ensure_session_project_backfill(&conn)?;
                ensure_model_catalog_schema(&conn)?;
                ensure_skills_schema(&conn)?;
                ensure_remote_schema(&conn)?;
                ensure_proposal_schema(&conn)?;
                ensure_manager_knowledge_schema(&conn)?;
                ensure_read_indexes(&conn)?;
                return Self::finish(conn, path);
            }
            if ledger==11 {
                if !schema_v11_valid(&conn)? { return Err(StorageError::InvalidAgent); }
                migrate_message_reactions(&mut conn, path, false)?;
                ensure_team_schema(&conn)?;
                ensure_queue_schema(&conn)?;
                ensure_automation_schema(&conn)?;
                ensure_memory_schema(&conn)?;
                ensure_opencode_effort_gate_open(&conn)?;
                ensure_steer_gate_open(&conn)?;
                ensure_session_project_backfill(&conn)?;
                ensure_model_catalog_schema(&conn)?;
                ensure_skills_schema(&conn)?;
                ensure_remote_schema(&conn)?;
                ensure_proposal_schema(&conn)?;
                ensure_manager_knowledge_schema(&conn)?;
                ensure_read_indexes(&conn)?;
                return Self::finish(conn, path);
            }
            if ledger==10 {
                if !schema_v10_valid(&conn)? { return Err(StorageError::InvalidAgent); }
                let backup_done = if let Some(path) = path { verified_backup(&conn, path, 10)?; true } else { false };
                migrate_session_model_lock(&mut conn, path, backup_done)?;
                ensure_team_schema(&conn)?;
                ensure_queue_schema(&conn)?;
                ensure_automation_schema(&conn)?;
                ensure_memory_schema(&conn)?;
                ensure_opencode_effort_gate_open(&conn)?;
                ensure_steer_gate_open(&conn)?;
                ensure_session_project_backfill(&conn)?;
                ensure_model_catalog_schema(&conn)?;
                ensure_skills_schema(&conn)?;
                ensure_remote_schema(&conn)?;
                ensure_proposal_schema(&conn)?;
                ensure_manager_knowledge_schema(&conn)?;
                ensure_read_indexes(&conn)?;
                migrate_message_reactions(&mut conn, path, false)?;
                return Self::finish(conn, path);
            }
            if ledger==9 {
                if !schema_v9_valid(&conn)? { return Err(StorageError::InvalidAgent); }
                let backup_done = if let Some(path) = path { verified_backup(&conn, path, 9)?; true } else { false };
                migrate_quota_snapshots(&mut conn, path, backup_done)?;
                let model_lock_backup = if let Some(path) = path { verified_backup(&conn, path, 10)?; true } else { false };
                migrate_session_model_lock(&mut conn, path, model_lock_backup)?;
                ensure_team_schema(&conn)?;
                ensure_queue_schema(&conn)?;
                ensure_automation_schema(&conn)?;
                ensure_memory_schema(&conn)?;
                ensure_opencode_effort_gate_open(&conn)?;
                ensure_steer_gate_open(&conn)?;
                ensure_session_project_backfill(&conn)?;
                ensure_model_catalog_schema(&conn)?;
                ensure_skills_schema(&conn)?;
                ensure_remote_schema(&conn)?;
                ensure_proposal_schema(&conn)?;
                ensure_manager_knowledge_schema(&conn)?;
                ensure_read_indexes(&conn)?;
                migrate_message_reactions(&mut conn, path, false)?;
                return Self::finish(conn, path);
            }
            if ledger==8 && !schema_v8_valid(&conn)? { return Err(StorageError::InvalidAgent); }
            if ledger==7 && !schema_v7_valid(&conn)? { return Err(StorageError::InvalidAgent); }
            if ledger==6 && !schema_v6_valid(&conn)? { return Err(StorageError::InvalidAgent); }
            if ledger==5 && !schema_v5_valid(&conn)? { return Err(StorageError::InvalidAgent); }
        }
        let has_ledger:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",[],|r|r.get(0))?;
        let mut backup_done=false;let mut backup_v2_done=false;let mut backup_v5_done=false;let mut backup_v6_done=false;
        if has_ledger {
            let ledger:i64=conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?;
            let user:i64=conn.query_row("PRAGMA user_version",[],|r|r.get(0))?;
            if ledger>12||(user!=0&&user!=ledger)||(ledger>=2&&user!=ledger){return Err(StorageError::InvalidAgent)}
            if ledger==1 {if let Some(p)=path{verified_backup(&conn,p,1)?;backup_done=true;}}
            if ledger==2 {if let Some(p)=path{verified_backup(&conn,p,2)?;backup_v2_done=true;}}
            if ledger==5 {if let Some(p)=path{verified_backup(&conn,p,5)?;backup_v5_done=true;}}
            if ledger==6 {if let Some(p)=path{verified_backup(&conn,p,6)?;backup_v6_done=true;}}
        }
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
          CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS hosts(id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL, status TEXT NOT NULL, data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS runtimes(id TEXT PRIMARY KEY, host_id TEXT NOT NULL, provider TEXT NOT NULL, protocol TEXT NOT NULL, executable TEXT NOT NULL, version TEXT, auth_state TEXT NOT NULL DEFAULT 'unknown', status TEXT NOT NULL, data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, runtime_id TEXT NOT NULL, provider TEXT NOT NULL, provider_session_id TEXT, project_path TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL, resumable INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS turns(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, state TEXT NOT NULL, created_at TEXT NOT NULL, completed_at TEXT, data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS messages(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, turn_id TEXT, sequence INTEGER NOT NULL, role TEXT NOT NULL, content TEXT NOT NULL, created_at TEXT NOT NULL, data TEXT NOT NULL DEFAULT '{}', UNIQUE(session_id, sequence));
          CREATE TABLE IF NOT EXISTS tool_calls(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, turn_id TEXT, state TEXT NOT NULL, data TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS permission_requests(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, provider_request_id TEXT, status TEXT NOT NULL, data TEXT NOT NULL, expires_at TEXT);
          CREATE TABLE IF NOT EXISTS file_changes(id TEXT PRIMARY KEY, session_id TEXT NOT NULL, turn_id TEXT, path TEXT NOT NULL, data TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS usage_events(id TEXT PRIMARY KEY, runtime_id TEXT NOT NULL, session_id TEXT NOT NULL, turn_id TEXT, provider TEXT NOT NULL, model TEXT, timestamp TEXT NOT NULL, input_tokens INTEGER, output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER, reasoning_tokens INTEGER, reported_cost_minor INTEGER, reported_currency TEXT, source TEXT NOT NULL, raw TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS usage_valuations(usage_event_id TEXT PRIMARY KEY REFERENCES usage_events(id) ON DELETE CASCADE,basis TEXT NOT NULL,amount_minor INTEGER,currency TEXT,pricing_rule_id TEXT,status TEXT NOT NULL,valued_at TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS pricing_rules(id TEXT PRIMARY KEY, provider TEXT NOT NULL, model TEXT NOT NULL, currency TEXT NOT NULL, input_per_million INTEGER, output_per_million INTEGER, cache_read_per_million INTEGER, cache_write_per_million INTEGER, effective_from TEXT NOT NULL, effective_to TEXT, source_url TEXT, aliases TEXT NOT NULL DEFAULT '[]');
          CREATE TABLE IF NOT EXISTS subscription_plans(id TEXT PRIMARY KEY, provider TEXT NOT NULL, currency TEXT NOT NULL, monthly_minor INTEGER, renewal_day INTEGER, quota_state TEXT NOT NULL DEFAULT 'unknown', data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS budget_policies(id TEXT PRIMARY KEY, scope_type TEXT NOT NULL, scope_id TEXT, period TEXT NOT NULL, metric TEXT NOT NULL, hard_limit INTEGER NOT NULL, warning_json TEXT NOT NULL DEFAULT '[50,80,95,100]', created_at TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, currency TEXT NOT NULL DEFAULT 'USD');
          CREATE TABLE IF NOT EXISTS budget_reservations(id TEXT PRIMARY KEY, policy_id TEXT NOT NULL, turn_id TEXT NOT NULL, amount INTEGER NOT NULL, status TEXT NOT NULL, created_at TEXT NOT NULL, reconciled_amount INTEGER, metric TEXT NOT NULL DEFAULT 'tokens');
          CREATE TABLE IF NOT EXISTS budget_violations(id TEXT PRIMARY KEY, policy_id TEXT NOT NULL, turn_id TEXT, reason TEXT NOT NULL, created_at TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS runtime_profiles(id TEXT PRIMARY KEY,name TEXT NOT NULL,provider TEXT NOT NULL,protocol TEXT NOT NULL,executable TEXT NOT NULL,args TEXT NOT NULL,host_id TEXT NOT NULL,working_directory_policy TEXT NOT NULL,data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS subscription_plans(id TEXT PRIMARY KEY,provider TEXT NOT NULL,currency TEXT NOT NULL,monthly_minor INTEGER,renewal_day INTEGER,quota_state TEXT NOT NULL DEFAULT 'unknown',data TEXT NOT NULL DEFAULT '{}');
          CREATE TABLE IF NOT EXISTS user_pricing_rules(id TEXT PRIMARY KEY,provider TEXT NOT NULL,model TEXT NOT NULL,aliases TEXT NOT NULL,input_rate TEXT,output_rate TEXT,cache_read_rate TEXT,cache_write_rate TEXT,currency TEXT NOT NULL,effective_from TEXT NOT NULL,effective_to TEXT,source_url TEXT,data TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS app_events(sequence INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT UNIQUE NOT NULL, timestamp TEXT NOT NULL, event_type TEXT NOT NULL, payload TEXT NOT NULL);
          CREATE INDEX IF NOT EXISTS idx_sessions_runtime_updated ON sessions(runtime_id, updated_at);
          CREATE INDEX IF NOT EXISTS idx_messages_session_sequence ON messages(session_id, sequence);
          CREATE INDEX IF NOT EXISTS idx_usage_runtime_time ON usage_events(runtime_id, timestamp);
          CREATE INDEX IF NOT EXISTS idx_usage_session_time ON usage_events(session_id, timestamp);
          CREATE INDEX IF NOT EXISTS idx_permissions_session_status ON permission_requests(session_id, status);
          CREATE INDEX IF NOT EXISTS idx_reservations_policy_status ON budget_reservations(policy_id, status);
          -- Read-path indexes for the calls the window makes constantly: a
          -- session's context counters and a turn's failure detail search
          -- `app_events` by event type, a session list resolves a project by
          -- path, and message counts and existence checks filter by role.
          CREATE INDEX IF NOT EXISTS idx_app_events_type_sequence ON app_events(event_type, sequence);
          CREATE INDEX IF NOT EXISTS idx_messages_session_role ON messages(session_id, role);
          INSERT OR IGNORE INTO schema_migrations(version, applied_at) VALUES(1, strftime('%Y-%m-%dT%H:%M:%fZ','now'));")?;
        let has_currency: bool = conn.query_row(
            "SELECT COUNT(*)>0 FROM pragma_table_info('budget_policies') WHERE name='currency'",
            [],
            |r| r.get(0),
        )?;
        if !has_currency {
            conn.execute(
                "ALTER TABLE budget_policies ADD COLUMN currency TEXT NOT NULL DEFAULT 'USD'",
                [],
            )?;
        }
        let has_reservation_metric: bool = conn.query_row(
            "SELECT COUNT(*)>0 FROM pragma_table_info('budget_reservations') WHERE name='metric'",
            [],
            |r| r.get(0),
        )?;
        if !has_reservation_metric {
            conn.execute(
                "ALTER TABLE budget_reservations ADD COLUMN metric TEXT NOT NULL DEFAULT 'tokens'",
                [],
            )?;
        }
        migrate_agents(&mut conn, path,backup_done)?;
        migrate_exec_snapshots(&mut conn, path,backup_v2_done)?;
        let mut backup_v3_done=false;
        if let Some(database_path) = path { let ledger:i64=conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations",[],|r|r.get(0))?; if ledger==3 { verified_backup(&conn,database_path,3)?; backup_v3_done=true; } }
        migrate_approval_modes(&mut conn,path,backup_v3_done)?;
        let mut backup_v4_done = false;
        if let Some(database_path) = path {
            let ledger: i64 = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            if ledger == 4 { verified_backup(&conn, database_path, 4)?; backup_v4_done = true; }
        }
        migrate_turn_analytics(&mut conn, path, backup_v4_done)?;
        migrate_context_failure_class(&mut conn)?;
        migrate_session_controls(&mut conn, path, backup_v5_done)?;
        migrate_agent_outfits(&mut conn, path, backup_v6_done)?;
        let backup_v7_done = if let Some(database_path) = path {
            let ledger: i64 = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            if ledger == 7 { verified_backup(&conn, database_path, 7)?; true } else { false }
        } else { false };
        migrate_exact_price_overrides(&mut conn, path, backup_v7_done)?;
        let backup_v8_done = if let Some(database_path) = path {
            let ledger: i64 = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            if ledger == 8 { verified_backup(&conn, database_path, 8)?; true } else { false }
        } else { false };
        migrate_agent_outfit_ids(&mut conn, path, backup_v8_done)?;
        let backup_v9_done = if let Some(database_path) = path {
            let ledger: i64 = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            if ledger == 9 { verified_backup(&conn, database_path, 9)?; true } else { false }
        } else { false };
        migrate_quota_snapshots(&mut conn, path, backup_v9_done)?;
        let backup_v10_done = if let Some(database_path) = path {
            let ledger: i64 = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
            if ledger == 10 { verified_backup(&conn, database_path, 10)?; true } else { false }
        } else { false };
        migrate_session_model_lock(&mut conn, path, backup_v10_done)?;
        ensure_team_schema(&conn)?;
        ensure_queue_schema(&conn)?;
                ensure_automation_schema(&conn)?;
                ensure_memory_schema(&conn)?;
                ensure_opencode_effort_gate_open(&conn)?;
                ensure_steer_gate_open(&conn)?;
                ensure_session_project_backfill(&conn)?;
                ensure_model_catalog_schema(&conn)?;
                ensure_skills_schema(&conn)?;
                ensure_remote_schema(&conn)?;
                ensure_proposal_schema(&conn)?;
                ensure_manager_knowledge_schema(&conn)?;
                ensure_read_indexes(&conn)?;
                ensure_tasks_schema(&conn)?;
        migrate_message_reactions(&mut conn, path, false)?;
        Self::finish(conn, path)
    }
    /// Wraps the migrated connection and opens the two read connections, once
    /// the file is settled: a reader opened before a migration would serve the
    /// old schema. A file database gets them; an in-memory one does not, because
    /// a second connection would see an empty database.
    fn finish(conn: Connection, path: Option<&Path>) -> Result<Self, StorageError> {
        let (snapshot_reader, read_conn, detail_conn) = match path {
            Some(path) => (Some(Mutex::new(open_reader(path)?)), Some(Mutex::new(open_reader(path)?)), Some(Mutex::new(open_reader(path)?))),
            None => (None, None, None),
        };
        Ok(Self { conn: Mutex::new(conn), snapshot_reader, read_conn, detail_conn, path: path.map(Path::to_path_buf) })
    }
    /// Changes the writer connection's durability mode. It exists so the
    /// timing example can compare the shipped `synchronous=FULL` (the owner's
    /// decision) with `NORMAL` on a database copy; the daemon never calls it,
    /// and only those two values are accepted.
    #[doc(hidden)]
    pub fn set_write_synchronous(&self, mode: &str) -> Result<(), StorageError> {
        if !matches!(mode, "FULL" | "NORMAL") { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute_batch(&format!("PRAGMA synchronous={mode}"))?;
        Ok(())
    }
    /// Runs one read on the given private connection inside a read transaction,
    /// so a value built from several queries cannot see a write land between
    /// them. Falls back to the one shared connection for an in-memory database.
    ///
    /// A read started after a write committed on the other connection sees that
    /// write: every call opens and closes its own transaction, and the log is in
    /// write-ahead mode, so a reader takes the newest commit at the moment it
    /// starts. Nothing holds a transaction open between calls, which is also
    /// what keeps a writer's checkpoint from stalling.
    fn read_in<T>(&self, reader: &Option<Mutex<Connection>>, read: impl FnOnce(&Connection) -> Result<T, StorageError>) -> Result<T, StorageError> {
        let Some(reader) = reader else {
            let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
            return read(&c);
        };
        let c = reader.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.unchecked_transaction()?;
        let value = read(&tx)?;
        tx.commit()?;
        Ok(value)
    }
    pub fn push_event(
        &self,
        event_type: &str,
        payload: &Value,
    ) -> Result<(u64, String, String), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id = Uuid::new_v4().to_string();
        let ts = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        conn.execute(
            "INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,?3,?4)",
            params![id, ts, event_type, serde_json::to_string(payload)?],
        )?;
        Ok((conn.last_insert_rowid() as u64, id, ts))
    }
    pub fn quota_snapshots(&self) -> Result<Vec<Value>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut query = conn.prepare("SELECT provider,runtime_id,snapshot_json,fetched_at,last_attempt_at,failure_count,retry_after,last_error FROM quota_snapshots ORDER BY provider")?;
        let rows = query.query_map([], |row| {
            let snapshot: Option<String> = row.get(2)?;
            let snapshot = snapshot.map(|value| serde_json::from_str::<Value>(&value)).transpose().map_err(|error| rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(error)))?;
            Ok(json!({
                "provider": row.get::<_, String>(0)?,
                "runtimeId": row.get::<_, String>(1)?,
                "snapshot": snapshot,
                "fetchedAt": row.get::<_, Option<String>>(3)?,
                "lastAttemptAt": row.get::<_, String>(4)?,
                "failureCount": row.get::<_, u32>(5)?,
                "retryAfter": row.get::<_, Option<String>>(6)?,
                "lastError": row.get::<_, Option<String>>(7)?,
            }))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn save_quota_snapshot(&self, provider: &str, runtime_id: &str, snapshot: &Value, fetched_at: &str) -> Result<(), StorageError> {
        if snapshot.is_null() || !snapshot.is_object() { return Err(StorageError::InvalidAnalytics); }
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        conn.execute(
            "INSERT INTO quota_snapshots(provider,runtime_id,snapshot_json,fetched_at,last_attempt_at,failure_count,retry_after,last_error) VALUES(?1,?2,?3,?4,?4,0,NULL,NULL) ON CONFLICT(provider) DO UPDATE SET runtime_id=excluded.runtime_id,snapshot_json=excluded.snapshot_json,fetched_at=excluded.fetched_at,last_attempt_at=excluded.last_attempt_at,failure_count=0,retry_after=NULL,last_error=NULL",
            params![provider, runtime_id, snapshot.to_string(), fetched_at],
        )?;
        Ok(())
    }
    pub fn record_quota_failure(&self, provider: &str, runtime_id: &str, attempted_at: &str, failure_count: u32, retry_after: &str, error_code: &str) -> Result<(), StorageError> {
        if !["timeout", "unavailable", "protocol", "other", "no_credentials", "unauthorized", "no_subscription"].contains(&error_code) { return Err(StorageError::InvalidAnalytics); }
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        conn.execute(
            "INSERT INTO quota_snapshots(provider,runtime_id,snapshot_json,fetched_at,last_attempt_at,failure_count,retry_after,last_error) VALUES(?1,?2,NULL,NULL,?3,?4,?5,?6) ON CONFLICT(provider) DO UPDATE SET last_attempt_at=excluded.last_attempt_at,failure_count=excluded.failure_count,retry_after=excluded.retry_after,last_error=excluded.last_error",
            params![provider, runtime_id, attempted_at, failure_count, retry_after, error_code],
        )?;
        Ok(())
    }
    /// The owner has not allowed the sign-in read, so this provider keeps no
    /// snapshot: drop any cached bar and record why it is missing, so nothing
    /// stale shows and the reason is `read_off`.
    pub fn clear_quota_snapshot(&self, provider: &str, runtime_id: &str, attempted_at: &str, error_code: &str) -> Result<(), StorageError> {
        if error_code != "read_off" { return Err(StorageError::InvalidAnalytics); }
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        conn.execute(
            "INSERT INTO quota_snapshots(provider,runtime_id,snapshot_json,fetched_at,last_attempt_at,failure_count,retry_after,last_error) VALUES(?1,?2,NULL,NULL,?3,0,NULL,?4) ON CONFLICT(provider) DO UPDATE SET runtime_id=excluded.runtime_id,snapshot_json=NULL,fetched_at=NULL,last_attempt_at=excluded.last_attempt_at,failure_count=0,retry_after=NULL,last_error=excluded.last_error",
            params![provider, runtime_id, attempted_at, error_code],
        )?;
        Ok(())
    }
    pub fn agent_list(&self, include_archived: bool, runtime_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let mut q=c.prepare("SELECT json_object('id',id,'name',name,'description',description,'instructions',instructions,'color',color,'outfit',outfit,'runtimeId',runtime_id,'accountId',account_id,'model',model,'thinking',thinking,'serviceTier',service_tier,'approvalMode',approval_mode,'effectiveApprovalMode',COALESCE(approval_mode,(SELECT json_extract(value,'$') FROM settings WHERE key='permissions.default_mode'),'ask'),'customArgs',json(custom_args),'customEnv',json(custom_env),'maxConcurrency',max_concurrency,'defaultProject',default_project,'sortOrder',sort_order,'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at,'projectId',project_id,'role',role,'leader',json(CASE WHEN leader=1 THEN 'true' ELSE 'false' END),'systemRole',system_role,'hidden',json(CASE WHEN hidden=1 THEN 'true' ELSE 'false' END),'parentAgentId',parent_agent_id,'look',json(look),'personality',json(personality),'notificationLevel',COALESCE(notification_level,'all'),'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'tags',json(tags),'computerWorkplace',json(CASE WHEN computer_workplace=1 THEN 'true' ELSE 'false' END),'replyIcons',json(CASE WHEN reply_icons=1 THEN 'true' ELSE 'false' END),'defaultFor',default_for,'lastProjectId',(SELECT COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(s.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=s.project_path LIMIT 1)) FROM sessions s WHERE ((s.agent_id=agents.id AND (json_extract(s.data,'$.link.kind') IS NULL OR json_extract(s.data,'$.link.kind') NOT IN ('automation','handoff'))) OR (json_extract(s.data,'$.link.kind')='side' AND json_extract(s.data,'$.link.peerAgentId')=agents.id)) AND s.archived=0 ORDER BY s.updated_at DESC LIMIT 1)) FROM agents WHERE (?1 OR archived=0) AND (?2 IS NULL OR runtime_id=?2) ORDER BY runtime_id,sort_order,created_at,id")?;
            let vals=q.query_map(params![include_archived,runtime_id],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            vals.into_iter().map(|v|Ok(serde_json::from_str(&v)?)).collect()
        })
    }
    // ── Team: projects, blob placement and side conversations ─────────────
    pub fn project_list(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        project_rows(&c)
    }
    pub fn project_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        project_rows(&c)?.into_iter().find(|project| project["id"] == id).ok_or(StorageError::AgentNotFound)
    }
    pub fn project_create(&self, name: &str, path: Option<&str>) -> Result<(Value, Vec<Value>), StorageError> {
        self.project_create_with_identity(name, path, None)
    }
    /// Phase 4: `repo_identity` is the repository identity read from the folder before the row is
    /// written, so the row and its `project.changed` event carry it. `None` leaves it empty.
    pub fn project_create_with_identity(&self, name: &str, path: Option<&str>, repo_identity: Option<&str>) -> Result<(Value, Vec<Value>), StorageError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let order: i64 = tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM projects", [], |r| r.get(0))?;
        tx.execute("INSERT INTO projects(id,name,path,sort_order,collapsed,created_at,updated_at,repo_identity) VALUES(?1,?2,?3,?4,0,?5,?5,?6)", params![id, name, path.map(str::trim).filter(|p| !p.is_empty()), order, now, repo_identity])?;
        let project = project_rows(&tx)?.into_iter().find(|project| project["id"] == id.as_str()).ok_or(StorageError::AgentNotFound)?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"created","project":project}))?;
        tx.commit()?;
        Ok((project, vec![event]))
    }
    /// Every project field except the overrides: those carry code (the setup script) and can widen
    /// what a bot may do, so only `project_update_with_overrides` writes them and it refuses them here.
    pub fn project_update(&self, id: &str, input: &Value) -> Result<(Value, Vec<Value>), StorageError> {
        if input.get("overrides").is_some() { return Err(StorageError::InvalidAgent); }
        self.project_update_with_overrides(id, input, None)
    }
    /// `overrides`, when given, replaces the whole object after validation (see `validate_project_overrides`).
    pub fn project_update_with_overrides(&self, id: &str, input: &Value, overrides: Option<&Value>) -> Result<(Value, Vec<Value>), StorageError> {
        self.project_update_with_identity(id, input, overrides, None)
    }
    /// Phase 4: `repo_identity` writes the project's repository identity in the same transaction when
    /// given — `Some(None)` clears it, `None` leaves it alone — so the `project.changed` event carries
    /// the value the caller just read from the folder.
    pub fn project_update_with_identity(&self, id: &str, input: &Value, overrides: Option<&Value>, repo_identity: Option<Option<&str>>) -> Result<(Value, Vec<Value>), StorageError> {
        let overrides = overrides.map(validate_project_overrides).transpose()?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        if let Some(name) = input.get("name") {
            let name = name.as_str().map(str::trim).filter(|n| !n.is_empty() && n.chars().count() <= 80).ok_or(StorageError::InvalidAgent)?;
            tx.execute("UPDATE projects SET name=?2,updated_at=?3 WHERE id=?1", params![id, name, now])?;
        }
        if let Some(path) = input.get("path") {
            let path = match path { Value::Null => None, Value::String(p) if !p.trim().is_empty() => Some(p.trim().to_owned()), _ => return Err(StorageError::InvalidAgent) };
            tx.execute("UPDATE projects SET path=?2,updated_at=?3 WHERE id=?1", params![id, path, now])?;
        }
        if let Some(description) = input.get("description") {
            let description = match description { Value::Null => String::new(), Value::String(d) if d.chars().count() <= 255 => d.trim().to_owned(), _ => return Err(StorageError::InvalidAgent) };
            tx.execute("UPDATE projects SET description=?2,updated_at=?3 WHERE id=?1", params![id, description, now])?;
        }
        if let Some(tags) = input.get("tags") {
            let tags = validate_entity_tags(tags)?;
            tx.execute("UPDATE projects SET tags=?2,updated_at=?3 WHERE id=?1", params![id, tags, now])?;
        }
        if let Some(collapsed) = input.get("collapsed") {
            tx.execute("UPDATE projects SET collapsed=?2 WHERE id=?1", params![id, collapsed.as_bool().ok_or(StorageError::InvalidAgent)?])?;
        }
        if let Some(order) = input.get("sortOrder") {
            tx.execute("UPDATE projects SET sort_order=?2 WHERE id=?1", params![id, order.as_i64().ok_or(StorageError::InvalidAgent)?])?;
        }
        if let Some(overrides) = &overrides {
            // Phase 4: trust in a `.retinue.json` is never part of a settings write. It is kept as it
            // is stored, and only `project_set_trusted_shared_hash` changes it.
            let mut next = overrides.clone();
            let stored: Option<String> = tx.query_row("SELECT json_extract(overrides_json,'$.trustedSharedHash') FROM projects WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten();
            if let Some(hash) = stored.filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))) { next["trustedSharedHash"] = json!(hash); }
            // The project's icon is kept the same way: a settings save leaves it as it is stored, and
            // only `project_set_icon` changes it. A stored value that no longer validates is dropped.
            let stored_icon: Option<String> = tx.query_row("SELECT json_extract(overrides_json,'$.icon') FROM projects WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten();
            if let Some(icon) = stored_icon.and_then(|icon| serde_json::from_str::<Value>(&icon).ok()).and_then(|icon| validate_project_icon(&icon).ok()) { next["icon"] = icon; }
            // 28 November 2026 (orchestration, B3): this project's lane presets are kept the same
            // way: `project.update` never sets, changes or clears them, and only
            // `orchestrator.lanes.set {projectId}` writes them. A stored value that no longer
            // validates is dropped, so a damaged row cannot block a project save.
            let stored_lanes: Option<String> = tx.query_row("SELECT json_extract(overrides_json,'$.lanes') FROM projects WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten();
            if let Some(lanes) = stored_lanes.and_then(|lanes| serde_json::from_str::<Value>(&lanes).ok()).and_then(|lanes| validate_lanes(&lanes).ok()) { next["lanes"] = lanes; }
            tx.execute("UPDATE projects SET overrides_json=?2,updated_at=?3 WHERE id=?1", params![id, next.to_string(), now])?;
        }
        if let Some(identity) = repo_identity {
            tx.execute("UPDATE projects SET repo_identity=?2 WHERE id=?1", params![id, identity])?;
        }
        let project = project_rows(&tx)?.into_iter().find(|project| project["id"] == id).ok_or(StorageError::AgentNotFound)?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"updated","project":project}))?;
        tx.commit()?;
        Ok((project, vec![event]))
    }
    /// Deleting a project keeps its blobs; they become casual (no project).
    pub fn project_delete(&self, id: &str) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute("DELETE FROM projects WHERE id=?1", [id])? == 0 { return Err(StorageError::AgentNotFound); }
        tx.execute("UPDATE agents SET project_id=NULL WHERE project_id=?1", [id])?;
        // Phase 9: a deleted project's team rows go with it.
        tx.execute("DELETE FROM project_members WHERE project_id=?1", [id])?;
        // A rule for a project that no longer exists could never match again.
        tx.execute("DELETE FROM permission_rules WHERE project_id=?1", [id])?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"deleted","projectId":id}))?;
        tx.commit()?;
        Ok(vec![event])
    }
    /// Placement and identity of a blob in the team: project, role label,
    /// leader flag (one leader at a time), sidebar visibility and order.
    pub fn agent_set_team(&self, id: &str, input: &Value) -> Result<(Value, Vec<Value>), StorageError> {
        validate_agent_id(id)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = agent_read(&tx, id)?;
        if old["archived"] == true { return Err(StorageError::AgentConflict); }
        // FIX36: the Manager works across every project; it can never be given
        // one, and its leadership is permanent (it can't be demoted).
        if old["systemRole"].as_str() == Some("manager") {
            if input.get("projectId").is_some_and(|project| !project.is_null()) { return Err(StorageError::AgentConflict); }
            if input.get("leader").is_some() { return Err(StorageError::AgentConflict); }
        }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        if let Some(project) = input.get("projectId") {
            let project = match project { Value::Null => None, Value::String(p) => Some(p.clone()), _ => return Err(StorageError::InvalidAgent) };
            if let Some(project) = project.as_deref() {
                let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [project], |r| r.get(0))?;
                if !exists { return Err(StorageError::AgentNotFound); }
            }
            tx.execute("UPDATE agents SET project_id=?2,updated_at=?3 WHERE id=?1", params![id, project, now])?;
        }
        if let Some(role) = input.get("role") {
            let role = role.as_str().map(str::trim).filter(|r| r.chars().count() <= 40).ok_or(StorageError::InvalidAgent)?;
            tx.execute("UPDATE agents SET role=?2,updated_at=?3 WHERE id=?1", params![id, role, now])?;
        }
        if let Some(tags) = input.get("tags") {
            let tags = validate_entity_tags(tags)?;
            tx.execute("UPDATE agents SET tags=?2,updated_at=?3 WHERE id=?1", params![id, tags, now])?;
        }
        if let Some(hidden) = input.get("hidden") {
            tx.execute("UPDATE agents SET hidden=?2,updated_at=?3 WHERE id=?1", params![id, hidden.as_bool().ok_or(StorageError::InvalidAgent)?, now])?;
        }
        if let Some(order) = input.get("sortOrder") {
            tx.execute("UPDATE agents SET sort_order=?2,updated_at=?3 WHERE id=?1", params![id, order.as_i64().ok_or(StorageError::InvalidAgent)?, now])?;
        }
        if let Some(leader) = input.get("leader") {
            let leader = leader.as_bool().ok_or(StorageError::InvalidAgent)?;
            if leader { tx.execute("UPDATE agents SET leader=0 WHERE leader=1 AND id!=?1", [id])?; }
            tx.execute("UPDATE agents SET leader=?2,updated_at=?3 WHERE id=?1", params![id, leader, now])?;
        }
        let agent = agent_read(&tx, id)?;
        let event = push_agent_event(&tx, "updated", &agent)?;
        tx.commit()?;
        Ok((agent, vec![event]))
    }
    /// FIX39 item 13: set or clear a bot's lock. The lock is the one setting a
    /// locked bot still accepts, and the Manager can never be locked (the owner
    /// must always be able to recover it). Returns the updated agent and the
    /// `agent.changed` events to broadcast.
    pub fn agent_set_locked(&self, id: &str, locked: bool) -> Result<(Value, Vec<Value>), StorageError> {
        validate_agent_id(id)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = agent_read(&tx, id)?;
        if old["archived"] == true { return Err(StorageError::AgentConflict); }
        if old["systemRole"].as_str() == Some("manager") && locked { return Err(StorageError::AgentConflict); }
        if old["locked"].as_bool().unwrap_or(false) == locked { tx.commit()?; return Ok((old, vec![])); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("UPDATE agents SET locked=?2,updated_at=?3 WHERE id=?1", params![id, locked, now])?;
        let agent = agent_read(&tx, id)?;
        let event = push_agent_event(&tx, "updated", &agent)?;
        tx.commit()?;
        Ok((agent, vec![event]))
    }
    pub fn leader_agent(&self) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id: Option<String> = c.query_row("SELECT id FROM agents WHERE leader=1 AND archived=0 LIMIT 1", [], |r| r.get(0)).optional()?;
        id.map(|id| agent_read(&c, &id)).transpose()
    }
    /// The one built-in Manager, archived or not, or `None` before it exists.
    pub fn manager_agent(&self) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id: Option<String> = c.query_row("SELECT id FROM agents WHERE system_role='manager' LIMIT 1", [], |r| r.get(0)).optional()?;
        id.map(|id| agent_read(&c, &id)).transpose()
    }
    /// Marks a session as a side conversation between two blobs.
    pub fn set_session_link(&self, id: &str, link: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.link',json(?2)) WHERE id=?1", params![id, link.to_string()])?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }
    /// Step 1, piece 3: where a conversation created through a gateway was started
    /// from. Merged into `link` so a later move or handoff keeps it, and so a
    /// `link` that is absent or null becomes the object it should be. Content-free:
    /// ids and a name. One lock, one read, one write (see `lessons.md`, 2026-11-17).
    pub fn set_session_started_from(&self, id: &str, started_from: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let existing = c
            .query_row(
                "SELECT json_extract(COALESCE(NULLIF(data,''),'{}'),'$.link') FROM sessions WHERE id=?1",
                [id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        let Some(existing) = existing else { return Err(StorageError::AgentNotFound) };
        let mut link = existing
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        link["startedFrom"] = started_from.clone();
        c.execute(
            "UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.link',json(?2)) WHERE id=?1",
            params![id, link.to_string()],
        )?;
        Ok(())
    }
    /// FIX39 P10: repoint a conversation at another folder. Used when a task's
    /// separate worktree copy is merged or discarded, so a follow-up does not
    /// resume a session whose working folder no longer exists.
    pub fn set_session_project_path(&self, id: &str, project_path: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET project_path=?2,updated_at=?3 WHERE id=?1",
            params![id, project_path, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }
    /// The open side conversation in which `peer` talks to `agent`, if any.
    pub fn side_session(&self, agent_id: &str, peer_agent_id: &str) -> Result<Option<String>, StorageError> {
        self.side_session_for(agent_id, peer_agent_id, "")
    }
    /// The open side conversation `peer` started with `agent`, preferring the
    /// one spawned from `origin_session` so a reply lands in its own thread,
    /// then the newest. An empty `origin_session` merely keeps the newest.
    pub fn side_session_for(&self, agent_id: &str, peer_agent_id: &str, origin_session: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT id FROM sessions WHERE agent_id=?1 AND archived=0 AND json_extract(data,'$.link.kind')='side' AND json_extract(data,'$.link.peerAgentId')=?2 ORDER BY (CASE WHEN json_extract(data,'$.link.spawnedFromSessionId')=?3 THEN 0 ELSE 1 END),updated_at DESC LIMIT 1", params![agent_id, peer_agent_id, origin_session], |r| r.get(0)).optional()?)
    }
    /// Open side conversations a blob takes part in, either as the one asked
    /// (`agentId`) or the one asking (`peerAgentId`), newest first.
    pub fn side_conversations(&self, agent_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT s.id, s.agent_id, json_extract(s.data,'$.link.peerAgentId'), s.title, json_extract(s.data,'$.link.topic'), s.updated_at, (SELECT COUNT(*) FROM messages m WHERE m.session_id=s.id AND m.role IN ('user','assistant')) FROM sessions s WHERE s.archived=0 AND json_extract(s.data,'$.link.kind')='side' AND (s.agent_id=?1 OR json_extract(s.data,'$.link.peerAgentId')=?1) ORDER BY s.updated_at DESC LIMIT 40")?;
        let rows = q.query_map([agent_id], |r| Ok(json!({
            "id": r.get::<_, String>(0)?, "agentId": r.get::<_, Option<String>>(1)?, "peerAgentId": r.get::<_, Option<String>>(2)?,
            "title": r.get::<_, String>(3)?, "topic": r.get::<_, Option<String>>(4)?, "updatedAt": r.get::<_, String>(5)?, "messages": r.get::<_, i64>(6)?,
        })))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// The newest assistant text in a session, for short recaps.
    pub fn last_reply(&self, session: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT content FROM messages WHERE session_id=?1 AND role='assistant' AND trim(content)<>'' ORDER BY sequence DESC LIMIT 1", [session], |r| r.get(0)).optional()?)
    }
    /// A blob's main conversation: its newest open session that is neither a
    /// side conversation, an automation run, nor a hand-off draft. Retinue keeps
    /// exactly one main conversation per blob, so none of those may replace it.
    pub fn main_session(&self, agent_id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT id FROM sessions WHERE agent_id=?1 AND archived=0 AND (json_extract(data,'$.link') IS NULL OR json_extract(data,'$.link.kind') NOT IN ('side','automation','handoff')) ORDER BY updated_at DESC LIMIT 1", [agent_id], |r| r.get(0)).optional()?)
    }
    /// Every conversation a blob has, newest first: the main conversations in
    /// its own sessions (`agent_id`) plus the side conversations it started as
    /// the asking peer (`link.peerAgentId`). Automation and hand-off sessions
    /// are never conversations. `project_id` filters on the stored or inferred
    /// project; archived rows appear only with `include_archived`.
    pub fn agent_conversations(&self, agent_id: &str, project_id: Option<&str>, include_archived: bool) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(
            "SELECT json_object(
                'id',s.id,
                'title',COALESCE(s.title_override,s.title),
                'state',s.state,
                'createdAt',s.created_at,
                'updatedAt',s.updated_at,
                'archived',json(CASE WHEN s.archived=1 THEN 'true' ELSE 'false' END),
                'projectId',COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(s.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=s.project_path LIMIT 1)),
                'projectName',COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(s.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=s.project_path LIMIT 1)),
                'kind',CASE WHEN json_extract(s.data,'$.link.kind')='side' THEN 'side' ELSE 'main' END,
                'agentId',s.agent_id,
                'peerAgentId',json_extract(s.data,'$.link.peerAgentId'),
                'topic',json_extract(s.data,'$.link.topic'),
                'spawnedFromSessionId',json_extract(s.data,'$.link.spawnedFromSessionId'),
                'originSessionId',json_extract(s.data,'$.link.originSessionId'),
                'messageCount',(SELECT COUNT(*) FROM messages m WHERE m.session_id=s.id AND m.role IN ('user','assistant'))
            ) FROM sessions s
            WHERE ((s.agent_id=?1 AND (json_extract(s.data,'$.link.kind') IS NULL OR json_extract(s.data,'$.link.kind') NOT IN ('automation','handoff')))
                OR (json_extract(s.data,'$.link.kind')='side' AND json_extract(s.data,'$.link.peerAgentId')=?1))
              AND (?2 OR s.archived=0)
              AND (?3 IS NULL OR COALESCE(json_extract(s.data,'$.projectId'),(SELECT p2.id FROM projects p2 WHERE p2.path=s.project_path LIMIT 1))=?3)
            ORDER BY s.updated_at DESC",
        )?;
        let rows = q.query_map(params![agent_id, include_archived, project_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|raw| Ok(serde_json::from_str(&raw)?)).collect()
    }
    /// Every project a bot has a non-archived conversation in, most recent
    /// activity first, plus its default project. The private workspace shows as
    /// `{id: null, name: "No project"}` when the bot has conversations there.
    pub fn agent_projects(&self, agent_id: &str) -> Result<Vec<Value>, StorageError> {
        let rows = self.agent_conversations(agent_id, None, false)?;
        let default_id = self.agent_get(agent_id)?["projectId"].as_str().map(str::to_owned);
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        // (project id, conversation count, latest activity)
        let mut groups: Vec<(Option<String>, i64, String)> = Vec::new();
        for row in &rows {
            let project = row["projectId"].as_str().map(str::to_owned);
            let at = row["updatedAt"].as_str().unwrap_or("").to_owned();
            match groups.iter_mut().find(|group| group.0 == project) {
                Some(group) => { group.1 += 1; if at > group.2 { group.2 = at; } }
                None => groups.push((project, 1, at)),
            }
        }
        if let Some(default) = &default_id {
            if !groups.iter().any(|group| group.0.as_ref() == Some(default)) { groups.push((Some(default.clone()), 0, String::new())); }
        }
        // Phase 9: a project the bot is hired into counts even with no
        // conversation yet. Read through the membership table, so a released
        // bot stops offering the project. The connection is already open here.
        let memberships: Vec<String> = {
            let mut q = c.prepare("SELECT project_id FROM project_members WHERE agent_id=?1 ORDER BY sort_order, hired_at, project_id")?;
            let rows = q.query_map([agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for id in memberships {
            if !groups.iter().any(|group| group.0.as_ref() == Some(&id)) { groups.push((Some(id), 0, String::new())); }
        }
        let mut out = Vec::new();
        for (project, count, at) in groups {
            let entry = match &project {
                Some(id) => {
                    let found: Option<(String, Option<String>)> = c.query_row("SELECT name,path FROM projects WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                    let Some((name, path)) = found else { continue };
                    let is_git = path.as_deref().is_some_and(|path| std::path::Path::new(path).join(".git").exists());
                    json!({"id":id,"name":name,"path":path,"isDefault":default_id.as_deref()==Some(id.as_str()),"conversationCount":count,"lastActivityAt":if at.is_empty() { Value::Null } else { json!(at) },"isGitRepo":is_git})
                }
                None => json!({"id":Value::Null,"name":"No project","path":Value::Null,"isDefault":false,"conversationCount":count,"lastActivityAt":at,"isGitRepo":false}),
            };
            out.push(entry);
        }
        out.sort_by(|a, b| b["lastActivityAt"].as_str().unwrap_or("").cmp(a["lastActivityAt"].as_str().unwrap_or("")));
        Ok(out)
    }
    /// The project of the bot's most recent non-archived conversation, or `None`.
    pub fn agent_last_project_id(&self, agent_id: &str) -> Result<Option<String>, StorageError> {
        Ok(self.agent_conversations(agent_id, None, false)?.first().and_then(|row| row["projectId"].as_str().map(str::to_owned)))
    }
    pub fn insert_question(&self, id: &str, session: &str, provider_id: &str, title: &str, questions: &Value, expires_at: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(()); }
        let data = json!({"id":id,"sessionId":session,"kind":"question","title":title,"detail":null,"choices":["answer","dismiss"],"questions":questions,"status":"pending"});
        c.execute("INSERT INTO permission_requests(id,session_id,provider_request_id,status,data,expires_at) VALUES(?1,?2,?3,'pending',?4,?5)", params![id, session, provider_id, data.to_string(), expires_at])?;
        Ok(())
    }
    /// The provider request id stored for a permission or question card.
    pub fn permission_provider_id(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT provider_request_id FROM permission_requests WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten())
    }
    /// The stored normalized `data` object for a permission or question card.
    pub fn permission_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row("SELECT data FROM permission_requests WHERE id=?1", [id], |r| r.get(0)).optional()?;
        Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)
    }
    /// The card's own stored status (`pending`, `resolving`, `resolved` or
    /// `expired`). This is the column every answer path moves; the JSON copy inside
    /// `data` can lag behind it (a failed reply puts a card back to `pending`
    /// without rewriting `data.status`), so a caller that must know whether the
    /// owner can still see a pending card reads this, not `permission_get`.
    pub fn permission_status(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT status FROM permission_requests WHERE id=?1", [id], |r| r.get(0)).optional()?)
    }
    /// Wave 14: the cards still waiting for the owner, oldest first, of one
    /// conversation (or every open conversation when `session` is empty). Only
    /// the fields the Retinue MCP shows: id, conversation, kind, title and detail.
    pub fn permissions_pending(&self, session: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        query_jsons(
            &c,
            "SELECT json_object('id',p.id,'sessionId',p.session_id,'kind',json_extract(p.data,'$.kind'),'title',json_extract(p.data,'$.title'),'detail',json_extract(p.data,'$.detail'),'choices',json_extract(p.data,'$.choices')) FROM permission_requests p JOIN sessions s ON s.id=p.session_id WHERE p.status='pending' AND s.archived=0 AND (?1='' OR p.session_id=?1) ORDER BY p.rowid",
            session,
        )
    }
    /// Wave 14: the latest recorded token counts of a turn, each `None` when the
    /// provider did not report it.
    pub fn turn_usage_tokens(&self, turn_id: &str) -> Result<(Option<i64>, Option<i64>), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(Option<i64>, Option<i64>)> = c.query_row(
            "SELECT input_tokens,output_tokens FROM usage_events WHERE turn_id=?1 ORDER BY rowid DESC LIMIT 1",
            [turn_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        Ok(row.unwrap_or((None, None)))
    }
    /// Marks a resolving question answered or dismissed. The row must be in the
    /// resolving state set by `begin_permission_reply`.
    pub fn resolve_question(&self, id: &str, status: &str) -> Result<(), StorageError> {
        if !["answered", "dismissed"].contains(&status) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE permission_requests SET status='resolved',data=json_set(data,'$.status',?2) WHERE id=?1 AND status='resolving'", params![id, status])?;
        if changed != 1 { return Err(StorageError::AgentConflict); }
        Ok(())
    }
    /// Whether this conversation is waiting for the owner to answer an
    /// `ask_user` question: a delegated turn that ended this way is not finished
    /// work, so the assignment stays open until the answer arrives.
    pub fn pending_question_exists(&self, session_id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM permission_requests WHERE session_id=?1 AND status='pending' AND json_extract(data,'$.kind')='question')", [session_id], |r| r.get(0))?)
    }
    /// The pending question cards of one conversation, oldest first, so a caller
    /// that must close them can work through each id.
    pub fn pending_questions_for_session(&self, session_id: &str) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT id FROM permission_requests WHERE session_id=?1 AND status='pending' AND json_extract(data,'$.kind')='question' ORDER BY rowid")?;
        let rows = q.query_map([session_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// Associates a question card with the assignment whose turn asked it. The
    /// daemon resolves the id from its own ledger, never from a caller's
    /// argument, and the first association stands: a repeated call, or one with
    /// a different id, leaves the stored one alone.
    pub fn question_set_delegation(&self, id: &str, delegation_id: &str) -> Result<(), StorageError> {
        if delegation_id.is_empty() { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE permission_requests SET data=json_set(data,'$.delegationId',?2) WHERE id=?1 AND json_extract(data,'$.kind')='question' AND json_extract(data,'$.delegationId') IS NULL",
            params![id, delegation_id],
        )?;
        Ok(())
    }
    /// Marks whether the answer to a question is still waiting for (or has not
    /// finished starting) a turn of its own. `true` records the moment, so the
    /// hold it creates can be bounded; `false` clears both, so a released
    /// assignment never reads as still waiting.
    pub fn question_mark_answer_pending(&self, id: &str, pending: bool) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if pending {
            c.execute(
                "UPDATE permission_requests SET data=json_set(data,'$.answerPending',json('true'),'$.answerPendingAt',?2) WHERE id=?1 AND json_extract(data,'$.kind')='question'",
                params![id, task_stamp()],
            )?;
        } else {
            c.execute(
                "UPDATE permission_requests SET data=json_remove(json_set(data,'$.answerPending',json('false')),'$.answerPendingAt') WHERE id=?1 AND json_extract(data,'$.kind')='question'",
                [id],
            )?;
        }
        Ok(())
    }
    /// Every question card of one assignment, whatever its status, oldest first.
    pub fn question_ids_for_delegation(&self, delegation_id: &str) -> Result<Vec<String>, StorageError> {
        if delegation_id.is_empty() { return Ok(Vec::new()); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT id FROM permission_requests WHERE json_extract(data,'$.kind')='question' AND json_extract(data,'$.delegationId')=?1 ORDER BY rowid")?;
        let rows = q.query_map([delegation_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// The still-pending question cards of one assignment, oldest first.
    pub fn pending_questions_for_delegation(&self, delegation_id: &str) -> Result<Vec<String>, StorageError> {
        if delegation_id.is_empty() { return Ok(Vec::new()); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT id FROM permission_requests WHERE status='pending' AND json_extract(data,'$.kind')='question' AND json_extract(data,'$.delegationId')=?1 ORDER BY rowid")?;
        let rows = q.query_map([delegation_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// Whether a question of this assignment still holds it open: one of its
    /// cards is unanswered, or it was answered/dismissed/expired and the answer
    /// has not started a turn yet. The second kind is bounded, so an answer whose
    /// queue item was deleted or whose queue stayed paused cannot hold the
    /// assignment for ever.
    ///
    /// A `resolving` card holds only while its claim is young: the claim is one
    /// transaction, so a card older than the hold lost its reply and must stop
    /// holding (the sweep expires it). A card with no timestamp was claimed by a
    /// build that did not record one, so it is treated as old for the same reason.
    ///
    /// Only an `ask_user` card (`mcp:` provider id) holds while `pending`: a
    /// provider's own question is answered through the live provider session, so
    /// once the turn this is read for has ended no answer can arrive and holding
    /// would leave the assignment waiting with nothing able to release it.
    pub fn question_holds_open(&self, delegation_id: &str) -> Result<bool, StorageError> {
        if delegation_id.is_empty() { return Ok(false); }
        let now = Utc::now();
        let cutoff = (now - QUESTION_ANSWER_HOLD).to_rfc3339_opts(SecondsFormat::Millis, true);
        let resolving_cutoff = (now - QUESTION_RESOLVING_HOLD).to_rfc3339_opts(SecondsFormat::Millis, true);
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM permission_requests WHERE json_extract(data,'$.kind')='question' AND json_extract(data,'$.delegationId')=?1 AND ((status='pending' AND COALESCE(provider_request_id,'') LIKE 'mcp:%') OR (status='resolving' AND (json_extract(data,'$.resolvingAt') IS NULL OR json_extract(data,'$.resolvingAt')>=?3)) OR (status IN ('resolved','expired') AND json_extract(data,'$.answerPending')=1 AND json_extract(data,'$.answerPendingAt')>=?2)))",
            params![delegation_id, cutoff, resolving_cutoff], |r| r.get(0),
        )?)
    }
    /// Expires question cards whose `resolving` claim is older than the resolving
    /// hold, returning `{id,sessionId}` for each so the caller can announce the
    /// change and let the assignment move on. Only question cards are touched.
    pub fn question_expire_stalled(&self) -> Result<Vec<Value>, StorageError> {
        let cutoff = (Utc::now() - QUESTION_RESOLVING_HOLD).to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows: Vec<(String, String)> = {
            let mut q = tx.prepare("SELECT id,session_id FROM permission_requests WHERE status='resolving' AND json_extract(data,'$.kind')='question' AND (json_extract(data,'$.resolvingAt') IS NULL OR json_extract(data,'$.resolvingAt')<=?1)")?;
            let collected = q.query_map([&cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            collected
        };
        for (id, _) in &rows {
            tx.execute(
                "UPDATE permission_requests SET status='expired',data=json_remove(json_set(data,'$.status','expired','$.resolution','answer_stalled'),'$.choice') WHERE id=?1 AND status='resolving'",
                [id],
            )?;
        }
        tx.commit()?;
        Ok(rows.into_iter().map(|(id, session_id)| json!({"id":id,"sessionId":session_id})).collect())
    }
    /// Question cards whose answer is marked pending but has not started a turn,
    /// older than the caller's bound, oldest first: `{id,sessionId,delegationId}`.
    /// The caller checks the conversation itself (a queued answer, a live turn) and
    /// releases the ones nothing can start.
    pub fn question_pending_answers(&self, before: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        query_jsons(&c,
            "SELECT json_object('id',id,'sessionId',session_id,'delegationId',json_extract(data,'$.delegationId')) FROM permission_requests WHERE json_extract(data,'$.kind')='question' AND json_extract(data,'$.answerPending')=1 AND json_extract(data,'$.answerPendingAt')<=?1 ORDER BY rowid",
            before)
    }
    /// Marks every pending card whose expiry has passed as `expired`, returning
    /// `{id,sessionId}` for each so the caller can announce the change. Expired
    /// cards are never treated as answered.
    pub fn expire_due_questions(&self, now: &str) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows: Vec<(String, String)> = {
            let mut q = tx.prepare("SELECT id,session_id FROM permission_requests WHERE status='pending' AND expires_at IS NOT NULL AND expires_at<=?1 AND json_extract(data,'$.kind') IS NOT 'proposal'")?;
            let collected = q.query_map([now], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            collected
        };
        for (id, _) in &rows {
            tx.execute("UPDATE permission_requests SET status='expired',data=json_set(data,'$.status','expired') WHERE id=?1 AND status='pending'", [id])?;
        }
        tx.commit()?;
        Ok(rows.into_iter().map(|(id, session_id)| json!({"id":id,"sessionId":session_id})).collect())
    }
    pub fn permission_kind(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT json_extract(data,'$.kind') FROM permission_requests WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0)).optional()?.flatten())
    }
    /// Record a pending proposal and surface it as a normal permission card
    /// (`kind: "proposal"`), so the main window, companion, tray badge and
    /// approval counts already include it. `record` names the proposal
    /// (`id`/`sessionId`/`agentId`/`kind`/`payload`); `permission` is the full
    /// card data the daemon built. Both rows are written together.
    pub fn insert_proposal(&self, record: &Value, permission: &Value, created_at: &str, expires_at: &str) -> Result<(), StorageError> {
        let id = record["id"].as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?;
        let session = record["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?;
        let kind = record["kind"].as_str().ok_or(StorageError::InvalidAgent)?;
        let agent_id = record["agentId"].as_str();
        let payload = &record["payload"];
        if !["project", "bot", "task", "playbook", "profile", "permission", "merge", "hire"].contains(&kind) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        tx.execute(
            "INSERT INTO proposals(id,session_id,agent_id,kind,payload,status,created_at) VALUES(?1,?2,?3,?4,?5,'pending',?6)",
            params![id, session, agent_id, kind, payload.to_string(), created_at],
        )?;
        tx.execute(
            "INSERT INTO permission_requests(id,session_id,provider_request_id,status,data,expires_at) VALUES(?1,?2,?3,'pending',?4,?5)",
            params![id, session, format!("proposal:{id}"), permission.to_string(), expires_at],
        )?;
        tx.commit()?;
        Ok(())
    }
    /// The stored proposal record, or `AgentNotFound` when it does not exist.
    pub fn proposal_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            "SELECT json_object('id',id,'sessionId',session_id,'agentId',agent_id,'kind',kind,'payload',json(payload),'status',status,'result',json(COALESCE(result,'null')),'createdAt',created_at,'decidedAt',decided_at) FROM proposals WHERE id=?1",
            [id],
            |r| r.get(0),
        ).optional()?;
        Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)
    }
    /// Claims a pending proposal for a decision (only one caller wins) and
    /// resolves its permission card in the same transaction. `choice` is the
    /// card's resolution label (`approve`/`reject`). Returns false when the
    /// proposal was not pending.
    pub fn proposal_decide(&self, id: &str, status: &str, result: Option<&Value>, decision: &str, decided_at: &str) -> Result<bool, StorageError> {
        if !["approved", "rejected"].contains(&status) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE proposals SET status=?2,result=?3,decided_at=?4 WHERE id=?1 AND status='pending'",
            params![id, status, result.map(Value::to_string), decided_at],
        )?;
        if changed != 1 { tx.rollback()?; return Ok(false); }
        tx.execute(
            "UPDATE permission_requests SET status='resolved',data=json_set(data,'$.status','resolved','$.choice',?2) WHERE id=?1 AND status IN ('pending','resolving')",
            params![id, decision],
        )?;
        tx.commit()?;
        Ok(true)
    }
    /// Marks every pending proposal whose 24-hour life has lapsed as `expired`,
    /// resolving its permission card too, and returns one row per proposal so
    /// the caller can announce the change. `cutoff` is the oldest `created_at`
    /// still alive (an injectable clock: the daemon passes `now - 24h`).
    pub fn expire_due_proposals(&self, cutoff: &str, decided_at: &str) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows: Vec<(String, String, Option<String>, String, String)> = {
            let mut q = tx.prepare("SELECT id,session_id,agent_id,kind,payload FROM proposals WHERE status='pending' AND created_at<=?1")?;
            let collected = q.query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.collect::<Result<Vec<_>, _>>()?;
            collected
        };
        for (id, _, _, _, _) in &rows {
            tx.execute("UPDATE proposals SET status='expired',decided_at=?2 WHERE id=?1 AND status='pending'", params![id, decided_at])?;
            tx.execute("UPDATE permission_requests SET status='expired',data=json_set(data,'$.status','expired') WHERE id=?1 AND status IN ('pending','resolving')", [id])?;
        }
        tx.commit()?;
        Ok(rows.into_iter().map(|(id, session_id, agent_id, kind, payload)| json!({
            "id": id, "sessionId": session_id, "agentId": agent_id, "kind": kind, "payload": serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null)
        })).collect())
    }
    /// Pending proposals, oldest first, for the Manager's handover.
    pub fn proposals_pending(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT json_object('id',id,'kind',kind,'payload',json(payload),'createdAt',created_at) FROM proposals WHERE status='pending' ORDER BY created_at")?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|value| Ok(serde_json::from_str(&value)?)).collect()
    }
    /// The last `limit` decided proposals, newest first, for the handover.
    pub fn proposals_recent_decisions(&self, limit: u32) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT json_object('id',id,'kind',kind,'payload',json(payload),'status',status,'decidedAt',decided_at) FROM proposals WHERE status IN ('approved','rejected') ORDER BY decided_at DESC, created_at DESC LIMIT ?1")?;
        let rows = q.query_map(params![limit.clamp(1, 50)], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|value| Ok(serde_json::from_str(&value)?)).collect()
    }
    // ── Manager knowledge (FIX36 D3): profile facts and the playbook ───────
    /// Every profile fact, locked first, then by category and key.
    pub fn manager_profile_list(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        profile_rows(&c)
    }
    /// One fact by its unique (category, key), or `None`.
    pub fn manager_profile_get(&self, category: &str, key: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            "SELECT json_object('id',id,'category',category,'key',key,'value',value,'source',source,'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at) FROM manager_profile WHERE category=?1 AND key=?2",
            params![category, key],
            |r| r.get(0),
        ).optional()?;
        Ok(raw.map(|value| serde_json::from_str::<Value>(&value)).transpose()?)
    }
    /// Insert a new fact or overwrite the value/source of an existing
    /// (category, key). `locked` is only applied when given; otherwise an
    /// existing lock is kept. Returns the stored row.
    pub fn manager_profile_put(&self, category: &str, key: &str, value: &str, source: &str, locked: Option<bool>) -> Result<Value, StorageError> {
        if !["identity","workflow","style","conventions","design","other"].contains(&category) { return Err(StorageError::InvalidAgent); }
        if !["said","learned","corrected"].contains(&source) { return Err(StorageError::InvalidAgent); }
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || key.chars().count() > 80 || value.is_empty() || value.chars().count() > 1000 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let existing: Option<String> = tx.query_row("SELECT id FROM manager_profile WHERE category=?1 AND key=?2", params![category, key], |r| r.get(0)).optional()?;
        match existing {
            Some(id) => {
                match locked {
                    Some(locked) => tx.execute("UPDATE manager_profile SET value=?2,source=?3,locked=?4,updated_at=?5 WHERE id=?1", params![id, value, source, locked, now])?,
                    None => tx.execute("UPDATE manager_profile SET value=?2,source=?3,updated_at=?4 WHERE id=?1", params![id, value, source, now])?,
                };
                let raw: String = tx.query_row(
                    "SELECT json_object('id',id,'category',category,'key',key,'value',value,'source',source,'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at) FROM manager_profile WHERE id=?1",
                    [id.as_str()], |r| r.get(0),
                )?;
                tx.commit()?;
                Ok(serde_json::from_str(&raw)?)
            }
            None => {
                let id = Uuid::new_v4().to_string();
                tx.execute("INSERT INTO manager_profile(id,category,key,value,source,locked,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)", params![id, category, key, value, source, locked.unwrap_or(false), now])?;
                let raw: String = tx.query_row(
                    "SELECT json_object('id',id,'category',category,'key',key,'value',value,'source',source,'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at) FROM manager_profile WHERE id=?1",
                    [id.as_str()], |r| r.get(0),
                )?;
                tx.commit()?;
                Ok(serde_json::from_str(&raw)?)
            }
        }
    }
    /// Delete one fact by id. Returns whether a row was removed.
    pub fn manager_profile_delete(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("DELETE FROM manager_profile WHERE id=?1", [id])? > 0)
    }
    /// Delete one fact by its unique (category, key). Returns whether a row was
    /// removed.
    pub fn manager_profile_delete_key(&self, category: &str, key: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("DELETE FROM manager_profile WHERE category=?1 AND key=?2", params![category, key.trim()])? > 0)
    }
    /// The current (latest) playbook version, or `AgentNotFound` (it is always
    /// seeded, so this only fails on a broken database).
    pub fn manager_playbook_current(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            "SELECT json_object('version',version,'text',text,'author',author,'createdAt',created_at) FROM manager_playbook ORDER BY version DESC LIMIT 1",
            [], |r| r.get(0),
        ).optional()?;
        Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)
    }
    /// The whole playbook history, newest first.
    pub fn manager_playbook_history(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT json_object('version',version,'text',text,'author',author,'createdAt',created_at) FROM manager_playbook ORDER BY version DESC")?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|value| Ok(serde_json::from_str(&value)?)).collect()
    }
    /// One playbook version by number.
    pub fn manager_playbook_get(&self, version: i64) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            "SELECT json_object('version',version,'text',text,'author',author,'createdAt',created_at) FROM manager_playbook WHERE version=?1",
            [version], |r| r.get(0),
        ).optional()?;
        Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)
    }
    /// Append a new playbook version (`user` or `manager`) and return it. The
    /// version number is `max + 1`, so history is append-only.
    pub fn manager_playbook_append(&self, text: &str, author: &str) -> Result<Value, StorageError> {
        if !["user","manager"].contains(&author) { return Err(StorageError::InvalidAgent); }
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 16000 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let next: i64 = tx.query_row("SELECT COALESCE(MAX(version),0)+1 FROM manager_playbook", [], |r| r.get(0))?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("INSERT INTO manager_playbook(version,text,author,created_at) VALUES(?1,?2,?3,?4)", params![next, text, author, now])?;
        let raw: String = tx.query_row(
            "SELECT json_object('version',version,'text',text,'author',author,'createdAt',created_at) FROM manager_playbook WHERE version=?1",
            [next], |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(serde_json::from_str(&raw)?)
    }
    /// Whether the next prompt for this session must carry a Manager handover.
    pub fn session_manager_handover(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let flag: Option<i64> = c.query_row("SELECT json_extract(data,'$.managerHandover') FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(flag == Some(1))
    }
    /// Arms (`true`) or clears the Manager handover for the next prompt.
    pub fn set_session_manager_handover(&self, id: &str, on: bool) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.managerHandover',?2) WHERE id=?1", params![id, if on { 1 } else { 0 }])?;
        Ok(())
    }
    /// FIX39 item 20: whether the next prompt for this session must carry a
    /// bounded recap of Retinue's own record. Only the fact is stored, never the
    /// text, so it survives a restart between the context loss and the prompt.
    pub fn session_recap_pending(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let flag: Option<i64> = c.query_row("SELECT json_extract(data,'$.recapPending') FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(flag == Some(1))
    }
    /// Arms (`true`) or clears the one-off recap for the next prompt.
    pub fn set_session_recap_pending(&self, id: &str, on: bool) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.recapPending',?2) WHERE id=?1", params![id, if on { 1 } else { 0 }])?;
        Ok(())
    }
    /// Whether the conversation has any user or assistant message, so a recap
    /// has something to summarise (a warm-up of a never-prompted session does
    /// not).
    pub fn session_has_conversation_history(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND role IN ('user','assistant'))", [id], |r| r.get(0))?)
    }
    /// The id of the newest user message, for provenance records that keep an id
    /// and never the text.
    pub fn session_latest_user_message_id(&self, session: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT id FROM messages WHERE session_id=?1 AND role='user' ORDER BY sequence DESC LIMIT 1", [session], |r| r.get::<_, String>(0)).optional()?)
    }
    /// The newest user message's text and `meta` (its `data.meta`, or null), for
    /// the follow-up suggestion (21 November 2026): one row, never a transcript.
    pub fn session_latest_user_message(&self, session: &str) -> Result<Option<(String, Value)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(String, String)> = c.query_row(
            "SELECT content, data FROM messages WHERE session_id=?1 AND role='user' ORDER BY sequence DESC LIMIT 1",
            [session],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        Ok(row.map(|(content, data)| {
            let meta = serde_json::from_str::<Value>(&data).ok().and_then(|data| data.get("meta").cloned()).unwrap_or(Value::Null);
            (content, meta)
        }))
    }
    /// The assistant text of the latest turn that replied, used to recognise a
    /// scheduled run that ended with the silent `(pass)`.
    pub fn latest_turn_reply(&self, session: &str) -> Result<Option<String>, StorageError> {
        let turn: Option<Option<String>> = {
            let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
            c.query_row("SELECT turn_id FROM messages WHERE session_id=?1 AND role='assistant' ORDER BY sequence DESC LIMIT 1", [session], |r| r.get(0)).optional()?
        };
        match turn.flatten().filter(|turn| !turn.is_empty()) {
            Some(turn) => self.turn_reply(session, &turn),
            None => Ok(None),
        }
    }
    /// Wave 13: whether a conversation changed anything since `since` (RFC3339):
    /// a recorded file change, or a tool that is not on the known read-only list.
    /// An unknown tool kind counts as a change, so a scheduled run is retried on
    /// its own only when it is known to have only read.
    pub fn session_acted_since(&self, session: &str, since: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM file_changes WHERE session_id=?1 AND json_extract(data,'$.createdAt')>=?2)
                OR EXISTS(SELECT 1 FROM tool_calls WHERE session_id=?1 AND json_extract(data,'$.startedAt')>=?2
                    AND lower(COALESCE(json_extract(data,'$.kind'),'other')) NOT IN ('read','search','fetch','think','grep','glob','list','ls','view','websearch','web_search','webfetch','web_fetch','todo','todoread','todowrite'))",
            params![session, since],
            |r| r.get(0),
        )?)
    }
    /// The latest assistant text of a turn, used to relay a side reply.
    pub fn turn_reply(&self, session: &str, turn: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let rows: Vec<String> = {
            let mut q = c.prepare("SELECT content FROM messages WHERE session_id=?1 AND turn_id=?2 AND role='assistant' ORDER BY sequence")?;
            let collected = q.query_map(params![session, turn], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            collected
        };
        let text = rows.join("\n\n").trim().to_owned();
        Ok((!text.is_empty()).then_some(text))
    }
    /// The first user message of a turn: what started it. Used to name a
    /// conversation from its first exchange without reading a transcript.
    pub fn turn_user_text(&self, session: &str, turn: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT content FROM messages WHERE session_id=?1 AND turn_id=?2 AND role='user' ORDER BY sequence LIMIT 1", params![session, turn], |r| r.get::<_, String>(0)).optional()?)
    }
    /// Whether a conversation already had an assistant reply in another turn, so
    /// a title written after the first reply can never be written again.
    pub fn session_replied_before(&self, session: &str, turn: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND role='assistant' AND turn_id IS NOT ?2)", params![session, turn], |r| r.get(0))?)
    }

    pub fn agent_get(&self, id:&str)->Result<Value,StorageError>{ validate_agent_id(id)?;self.read_in(&self.read_conn,|c| agent_read(c,id)) }
    pub fn agent_create(&self, input:&Value)->Result<(Value,Vec<Value>),StorageError>{
        validate_agent_fields(input,true)?;
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?; let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if input["systemRole"].as_str()==Some("manager"){let taken:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE system_role='manager')",[],|r|r.get(0))?;if taken{return Err(StorageError::AgentConflict)}}
        let runtime=input["runtimeId"].as_str().unwrap(); if !runtime_exists(&tx,runtime)?{return Err(StorageError::AgentNotFound)}
        // 28 November 2026: one default per runtime, and the store says so before
        // the row is written (the unique index behind it is only a backstop).
        if let Some(marker)=input["defaultFor"].as_str(){ if default_agents::runtime_taken(&tx,marker,None)?{ return Err(StorageError::AgentConflict); } }
        let id=Uuid::new_v4().to_string(); let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        let name=trimmed(input,"name"); let key=name.to_lowercase(); ensure_name_free(&tx,&key,None)?;
        let pos:i64=tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL",[runtime],|r|r.get(0))?;
        insert_agent(&tx,&id,input,&name,&key,pos,&now)?;
        let agent=agent_read(&tx,&id)?; let event=push_agent_event(&tx,"created",&agent)?; tx.commit()?; Ok((agent,vec![event]))
    }
    pub fn agent_update(&self,id:&str,input:&Value)->Result<(Value,Vec<Value>),StorageError>{
        validate_agent_id(id)?;validate_agent_fields(input,false)?; let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?; let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut old=agent_read(&tx,id)?; if old["archived"]==true{return Err(StorageError::AgentConflict)}
        let mut next=old.clone(); for k in ["name","runtimeId","description","instructions","color","outfit","look","model","thinking","serviceTier","approvalMode","customArgs","customEnv","maxConcurrency","defaultProject","notificationLevel","accountId","computerWorkplace","replyIcons"]{if let Some(v)=input.get(k){next[k]=v.clone();}}
        let name=next["name"].as_str().unwrap_or("").trim().to_owned(); let key=name.to_lowercase(); ensure_name_free(&tx,&key,Some(id))?;
        let old_runtime=old["runtimeId"].as_str().unwrap_or("").to_owned(); let runtime=next["runtimeId"].as_str().unwrap_or("").to_owned(); if !runtime_exists(&tx,&runtime)?{return Err(StorageError::AgentNotFound)}
        let old_order=if runtime!=old_runtime{active_order(&tx,&old_runtime)?}else{vec![]};
        let unchanged= ["name","runtimeId","description","instructions","color","outfit","look","model","thinking","serviceTier","approvalMode","customArgs","customEnv","maxConcurrency","defaultProject","notificationLevel","accountId","computerWorkplace","replyIcons"].iter().all(|k|next[*k]==old[*k]);
        if unchanged { tx.commit()?; return Ok((old,vec![])); }
        let color=next["color"].as_str().unwrap_or("mint");let color=if color.starts_with('#'){color.to_ascii_uppercase()}else{color.to_owned()};
        let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        if runtime!=old_runtime { let pos:i64=tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL",[&runtime],|r|r.get(0))?;tx.execute("UPDATE agents SET runtime_id=?2,sort_order=?3 WHERE id=?1",params![id,runtime,pos])?;shift_active(&tx,&old_runtime)?;let old_ids=old_order.iter().filter(|a|a["id"]!=id).map(|a|a["id"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>();assign_active_order(&tx,&old_ids,&old_order,&now)?; }
        tx.execute("UPDATE agents SET name=?2,name_key=?3,description=?4,instructions=?5,color=?6,outfit=?7,model=?8,thinking=?9,service_tier=?10,approval_mode=?11,custom_args=?12,custom_env=?13,max_concurrency=?14,default_project=?15,notification_level=?16,updated_at=?17 WHERE id=?1",params![id,name,key,next["description"].as_str().unwrap_or(""),next["instructions"].as_str().unwrap_or(""),color,next["outfit"].as_str().unwrap_or("auto"),nullable(&next["model"]),nullable(&next["thinking"]),nullable(&next["serviceTier"]),nullable(&next["approvalMode"]),next["customArgs"].to_string(),next["customEnv"].to_string(),next["maxConcurrency"].as_i64().unwrap_or(1),nullable(&next["defaultProject"]),nullable(&next["notificationLevel"]),now])?;
        tx.execute("UPDATE agents SET look=?2 WHERE id=?1",params![id,look_column(&next["look"])])?;
        tx.execute("UPDATE agents SET account_id=?2 WHERE id=?1",params![id,nullable(&next["accountId"])])?;
        tx.execute("UPDATE agents SET computer_workplace=?2 WHERE id=?1",params![id,next["computerWorkplace"].as_bool().unwrap_or(false)])?;
        tx.execute("UPDATE agents SET reply_icons=?2 WHERE id=?1",params![id,next["replyIcons"].as_bool().unwrap_or(false)])?;
        old=agent_read(&tx,id)?; let mut events=Vec::new();
        if runtime!=old_runtime {
            let after=active_order(&tx,&old_runtime)?;
            for previous in old_order {
                if previous["id"]==id {continue;}
                if let Some(current)=after.iter().find(|a|a["id"]==previous["id"]) {
                    if current["sortOrder"]!=previous["sortOrder"] {events.push(push_agent_event(&tx,"reordered",current)?);}
                }
            }
        }
        events.push(push_agent_event(&tx,"updated",&old)?);tx.commit()?; Ok((old,events))
    }
    /// Moves a bot onto another runtime of its provider. This is the daemon's
    /// own repair of a runtime id an executable move retired, not an edit the
    /// owner made, so it applies to an archived bot too and changes only the
    /// runtime and (when given) the model and effort. It is announced as an
    /// `agent.changed` like any other change.
    pub fn agent_repoint_runtime(&self,id:&str,runtime_id:&str,model:Option<&str>,thinking:Option<&str>)->Result<(Value,Vec<Value>),StorageError>{
        validate_agent_id(id)?;
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;
        let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old=agent_read(&tx,id)?;
        if old["runtimeId"].as_str()==Some(runtime_id){tx.commit()?;return Ok((old,vec![]));}
        if !runtime_exists(&tx,runtime_id)?{return Err(StorageError::AgentNotFound);}
        let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        let pos:i64=tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL",[runtime_id],|r|r.get(0))?;
        tx.execute("UPDATE agents SET runtime_id=?2,sort_order=?3,model=COALESCE(?4,model),thinking=COALESCE(?5,thinking),updated_at=?6 WHERE id=?1",params![id,runtime_id,pos,model,thinking,now])?;
        let agent=agent_read(&tx,id)?;let event=push_agent_event(&tx,"updated",&agent)?;tx.commit()?;Ok((agent,vec![event]))
    }
    pub fn agent_archive(&self,id:&str)->Result<(Value,Vec<Value>),StorageError>{
        validate_agent_id(id)?;let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;let old=agent_read(&tx,id)?;
        if old["systemRole"].as_str()==Some("manager"){return Err(StorageError::AgentConflict)}
        if old["archived"]==true{tx.commit()?;return Ok((old,vec![]));} let rt=old["runtimeId"].as_str().unwrap_or("").to_owned(); let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        let before=active_order(&tx,&rt)?;shift_active_except(&tx,&rt,id)?; tx.execute("UPDATE agents SET archived=1,updated_at=?2 WHERE id=?1",params![id,now])?;
        // Phase 9: an archived employee frees its preset, so hiring that preset
        // again makes a fresh bot instead of failing the unique index.
        tx.execute("UPDATE agents SET preset_id=NULL WHERE id=?1",params![id])?;
        let remaining=active_ids(&tx,&rt)?;assign_active_order(&tx,&remaining,&before,&now)?;
        let mut events=Vec::new();let archived=agent_read(&tx,id)?;events.push(push_agent_event(&tx,"archived",&archived)?);
        for a in changed_agents(&tx,&rt)?{if before.iter().find(|previous|previous["id"]==a["id"]).is_some_and(|previous|previous["sortOrder"]!=a["sortOrder"]){events.push(push_agent_event(&tx,"reordered",&a)?);}}
        tx.commit()?;Ok((archived,events))
    }
    /// Includes both sides of a bot-to-bot conversation, even when archived.
    pub fn agent_purge_sessions(&self, id: &str) -> Result<Vec<String>, StorageError> {
        validate_agent_id(id)?;
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut statement = c.prepare("SELECT id FROM sessions WHERE agent_id=?1 OR (json_extract(data,'$.link.kind')='side' AND json_extract(data,'$.link.peerAgentId')=?1) ORDER BY id")?;
        let ids = statement.query_map([id], |row| row.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(ids)
    }

    /// One transaction: a busy related conversation prevents every deletion.
    pub fn agent_purge(&self, id: &str) -> Result<(Vec<String>, Vec<Value>), StorageError> {
        validate_agent_id(id)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let agent = agent_read(&tx, id)?;
        if agent["systemRole"].as_str() == Some("manager") || agent["locked"] == true { return Err(StorageError::AgentConflict); }
        let sessions = {
            let mut statement = tx.prepare("SELECT id,state FROM sessions WHERE agent_id=?1 OR (json_extract(data,'$.link.kind')='side' AND json_extract(data,'$.link.peerAgentId')=?1) ORDER BY id")?;
            let rows = statement.query_map([id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            if rows.iter().any(|(_, state)| matches!(state.as_str(), "starting" | "working" | "cancelling" | "waiting_permission")) { return Err(StorageError::SessionActive); }
            rows.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
        };
        for session in &sessions {
            tx.execute("DELETE FROM active_turn_reservations WHERE session_id=?1", [session])?;
            tx.execute("DELETE FROM exec_snapshots WHERE session_id=?1", [session])?;
            tx.execute("DELETE FROM usage_valuations WHERE usage_event_id IN (SELECT id FROM usage_events WHERE session_id=?1)", [session])?;
            for table in ["messages", "tool_calls", "file_changes", "permission_requests", "usage_events", "turns", "queued_prompts", "proposals", "team_queue"] {
                tx.execute(&format!("DELETE FROM {table} WHERE session_id=?1"), [session])?;
            }
            tx.execute("DELETE FROM app_events WHERE json_valid(payload) AND (json_extract(payload,'$.sessionId')=?1 OR json_extract(payload,'$.session.id')=?1 OR (event_type='session.changed' AND json_extract(payload,'$.id')=?1))", [session])?;
            tx.execute("DELETE FROM automation_runs WHERE session_id=?1", [session])?;
            tx.execute("UPDATE automations SET enabled=0,pause_reason='conversation_deleted',reuse_session_id=NULL WHERE reuse_session_id=?1", [session])?;
            tx.execute("DELETE FROM sessions WHERE id=?1", [session])?;
        }
        tx.execute("DELETE FROM automation_runs WHERE automation_id IN (SELECT id FROM automations WHERE agent_id=?1)", [id])?;
        tx.execute("DELETE FROM automations WHERE agent_id=?1", [id])?;
        tx.execute("DELETE FROM memory_versions WHERE record_id IN (SELECT id FROM memory_records WHERE scope='blob' AND scope_id=?1)", [id])?;
        tx.execute("DELETE FROM memory_fts WHERE record_id IN (SELECT id FROM memory_records WHERE scope='blob' AND scope_id=?1)", [id])?;
        tx.execute("DELETE FROM memory_records WHERE scope='blob' AND scope_id=?1", [id])?;
        tx.execute("DELETE FROM skill_agent_settings WHERE agent_id=?1", [id])?;
        // Wave 3: a purged bot's learned skills go with it. Their folders are
        // removed by the daemon, which holds the data folder.
        tx.execute("DELETE FROM skills WHERE source='agent' AND learned_by=?1", [id])?;
        tx.execute("DELETE FROM proposals WHERE agent_id=?1", [id])?;
        tx.execute("DELETE FROM app_events WHERE event_type='agent.changed' AND json_extract(payload,'$.agentId')=?1", [id])?;
        // Phase 9: a purged bot leaves every project's team.
        tx.execute("DELETE FROM project_members WHERE agent_id=?1", [id])?;
        // 28 November 2026: a purged default leaves a marker keyed by its coding
        // agent, so `agent.ensureDefaults` never makes it again.
        default_agents::tombstone_on_purge(&tx, id, &Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true))?;
        tx.execute("DELETE FROM agents WHERE id=?1", [id])?;
        let event = push_agent_event(&tx, "deleted", &agent)?;
        tx.commit()?;
        Ok((sessions, vec![event]))
    }

    pub fn agent_reorder(&self,runtime:&str,ids:&[String])->Result<(Vec<Value>,Vec<Value>),StorageError>{
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;if !runtime_exists(&tx,runtime)?{return Err(StorageError::AgentNotFound)}
        let current=active_ids(&tx,runtime)?; let mut supplied=ids.to_vec(); supplied.sort();let mut sorted=current.clone();sorted.sort(); if supplied!=sorted{return Err(StorageError::InvalidAgent)}
        let before=active_order(&tx,runtime)?;let before_ids=before.iter().map(|a|a["id"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>();if before_ids==ids{tx.commit()?;return Ok((before,vec![]));}let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);shift_active(&tx,runtime)?;
        assign_active_order(&tx,ids,&before,&now)?;
        let after=active_order(&tx,runtime)?;let mut events=Vec::new();for a in &after{let oldpos=before.iter().find(|x|x["id"]==a["id"]).and_then(|x|x["sortOrder"].as_i64());if oldpos!=a["sortOrder"].as_i64(){events.push(push_agent_event(&tx,"reordered",a)?);}}
        tx.commit()?;Ok((after,events))
    }
    pub fn replay_events(&self, after: u64, limit: usize) -> Result<Vec<Value>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let min: Option<u64> = conn
            .query_row("SELECT MIN(sequence) FROM app_events", [], |r| r.get(0))
            .optional()?
            .flatten();
        let rows = {
            let mut s=conn.prepare("SELECT sequence,event_id,timestamp,event_type,payload FROM app_events WHERE sequence>?1 ORDER BY sequence LIMIT ?2")?;
            let iter = s.query_map(params![after, limit as u64], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            iter.collect::<Result<Vec<_>, _>>()?
        };
        if let Some(m) = min {
            if after + 1 < m && after != 0 {
                return Ok(vec![json!({"replayAvailable":false,"earliestSequence":m})]);
            }
        }
        rows.into_iter().map(|(sequence,event_id,timestamp,event_type,payload)|Ok(json!({"v":1,"eventId":event_id,"sequence":sequence,"timestamp":timestamp,"type":event_type,"payload":serde_json::from_str::<Value>(&payload)?}))).collect()
    }
    pub fn latest_sequence(&self) -> Result<u64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT COALESCE(MAX(sequence),0) FROM app_events",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn upsert_runtime(&self, runtime: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("INSERT INTO runtimes(id,host_id,provider,protocol,executable,version,auth_state,status,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(id) DO UPDATE SET host_id=excluded.host_id,provider=excluded.provider,protocol=excluded.protocol,executable=excluded.executable,version=excluded.version,auth_state=excluded.auth_state,status=excluded.status,data=excluded.data",params![runtime["id"].as_str().unwrap_or(""),runtime["hostId"].as_str().unwrap_or("host_windows_local"),runtime["provider"].as_str().unwrap_or(""),runtime["protocolFamily"].as_str().unwrap_or(""),runtime["executablePath"].as_str().unwrap_or(""),runtime["version"].as_str(),runtime["authState"].as_str().unwrap_or("unknown"),runtime["status"].as_str().unwrap_or("offline"),runtime.to_string()])?;
        Ok(())
    }
    pub fn runtimes(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut s = c.prepare("SELECT data FROM runtimes ORDER BY provider")?;
        let vals = s
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        vals.into_iter()
            .map(|v| Ok(serde_json::from_str(&v)?))
            .collect()
    }
    /// Read one persisted model catalog. A hit counts as stale downstream.
    pub fn catalog_cache_get(&self, key: &str) -> Result<Option<(String, Value)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT fetched_at,value_json FROM model_catalog_cache WHERE key=?1")?;
        let row = q.query_row([key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?;
        row.map(|(fetched_at, value)| Ok((fetched_at, serde_json::from_str::<Value>(&value)?))).transpose()
    }
    /// Persist one model catalog under its cache key.
    pub fn catalog_cache_put(&self, key: &str, runtime_id: &str, provider: &str, fetched_at: &str, value: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO model_catalog_cache(key,runtime_id,provider,fetched_at,value_json) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(key) DO UPDATE SET runtime_id=excluded.runtime_id,provider=excluded.provider,fetched_at=excluded.fetched_at,value_json=excluded.value_json",
            params![key, runtime_id, provider, fetched_at, value.to_string()],
        )?;
        Ok(())
    }
    /// Drop persisted catalogs for one runtime, or every runtime when `None`.
    pub fn catalog_cache_clear(&self, runtime_id: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        match runtime_id {
            Some(runtime_id) => { c.execute("DELETE FROM model_catalog_cache WHERE runtime_id=?1", [runtime_id])?; }
            None => { c.execute("DELETE FROM model_catalog_cache", [])?; }
        }
        Ok(())
    }
    pub fn create_session(
        &self,
        id: &str,
        runtime_id: &str,
        provider: &str,
        project: &str,
        title: &str,
    ) -> Result<(), StorageError> {
        self.create_session_for_agent(id,runtime_id,provider,project,title,None)
    }
    pub fn create_session_for_agent(
        &self,
        id: &str,
        runtime_id: &str,
        provider: &str,
        project: &str,
        title: &str,
        agent_id: Option<&str>,
    ) -> Result<(), StorageError> {
        self.create_session_for_agent_with_model_lock(id, runtime_id, provider, project, title, agent_id, None)
    }
    // Session creation mirrors the persisted column set; a struct would only relocate the fields.
    #[allow(clippy::too_many_arguments)]
    pub fn create_session_for_agent_with_model_lock(
        &self,
        id: &str,
        runtime_id: &str,
        provider: &str,
        project: &str,
        title: &str,
        agent_id: Option<&str>,
        model_lock: Option<&Value>,
    ) -> Result<(), StorageError> {
        if model_lock.is_some_and(|lock| {
            !lock.is_object()
                || !["model", "thinking"].iter().all(|key| lock.get(*key).is_some_and(|value| value.is_null() || value.as_str().is_some()))
        }) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(agent_id)=agent_id {
            let row:Option<(String,bool)>=tx.query_row("SELECT runtime_id,archived FROM agents WHERE id=?1",[agent_id],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            let (agent_runtime,archived)=row.ok_or(StorageError::AgentNotFound)?;
            if archived {return Err(StorageError::AgentConflict)}
            if agent_runtime!=runtime_id {return Err(StorageError::InvalidAgent)}
        }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        tx.execute("INSERT INTO sessions(id,runtime_id,provider,project_path,title,state,created_at,updated_at,agent_id,model_lock_json) VALUES(?1,?2,?3,?4,?5,'starting',?6,?6,?7,?8)",params![id,runtime_id,provider,project,title,now,agent_id,model_lock.map(Value::to_string)])?;tx.commit()?;
        Ok(())
    }
    pub fn set_session_model_lock(&self, id: &str, model_lock: &Value) -> Result<Value, StorageError> {
        if !model_lock.is_object()
            || !["model", "thinking"].iter().all(|key| model_lock.get(*key).is_some_and(|value| value.is_null() || value.as_str().is_some()))
        { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET model_lock_json=?2,updated_at=?3 WHERE id=?1",
            params![id, model_lock.to_string(), Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        session_event_summary_locked(&c, id)
    }
    /// Writes a conversation's new model lock and, when the provider needs a
    /// fresh context, discards the saved provider handle in the same SQLite
    /// transaction. Two separate writes could leave the provider id cleared
    /// while the old lock survived (or the reverse) if the second failed.
    pub fn session_apply_model_change(&self, id: &str, model_lock: &Value, clear_provider: bool) -> Result<Value, StorageError> {
        if !model_lock.is_object()
            || !["model", "thinking"].iter().all(|key| model_lock.get(*key).is_some_and(|value| value.is_null() || value.as_str().is_some()))
        { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let changed = if clear_provider {
            tx.execute(
                "UPDATE sessions SET model_lock_json=?2,provider_session_id=NULL,resumable=0,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.providerTurns',0),updated_at=?3 WHERE id=?1",
                params![id, model_lock.to_string(), now],
            )?
        } else {
            tx.execute(
                "UPDATE sessions SET model_lock_json=?2,updated_at=?3 WHERE id=?1",
                params![id, model_lock.to_string(), now],
            )?
        };
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        let summary = session_event_summary_locked(&tx, id)?;
        tx.commit()?;
        Ok(summary)
    }
    pub fn set_session_exec_snapshot(&self,session_id:&str,snapshot_id:&str,first:bool)->Result<(),StorageError>{
        let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session_id], |r| r.get(0))?;
        if !exists { return Ok(()); }
        if first { c.execute("UPDATE sessions SET first_exec_snapshot_id=COALESCE(first_exec_snapshot_id,?2) WHERE id=?1",params![session_id,snapshot_id])?; }
        else { c.execute("UPDATE sessions SET latest_exec_snapshot_id=?2 WHERE id=?1",params![session_id,snapshot_id])?; }
        Ok(())
    }
    pub fn claude_instruction_sha256(&self,session_id:&str)->Result<Option<String>,StorageError>{
        let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;Ok(c.query_row("SELECT claude_instruction_sha256 FROM sessions WHERE id=?1",[session_id],|r|r.get(0))?)
    }
    pub fn codex_thread_instruction_sha256(&self,session_id:&str)->Result<Option<String>,StorageError>{
        let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;Ok(c.query_row("SELECT codex_thread_instruction_sha256 FROM sessions WHERE id=?1",[session_id],|r|r.get(0))?)
    }
    // Snapshot creation mirrors the persisted columns; a struct would only relocate the fields.
    #[allow(clippy::too_many_arguments)]
    pub fn create_exec_snapshot(&self,session_id:&str,turn_id:&str,id:&str,requested:&Value,applied:&Value,evidence:&Value,instruction_sha256:Option<&str>,adapter_flags:&Value,status:&str)->Result<Value,StorageError>{
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let session:Option<(String,String,Option<String>)>=tx.query_row("SELECT runtime_id,provider,agent_id FROM sessions WHERE id=?1",[session_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let (runtime,provider,agent)=session.ok_or(StorageError::AgentNotFound)?;
        let belongs:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM turns WHERE id=?1 AND session_id=?2)",params![turn_id,session_id],|r|r.get(0))?;
        if !belongs||!matches!(status,"applied"|"partial"|"rejected"|"runtime_default"){return Err(StorageError::InvalidAgent)}
        let requested=snapshot_requested(requested);let applied=snapshot_outcomes(applied);let evidence=snapshot_evidence(evidence);let adapter_flags=snapshot_flags(adapter_flags);
        let instruction_sha256=instruction_sha256.filter(|hash|hash.len()==64&&hash.bytes().all(|b|b.is_ascii_hexdigit()));
        let created=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        tx.execute("INSERT INTO exec_snapshots(id,session_id,turn_id,agent_id,runtime_id,provider,created_at,requested_json,applied_json,evidence_json,instruction_sha256,adapter_flags_json,status) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![id,session_id,turn_id,agent,runtime,provider,created,requested.to_string(),applied.to_string(),evidence.to_string(),instruction_sha256,adapter_flags.to_string(),status])?;
        tx.execute("UPDATE sessions SET first_exec_snapshot_id=COALESCE(first_exec_snapshot_id,?2),latest_exec_snapshot_id=?2 WHERE id=?1",params![session_id,id])?;
        let value=exec_snapshot_read(&tx,id)?.ok_or(StorageError::InvalidAgent)?;tx.commit()?;Ok(value)
    }
    /// Atomically records a preflight-rejected turn, user message, rejected
    /// snapshot and rejection event. This path intentionally creates no capacity reservation.
    // Rejected-turn recording mirrors the persisted columns; a struct would only relocate the fields.
    #[allow(clippy::too_many_arguments)]
    pub fn reject_exec_turn(&self,session_id:&str,turn_id:&str,snapshot_id:&str,text:&str,requested:&Value,applied:&Value,evidence:&Value,instruction_sha256:Option<&str>,adapter_flags:&Value,event_payload:&Value)->Result<(Value,Value),StorageError>{
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (runtime,provider,agent):(String,String,Option<String>)=tx.query_row("SELECT runtime_id,provider,agent_id FROM sessions WHERE id=?1",[session_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);
        tx.execute("INSERT INTO turns(id,session_id,state,created_at,completed_at,failure_class) VALUES(?1,?2,'error',?3,?3,'config_unsupported')",params![turn_id,session_id,now])?;
        let sequence:i64=tx.query_row("SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",[session_id],|r|r.get(0))?;
        let message_id=Uuid::new_v4().to_string();tx.execute("INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at) VALUES(?1,?2,?3,?4,'user',?5,?6)",params![message_id,session_id,turn_id,sequence,text,now])?;
        let requested=snapshot_requested(requested);let applied=snapshot_outcomes(applied);let evidence=snapshot_evidence(evidence);let flags=snapshot_flags(adapter_flags);
        let hash=instruction_sha256.filter(|h|h.len()==64&&h.bytes().all(|b|b.is_ascii_hexdigit()));
        tx.execute("INSERT INTO exec_snapshots(id,session_id,turn_id,agent_id,runtime_id,provider,created_at,requested_json,applied_json,evidence_json,instruction_sha256,adapter_flags_json,status) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,'rejected')",params![snapshot_id,session_id,turn_id,agent,runtime,provider,now,requested.to_string(),applied.to_string(),evidence.to_string(),hash,flags.to_string()])?;
        tx.execute("UPDATE sessions SET first_exec_snapshot_id=COALESCE(first_exec_snapshot_id,?2),latest_exec_snapshot_id=?2 WHERE id=?1",params![session_id,snapshot_id])?;
        let mut payload=event_payload.clone();payload["sessionId"]=json!(session_id);payload["turnId"]=json!(turn_id);payload["snapshotId"]=json!(snapshot_id);
        let event_id=Uuid::new_v4().to_string();tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'exec.options.rejected',?3)",params![event_id,now,payload.to_string()])?;
        let event=json!({"v":1,"eventId":event_id,"sequence":tx.last_insert_rowid(),"timestamp":now,"type":"exec.options.rejected","payload":payload});
        let snapshot=exec_snapshot_read(&tx,snapshot_id)?.ok_or(StorageError::InvalidAgent)?;tx.commit()?;Ok((snapshot,event))
    }
    /// Adds normalized adapter evidence to an admitted snapshot and persists
    /// the corresponding options event in the same transaction.
    pub fn update_exec_snapshot_evidence(&self,turn_id:&str,outcomes:&Value)->Result<(Value,Value),StorageError>{
        let mut c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id:Option<String>=tx.query_row("SELECT id FROM exec_snapshots WHERE turn_id=?1",[turn_id],|r|r.get(0)).optional()?;let id=id.ok_or(StorageError::AgentNotFound)?;
        let snapshot=exec_snapshot_read(&tx,&id)?.ok_or(StorageError::AgentNotFound)?;
        let applied=snapshot_outcomes(outcomes);let evidence=snapshot_evidence(outcomes);
        let failed=outcomes.as_object().is_some_and(|m|m.values().any(|v|v["applied"]==false));
        let pending=outcomes.as_object().is_some_and(|m|m.values().any(|v|v["applied"].is_null()));
        let status=if failed||pending{"partial"}else{"applied"};
        tx.execute("UPDATE exec_snapshots SET applied_json=?2,evidence_json=?3,status=?4 WHERE id=?1",params![id,applied.to_string(),evidence.to_string(),status])?;
        if snapshot["provider"]=="claude"&&outcomes["instructions"]["applied"]==true { tx.execute("UPDATE sessions SET claude_instruction_sha256=?2 WHERE id=?1",params![snapshot["sessionId"].as_str().unwrap_or(""),snapshot["instructionSha256"].as_str()])?; }
        if snapshot["provider"]=="codex"&&outcomes["instructions"]["applied"]==true {
            // A successful new-thread turn proves the text installed at
            // thread/start: keep the first write only (COALESCE). An
            // applied-with-evidence change on an existing thread proves the
            // installed text moved, so it takes the explicit overwrite path.
            let session=snapshot["sessionId"].as_str().unwrap_or("");let hash=snapshot["instructionSha256"].as_str();
            if outcomes["instructions"]["evidenceKind"].as_str()==Some("provider_echo") {
                tx.execute("UPDATE sessions SET codex_thread_instruction_sha256=?2 WHERE id=?1",params![session,hash])?;
            } else {
                tx.execute("UPDATE sessions SET codex_thread_instruction_sha256=COALESCE(codex_thread_instruction_sha256,?2) WHERE id=?1",params![session,hash])?;
            }
        }
        let payload=json!({"sessionId":snapshot["sessionId"],"turnId":turn_id,"agentId":snapshot["agentId"],"runtimeId":snapshot["runtimeId"],"requested":snapshot["requested"],"applied":outcomes,"snapshotId":id});
        let event_id=Uuid::new_v4().to_string();let now=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'exec.options.changed',?3)",params![event_id,now,payload.to_string()])?;
        let event=json!({"v":1,"eventId":event_id,"sequence":tx.last_insert_rowid(),"timestamp":now,"type":"exec.options.changed","payload":payload});
        let updated=exec_snapshot_read(&tx,&id)?.ok_or(StorageError::InvalidAgent)?;tx.commit()?;Ok((updated,event))
    }
    pub fn exec_snapshot_get(&self,id:&str)->Result<Option<Value>,StorageError>{let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;exec_snapshot_read(&c,id)}
    pub fn exec_snapshot_latest(&self,session_id:&str)->Result<Option<Value>,StorageError>{let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let id:Option<String>=c.query_row("SELECT latest_exec_snapshot_id FROM sessions WHERE id=?1",[session_id],|r|r.get(0)).optional()?.flatten();match id{Some(id)=>exec_snapshot_read(&c,&id),None=>Ok(None)}}
    pub fn exec_snapshot_list(&self,session_id:&str,after:Option<&str>,limit:u32)->Result<(Vec<Value>,Option<String>),StorageError>{
        let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;let limit=limit.clamp(1,200) as i64;
        let mut q=c.prepare("SELECT id FROM exec_snapshots WHERE session_id=?1 AND (?2 IS NULL OR (created_at,id)>(SELECT created_at,id FROM exec_snapshots WHERE id=?2)) ORDER BY created_at,id LIMIT ?3")?;
        let ids=q.query_map(params![session_id,after,limit+1],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        let next=if ids.len()>limit as usize{ids.get(limit as usize-1).cloned()}else{None};let ids=ids.into_iter().take(limit as usize).collect::<Vec<_>>();let mut values=Vec::new();for id in ids{if let Some(v)=exec_snapshot_read(&c,&id)?{values.push(v)}}Ok((values,next))
    }
    pub fn set_session_provider_id(
        &self,
        id: &str,
        provider_id: &str,
        resumable: bool,
    ) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Ok(()); }
        c.execute("UPDATE sessions SET provider_session_id=?2,resumable=?3 WHERE id=?1",params![id,provider_id,resumable])?;
        Ok(())
    }
    pub fn sessions(&self) -> Result<Vec<Value>, StorageError> { self.session_list(false) }
    pub fn session_list(&self, include_archived: bool) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut s=c.prepare("SELECT id,runtime_id,provider,provider_session_id,project_path,COALESCE(title_override,title),state,resumable,created_at,updated_at,agent_id,archived,model_lock_json,json_extract(data,'$.link'),COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path),'Casual'),limited_until,COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path)),COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path)),(SELECT f.id FROM fanouts f WHERE f.id=json_extract(sessions.data,'$.fanoutId')),(SELECT CASE WHEN json_valid(q.overrides_json) THEN json_extract(q.overrides_json,'$.approvalMode') END FROM projects q WHERE q.id=COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path))),(SELECT m.created_at FROM messages m WHERE m.session_id=sessions.id AND m.role IN ('user','assistant') ORDER BY m.sequence DESC LIMIT 1),limit_auto_resume,limit_snoozed,snoozed_until_needed,json_extract(data,'$.origin'),json_extract(data,'$.import'),CASE WHEN json_extract(data,'$.import') IS NOT NULL AND resumable!=0 AND provider_session_id IS NOT NULL AND EXISTS(SELECT 1 FROM agents a JOIN runtimes r ON r.id=a.runtime_id WHERE a.id=sessions.agent_id AND r.provider=sessions.provider) THEN 1 ELSE 0 END FROM sessions WHERE (?1 OR archived=0) ORDER BY updated_at DESC")?;
        let iter=s.query_map([include_archived],|r|{
            let mut row=json!({"id":r.get::<_,String>(0)?,"runtimeId":r.get::<_,String>(1)?,"provider":r.get::<_,String>(2)?,"providerSessionId":r.get::<_,Option<String>>(3)?,"projectPath":r.get::<_,String>(4)?,"title":r.get::<_,String>(5)?,"state":r.get::<_,String>(6)?,"resumable":r.get::<_,bool>(7)?,"createdAt":r.get::<_,String>(8)?,"updatedAt":r.get::<_,String>(9)?,"agentId":r.get::<_,Option<String>>(10)?,"archived":r.get::<_,bool>(11)?,"modelLock":r.get::<_,Option<String>>(12)?.and_then(|value|serde_json::from_str::<Value>(&value).ok()),"link":r.get::<_,Option<String>>(13)?.and_then(|value|serde_json::from_str::<Value>(&value).ok()),"workspaceLabel":r.get::<_,String>(14)?,"limitedUntil":r.get::<_,Option<String>>(15)?,"projectId":r.get::<_,Option<String>>(16)?,"projectName":r.get::<_,Option<String>>(17)?,"fanoutId":r.get::<_,Option<String>>(18)?,"projectApprovalMode":r.get::<_,Option<String>>(19)?,"lastMessageAt":r.get::<_,Option<String>>(20)?});
            // The two per-conversation limit choices travel only while the
            // conversation is waiting for a limit.
            if row["state"] == "limited" {
                row["limitAutoResume"] = json!(r.get::<_, bool>(21)?);
                row["limitSnoozed"] = json!(r.get::<_, bool>(22)?);
            }
            // The owner's snooze is independent of the limit state, and present
            // only while it is set.
            if r.get::<_, bool>(23)? { row["snoozed"] = json!(true); }
            // The origin a conversation was started from (B2, 14 November 2026):
            // present only when it has one, never null.
            if let Some(origin) = r.get::<_, Option<String>>(24)?.and_then(|value| serde_json::from_str::<Value>(&value).ok()) { row["origin"] = origin; }
            // Conversation import (22 November 2026): the list row carries the
            // same `imported` mark as the event summary, so the read-only banner
            // is there after a restart, not only after a live change.
            let import_meta = r.get::<_, Option<String>>(25)?.and_then(|value| serde_json::from_str::<Value>(&value).ok()).unwrap_or(Value::Null);
            if let Some(imported) = imported_summary(import_meta, r.get::<_, i64>(26)? != 0) { row["imported"] = imported; }
            Ok(row)
        })?;
        iter.collect::<Result<Vec<_>, _>>()
            .map_err(StorageError::from)
    }
    pub fn session_exists(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [id], |r| r.get(0))?)
    }
    pub fn session_state(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT state FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?)
    }
    /// The few session fields the recovery hooks decide with. Reading them must
    /// not load the conversation: a turn-end hook asks only what kind of session
    /// this is, which provider runs it and whether it is archived. The scalar
    /// columns are included because they cost nothing to read from the same row.
    pub fn session_brief(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            "SELECT json_object('id',id,'runtimeId',runtime_id,'agentId',agent_id,'provider',provider,'providerSessionId',provider_session_id,'projectPath',project_path,'title',COALESCE(title_override,title),'titleOverride',title_override,'titleSource',json_extract(data,'$.titleSource'),'state',state,'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'projectId',COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path)),'link',json_extract(data,'$.link'),'importMeta',json_extract(data,'$.import'),'resumableNow',json(CASE WHEN resumable!=0 AND provider_session_id IS NOT NULL AND EXISTS(SELECT 1 FROM agents a JOIN runtimes r ON r.id=a.runtime_id WHERE a.id=sessions.agent_id AND r.provider=sessions.provider) THEN 'true' ELSE 'false' END),'lastMessageAt',(SELECT m.created_at FROM messages m WHERE m.session_id=sessions.id AND m.role IN ('user','assistant') ORDER BY m.sequence DESC LIMIT 1)) FROM sessions WHERE id=?1",
            [id],
            |r| r.get(0),
        ).optional()?;
        let mut brief: Value = serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?;
        let imported = imported_summary(brief.get("importMeta").cloned().unwrap_or(Value::Null), brief["resumableNow"].as_bool() == Some(true));
        if let Some(object) = brief.as_object_mut() { object.remove("importMeta"); object.remove("resumableNow"); }
        if let Some(imported) = imported { brief["imported"] = imported; }
        Ok(brief)
    }
    pub fn session_event_summary(&self, id: &str) -> Result<Value, StorageError> {
        self.read_in(&self.read_conn, |c| session_event_summary_locked(c, id))
    }
    pub fn session_rename(&self, id: &str, title: &str) -> Result<Value, StorageError> {
        let title = title.trim();
        let count = title.chars().count();
        if !(1..=120).contains(&count) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE sessions SET title_override=?2,updated_at=?3 WHERE id=?1", params![id, title, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        session_event_summary_locked(&c, id)
    }
    /// Writes a title derived from the first prompt, but only while the row
    /// still carries a default title (`'New chat'` or the agent's own name), no
    /// user message exists yet, the row is not a side conversation and the user
    /// has not renamed it. It writes `title`, never `title_override`, so a user
    /// rename always wins, and marks the title's provenance `rule` in
    /// `data.titleSource` so a later model title (28 November 2026) may replace
    /// exactly this one. Returns the summary when a row changed.
    pub fn session_auto_title(&self, id: &str, title: &str) -> Result<Option<Value>, StorageError> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 120 { return Ok(None); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET title=?2,updated_at=?3,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.titleSource','rule') WHERE id=?1 AND title_override IS NULL AND (title='New chat' OR title=COALESCE((SELECT name FROM agents WHERE agents.id=sessions.agent_id),'')) AND json_extract(data,'$.link.kind') IS NOT 'side' AND NOT EXISTS(SELECT 1 FROM messages m WHERE m.session_id=sessions.id AND m.role='user')",
            params![id, title, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
        if changed == 0 { return Ok(None); }
        Ok(Some(session_event_summary_locked(&c, id)?))
    }
    /// Writes the model-written title after a conversation's first reply, and
    /// only while the row still shows the title the automatic rule wrote
    /// (`data.titleSource = 'rule'`), has no owner rename and is not a side
    /// conversation. A provider title or an owner rename is therefore never
    /// overwritten. It writes `title`, never `title_override`, and marks the
    /// source `model`. Returns the summary when a row changed.
    pub fn session_model_title(&self, id: &str, title: &str) -> Result<Option<Value>, StorageError> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 120 { return Ok(None); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET title=?2,updated_at=?3,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.titleSource','model') WHERE id=?1 AND title_override IS NULL AND json_extract(data,'$.titleSource')='rule' AND json_extract(data,'$.link.kind') IS NOT 'side'",
            params![id, title, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
        if changed == 0 { return Ok(None); }
        Ok(Some(session_event_summary_locked(&c, id)?))
    }
    /// Merges top-level keys into a session's `data` object (RFC 7396 patch).
    pub fn merge_session_data(&self, id: &str, fields: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE sessions SET data=json_patch(COALESCE(NULLIF(data,''),'{}'),json(?2)) WHERE id=?1", params![id, fields.to_string()])?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }
    /// Whether a conversation was created lazily and has not started its
    /// provider yet (`data.lazyStart`, cleared once the provider installs).
    /// Clears a new conversation's "run the project's setup script" flag and says whether it was set.
    /// One statement, so the script can never be taken twice.
    pub fn session_take_setup_pending(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("UPDATE sessions SET data=json_remove(data,'$.setupPending') WHERE id=?1 AND json_extract(data,'$.setupPending')=1", [id])? > 0)
    }
    pub fn session_lazy_start(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let flag: Option<i64> = c.query_row("SELECT json_extract(data,'$.lazyStart') FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(flag == Some(1))
    }
    /// Clears the lazy-start marker once a prompt has been delivered.
    pub fn clear_session_lazy_start(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET data=json_remove(data,'$.lazyStart') WHERE id=?1", [id])?;
        Ok(())
    }
    /// How many prompts have reached the adapter for the current provider
    /// context. Most providers never save a session that received no prompt,
    /// so the count decides whether a provider id is resumable and whether
    /// replacing the context actually loses anything.
    pub fn session_provider_turns(&self, id: &str) -> Result<u32, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let turns: Option<i64> = c.query_row("SELECT json_extract(data,'$.providerTurns') FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(turns.unwrap_or(0).max(0) as u32)
    }
    /// Whether the current provider context has had a delivered prompt, for the
    /// decisions that must not lose a real context-loss notice. A session stored
    /// before `providerTurns` existed has no such key (absent, not 0): for those
    /// the stored user and assistant messages stand in, but only when the row
    /// already held a provider context (a saved handle or `resumable`). A
    /// brand-new session that is still receiving its first message has neither,
    /// so its first activation stays silent. An explicit 0 still means no turns.
    pub fn session_had_provider_turns(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(Option<i64>, Option<String>, bool)> = c
            .query_row("SELECT json_extract(data,'$.providerTurns'),provider_session_id,resumable FROM sessions WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((turns, provider_id, resumable)) = row else { return Ok(false); };
        if let Some(turns) = turns { return Ok(turns > 0); }
        if !resumable && provider_id.is_none_or(|value| value.is_empty()) { return Ok(false); }
        let has_message: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND role IN ('user','assistant'))", [id], |r| r.get(0))?;
        Ok(has_message)
    }
    /// Whether the conversation already holds user turns, even if no prompt
    /// has reached a provider yet. A model change in such a conversation can
    /// lose the thread of what the user asked, so it is warned about.
    pub fn session_has_user_messages(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND role='user')", [id], |r| r.get(0))?;
        Ok(exists)
    }
    /// Records that a prompt reached the adapter for the current provider
    /// context and returns the new count.
    pub fn increment_session_provider_turns(&self, id: &str) -> Result<u32, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.providerTurns',COALESCE(json_extract(data,'$.providerTurns'),0)+1) WHERE id=?1",
            [id],
        )?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        let turns: Option<i64> = c.query_row("SELECT json_extract(data,'$.providerTurns') FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
        Ok(turns.unwrap_or(0).max(0) as u32)
    }
    /// Starts a new provider context: the previous context's turns no longer apply.
    pub fn reset_session_provider_turns(&self, id: &str) -> Result<(), StorageError> {
        self.merge_session_data(id, &json!({"providerTurns": 0}))
    }
    /// Whether a provider handle may be resumed. Only a context that has had a
    /// prompt qualifies; providers usually do not save an empty session.
    pub fn set_session_resumable(&self, id: &str, resumable: bool) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET resumable=?2 WHERE id=?1", params![id, resumable])?;
        Ok(())
    }
    /// The id of the project whose folder is exactly `path`, if any.
    pub fn project_id_for_path(&self, path: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT id FROM projects WHERE path=?1 LIMIT 1", [path], |r| r.get(0)).optional()?)
    }
    pub fn session_provider_title(&self, id: &str, title: &str) -> Result<Option<Value>, StorageError> {
        let title = title.trim();
        let count = title.chars().count();
        if !(1..=120).contains(&count) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE sessions SET title=?2,updated_at=?3,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.titleSource','provider') WHERE id=?1 AND title_override IS NULL",
            params![id, title, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)],
        )?;
        if changed == 0 {
            let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [id], |r| r.get(0))?;
            return if exists { Ok(None) } else { Err(StorageError::AgentNotFound) };
        }
        Ok(Some(session_event_summary_locked(&c, id)?))
    }
    pub fn session_archive(&self, id: &str, archived: bool) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE sessions SET archived=?2,updated_at=?3 WHERE id=?1", params![id, archived, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        session_event_summary_locked(&c, id)
    }
    pub fn session_delete(&self, id: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let state: Option<String> = tx.query_row("SELECT state FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?;
        let state = state.ok_or(StorageError::AgentNotFound)?;
        if matches!(state.as_str(), "starting" | "working" | "cancelling" | "waiting_permission") { return Err(StorageError::SessionActive); }
        tx.execute("DELETE FROM active_turn_reservations WHERE session_id=?1", [id])?;
        tx.execute("DELETE FROM exec_snapshots WHERE session_id=?1", [id])?;
        tx.execute("DELETE FROM usage_valuations WHERE usage_event_id IN (SELECT id FROM usage_events WHERE session_id=?1)", [id])?;
        for table in ["messages", "tool_calls", "file_changes", "permission_requests", "usage_events", "turns", "team_queue"] {
            tx.execute(&format!("DELETE FROM {table} WHERE session_id=?1"), [id])?;
        }
        tx.execute("DELETE FROM queued_prompts WHERE session_id=?1", [id])?;
        tx.execute("DELETE FROM app_events WHERE json_valid(payload) AND (json_extract(payload,'$.sessionId')=?1 OR json_extract(payload,'$.session.id')=?1 OR (event_type='session.changed' AND json_extract(payload,'$.id')=?1))", [id])?;
        tx.execute("DELETE FROM sessions WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }
    // ── Durable prompt queue ───────────────────────────────────────────────
    /// Elect exactly one recovery decision owner for a terminal turn.
    pub fn watchdog_claim_turn(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("UPDATE turns SET data=json_set(data,'$.retryDecision',json_object('decision','deciding')) WHERE id=?1 AND json_type(data,'$.retryDecision') IS NULL", [id])? == 1)
    }
    /// Keep the last reset as a watermark so an expired window cannot re-arm.
    /// A new episode takes the global experiment's value and clears any snooze.
    pub fn watchdog_limit(&self, id: &str, reset: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let auto_resume = !matches!(
            c.query_row("SELECT value FROM settings WHERE key='experimental.resumeAfterUsageLimits'", [], |r| r.get::<_, String>(0)).optional()?.as_deref(),
            Some("false")
        );
        c.execute("UPDATE sessions SET state='limited',limit_auto_resume=CASE WHEN state='limited' THEN limit_auto_resume ELSE ?3 END,limit_snoozed=CASE WHEN state='limited' THEN limit_snoozed ELSE 0 END,limited_until=CASE WHEN recovery_count<3 AND ?2 IS NOT NULL AND (?2 > COALESCE(json_extract(data,'$.lastLimitReset'),'')) THEN ?2 ELSE NULL END,continuation_pending=0 WHERE id=?1", params![id,reset,auto_resume])?;
        Ok(())
    }
    pub fn watchdog_interrupted(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET continuation_pending=1 WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn watchdog_clear_pending(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET continuation_pending=0 WHERE id=?1", [id])?;
        Ok(())
    }
    /// The sessions whose usage-limit window is due, for the one-second sweep.
    /// A small read instead of the full session list on every tick; the caller
    /// still re-checks the condition atomically in `watchdog_enqueue`.
    /// A session that can never be enqueued — its automatic continuations are
    /// used up, it is an unattended automation, it opted out with
    /// `limit_auto_resume=0`, or it is snoozed — is not returned at all, so the
    /// sweep stops re-querying it every second. The conditions are the ones
    /// `watchdog_enqueue` refuses on, kept in step by hand.
    pub fn watchdog_due_sessions(&self, now: &str) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut s = c.prepare("SELECT id FROM sessions WHERE state='limited' AND limited_until IS NOT NULL AND limited_until<=?1 AND archived=0 AND recovery_count<3 AND limit_auto_resume!=0 AND limit_snoozed=0 AND json_extract(data,'$.link.kind') IS NOT 'automation'")?;
        let rows = s.query_map([now], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }
    pub fn watchdog_retry_idle(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("UPDATE sessions SET state='idle' WHERE id=?1 AND state='retrying'", [id])? == 1)
    }
    pub fn watchdog_reset(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        // A user prompt (or a completed turn) starts a fresh recovery budget:
        // the exhaustion flag belongs to the episode that used the last three
        // continuations, so it is cleared with the counters.
        c.execute("UPDATE sessions SET limited_until=NULL,continuation_pending=0,recovery_count=0,limit_snoozed=0,data=json_remove(COALESCE(NULLIF(data,''),'{}'),'$.autoContinueExhausted') WHERE id=?1", [id])?;
        Ok(())
    }
    /// Settle a session whose automatic continuations are used up, once.
    ///
    /// This is the only place that decides an exhausted session is exhausted:
    /// it repeats the exact conditions `watchdog_enqueue` refuses on, so the two
    /// cannot disagree, and the `autoContinueExhausted` flag makes a second call
    /// a no-op. A user prompt that wins the race clears `recovery_count` and
    /// moves the state on, which makes this update match nothing: the prompt
    /// wins. Not for automation sessions, whose rules are unchanged.
    pub fn watchdog_settle_exhausted(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let changed = c.execute(
            "UPDATE sessions SET state='idle',limited_until=NULL,continuation_pending=0,limit_snoozed=0,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.autoContinueExhausted',json('true')),updated_at=?2 WHERE id=?1 AND archived=0 AND recovery_count>=3 AND json_extract(data,'$.link.kind') IS NOT 'automation' AND json_extract(data,'$.autoContinueExhausted') IS NOT 1 AND (state='limited' OR (continuation_pending=1 AND state NOT IN ('starting','working','cancelling','waiting_permission')))",
            params![id, now],
        )?;
        Ok(changed == 1)
    }
    /// Atomically consume a pending recovery and create exactly one durable
    /// continuation. Neither the original prompt nor a recap is copied here.
    pub fn watchdog_enqueue(&self, id: &str, limited: bool, now: &str) -> Result<bool, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute("UPDATE sessions SET state='idle',continuation_pending=0,recovery_count=recovery_count+1,limit_snoozed=0,data=CASE WHEN ?2 THEN json_set(data,'$.lastLimitReset',limited_until) ELSE data END,limited_until=NULL WHERE id=?1 AND archived=0 AND recovery_count<3 AND json_extract(data,'$.link.kind') IS NOT 'automation' AND ((?2 AND state='limited' AND limited_until IS NOT NULL AND limited_until<=?3) OR (NOT ?2 AND continuation_pending=1 AND state NOT IN ('starting','working','cancelling','waiting_permission'))) AND NOT EXISTS(SELECT 1 FROM queued_prompts WHERE session_id=?1 AND kind='retry' AND status IN ('queued','sending'))", params![id,limited,now])?;
        if changed == 0 { return Ok(false); }
        tx.execute("UPDATE turns SET data=json_set(data,'$.recoveryHandled',json('true')) WHERE session_id=?1 AND json_extract(data,'$.watchdogInterrupted')=1", [id])?;
        let count: i64 = tx.query_row("SELECT recovery_count FROM sessions WHERE id=?1", [id], |r| r.get(0))?;
        let queue_id = Uuid::new_v4().to_string();
        let params = queue_params_with_send_id(&queue_id, &json!({"text":"Continue where you left off.","attachments":[],"meta":{"kind":"auto_retry","retryOf":format!("watchdog:{id}"),"attempt":count}}));
        tx.execute("INSERT INTO queued_prompts(id,session_id,position,params_json,kind,due_at,status,error,created_at,updated_at) VALUES(?1,?2,-1,?3,'retry',?4,'queued',NULL,?4,?4)", params![queue_id,id,params,now])?;
        tx.commit()?;
        Ok(true)
    }
    /// Append one validated prompt to a session's durable queue. The caller
    /// owns user-facing validation; storage checks that the session exists.
    pub fn queue_add(&self, session_id: &str, params: &Value, kind: &str, due_at: Option<&str>) -> Result<Value, StorageError> {
        if !["user", "send_later", "retry"].contains(&kind) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let position: i64 = tx.query_row("SELECT COALESCE(MAX(position)+1,0) FROM queued_prompts WHERE session_id=?1", [session_id], |r| r.get(0))?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let params_json = queue_params_with_send_id(&id, params);
        tx.execute("INSERT INTO queued_prompts(id,session_id,position,params_json,kind,due_at,status,error,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,'queued',NULL,?7,?7)", params![id,session_id,position,params_json,kind,due_at,now])?;
        tx.commit()?;
        Ok(queued_prompt_dto(&id,session_id,position,&params_json,kind,due_at,"queued",None,&now,Utc::now()))
    }
    /// Insert one plain prompt at the head of a session's queue, shifting the
    /// other rows down. Used when a steer falls back to the 2A queue so the
    /// user's text is tried again before anything already waiting.
    pub fn queue_add_front(&self, session_id: &str, params: &Value) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        tx.execute("UPDATE queued_prompts SET position=position+1 WHERE session_id=?1", [session_id])?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let params_json = queue_params_with_send_id(&id, params);
        tx.execute("INSERT INTO queued_prompts(id,session_id,position,params_json,kind,due_at,status,error,created_at,updated_at) VALUES(?1,?2,0,?3,'user',NULL,'queued',NULL,?4,?4)", params![id,session_id,params_json,now])?;
        tx.commit()?;
        Ok(queued_prompt_dto(&id,session_id,0,&params_json,"user",None,"queued",None,&now,Utc::now()))
    }
    /// Full list for a session: scheduled items by due time first, then plain
    /// items by position. `lateBySecs` is derived here, never stored.
    pub fn queue_list(&self, session_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now();
        let mut q = c.prepare("SELECT id,position,params_json,kind,due_at,status,error,created_at FROM queued_prompts WHERE session_id=?1 ORDER BY CASE WHEN kind IN ('send_later','retry') THEN 0 ELSE 1 END,due_at,position,created_at,id")?;
        let rows = q.query_map([session_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,Option<String>>(6)?,r.get::<_,String>(7)?)))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows.into_iter().map(|(id,position,params,kind,due,status,error,created)| queued_prompt_dto(&id,session_id,position,&params,&kind,due.as_deref(),&status,error.as_deref(),&created,now)).collect())
    }
    pub fn queue_get(&self, session_id: &str, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now();
        let row = c.query_row("SELECT position,params_json,kind,due_at,status,error,created_at FROM queued_prompts WHERE session_id=?1 AND id=?2", params![session_id,id], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,String>(6)?))).optional()?;
        let (position,params,kind,due,status,error,created) = row.ok_or(StorageError::AgentNotFound)?;
        Ok(queued_prompt_dto(id,session_id,position,&params,&kind,due.as_deref(),&status,error.as_deref(),&created,now))
    }
    /// Finds the queued item a client-supplied id created, so a resent queue add
    /// returns the first item instead of adding a duplicate. Served by
    /// `idx_queued_prompts_client_id`, the expression index over params_json.
    pub fn queue_item_by_client_id(&self, session_id: &str, client_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now();
        let row = c.query_row("SELECT id,position,params_json,kind,due_at,status,error,created_at FROM queued_prompts WHERE session_id=?1 AND json_extract(params_json,'$.clientMessageId')=?2 ORDER BY created_at,id LIMIT 1", params![session_id,client_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?,r.get::<_,Option<String>>(6)?,r.get::<_,String>(7)?))).optional()?;
        Ok(row.map(|(id,position,params,kind,due,status,error,created)| queued_prompt_dto(&id,session_id,position,&params,&kind,due.as_deref(),&status,error.as_deref(),&created,now)))
    }
    pub fn queue_count_queued(&self, session_id: &str) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM queued_prompts WHERE session_id=?1 AND status='queued'", [session_id], |r| r.get(0))?)
    }
    pub fn queue_has_queued(&self, session_id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM queued_prompts WHERE session_id=?1 AND status='queued')", [session_id], |r| r.get(0))?)
    }
    /// Whether this conversation still holds the queued answer to one question:
    /// the prompt an `ask_user` answer travels back in. Used by the restart
    /// reconciliation, so an answer that can still start a turn keeps holding its
    /// assignment open and one that cannot is released.
    pub fn queue_has_question_answer(&self, session_id: &str, question_id: &str) -> Result<bool, StorageError> {
        if question_id.is_empty() { return Ok(false); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM queued_prompts WHERE session_id=?1 AND status IN ('queued','sending') AND json_extract(params_json,'$.meta.kind')='question_answer' AND json_extract(params_json,'$.meta.questionId')=?2)",
            params![session_id, question_id], |r| r.get(0),
        )?)
    }
    /// Edit a still-queued item. `text` replaces the text; `due_at` is
    /// `None` to leave scheduling alone, `Some(None)` to convert to a plain
    /// item, and `Some(Some(at))` to schedule it.
    pub fn queue_update(&self, session_id: &str, id: &str, text: Option<&str>, due_at: Option<Option<&str>>) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(i64,String,String,String,Option<String>)> = tx.query_row("SELECT position,params_json,status,kind,due_at FROM queued_prompts WHERE session_id=?1 AND id=?2", params![session_id,id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional()?;
        let (position,mut params_json,status,mut kind,mut due) = row.ok_or(StorageError::AgentNotFound)?;
        if status != "queued" { return Err(StorageError::AgentConflict); }
        if let Some(text) = text {
            let mut params: Value = serde_json::from_str(&params_json)?;
            params["text"] = json!(text);
            params_json = params.to_string();
        }
        if let Some(next) = due_at {
            // Picking a time (or none) replaces "when the limit resets".
            if let Ok(mut params) = serde_json::from_str::<Value>(&params_json) {
                if let Some(map) = params.as_object_mut() { if map.remove("whenLimitResets").is_some() { params_json = params.to_string(); } }
            }
            match next {
                None => { kind = "user".to_owned(); due = None; }
                Some(value) => { kind = "send_later".to_owned(); due = Some(value.to_owned()); }
            }
        }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("UPDATE queued_prompts SET params_json=?2,kind=?3,due_at=?4,updated_at=?5 WHERE id=?1", params![id,&params_json,&kind,&due,&now])?;
        tx.commit()?;
        Ok(queued_prompt_dto(id,session_id,position,&params_json,&kind,due.as_deref(),"queued",None,&now,Utc::now()))
    }
    /// Edit an item that failed with an ambiguous outcome (Retinue stopped while
    /// sending it). The owner's confirmation is what allows the edit, so the
    /// `ambiguous` marker is cleared, but the item stays `failed`: editing never
    /// sends it, and only an explicit `send_now` claims it afterwards.
    pub fn queue_revise_failed(&self, session_id: &str, id: &str, text: Option<&str>, due_at: Option<Option<&str>>) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // position, params_json, status, kind, due_at, error
        type FailedRow = (i64,String,String,String,Option<String>,Option<String>);
        let row: Option<FailedRow> = tx.query_row("SELECT position,params_json,status,kind,due_at,error FROM queued_prompts WHERE session_id=?1 AND id=?2", params![session_id,id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
        let (position,params_json,status,mut kind,mut due,error) = row.ok_or(StorageError::AgentNotFound)?;
        if status != "failed" { return Err(StorageError::AgentConflict); }
        let mut params: Value = serde_json::from_str(&params_json)?;
        let previous_text = params.get("text").and_then(Value::as_str).map(str::to_owned);
        if let Some(text) = text { params["text"] = json!(text); }
        if let Some(object) = params.as_object_mut() { object.remove("ambiguous"); }
        // The send id may be reused only while the text is unchanged: the replay
        // rule answers a stored message under that id by comparing its content,
        // so an edited resend under the old id would be refused as "already used
        // for a different message". A changed text is a genuinely new send and
        // takes a fresh id, leaving the old row's evidence untouched.
        if text.is_some_and(|text| Some(text) != previous_text.as_deref()) {
            let fresh = format!("q-{}", Uuid::new_v4().simple());
            params["sendId"] = json!(fresh);
        }
        if let Some(next) = due_at {
            match next {
                None => { kind = "user".to_owned(); due = None; }
                Some(value) => { kind = "send_later".to_owned(); due = Some(value.to_owned()); }
            }
        }
        let params_json = params.to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("UPDATE queued_prompts SET params_json=?2,kind=?3,due_at=?4,updated_at=?5 WHERE id=?1", params![id,&params_json,&kind,&due,&now])?;
        tx.commit()?;
        Ok(queued_prompt_dto(id,session_id,position,&params_json,&kind,due.as_deref(),"failed",error.as_deref(),&now,Utc::now()))
    }
    /// Replace the order of a session's queued plain items. `ids` must be
    /// exactly that set, otherwise the request is invalid.
    pub fn queue_reorder(&self, session_id: &str, ids: &[String]) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Vec<String> = {
            let mut q = tx.prepare("SELECT id FROM queued_prompts WHERE session_id=?1 AND status='queued' AND kind='user'")?;
            let rows = q.query_map([session_id], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            rows
        };
        let mut requested = ids.to_vec(); requested.sort();
        let mut current = existing; current.sort();
        if requested != current { return Err(StorageError::InvalidAgent); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        for (index, id) in ids.iter().enumerate() {
            tx.execute("UPDATE queued_prompts SET position=?2,updated_at=?3 WHERE session_id=?4 AND id=?1 AND status='queued'", params![id,index as i64,now,session_id])?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn queue_delete(&self, session_id: &str, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("DELETE FROM queued_prompts WHERE session_id=?1 AND id=?2 AND status IN ('queued','failed')", params![session_id,id])?;
        if changed == 0 {
            let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM queued_prompts WHERE session_id=?1 AND id=?2)", params![session_id,id], |r| r.get(0))?;
            return if exists { Err(StorageError::AgentConflict) } else { Err(StorageError::AgentNotFound) };
        }
        Ok(())
    }
    /// Move one queued plain item to the head of the plain queue.
    pub fn queue_move_to_front(&self, session_id: &str, id: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let status: Option<String> = tx.query_row("SELECT status FROM queued_prompts WHERE session_id=?1 AND id=?2", params![session_id,id], |r| r.get(0)).optional()?;
        match status.as_deref() {
            Some("queued") => {}
            Some(_) => return Err(StorageError::AgentConflict),
            None => return Err(StorageError::AgentNotFound),
        }
        let mut ordered: Vec<String> = {
            let mut q = tx.prepare("SELECT id FROM queued_prompts WHERE session_id=?1 AND status='queued' AND kind='user' ORDER BY position,created_at,id")?;
            let rows = q.query_map([session_id], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            rows
        };
        if let Some(index) = ordered.iter().position(|candidate| candidate == id) { ordered.remove(index); }
        ordered.insert(0, id.to_owned());
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        for (index, item) in ordered.iter().enumerate() {
            tx.execute("UPDATE queued_prompts SET position=?2,updated_at=?3 WHERE session_id=?4 AND id=?1 AND status='queued'", params![item,index as i64,now,session_id])?;
        }
        tx.commit()?;
        Ok(())
    }
    /// Atomically claim the next eligible item. When `allow_plain` is false
    /// only due scheduled items are candidates, so a paused session never
    /// auto-sends a plain prompt.
    pub fn queue_claim_next(&self, session_id: &str, now: &str, allow_plain: bool, include_waiters: bool) -> Result<Option<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String,i64,String,String,Option<String>)> = tx.query_row(
            "SELECT id,position,params_json,kind,due_at FROM queued_prompts WHERE session_id=?1 AND status='queued' AND ((kind IN ('send_later','retry') AND due_at IS NOT NULL AND due_at<=?2) OR (?3 AND kind='user')) AND (?4 OR COALESCE(json_extract(params_json,'$.whenLimitResets'),0)!=1) ORDER BY CASE WHEN kind IN ('send_later','retry') THEN 0 ELSE 1 END,COALESCE(json_extract(params_json,'$.whenLimitResets'),0),due_at,position,created_at,id LIMIT 1",
            params![session_id,now,allow_plain,include_waiters],
            |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
        ).optional()?;
        let Some((id,position,params,kind,due)) = row else { tx.commit()?; return Ok(None); };
        let changed = tx.execute("UPDATE queued_prompts SET status='sending',updated_at=?2 WHERE id=?1 AND status='queued'", params![id,now])?;
        tx.commit()?;
        if changed == 0 { return Ok(None); }
        Ok(Some(queued_prompt_dto(&id,session_id,position,&params,&kind,due.as_deref(),"sending",None,now,Utc::now())))
    }
    /// Claim one specific queued item (used by `send_now` on an idle session).
    /// A previously `failed` item can be retried: claiming it clears `error` and
    /// the `ambiguous` marker (the owner has confirmed the resend) and keeps its
    /// position.
    pub fn queue_claim(&self, session_id: &str, id: &str, now: &str) -> Result<Option<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute("UPDATE queued_prompts SET status='sending',error=NULL,params_json=json_remove(params_json,'$.ambiguous'),updated_at=?3 WHERE session_id=?1 AND id=?2 AND status IN ('queued','failed')", params![session_id,id,now])?;
        if changed == 0 { tx.commit()?; return Ok(None); }
        let (position,params,kind,due): (i64,String,String,Option<String>) = tx.query_row("SELECT position,params_json,kind,due_at FROM queued_prompts WHERE id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
        tx.commit()?;
        Ok(Some(queued_prompt_dto(id,session_id,position,&params,&kind,due.as_deref(),"sending",None,now,Utc::now())))
    }
    pub fn queue_mark_sent(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("DELETE FROM queued_prompts WHERE id=?1 AND status='sending'", [id])?;
        Ok(())
    }
    pub fn queue_mark_failed(&self, id: &str, error: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE queued_prompts SET status='failed',error=?2,updated_at=?3 WHERE id=?1 AND status='sending'", params![id,error,now])?;
        Ok(())
    }
    /// Mark a claimed send failed because its outcome is unknown: the agent may
    /// already have received it. The failure and the `ambiguous` marker are one
    /// statement, so the marker can never be separated from the failure that
    /// needs it (the boot rewrite at `recover_restart_state` writes the same
    /// pair). Such an item is never claimed by the drain, and resending it needs
    /// the owner's `confirmResend`.
    pub fn queue_mark_failed_ambiguous(&self, id: &str, error: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE queued_prompts SET status='failed',error=?2,params_json=json_set(params_json,'$.ambiguous',json('true')),updated_at=?3 WHERE id=?1 AND status='sending'", params![id,error,now])?;
        Ok(())
    }
    /// Return a claimed item to the queue without changing its position or
    /// flagging a failure. Used when a provider reports a transient conflict
    /// (for example a turn that started between the idle check and the send).
    pub fn queue_requeue(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE queued_prompts SET status='queued',error=NULL,updated_at=?2 WHERE id=?1 AND status='sending'", params![id,now])?;
        Ok(())
    }
    pub fn queue_due_sessions(&self, now: &str) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT DISTINCT session_id FROM queued_prompts WHERE status='queued' AND kind IN ('send_later','retry') AND due_at IS NOT NULL AND due_at<=?1")?;
        let rows = q.query_map([now], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows)
    }
    /// Every conversation that holds queued messages at startup, with what the
    /// daemon needs to decide whether to send them or hold them (22 November
    /// 2026): the oldest waiting message's time, the last turn's state and the
    /// conversation's own state.
    pub fn queue_startup_review(&self) -> Result<Vec<QueueStartupRow>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT q.session_id, MIN(q.created_at), (SELECT t.state FROM turns t WHERE t.session_id=q.session_id ORDER BY t.created_at DESC LIMIT 1), (SELECT s.state FROM sessions s WHERE s.id=q.session_id) FROM queued_prompts q WHERE q.status='queued' AND q.kind='user' GROUP BY q.session_id")?;
        let rows = q.query_map([], |r| Ok(QueueStartupRow { session_id: r.get(0)?, oldest_at: r.get(1)?, last_turn_state: r.get(2)?, session_state: r.get(3)? }))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    /// How many messages wait in each conversation's queue, for the lists that
    /// show a waiting queue outside its conversation (22 November 2026).
    pub fn queue_overview(&self) -> Result<Vec<(String, i64)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT session_id, COUNT(*) FROM queued_prompts WHERE status='queued' AND kind='user' GROUP BY session_id")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn queue_paused_sessions(&self) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT DISTINCT session_id FROM queued_prompts WHERE status='queued' AND kind='user'")?;
        let rows = q.query_map([], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows)
    }
    /// The session's pending automatic-retry item, if one is queued or being sent.
    /// Returns `{id,retryOf,attempt}` or `None`.
    pub fn queue_pending_retry(&self, session_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(String, String)> = c.query_row(
            "SELECT id,params_json FROM queued_prompts WHERE session_id=?1 AND kind='retry' AND status IN ('queued','sending') ORDER BY created_at,id LIMIT 1",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        Ok(row.map(|(id, params)| {
            let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
            json!({"id":id,"retryOf":params["meta"]["retryOf"],"attempt":params["meta"]["attempt"]})
        }))
    }
    /// Remove every pending retry item for a session, returning what was removed
    /// so the caller can record the cancel in the original turn's audit data.
    pub fn queue_delete_retries(&self, session_id: &str) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = {
            let mut q = tx.prepare("SELECT id,params_json FROM queued_prompts WHERE session_id=?1 AND kind='retry' AND status IN ('queued','sending')")?;
            let collected = q.query_map([session_id], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?;
            collected
        };
        tx.execute("DELETE FROM queued_prompts WHERE session_id=?1 AND kind='retry' AND status IN ('queued','sending')", [session_id])?;
        tx.commit()?;
        Ok(rows.into_iter().map(|(id, params)| {
            let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
            json!({"id":id,"retryOf":params["meta"]["retryOf"],"attempt":params["meta"]["attempt"]})
        }).collect())
    }
    /// Sessions with a pending retry item (queued or being sent).
    pub fn queue_retry_sessions(&self) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT DISTINCT session_id FROM queued_prompts WHERE kind='retry' AND status IN ('queued','sending')")?;
        let rows = q.query_map([], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows)
    }
    /// Queued retry items whose due time is at or before `cutoff`. Used after a
    /// restart to drop retries that are too overdue to fire safely.
    pub fn queue_stale_retries(&self, cutoff: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT id,session_id,params_json,due_at FROM queued_prompts WHERE kind='retry' AND status='queued' AND due_at IS NOT NULL AND due_at<=?1")?;
        let rows = q.query_map([cutoff], |r| Ok((r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?, r.get::<_,String>(3)?)))?.collect::<Result<Vec<_>,_>>()?;
        Ok(rows.into_iter().map(|(id, session, params, due)| {
            let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
            json!({"id":id,"sessionId":session,"retryOf":params["meta"]["retryOf"],"attempt":params["meta"]["attempt"],"dueAt":due})
        }).collect())
    }
    /// Rewrite a retry item's due time without changing its kind. Deterministic
    /// tests use this to fire a scheduled retry immediately.
    #[doc(hidden)]
    pub fn queue_set_retry_due(&self, id: &str, due_at: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE queued_prompts SET due_at=?2,updated_at=?3 WHERE id=?1 AND kind='retry'", params![id, due_at, now])?;
        Ok(())
    }
    /// Remove one queued or failed row by id (used to drop an overdue retry).
    pub fn queue_delete_by_id(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("DELETE FROM queued_prompts WHERE id=?1 AND status IN ('queued','failed')", [id])?;
        Ok(())
    }
    // ── Durable delegation ledger (FIX47) ──────────────────────────────────
    /// Record one Manager assignment. It is written before anything is
    /// delivered, so the record exists even if the provider never starts. Both
    /// conversations must exist; the row is removed with either of them.
    ///
    /// Idempotent per `dedupeKey` when one is supplied: a replayed tool call finds
    /// the row already recorded and gets it back with `false`, so the caller
    /// delivers nothing a second time. The unique index makes the check atomic, so
    /// two concurrent replays cannot both be recorded.
    pub fn delegation_create(&self, input: &Value) -> Result<(Value, bool), StorageError> {
        let text = |key: &str, limit: usize| -> Result<String, StorageError> {
            input[key].as_str().map(str::trim).filter(|text| !text.is_empty() && text.len() <= limit).map(str::to_owned).ok_or(StorageError::InvalidAgent)
        };
        let origin = text("originSessionId", 128)?;
        let side = text("sideSessionId", 128)?;
        let from_agent = text("fromAgentId", 128)?;
        let target_agent = text("targetAgentId", 128)?;
        let topic = text("topic", 200)?;
        let preview: String = input["briefPreview"].as_str().unwrap_or("").trim().chars().take(280).collect();
        let workspace = text("workspacePath", 4096)?;
        // The brief is kept only while the row waits, so a restart can redeliver
        // it; it is capped like the tool argument that produced it.
        let delivery = input["deliveryText"].as_str().filter(|text| text.len() <= 200_000).map(str::to_owned);
        let origin_turn = match input.get("originTurnId") { None | Some(Value::Null) => None, Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned()) };
        let depth = match input.get("deliveryDepth") { None | Some(Value::Null) => 0, Some(value) => value.as_u64().filter(|depth| *depth <= 64).ok_or(StorageError::InvalidAgent)? as i64 };
        let worktree = match input.get("worktree") { Some(value) if value.is_object() => Some(value.to_string()), _ => None };
        let dedupe = input["dedupeKey"].as_str().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned);
        // The observable "done when" for the work, if the Manager supplied one.
        let done_goal = input["doneGoal"].as_str().map(str::trim).filter(|goal| !goal.is_empty()).map(|goal| goal.chars().take(4000).collect::<String>());
        let queue_reason = match input["queueReason"].as_str() { Some(reason @ ("busy" | "slots")) => Some(reason.to_owned()), _ => None };
        // Orchestration, B1: the lane this assignment belongs to, and what ran it.
        // A lane id is `[a-z0-9-]{1,40}` (the shape `orchestrator.lanes` uses), so a
        // bad one is refused here as well as at the tool edge.
        let role = match input.get("role") { None | Some(Value::Null) => None, Some(value) => Some(value.as_str().filter(|role| valid_lane_id(role)).ok_or(StorageError::InvalidAgent)?.to_owned()) };
        let provider = input["provider"].as_str().map(str::trim).filter(|text| !text.is_empty() && text.len() <= 40).map(str::to_owned);
        let model = input["model"].as_str().map(str::trim).filter(|text| !text.is_empty() && text.chars().count() <= 200).map(str::to_owned);
        let thinking = input["thinking"].as_str().map(str::trim).filter(|text| !text.is_empty() && text.len() <= 40).map(str::to_owned);
        let id = Uuid::new_v4().to_string();
        let now = task_stamp();
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if let Some(key) = &dedupe {
            if let Some(existing) = delegation_find_by_dedupe(&c, key)? { return Ok((existing, false)); }
        }
        for session in [&origin, &side] {
            if !c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get::<_, bool>(0))? { return Err(StorageError::AgentNotFound); }
        }
        let inserted = c.execute(
            "INSERT OR IGNORE INTO delegations(id,origin_session_id,origin_turn_id,side_session_id,side_turn_id,from_agent_id,target_agent_id,topic,brief_preview,status,error,delivery_text,delivery_depth,workspace_path,worktree_json,created_at,started_at,finished_at,updated_at,dedupe_key,queue_reason,done_goal,role,provider,model,thinking) VALUES(?1,?2,?3,?4,NULL,?5,?6,?7,?8,'queued',NULL,?9,?10,?11,?12,?13,NULL,NULL,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![id, origin, origin_turn, side, from_agent, target_agent, topic, preview, delivery, depth, workspace, worktree, now, dedupe, queue_reason, done_goal, role, provider, model, thinking],
        )?;
        // A concurrent replay won the unique index between the lookup above and
        // this insert: return its row instead of a second assignment.
        if inserted == 0 {
            if let Some(key) = &dedupe {
                if let Some(existing) = delegation_find_by_dedupe(&c, key)? { return Ok((existing, false)); }
            }
            return Err(StorageError::AgentConflict);
        }
        Ok((delegation_read(&c, &id)?, true))
    }

    pub fn delegation_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        delegation_read(&c, id)
    }

    /// Every assignment a conversation made, oldest first, so a transcript reads
    /// in the order the Manager delegated.
    pub fn delegation_list_for_origin(&self, origin_session_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        delegation_list(&c, &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE origin_session_id=?1 ORDER BY created_at,rowid"), origin_session_id)
    }

    /// Every assignment one side conversation carries, oldest first (several
    /// assignments may share a side conversation).
    pub fn delegation_list_for_side(&self, side_session_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        delegation_list(&c, &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE side_session_id=?1 ORDER BY created_at,rowid"), side_session_id)
    }

    /// The assignment started: its turn id, a start time observed once, and no
    /// further need for the brief. The turn is added to the row's own turn list,
    /// so a retry of an earlier turn can still find this assignment after
    /// `side_turn_id` moved on to an answer turn.
    pub fn delegation_mark_running(&self, id: &str, side_turn_id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE delegations SET status='running',side_turn_id=?2,queue_reason=NULL,started_at=COALESCE(started_at,?3),delivery_text=NULL,updated_at=?3,
                turn_ids=CASE WHEN turn_ids IS NULL THEN json_array(?2)
                    WHEN EXISTS(SELECT 1 FROM json_each(turn_ids) WHERE json_each.value=?2) THEN turn_ids
                    ELSE json_insert(turn_ids,'$[#]',?2) END
             WHERE id=?1 AND status IN ('queued','running')",
            params![id, side_turn_id, task_stamp()],
        )?;
        delegation_read(&c, id)
    }

    /// The assignment ended. A terminal row is never rewritten, so a late
    /// duplicate turn ending cannot move it; the brief is dropped for good.
    /// `reply_preview` is the child's own last line (a completion's reply, or the
    /// error), collapsed to one line and cut to 280 characters by the caller.
    pub fn delegation_mark_terminal(&self, id: &str, status: &str, error: Option<&str>, reply_preview: Option<&str>) -> Result<Value, StorageError> {
        if !matches!(status, "completed" | "failed" | "cancelled" | "interrupted") { return Err(StorageError::InvalidAgent); }
        let error = match status { "failed" | "interrupted" => error.map(|text| text.chars().take(300).collect::<String>()), _ => None };
        let preview = reply_preview.map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty()).map(|text| text.chars().take(280).collect::<String>());
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = task_stamp();
        c.execute(
            "UPDATE delegations SET status=?2,error=?3,reply_preview=?5,delivery_text=NULL,finished_at=COALESCE(finished_at,?4),updated_at=?4 WHERE id=?1 AND status IN ('queued','running')",
            params![id, status, error, now, preview],
        )?;
        delegation_read(&c, id)
    }

    pub fn delegation_list_by_status(&self, status: &str) -> Result<Vec<Value>, StorageError> {
        if !DELEGATION_STATES.contains(&status) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        delegation_list(&c, &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE status=?1 ORDER BY created_at,rowid"), status)
    }

    /// The assignment finished silently: a side conversation whose whole reply was
    /// `(pass)` completed it and nothing was sent to its Manager, so nothing is
    /// owed either (wave 12, part D). One statement, so the flag and the terminal
    /// status can never disagree.
    pub fn delegation_mark_silent_complete(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = task_stamp();
        c.execute(
            "UPDATE delegations SET status='completed',error=NULL,delivery_text=NULL,silent=1,finished_at=COALESCE(finished_at,?2),updated_at=?2 WHERE id=?1 AND status IN ('queued','running')",
            params![id, now],
        )?;
        delegation_read(&c, id)
    }

    /// The Doctor's database reading: SQLite's own quick check, the schema version
    /// this build expects, and the file's size. Read-only, and it never returns a
    /// row of user data.
    pub fn diagnosis(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let migrations: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
        let pages: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let page_size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok(json!({"quickCheck":check,"schemaVersion":version,"schemaMigrations":migrations,"sizeBytes":pages*page_size}))
    }

    /// The assignment whose turn this was, if any.
    pub fn delegation_find_for_side_turn(&self, side_session_id: &str, turn_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE side_session_id=?1 AND side_turn_id=?2 ORDER BY created_at DESC,rowid DESC LIMIT 1"),
            params![side_session_id, turn_id], |r| r.get(0),
        ).optional()?;
        match raw {
            Some(raw) => Ok(Some(delegation_dto(serde_json::from_str(&raw)?))),
            None => Ok(None),
        }
    }

    /// Every open assignment of a side conversation that has used this turn: its
    /// current `side_turn_id`, or any turn it used before that (an answer turn
    /// moves the current one, a retry still refers to the failed turn). A caller
    /// that must act on exactly one row checks the length; the daemon never picks
    /// between two.
    pub fn delegation_open_rows_for_turn(&self, side_session_id: &str, turn_id: &str) -> Result<Vec<Value>, StorageError> {
        if turn_id.is_empty() { return Ok(Vec::new()); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE side_session_id=?1 AND status IN ('queued','running') AND (side_turn_id=?2 OR EXISTS(SELECT 1 FROM json_each(CASE WHEN json_valid(turn_ids) THEN turn_ids ELSE '[]' END) WHERE json_each.value=?2)) ORDER BY created_at,rowid"))?;
        let rows = q.query_map(params![side_session_id, turn_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|raw| Ok(delegation_dto(serde_json::from_str(&raw)?))).collect()
    }

    /// The assignment a replayed brief already recorded, if any. The unique index
    /// on `dedupe_key` makes this the same row the insert would collide with.
    pub fn delegation_find_by_dedupe(&self, dedupe_key: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        delegation_find_by_dedupe(&c, dedupe_key)
    }

    /// The one open assignment of a side conversation: the running one when a
    /// turn is in flight (deliveries start in creation order), else the oldest
    /// still waiting.
    pub fn delegation_latest_open_for_side(&self, side_session_id: &str) -> Result<Option<Value>, StorageError> {        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            &format!("SELECT json_object({DELEGATION_COLUMNS}) FROM delegations WHERE side_session_id=?1 AND status IN ('queued','running') ORDER BY CASE WHEN status='running' THEN 0 ELSE 1 END, created_at, rowid LIMIT 1"),
            [side_session_id], |r| r.get(0),
        ).optional()?;
        match raw {
            Some(raw) => Ok(Some(delegation_dto(serde_json::from_str(&raw)?))),
            None => Ok(None),
        }
    }

    /// What a restart needs to put a waiting delivery back in memory: the brief
    /// it has not sent yet and the hop depth it must carry. Never exposed as a DTO.
    pub fn delegation_queued_for_recovery(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        query_jsons(&c, "SELECT json_object('id',id,'sideSessionId',side_session_id,'fromAgentId',from_agent_id,'deliveryText',delivery_text,'deliveryDepth',delivery_depth) FROM delegations WHERE status='queued' AND delivery_text IS NOT NULL ORDER BY created_at,rowid", "")
    }

    /// The reply to the Manager is owed once per terminal outcome, so the first
    /// caller that finds the slot empty claims it: a duplicate turn ending finds
    /// it taken and sends nothing. `pending` also outlives a restart, which is
    /// what lets the next boot offer the reply again.
    pub fn delegation_reply_claim(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE delegations SET reply_state='pending',updated_at=?2 WHERE id=?1 AND reply_state IS NULL",
            params![id, task_stamp()],
        )?;
        Ok(changed == 1)
    }

    /// Records a claimed reply that went out. A reply still waiting in the queue
    /// keeps `pending`, so the next boot offers it again rather than losing it.
    pub fn delegation_reply_settle(&self, id: &str, delivered: bool) -> Result<(), StorageError> {
        if !delivered { return Ok(()); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE delegations SET reply_state='delivered',updated_at=?2 WHERE id=?1 AND reply_state='pending'",
            params![id, task_stamp()],
        )?;
        Ok(())
    }

    /// A child's pending approval or question wakes its Manager at most once per
    /// request (durable, idempotent on replay): the first caller to claim the
    /// request id wins, a repeat (a resend, a second surface, a retried event)
    /// finds it taken and sends nothing. One atomic statement, so two racing
    /// callers cannot both win. Only a running assignment wakes anything.
    ///
    /// Lane V1: the claim also stores what the wake will say (`pending` state, the
    /// already-shortened title and the request kind) in the same statement, so a
    /// restart can re-offer it. A claim that would replace a wake still `pending`
    /// is refused (`false`): one row holds one wake at a time, and dropping the
    /// older pending wake here would lose a notice the Manager never received.
    /// The older wake is delivered first by the live path or the boot re-offer;
    /// a later announcement for the newer request can claim once it has settled.
    pub fn delegation_wake_claim(&self, id: &str, request_id: &str, title: &str, kind: &str) -> Result<bool, StorageError> {
        if request_id.is_empty() || !matches!(kind, "question" | "approval") { return Ok(false); }
        let title: String = title.chars().take(160).collect();
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE delegations SET wake_request=?2,wake_state='pending',wake_title=?3,wake_kind=?4,updated_at=?5
             WHERE id=?1 AND status='running' AND (wake_request IS NULL OR wake_request != ?2)
               AND (wake_state IS NULL OR wake_state != 'pending')",
            params![id, request_id, title, kind, task_stamp()],
        )?;
        Ok(changed == 1)
    }

    /// Whether one request's wake is still waiting to be delivered. The live path
    /// checks it just before delivering, so a wake dropped between the claim and
    /// the spawned delivery task (the assignment ended in between) is never sent.
    pub fn delegation_wake_pending(&self, id: &str, request_id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM delegations WHERE id=?1 AND wake_request=?2 AND wake_state='pending')",
            params![id, request_id], |r| r.get(0),
        )?)
    }

    /// Records that the claimed wake went out (`sent`) or is no longer meaningful
    /// (`dropped`). Conditional on the same request id and on `pending`, so a late
    /// ack for an older request can never overwrite a newer wake, and a repeated
    /// ack changes nothing. The title and kind are dropped with it: once settled,
    /// nothing needs to know what the request was called.
    pub fn delegation_wake_settle(&self, id: &str, request_id: &str, state: &str) -> Result<bool, StorageError> {
        if !matches!(state, "sent" | "dropped") { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE delegations SET wake_state=?3,wake_title=NULL,wake_kind=NULL,updated_at=?4
             WHERE id=?1 AND wake_request=?2 AND wake_state='pending'",
            params![id, request_id, state, task_stamp()],
        )?;
        Ok(changed == 1)
    }

    /// Drops whatever wake one assignment still holds pending, whatever request it
    /// belongs to: the row has ended, so no re-offer may announce a request of
    /// finished work. Idempotent, and a no-op on a row with no pending wake.
    pub fn delegation_drop_pending_wake(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE delegations SET wake_state='dropped',wake_title=NULL,wake_kind=NULL,updated_at=?2
             WHERE id=?1 AND wake_state='pending'",
            params![id, task_stamp()],
        )?;
        Ok(changed == 1)
    }

    /// The wakes a restart must re-offer: one row per assignment whose claim is
    /// still `pending`. The stored title and kind are all the re-offer composes
    /// from, so nothing about the question itself is kept.
    pub fn delegation_pending_wakes(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        query_jsons(&c, "SELECT json_object('id',id,'originSessionId',origin_session_id,'sideSessionId',side_session_id,'requestId',wake_request,'targetAgentId',target_agent_id,'title',wake_title,'kind',wake_kind,'deliveryDepth',delivery_depth,'status',status) FROM delegations WHERE wake_state='pending' ORDER BY created_at,rowid", "")
    }

    /// Check the exact assignment and request, not the display text: separate
    /// requests can have identical titles and a teammate can be renamed.
    pub fn delegation_wake_delivered(&self, origin_session_id: &str, delegation_id: &str, request_id: &str) -> Result<bool, StorageError> {
        if origin_session_id.is_empty() || delegation_id.is_empty() || request_id.is_empty() { return Ok(false); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT 1 FROM messages WHERE session_id=?1 AND role='user' AND json_extract(data,'$.meta.kind')='blob_update' AND json_extract(data,'$.meta.delegationId')=?2 AND json_extract(data,'$.meta.requestId')=?3 LIMIT 1",
            params![origin_session_id, delegation_id, request_id], |_| Ok(()),
        ).optional()?.is_some())
    }

    /// Whether new Manager assignments are paused. One keyed read, so the
    /// assignment path never loads the whole settings table. Absent or malformed
    /// means not paused.
    pub fn delegation_paused(&self) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row("SELECT value FROM settings WHERE key='delegation.paused'", [], |r| r.get(0)).optional()?;
        Ok(raw.and_then(|raw| serde_json::from_str::<Value>(&raw).ok()).is_some_and(|value| value == true))
    }

    /// What a restart re-offers: an assignment that ended (completed, failed or
    /// cancelled) while its reply was still waiting for the Manager's conversation.
    /// An interrupted row is never re-offered: nothing was answered. The reply text
    /// itself is not stored, except a failure's short error; a completion's reply
    /// is read from the side turn again.
    pub fn delegation_pending_replies(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        query_jsons(&c, "SELECT json_object('id',id,'originSessionId',origin_session_id,'sideSessionId',side_session_id,'sideTurnId',side_turn_id,'targetAgentId',target_agent_id,'deliveryDepth',delivery_depth,'status',status,'error',error) FROM delegations WHERE status IN ('completed','failed','cancelled') AND reply_state='pending' ORDER BY created_at,rowid", "")
    }

    // ── Durable board tasks (expansion-v2 slice 1A) ────────────────────────
    /// Create an unassigned draft. There is deliberately no assignment field:
    /// only `task_dispatch_claim` (the owner's drop action) can assign work.
    pub fn task_create(&self, input: &Value) -> Result<Value, StorageError> {
        let title = input["title"].as_str().map(str::trim).filter(|title| (1..=120).contains(&title.chars().count())).ok_or(StorageError::InvalidAgent)?.to_owned();
        let text = |key: &str, limit: usize| -> Result<String, StorageError> {
            match input.get(key) {
                None | Some(Value::Null) => Ok(String::new()),
                Some(value) => value.as_str().filter(|text| text.len() <= limit).map(str::to_owned).ok_or(StorageError::InvalidAgent),
            }
        };
        let brief = text("brief", 12_000)?;
        let done_goal = text("doneGoal", 4_000)?;
        let report_back = text("reportBack", 4_000)?;
        let project_id = match input.get("projectId") { None | Some(Value::Null) => None, Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned()) };
        let origin_session_id = match input.get("originSessionId") { None | Some(Value::Null) => None, Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned()) };
        let parent_task_id = match input.get("parentTaskId") { None | Some(Value::Null) => None, Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned()) };
        let supervision_policy = match input.get("supervisionPolicy") {
            None | Some(Value::Null) => "report_only".to_owned(),
            Some(Value::String(policy)) if ["report_only", "bounded", "manager_completes"].contains(&policy.as_str()) => policy.clone(),
            _ => return Err(StorageError::InvalidAgent),
        };
        let estimate_minutes = match input.get("estimateMinutes") { None | Some(Value::Null) => None, Some(value) => Some(value.as_i64().filter(|minutes| (1..=10_080).contains(minutes)).ok_or(StorageError::InvalidAgent)?) };
        let max_runtime_secs = match input.get("maxRuntimeSecs") { None | Some(Value::Null) => 1800, Some(value) => value.as_i64().filter(|secs| (60..=86_400).contains(secs)).ok_or(StorageError::InvalidAgent)? };
        let images = match input.get("images") { None | Some(Value::Null) => json!([]), Some(value) => task_images_valid(value)? };
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let schedule = task_schedule_parse(&tx, input.get("schedule").unwrap_or(&Value::Null), input.get("scheduleAgentId").unwrap_or(&Value::Null))?;
        if let Some(project) = project_id.as_deref() {
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [project], |r| r.get::<_, bool>(0))? { return Err(StorageError::AgentNotFound); }
        }
        if let Some(session) = origin_session_id.as_deref() {
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get::<_, bool>(0))? { return Err(StorageError::AgentNotFound); }
        }
        let root_task_id = match parent_task_id.as_deref() {
            Some(parent) => task_read(&tx, parent)?["rootTaskId"].as_str().unwrap_or(parent).to_owned(),
            None => String::new(),
        };
        let id = Uuid::new_v4().to_string();
        let root_task_id = if root_task_id.is_empty() { id.clone() } else { root_task_id };
        let now = task_stamp();
        let snapshot = json!({"policy": supervision_policy, "maxRuntimeSecs": max_runtime_secs});
        tx.execute(
            "INSERT INTO tasks(id,title,brief,done_goal,report_back,project_id,origin_session_id,parent_task_id,root_task_id,assignee_agent_id,supervision_policy,supervision_snapshot,estimate_minutes,max_runtime_secs,state,queue_position,version,created_at,updated_at,assigned_at,started_at,completed_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,NULL,?10,?11,?12,?13,'unassigned',NULL,1,?14,?14,NULL,NULL,NULL)",
            params![id, title, brief, done_goal, report_back, project_id, origin_session_id, parent_task_id, root_task_id, supervision_policy, snapshot.to_string(), estimate_minutes, max_runtime_secs, now],
        )?;
        tx.execute(
            "UPDATE tasks SET attachments_json=?2,schedule_json=?3,schedule_agent_id=?4,schedule_next_at=?5,schedule_state=?6 WHERE id=?1",
            params![id, images.to_string(), schedule.json, schedule.agent_id, schedule.next_at, schedule.state],
        )?;
        let dto = task_read(&tx, &id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn task_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        task_read(&c, id)
    }

    pub fn task_list(&self, state: Option<&str>, project_id: Option<&str>, assignee_agent_id: Option<&str>, parent_task_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        if state.is_some_and(|state| !TASK_STATES.contains(&state)) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM tasks WHERE (?1 IS NULL OR state=?1) AND (?2 IS NULL OR project_id=?2) AND (?3 IS NULL OR assignee_agent_id=?3) AND (?4 IS NULL OR parent_task_id=?4) ORDER BY CASE WHEN state='queued' THEN 0 ELSE 1 END, queue_position, updated_at DESC, id")?;
            let rows = q.query_map(params![state, project_id, assignee_agent_id, parent_task_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| task_read(&c, id)).collect()
    }

    /// Owner draft edits. Only an unassigned draft is editable, so an edit can
    /// never rewrite the scope of work a bot is already running.
    pub fn task_update(&self, id: &str, expected: i64, input: &Value) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = task_read(&tx, id)?;
        if existing["version"].as_i64() != Some(expected) || existing["state"] != "unassigned" { return Err(StorageError::AgentConflict); }
        let title = match input.get("title") {
            None => existing["title"].as_str().unwrap_or("").to_owned(),
            Some(value) => value.as_str().map(str::trim).filter(|title| (1..=120).contains(&title.chars().count())).ok_or(StorageError::InvalidAgent)?.to_owned(),
        };
        let field = |key: &str, limit: usize| -> Result<String, StorageError> {
            match input.get(key) {
                None => Ok(existing[key].as_str().unwrap_or("").to_owned()),
                Some(Value::Null) => Ok(String::new()),
                Some(value) => value.as_str().filter(|text| text.len() <= limit).map(str::to_owned).ok_or(StorageError::InvalidAgent),
            }
        };
        let brief = field("brief", 12_000)?;
        let done_goal = field("doneGoal", 4_000)?;
        let report_back = field("reportBack", 4_000)?;
        let project_id: Option<String> = match input.get("projectId") {
            None => existing["projectId"].as_str().map(str::to_owned),
            Some(Value::Null) => None,
            Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned()),
        };
        if let Some(project) = project_id.as_deref() {
            if !tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [project], |r| r.get::<_, bool>(0))? { return Err(StorageError::AgentNotFound); }
        }
        let supervision_policy = match input.get("supervisionPolicy") {
            None => existing["supervisionPolicy"].as_str().unwrap_or("report_only").to_owned(),
            Some(Value::String(policy)) if ["report_only", "bounded", "manager_completes"].contains(&policy.as_str()) => policy.clone(),
            _ => return Err(StorageError::InvalidAgent),
        };
        let estimate_minutes: Option<i64> = match input.get("estimateMinutes") {
            None => existing["estimateMinutes"].as_i64(),
            Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|minutes| (1..=10_080).contains(minutes)).ok_or(StorageError::InvalidAgent)?),
        };
        let max_runtime_secs = match input.get("maxRuntimeSecs") {
            None | Some(Value::Null) => existing["maxRuntimeSecs"].as_i64().unwrap_or(1800),
            Some(value) => value.as_i64().filter(|secs| (60..=86_400).contains(secs)).ok_or(StorageError::InvalidAgent)?,
        };
        let images = match input.get("images") { None => existing["images"].clone(), Some(value) => task_images_valid(value)? };
        let now = task_stamp();
        let snapshot = json!({"policy": supervision_policy, "maxRuntimeSecs": max_runtime_secs});
        tx.execute(
            "UPDATE tasks SET title=?2,brief=?3,done_goal=?4,report_back=?5,project_id=?6,supervision_policy=?7,supervision_snapshot=?8,estimate_minutes=?11,max_runtime_secs=?12,attachments_json=?13,version=version+1,updated_at=?9 WHERE id=?1 AND version=?10",
            params![id, title, brief, done_goal, report_back, project_id, supervision_policy, snapshot.to_string(), now, expected, estimate_minutes, max_runtime_secs, images.to_string()],
        )?;
        if input.get("schedule").is_some() {
            let schedule = task_schedule_parse(&tx, input.get("schedule").unwrap_or(&Value::Null), input.get("scheduleAgentId").unwrap_or(&Value::Null))?;
            tx.execute(
                "UPDATE tasks SET schedule_json=?2,schedule_agent_id=?3,schedule_next_at=?4,schedule_state=?5,schedule_last_at=NULL,schedule_last_outcome=NULL WHERE id=?1",
                params![id, schedule.json, schedule.agent_id, schedule.next_at, schedule.state],
            )?;
        }
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Scheduled tasks whose next occurrence is due, oldest first. Only an unassigned task with an
    /// active schedule is ever returned, so a cancelled or already started task never fires.
    pub fn task_schedules_due(&self, now: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM tasks WHERE schedule_state='active' AND state='unassigned' AND schedule_next_at IS NOT NULL AND schedule_next_at<=?1 ORDER BY schedule_next_at,id LIMIT 20")?;
            let rows = q.query_map([now], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| task_read(&c, id)).collect()
    }

    /// Record what one occurrence did and where the schedule goes next. `state` is `active` (a repeat
    /// moves on), `completed` (a one-time task fired) or `missed` (it was skipped); the version moves
    /// so an open board re-reads the card.
    pub fn task_schedule_record(&self, id: &str, outcome: &str, next_at: Option<&str>, state: &str) -> Result<Value, StorageError> {
        if !["active", "completed", "missed"].contains(&state) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        task_read(&tx, id)?;
        let now = task_stamp();
        tx.execute(
            "UPDATE tasks SET schedule_last_at=?2,schedule_last_outcome=?3,schedule_next_at=?4,schedule_state=?5,version=version+1,updated_at=?2 WHERE id=?1",
            params![id, now, outcome, next_at, state],
        )?;
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// A run that starts without the owner present keeps the unattended rails (no bypass, no waiting on
    /// approvals or questions). The flag is set before the run is claimed.
    pub fn task_mark_unattended(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if c.execute("UPDATE tasks SET unattended=1 WHERE id=?1", [id])? == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }

    /// Plan (or clear) a check-back on a task (idea 4.3). `at` is a UTC instant;
    /// the version moves so an open board re-reads the card.
    pub fn task_set_next_check(&self, id: &str, expected: i64, at: Option<&str>) -> Result<Value, StorageError> {
        let at = match at {
            None => None,
            Some(text) => Some(cron::format_utc(cron::parse_rfc3339_utc(text)?)),
        };
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        task_read(&tx, id)?;
        let now = task_stamp();
        if tx.execute(
            "UPDATE tasks SET next_check_at=?2,version=version+1,updated_at=?3 WHERE id=?1 AND version=?4",
            params![id, at, now, expected],
        )? == 0 {
            return Err(StorageError::AgentConflict);
        }
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Tasks whose planned check is due and whose board slot is free. A task that
    /// is queued, running or waiting on a person is left for a later tick; it is
    /// never dropped.
    pub fn task_checks_due(&self, now: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM tasks WHERE next_check_at IS NOT NULL AND next_check_at<=?1 AND state NOT IN ('queued','running','needs_you') ORDER BY next_check_at,id LIMIT 20")?;
            let rows = q.query_map([now], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| task_read(&c, id)).collect()
    }

    /// Take one due check exactly once: the stored instant is the guard, so two
    /// ticks (or a restart) can never fire it twice. Returns `None` when it was
    /// already taken or cleared.
    pub fn task_take_due_check(&self, id: &str, due_at: &str) -> Result<Option<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = task_stamp();
        if tx.execute(
            "UPDATE tasks SET next_check_at=NULL,version=version+1,updated_at=?3 WHERE id=?1 AND next_check_at=?2",
            params![id, due_at, now],
        )? == 0 {
            return Ok(None);
        }
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(Some(dto))
    }

    /// Mark that the next run of this task starts from its planned check, so the
    /// fixed nudge is appended whichever path starts it (a free slot now, or a
    /// queued start later). Set inside the same write as taking the check.
    pub fn task_mark_check_pending(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if c.execute("UPDATE tasks SET check_pending=1 WHERE id=?1", [id])? == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }

    /// Whether the next run starts from a planned check, and clears the flag.
    pub fn task_take_check_pending(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let pending: bool = c.query_row("SELECT check_pending=1 FROM tasks WHERE id=?1", [id], |r| r.get(0)).optional()?.unwrap_or(false);
        if pending { c.execute("UPDATE tasks SET check_pending=0 WHERE id=?1", [id])?; }
        Ok(pending)
    }

    /// One occurrence of a repeating task: a new unassigned task that copies the template's text, images,
    /// project and limits, hangs under the template, and carries the unattended flag.
    pub fn task_clone_scheduled(&self, template_id: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let template = task_read(&tx, template_id)?;
        let id = Uuid::new_v4().to_string();
        let now = task_stamp();
        tx.execute(
            "INSERT INTO tasks(id,title,brief,done_goal,report_back,project_id,origin_session_id,parent_task_id,root_task_id,assignee_agent_id,supervision_policy,supervision_snapshot,estimate_minutes,max_runtime_secs,state,queue_position,version,created_at,updated_at,assigned_at,started_at,completed_at,attachments_json,unattended)
             SELECT ?2,title,brief,done_goal,report_back,project_id,origin_session_id,id,root_task_id,NULL,supervision_policy,supervision_snapshot,estimate_minutes,max_runtime_secs,'unassigned',NULL,1,?3,?3,NULL,NULL,NULL,attachments_json,1 FROM tasks WHERE id=?1",
            params![template["id"].as_str().unwrap_or(""), id, now],
        )?;
        let dto = task_read(&tx, &id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Children of a repeating task that are still queued, running or waiting on the owner's approval: a
    /// new occurrence is skipped while one of them exists.
    pub fn task_active_children(&self, parent_id: &str) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM tasks WHERE parent_task_id=?1 AND unattended=1 AND state IN ('queued','running','needs_you')", [parent_id], |r| r.get(0))?)
    }

    /// Whether any task still lists this image file, so a removed image is deleted only when nothing
    /// else (a repeat's copies share the template's files) points at it.
    pub fn task_image_in_use(&self, file: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let needle = format!("%\"file\":\"{}\"%", file.replace(['%', '_'], ""));
        Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE attachments_json LIKE ?1)", [needle], |r| r.get(0))?)
    }

    /// Runs the provider is working on, each with its task's runtime cap, for the daemon's time limit.
    pub fn task_runs_running(&self) -> Result<Vec<(Value, i64)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let rows = {
            let mut q = c.prepare("SELECT r.id,t.max_runtime_secs FROM task_runs r JOIN tasks t ON t.id=r.task_id WHERE r.state='running' AND r.started_at IS NOT NULL")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        rows.into_iter().map(|(run_id, cap)| Ok((task_run_read(&c, &run_id)?, cap))).collect()
    }

    /// Atomically assign, claim and (when the caller may start at once) record
    /// the dispatch. The claim row, the run and the idempotency key are
    /// committed together before any provider session exists, so a crash can
    /// never lose the fact that the owner asked for this work.
    ///
    /// `queued` is decided by the daemon from live turns and the concurrency
    /// caps; the queue position is computed here, inside the same transaction,
    /// so two simultaneous drops cannot share a position.
    pub fn task_dispatch_claim(&self, id: &str, agent_id: &str, expected: i64, idempotency_key: &str, queued: bool, reason: Option<&str>) -> Result<(Value, Value, bool), StorageError> {
        let key = idempotency_key.trim();
        if key.is_empty() || key.len() > 200 || key.chars().any(char::is_control) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((key_task, key_run)) = tx.query_row("SELECT task_id,run_id FROM task_dispatch_keys WHERE idempotency_key=?1", [key], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()? {
            if key_task != id { return Err(StorageError::AgentConflict); }
            let task = task_read(&tx, &key_task)?;
            if task["assigneeAgentId"].as_str() != Some(agent_id) { return Err(StorageError::AgentConflict); }
            let run = task_run_read(&tx, &key_run)?;
            tx.commit()?;
            return Ok((task, run, true));
        }
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) { return Err(StorageError::AgentConflict); }
        let from_state = task["state"].as_str().unwrap_or("").to_owned();
        // A running task must be stopped, a queued one unassigned, and a
        // finished one is not re-opened; awaiting review or needs-you work may
        // be dropped on a bot again as a fresh attempt.
        if !matches!(from_state.as_str(), "unassigned" | "awaiting_review" | "needs_you" | "failed") { return Err(StorageError::AgentConflict); }
        let agent: Option<(bool, String)> = tx.query_row("SELECT archived,name FROM agents WHERE id=?1", [agent_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let (archived, agent_name) = agent.ok_or(StorageError::AgentNotFound)?;
        if archived { return Err(StorageError::AgentConflict); }
        let attempt: i64 = tx.query_row("SELECT COALESCE(MAX(attempt),0)+1 FROM task_runs WHERE task_id=?1", [id], |r| r.get(0))?;
        let position = if queued {
            Some(tx.query_row("SELECT COALESCE(MAX(queue_position),-1)+1 FROM tasks WHERE assignee_agent_id=?1 AND state='queued'", [agent_id], |r| r.get::<_, i64>(0))?)
        } else { None };
        let run_id = Uuid::new_v4().to_string();
        let run_state = if queued { "queued" } else { "claimed" };
        let to_state = if queued { "queued" } else { "running" };
        let now = task_stamp();
        tx.execute(
            "INSERT INTO task_runs(id,task_id,attempt,session_id,assignee_agent_id,assignee_agent_name,state,started_at,ended_at,cancel_requested_at,correction_rounds,decision_json,error_code,created_at,updated_at) VALUES(?1,?2,?3,NULL,?4,?5,?6,NULL,NULL,NULL,0,NULL,NULL,?7,?7)",
            params![run_id, id, attempt, agent_id, agent_name, run_state, now],
        )?;
        tx.execute("INSERT INTO task_dispatch_keys(idempotency_key,task_id,run_id,created_at) VALUES(?1,?2,?3,?4)", params![key, id, run_id, now])?;
        tx.execute(
            "UPDATE tasks SET assignee_agent_id=?2,state=?3,queue_position=?4,version=version+1,assigned_at=COALESCE(assigned_at,?5),updated_at=?5,completed_at=NULL WHERE id=?1",
            params![id, agent_id, to_state, position, now],
        )?;
        task_event_insert(&tx, &run_id, id, "dispatch_claimed", &now, &json!({
            "fromState": from_state, "toState": to_state, "fromAgentId": task["assigneeAgentId"], "toAgentId": agent_id,
            "queued": queued, "reason": reason, "queuePosition": position,
        }))?;
        let task = task_read(&tx, id)?;
        let run = task_run_read(&tx, &run_id)?;
        tx.commit()?;
        Ok((task, run, false))
    }

    /// Bind the claimed run to the provider session that will run it. The run's
    /// `startedAt` is this observed moment: the point just before the task's
    /// first turn is delivered, never the session's creation time.
    pub fn task_run_bind_session(&self, run_id: &str, session_id: &str) -> Result<(Value, Value), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task_id, state, started): (String, String, Option<String>) = tx.query_row("SELECT task_id,state,started_at FROM task_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if !matches!(state.as_str(), "claimed" | "queued") { return Err(StorageError::AgentConflict); }
        let now = task_stamp();
        let started = started.unwrap_or_else(|| now.clone());
        tx.execute("UPDATE task_runs SET session_id=?2,state='running',started_at=?3,ended_at=NULL,updated_at=?4 WHERE id=?1", params![run_id, session_id, started, now])?;
        tx.execute("UPDATE tasks SET state='running',queue_position=NULL,version=version+1,started_at=COALESCE(started_at,?2),updated_at=?2,completed_at=NULL WHERE id=?1", params![task_id, now])?;
        task_event_insert(&tx, run_id, &task_id, "session_bound", &now, &json!({"fromState": state, "toState": "running", "sessionId": session_id}))?;
        let task = task_read(&tx, &task_id)?;
        let run = task_run_read(&tx, run_id)?;
        tx.commit()?;
        Ok((task, run))
    }

    /// Record a run outcome. `awaiting_review` ends the attempt but not the
    /// task: only an owner review can close it.
    pub fn task_run_finish(&self, run_id: &str, state: &str, code: Option<&str>, decision: Option<&Value>) -> Result<(Value, Value), StorageError> {
        if !matches!(state, "needs_you" | "awaiting_review" | "failed" | "cancelled") { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task_id, old_state): (String, String) = tx.query_row("SELECT task_id,state FROM task_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if !matches!(old_state.as_str(), "claimed" | "queued" | "running" | "needs_you") { return Err(StorageError::AgentConflict); }
        let now = task_stamp();
        let ended = state != "needs_you";
        let completed = matches!(state, "failed" | "cancelled");
        tx.execute(
            "UPDATE task_runs SET state=?2,error_code=?3,decision_json=COALESCE(?4,decision_json),ended_at=CASE WHEN ?5 THEN COALESCE(ended_at,?6) ELSE NULL END,updated_at=?6 WHERE id=?1",
            params![run_id, state, code, decision.map(Value::to_string), ended, now],
        )?;
        tx.execute(
            "UPDATE tasks SET state=?2,completed_at=CASE WHEN ?3 THEN ?4 ELSE NULL END,version=version+1,updated_at=?4 WHERE id=?1",
            params![task_id, state, completed, now],
        )?;
        task_event_insert(&tx, run_id, &task_id, if ended { "run_finished" } else { "state_changed" }, &now, &json!({
            "fromState": old_state, "toState": state, "errorCode": code, "at": now, "decision": decision,
        }))?;
        let task = task_read(&tx, &task_id)?;
        let run = task_run_read(&tx, run_id)?;
        tx.commit()?;
        Ok((task, run))
    }

    /// A resolved approval or answered question lets a waiting run continue.
    pub fn task_run_resume(&self, run_id: &str) -> Result<Option<(Value, Value)>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task_id, state): (String, String) = tx.query_row("SELECT task_id,state FROM task_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if state != "needs_you" { tx.commit()?; return Ok(None); }
        let now = task_stamp();
        tx.execute("UPDATE task_runs SET state='running',ended_at=NULL,updated_at=?2 WHERE id=?1", params![run_id, now])?;
        tx.execute("UPDATE tasks SET state='running',completed_at=NULL,version=version+1,updated_at=?2 WHERE id=?1", params![task_id, now])?;
        task_event_insert(&tx, run_id, &task_id, "state_changed", &now, &json!({"fromState": "needs_you", "toState": "running"}))?;
        let task = task_read(&tx, &task_id)?;
        let run = task_run_read(&tx, run_id)?;
        tx.commit()?;
        Ok(Some((task, run)))
    }

    /// Remove an assignment that never started. Only a queued task with an
    /// unstarted run may be unassigned; a live run must be stopped first.
    pub fn task_unassign(&self, id: &str, expected: i64) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) || task["state"] != "queued" { return Err(StorageError::AgentConflict); }
        let run: Option<(String, String)> = tx.query_row("SELECT id,state FROM task_runs WHERE task_id=?1 AND state IN ('queued','claimed','running') ORDER BY attempt DESC LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        let (run_id, run_state) = run.ok_or(StorageError::AgentConflict)?;
        if run_state != "queued" { return Err(StorageError::AgentConflict); }
        let now = task_stamp();
        tx.execute("UPDATE task_runs SET state='cancelled',error_code='unassigned',ended_at=?2,updated_at=?2 WHERE id=?1", params![run_id, now])?;
        tx.execute("UPDATE tasks SET assignee_agent_id=NULL,state='unassigned',queue_position=NULL,version=version+1,updated_at=?2,started_at=NULL,completed_at=NULL WHERE id=?1", params![id, now])?;
        task_event_insert(&tx, &run_id, id, "unassigned", &now, &json!({"fromState": "queued", "toState": "unassigned", "fromAgentId": task["assigneeAgentId"]}))?;
        task_compact_queue(&tx, task["assigneeAgentId"].as_str().unwrap_or(""))?;
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Move a queued task within its bot's queue. Every card whose position
    /// changes gets a version bump, so a stale board row cannot silently
    /// reorder work it did not read.
    pub fn task_reorder(&self, id: &str, before_task_id: Option<&str>, expected: i64) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) || task["state"] != "queued" { return Err(StorageError::AgentConflict); }
        let agent_id = task["assigneeAgentId"].as_str().unwrap_or("");
        let ids = {
            let mut q = tx.prepare("SELECT id FROM tasks WHERE state='queued' AND assignee_agent_id=?1 ORDER BY queue_position,created_at,id")?;
            let rows = q.query_map([agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let mut ids = ids.into_iter().filter(|candidate| candidate != id).collect::<Vec<_>>();
        let index = match before_task_id {
            Some(target) => ids.iter().position(|candidate| candidate == target).ok_or(StorageError::AgentNotFound)?,
            None => ids.len(),
        };
        ids.insert(index, id.to_owned());
        let now = task_stamp();
        for (position, task_id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE tasks SET queue_position=?2,version=version+1,updated_at=?3 WHERE id=?1 AND state='queued'",
                params![task_id, position as i64, now],
            )?;
        }
        // One append-only note on the moved card's own queued run, so the board
        // history says why its position changed without inventing a run.
        if let Some(run_id) = tx.query_row("SELECT id FROM task_runs WHERE task_id=?1 AND state='queued' ORDER BY attempt DESC LIMIT 1", [id], |r| r.get::<_, String>(0)).optional()? {
            task_event_insert(&tx, &run_id, id, "reordered", &now, &json!({"queuePosition": index as i64, "beforeTaskId": before_task_id}))?;
        }
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Cancel an unstarted task (draft or queued). A running task returns
    /// conflict and must go through `task_request_stop`.
    pub fn task_cancel_pending(&self, id: &str, expected: i64) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) { return Err(StorageError::AgentConflict); }
        if !matches!(task["state"].as_str(), Some("unassigned" | "queued")) { return Err(StorageError::AgentConflict); }
        let now = task_stamp();
        if let Some((run_id, run_state)) = tx.query_row("SELECT id,state FROM task_runs WHERE task_id=?1 AND state IN ('queued','claimed','running') ORDER BY attempt DESC LIMIT 1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()? {
            if run_state != "queued" { return Err(StorageError::AgentConflict); }
            tx.execute("UPDATE task_runs SET state='cancelled',error_code='cancelled',ended_at=?2,updated_at=?2 WHERE id=?1", params![run_id, now])?;
            task_event_insert(&tx, &run_id, id, "run_finished", &now, &json!({"fromState": "queued", "toState": "cancelled"}))?;
        }
        tx.execute("UPDATE tasks SET state='cancelled',queue_position=NULL,completed_at=?2,version=version+1,updated_at=?2 WHERE id=?1", params![id, now])?;
        if let Some(agent_id) = task["assigneeAgentId"].as_str() { task_compact_queue(&tx, agent_id)?; }
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Durable stop for a live task: the cancellation is recorded first and the
    /// daemon then cancels the turn. The turn-end path moves the task on. A task
    /// waiting on an approval (`needs_you`) can be stopped the same way.
    pub fn task_request_stop(&self, id: &str, expected: i64) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) || !matches!(task["state"].as_str(), Some("running" | "needs_you")) { return Err(StorageError::AgentConflict); }
        let (run_id, run_state): (String, String) = tx.query_row("SELECT id,state FROM task_runs WHERE task_id=?1 AND state IN ('running','needs_you') ORDER BY attempt DESC LIMIT 1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(StorageError::AgentConflict)?;
        let now = task_stamp();
        tx.execute("UPDATE task_runs SET cancel_requested_at=COALESCE(cancel_requested_at,?2),updated_at=?2 WHERE id=?1", params![run_id, now])?;
        tx.execute("UPDATE tasks SET version=version+1,updated_at=?2 WHERE id=?1", params![id, now])?;
        task_event_insert(&tx, &run_id, id, "stop_requested", &now, &json!({"fromState": run_state, "toState": "cancelling", "at": now}))?;
        let dto = task_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    /// Store the desktop owner's evidence-backed review. Only this call can
    /// close a task as done; a provider turn ending never does.
    pub fn task_review(&self, id: &str, run_id: &str, decision: &str, evidence: &str, reviewer: &str, expected: i64) -> Result<(Value, Value), StorageError> {
        if !["done", "needs_changes", "not_done"].contains(&decision) || !["owner"].contains(&reviewer) { return Err(StorageError::InvalidAgent); }
        let summary = evidence.trim();
        if summary.is_empty() || summary.chars().count() > 1200 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let task = task_read(&tx, id)?;
        if task["version"].as_i64() != Some(expected) { return Err(StorageError::AgentConflict); }
        if !matches!(task["state"].as_str(), Some("awaiting_review" | "needs_you")) { return Err(StorageError::AgentConflict); }
        let (run_task, run_state, agent_id, rounds): (String, String, Option<String>, i64) = tx.query_row("SELECT task_id,state,assignee_agent_id,correction_rounds FROM task_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if run_task != id || !matches!(run_state.as_str(), "awaiting_review" | "needs_you" | "failed") { return Err(StorageError::AgentConflict); }
        let now = task_stamp();
        let status = match decision { "done" => "accepted", "needs_changes" => "needs_changes", _ => "rejected" };
        let review = json!({
            "status": status, "summary": summary,
            "evidence": [{"source": "review", "id": run_id, "at": now, "summary": summary}],
            "at": now, "reviewer": reviewer, "round": rounds + 1,
        });
        // `needs_changes` keeps the task in review with the note attached: the
        // owner decides whether to drop it on a bot again for a fresh attempt.
        let to_state = match decision { "done" => "done", "needs_changes" => "awaiting_review", _ => "failed" };
        let run_to = match decision { "done" => "done", "needs_changes" => run_state.as_str(), _ => "failed" };
        let terminal = to_state != "awaiting_review";
        tx.execute(
            "UPDATE task_runs SET state=?2,decision_json=?3,ended_at=CASE WHEN ?4 THEN COALESCE(ended_at,?5) ELSE ended_at END,updated_at=?5 WHERE id=?1",
            params![run_id, run_to, review.to_string(), terminal, now],
        )?;
        tx.execute(
            "UPDATE tasks SET state=?2,completed_at=CASE WHEN ?3 THEN ?4 ELSE NULL END,version=version+1,updated_at=?4 WHERE id=?1",
            params![id, to_state, terminal, now],
        )?;
        task_event_insert(&tx, run_id, id, "review_decided", &now, &json!({
            "fromState": task["state"], "toState": to_state, "fromAgentId": agent_id, "toAgentId": agent_id,
            "reviewer": reviewer, "decision": decision, "review": review,
        }))?;
        let task = task_read(&tx, id)?;
        let run = task_run_read(&tx, run_id)?;
        tx.commit()?;
        Ok((task, run))
    }

    pub fn task_runs_list(&self, id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        task_run_ids(&c, id)?.iter().map(|run_id| task_run_read(&c, run_id)).collect()
    }

    pub fn task_run_latest(&self, id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let run_id: Option<String> = c.query_row("SELECT id FROM task_runs WHERE task_id=?1 ORDER BY attempt DESC LIMIT 1", [id], |r| r.get(0)).optional()?;
        run_id.map(|run_id| task_run_read(&c, &run_id)).transpose()
    }

    /// The live run bound to a session, for the turn-end and approval hooks.
    pub fn task_run_for_session(&self, session_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let run_id: Option<String> = c.query_row("SELECT id FROM task_runs WHERE session_id=?1 AND state IN ('running','needs_you') ORDER BY attempt DESC LIMIT 1", [session_id], |r| r.get(0)).optional()?;
        run_id.map(|run_id| task_run_read(&c, &run_id)).transpose()
    }

    /// Queued tasks in queue order, optionally for one bot.
    pub fn task_queued(&self, agent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM tasks WHERE state='queued' AND (?1 IS NULL OR assignee_agent_id=?1) ORDER BY queue_position,created_at,id")?;
            let rows = q.query_map([agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| task_read(&c, id)).collect()
    }

    /// Atomically move one queued run to `claimed` so only one caller can start
    /// it. `None` means somebody else already claimed or cancelled it.
    pub fn task_run_claim_queued(&self, run_id: &str) -> Result<Option<(Value, Value)>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (task_id, state): (String, String) = tx.query_row("SELECT task_id,state FROM task_runs WHERE id=?1", [run_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if state != "queued" { tx.commit()?; return Ok(None); }
        let now = task_stamp();
        tx.execute("UPDATE task_runs SET state='claimed',updated_at=?2 WHERE id=?1", params![run_id, now])?;
        tx.execute("UPDATE tasks SET state='running',queue_position=NULL,version=version+1,updated_at=?2 WHERE id=?1", params![task_id, now])?;
        task_event_insert(&tx, run_id, &task_id, "queue_started", &now, &json!({"fromState": "queued", "toState": "running"}))?;
        let task = task_read(&tx, &task_id)?;
        let run = task_run_read(&tx, run_id)?;
        tx.commit()?;
        Ok(Some((task, run)))
    }

    /// Runs that hold a task slot: claimed (spawning) or running.
    pub fn task_running_count(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM task_runs WHERE state IN ('claimed','running')", [], |r| r.get(0))?)
    }

    /// Startup reconciliation. A claim or a run without an unambiguous live
    /// session is never respawned: it moves to `needs_you` so the owner can
    /// decide. Queued work is left queued and resumed once by the daemon.
    pub fn task_recover_after_restart(&self) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = {
            let mut q = tx.prepare("SELECT id,task_id,state FROM task_runs WHERE state IN ('claimed','running')")?;
            let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let now = task_stamp();
        let mut changed = Vec::new();
        for (run_id, task_id, state) in rows {
            tx.execute("UPDATE task_runs SET state='ambiguous',error_code='restart_ambiguous',ended_at=COALESCE(ended_at,?2),updated_at=?2 WHERE id=?1", params![run_id, now])?;
            tx.execute("UPDATE tasks SET state='needs_you',completed_at=NULL,version=version+1,updated_at=?2 WHERE id=?1 AND state IN ('running','queued')", params![task_id, now])?;
            task_event_insert(&tx, &run_id, &task_id, "restart_ambiguous", &now, &json!({"fromState": state, "toState": "ambiguous", "errorCode": "restart_ambiguous"}))?;
            changed.push(task_read(&tx, &task_id)?);
        }
        tx.commit()?;
        Ok(changed)
    }

    // ── Scheduled automations ──────────────────────────────────────────────
    /// Insert an automation after full validation. New automations are
    /// disabled unless the request explicitly sets `enabled:true`; run
    /// sessions are clamped to `plan`/`auto` at execution time.
    pub fn automation_create(&self, input: &Value) -> Result<Value, StorageError> {
        let agent_id = input["agentId"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or(StorageError::InvalidAgent)?.to_owned();
        let name = input["name"].as_str().map(str::trim).unwrap_or("");
        if !(1..=80).contains(&name.chars().count()) { return Err(StorageError::InvalidAgent); }
        let prompt = input["prompt"].as_str().unwrap_or("");
        if prompt.is_empty() || prompt.len() > 8000 { return Err(StorageError::InvalidAgent); }
        let session_mode = automation_session_mode(input)?;
        let approval_mode = automation_approval_mode(input, "auto")?;
        let max_runtime_secs = automation_runtime_secs(input)?;
        let enabled = match input.get("enabled") { None | Some(Value::Null) => false, Some(value) => value.as_bool().ok_or(StorageError::InvalidAgent)? };
        let created_by = match input.get("createdBy") { None | Some(Value::Null) => "user".to_owned(), Some(Value::String(value)) if value == "user" || value == "agent" => value.clone(), _ => return Err(StorageError::InvalidAgent) };
        let pause_reason = match input.get("pauseReason") { None | Some(Value::Null) => None, Some(Value::String(value)) => Some(value.clone()), _ => return Err(StorageError::InvalidAgent) };
        let skip_unchanged = match input.get("skipUnchanged") { None | Some(Value::Null) => false, Some(value) => value.as_bool().ok_or(StorageError::InvalidAgent)? };
        let spend_check_usd = automation_spend_check(input)?;
        let source_message_id = automation_message_id(input, "sourceMessageId")?;
        let now = Utc::now();
        let schedule = cron::parse_schedule(&input["schedule"], Some(now))?;
        let next_run_at = cron::next_run_at(&schedule, now)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let agent: Option<(bool,)> = tx.query_row("SELECT archived FROM agents WHERE id=?1", [&agent_id], |r| Ok((r.get(0)?,))).optional()?;
        let (archived,) = agent.ok_or(StorageError::AgentNotFound)?;
        if archived { return Err(StorageError::AgentConflict); }
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM automations", [], |r| r.get(0))?;
        if count >= 50 { return Err(StorageError::AgentConflict); }
        let id = Uuid::new_v4().to_string();
        let now_text = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        // The authoriser is recorded from the first write: a bot may only ever
        // propose, and a schedule created off (`enabled` false by a bot) has no
        // approved definition until the owner resumes it.
        let authorised_by = if created_by == "agent" { "bot" } else { "owner" };
        tx.execute(
            "INSERT INTO automations(id,agent_id,name,prompt,schedule_kind,cron,timezone,once_at,session_mode,approval_mode,max_runtime_secs,enabled,created_by,reuse_session_id,next_run_at,last_run_at,consecutive_failures,pause_reason,created_at,updated_at,skip_unchanged,spend_check_usd,authorised_by,authorised_message_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,NULL,?14,NULL,0,?15,?16,?16,?17,?18,?19,?20)",
            params![id, agent_id, name, prompt, schedule.kind, schedule.cron, schedule.timezone, schedule.once_at, session_mode, approval_mode, max_runtime_secs, enabled, created_by, next_run_at, pause_reason, now_text, skip_unchanged, spend_check_usd, authorised_by, source_message_id],
        )?;
        let dto = automation_read(&tx, &id)?;
        if enabled {
            tx.execute(
                "UPDATE automations SET approved_definition=?2,approved_at=?3 WHERE id=?1",
                params![id, automation_definition(&dto), now_text],
            )?;
        }
        let dto = automation_read(&tx, &id)?;
        tx.commit()?;
        Ok(dto)
    }

    pub fn automation_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        automation_read(&c, id)
    }

    pub fn automation_list(&self, agent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM automations WHERE (?1 IS NULL OR agent_id=?1) ORDER BY created_at,id")?;
            let rows = q.query_map(params![agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| automation_read(&c, id)).collect()
    }

    /// Update mutable fields and recompute `next_run_at` from the (possibly new)
    /// schedule. `enabled` is the one toggle; pausing with a reason is a
    /// separate call so a scheduler race cannot silently re-enable a blob.
    pub fn automation_update(&self, id: &str, input: &Value) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = automation_read(&tx, id)?;
        let now = Utc::now();
        let name = match input.get("name") { None => existing["name"].as_str().unwrap_or("").to_owned(), Some(value) => value.as_str().map(str::trim).filter(|value| (1..=80).contains(&value.chars().count())).ok_or(StorageError::InvalidAgent)?.to_owned() };
        let prompt = match input.get("prompt") { None => existing["prompt"].as_str().unwrap_or("").to_owned(), Some(value) => value.as_str().filter(|value| !value.is_empty() && value.len() <= 8000).ok_or(StorageError::InvalidAgent)?.to_owned() };
        let session_mode = match input.get("sessionMode") { None => existing["sessionMode"].as_str().unwrap_or("new").to_owned(), Some(_) => automation_session_mode(input)? };
        let approval_mode = match input.get("approvalMode") { None => existing["approvalMode"].as_str().unwrap_or("auto").to_owned(), Some(_) => automation_approval_mode(input, "auto")? };
        let max_runtime_secs = match input.get("maxRuntimeSecs") { None => existing["maxRuntimeSecs"].as_i64().unwrap_or(1800), Some(_) => automation_runtime_secs(input)? };
        let skip_unchanged = match input.get("skipUnchanged") { None => existing["skipUnchanged"].as_bool().unwrap_or(false), Some(value) => value.as_bool().ok_or(StorageError::InvalidAgent)? };
        let spend_check_usd = match input.get("spendCheckUsd") { None => existing["spendCheckUsd"].as_str().map(str::to_owned), Some(_) => automation_spend_check(input)? };
        let awaiting_approval = existing["pauseReason"].as_str() == Some("needs_approval");
        let approve = match input.get("approve") { None | Some(Value::Null) => false, Some(value) => value.as_bool().ok_or(StorageError::InvalidAgent)? };
        let mut enabled = match input.get("enabled") { None => existing["enabled"].as_bool().unwrap_or(false), Some(value) => value.as_bool().ok_or(StorageError::InvalidAgent)? };
        let schedule = match input.get("schedule") {
            None => cron::parse_schedule(&existing["schedule"], None)?,
            Some(value) => cron::parse_schedule(value, Some(now))?,
        };
        let next_run_at = cron::next_run_at(&schedule, now)?;
        let mut pause_reason: Option<String> = match input.get("pauseReason") {
            None => existing["pauseReason"].as_str().map(str::to_owned),
            Some(Value::Null) => None,
            Some(Value::String(value)) => Some(value.clone()),
            _ => return Err(StorageError::InvalidAgent),
        };
        // `approve` is the owner saving an edit of a proposal: it is the one path
        // that can turn a waiting row on, and it records the definition.
        if approve && awaiting_approval { enabled = true; pause_reason = None; }
        let now_text = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute(
            "UPDATE automations SET name=?2,prompt=?3,schedule_kind=?4,cron=?5,timezone=?6,once_at=?7,session_mode=?8,approval_mode=?9,max_runtime_secs=?10,enabled=?11,next_run_at=?12,pause_reason=?13,updated_at=?14,skip_unchanged=?15,spend_check_usd=?16 WHERE id=?1",
            params![id, name, prompt, schedule.kind, schedule.cron, schedule.timezone, schedule.once_at, session_mode, approval_mode, max_runtime_secs, enabled, next_run_at, pause_reason, now_text, skip_unchanged, spend_check_usd],
        )?;
        let mut dto = automation_read(&tx, id)?;
        let changed = automation_definition(&existing) != automation_definition(&dto);
        let authorised = approve || dto["pauseReason"].as_str().is_none_or(|reason| reason != "needs_approval");
        if authorised && (changed || approve) {
            let message_id = automation_message_id(input, "sourceMessageId")?;
            tx.execute(
                "UPDATE automations SET approved_definition=?2,approved_at=?3,authorised_by='owner',authorised_message_id=COALESCE(?4,authorised_message_id) WHERE id=?1",
                params![id, automation_definition(&dto), now_text, message_id],
            )?;
            dto = automation_read(&tx, id)?;
        }
        dto["definitionChanged"] = json!(changed);
        tx.commit()?;
        Ok(dto)
    }

    pub fn automation_pause(&self, id: &str) -> Result<Value, StorageError> {
        self.automation_set_enabled(id, false, Some("user"), false)
    }

    /// Resume clears the failure counter and pause reason and recomputes the
    /// next occurrence from now. It is also the owner's approval of a proposed
    /// schedule: the definition it approves is stored next to the record of who
    /// authorised it, so a later change can be recognised as a different thing.
    pub fn automation_resume(&self, id: &str, message_id: Option<&str>) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = automation_read(&tx, id)?;
        let schedule = cron::parse_schedule(&existing["schedule"], None)?;
        let next_run_at = cron::next_run_at(&schedule, Utc::now())?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute(
            "UPDATE automations SET enabled=1,pause_reason=NULL,consecutive_failures=0,next_run_at=?2,updated_at=?3,authorised_by='owner',approved_definition=?4,approved_at=?3,authorised_message_id=COALESCE(?5,authorised_message_id) WHERE id=?1",
            params![id, next_run_at, now, automation_definition(&existing), message_id],
        )?;
        let dto = automation_read(&tx, id)?;
        tx.commit()?;
        Ok(dto)
    }

    fn automation_set_enabled(&self, id: &str, enabled: bool, pause_reason: Option<&str>, clear_failures: bool) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let changed = if clear_failures {
            c.execute("UPDATE automations SET enabled=?2,pause_reason=?3,consecutive_failures=0,updated_at=?4 WHERE id=?1", params![id, enabled, pause_reason, now])?
        } else {
            c.execute("UPDATE automations SET enabled=?2,pause_reason=?3,updated_at=?4 WHERE id=?1", params![id, enabled, pause_reason, now])?
        };
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        automation_read(&c, id)
    }

    /// Turn an automation's webhook on or off (Phase 5, section 8). The signing
    /// secret is not stored here: it lives in the credential store. Disabling
    /// clears `includeBody` too, so a later enable starts from the safe default.
    pub fn automation_webhook_set(&self, id: &str, enabled: bool, include_body: bool) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let include_body = enabled && include_body;
        if c.execute(
            "UPDATE automations SET webhook_enabled=?2,webhook_include_body=?3,updated_at=?4 WHERE id=?1",
            params![id, enabled, include_body, now],
        )? == 0 {
            return Err(StorageError::AgentNotFound);
        }
        automation_read(&c, id)
    }

    /// Delete the automation but keep its run history and run sessions.
    pub fn automation_delete(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if c.execute("DELETE FROM automations WHERE id=?1", [id])? == 0 { return Err(StorageError::AgentNotFound); }
        Ok(())
    }

    /// Pause every automation owned by an archived blob, returning the updated
    /// DTOs so the daemon can emit `automation.changed`.
    pub fn automation_pause_for_agent(&self, agent_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM automations WHERE agent_id=?1 AND (enabled=1 OR pause_reason IS NULL)")?;
            let rows = q.query_map([agent_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        if ids.is_empty() { return Ok(Vec::new()); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut updated = Vec::new();
        for id in ids {
            c.execute("UPDATE automations SET enabled=0,pause_reason='user',updated_at=?2 WHERE id=?1", params![id, now])?;
            updated.push(automation_read(&c, &id)?);
        }
        Ok(updated)
    }

    pub fn automation_count(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM automations", [], |r| r.get(0))?)
    }

    /// Enabled automations whose `next_run_at` has arrived.
    pub fn automation_due(&self, now: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut q = c.prepare("SELECT id FROM automations WHERE enabled=1 AND next_run_at IS NOT NULL AND next_run_at<=?1 ORDER BY next_run_at,id")?;
            let rows = q.query_map([now], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| automation_read(&c, id)).collect()
    }

    /// Write the next occurrence. `None` clears it (once, or a schedule with no
    /// future occurrence).
    pub fn automation_set_next(&self, id: &str, next_run_at: Option<&str>) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE automations SET next_run_at=?2,updated_at=?3 WHERE id=?1", params![id, next_run_at, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        automation_read(&c, id)
    }

    /// Record a completed occurrence: reset the failure counter and move to the
    /// next occurrence (or disable a `once` automation).
    pub fn automation_finish_success(&self, id: &str, next_run_at: Option<&str>, disable: bool) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute(
            "UPDATE automations SET consecutive_failures=0,last_run_at=?2,next_run_at=?3,enabled=CASE WHEN ?4 THEN 0 ELSE enabled END,pause_reason=NULL,updated_at=?2 WHERE id=?1",
            params![id, now, next_run_at, disable],
        )?;
        automation_read(&c, id)
    }

    /// Record a failed occurrence. Below the auto-pause threshold the caller
    /// passes the retry time; at three consecutive failures the automation is
    /// disabled with `pause_reason='auto_failures'`.
    pub fn automation_finish_failure(&self, id: &str, failures: i64, next_run_at: Option<&str>, auto_pause: bool) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        if auto_pause {
            c.execute(
                "UPDATE automations SET consecutive_failures=?2,last_run_at=?3,next_run_at=NULL,enabled=0,pause_reason='auto_failures',updated_at=?3 WHERE id=?1",
                params![id, failures, now],
            )?;
        } else {
            c.execute(
                "UPDATE automations SET consecutive_failures=?2,last_run_at=?3,next_run_at=?4,updated_at=?3 WHERE id=?1",
                params![id, failures, now, next_run_at],
            )?;
        }
        automation_read(&c, id)
    }

    pub fn automation_set_reuse_session(&self, id: &str, session_id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE automations SET reuse_session_id=?2,updated_at=?3 WHERE id=?1", params![id, session_id, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        Ok(())
    }

    /// Remember the project fingerprint a successful run saw, for the opt-in
    /// "skip when nothing changed" check (idea 4.5). A hash, never a path.
    pub fn automation_set_fingerprint(&self, id: &str, fingerprint: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE automations SET last_fingerprint=?2 WHERE id=?1", params![id, fingerprint])?;
        Ok(())
    }

    /// The automation run a conversation belongs to, read from the session's own
    /// link (never the transcript), so a cost report lands on the run that made
    /// it even when the session is reused across runs.
    pub fn automation_link_for_session(&self, session_id: &str) -> Result<Option<(String, String)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(Option<String>, Option<String>)> = c
            .query_row(
                "SELECT json_extract(data,'$.link.automationId'),json_extract(data,'$.link.runId') FROM sessions WHERE id=?1 AND json_extract(data,'$.link.kind')='automation'",
                [session_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.and_then(|(automation_id, run_id)| Some((automation_id?, run_id?))))
    }

    /// Record one provider usage report against a run's reported total. `amount`
    /// is the cost that report carried, when it carried one; an unreported
    /// report only increments its counter, so a screen can say "no cost
    /// reported" instead of showing zero. Never stored for any other kind of
    /// conversation: reported money stays out of the general usage model.
    pub fn automation_cost_add(&self, run_id: &str, automation_id: &str, amount: Option<&str>, currency: &str) -> Result<(), StorageError> {
        let add = amount.and_then(retinue_usage::major_units);
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(Option<String>, i64, i64)> = tx
            .query_row(
                "SELECT cost_decimal,reported_updates,unreported_updates FROM automation_run_costs WHERE run_id=?1",
                [run_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (total, mut reported, mut unreported) = existing.unwrap_or((None, 0, 0));
        let total = match add {
            Some(add) => {
                reported += 1;
                automation_cost_total(total.as_deref(), add)
            }
            None => {
                unreported += 1;
                total
            }
        };
        tx.execute(
            "INSERT INTO automation_run_costs(run_id,automation_id,cost_decimal,currency,reported_updates,unreported_updates,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(run_id) DO UPDATE SET cost_decimal=?3,currency=?4,reported_updates=?5,unreported_updates=?6,updated_at=?7",
            params![run_id, automation_id, total, currency, reported, unreported, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Whether a run's reported total has reached `amount`, an exact decimal in
    /// major units. A run that reported nothing never reaches it.
    pub fn automation_run_cost_at_least(&self, run_id: &str, amount: &str) -> Result<bool, StorageError> {
        let threshold = retinue_usage::major_units(amount).ok_or(StorageError::InvalidAgent)?;
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let total: Option<String> = c
            .query_row("SELECT cost_decimal FROM automation_run_costs WHERE run_id=?1", [run_id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten();
        Ok(total.and_then(|total| retinue_usage::major_units(&total)).is_some_and(|total| total >= threshold))
    }

    /// The reported cost of one run, as `{amount, currency, reported, unreported}`.
    pub fn automation_run_cost(&self, run_id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        automation_cost_read(&c, run_id)
    }

    /// The priced runs a monthly projection averages: the last `limit` runs of an
    /// automation that reported a cost, summed exactly. `pricedRuns` is how many
    /// the total came from; `total` and `currency` stay null when none did.
    pub fn automation_costs_recent(&self, automation_id: &str, limit: usize) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let rows = {
            let mut q = c.prepare("SELECT cost_decimal,currency FROM automation_run_costs WHERE automation_id=?1 AND cost_decimal IS NOT NULL ORDER BY updated_at DESC LIMIT ?2")?;
            let collected = q.query_map(params![automation_id, limit as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        };
        let Some((_, currency)) = rows.first().cloned() else {
            return Ok(json!({"pricedRuns":0,"total":Value::Null,"currency":Value::Null}));
        };
        let mut total = 0i128;
        let mut priced = 0i64;
        for (amount, row_currency) in rows {
            if row_currency != currency { continue; }
            let Some(units) = retinue_usage::major_units(&amount) else { continue };
            total += units;
            priced += 1;
        }
        Ok(json!({
            "pricedRuns":priced,
            "total":(priced > 0).then(|| retinue_usage::major_units_decimal(total)),
            "currency":(priced > 0).then_some(currency),
        }))
    }

    // ── Automation runs ────────────────────────────────────────────────────
    // Run insertion mirrors the persisted columns; a struct would only relocate the fields.
    #[allow(clippy::too_many_arguments)]
    pub fn automation_run_insert(&self, id: &str, automation_id: &str, session_id: Option<&str>, status: &str, reason: Option<&str>, scheduled_for: Option<&str>, started_at: &str) -> Result<Value, StorageError> {
        if !["running", "completed", "failed", "skipped", "cancelled", "timeout", "interrupted"].contains(&status) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO automation_runs(id,automation_id,session_id,status,reason,scheduled_for,started_at,finished_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, automation_id, session_id, status, reason, scheduled_for, started_at, if status == "running" { None } else { Some(started_at) }],
        )?;
        automation_run_dto(&c, id)
    }

    /// Finish a run only while it is still `running`, so a watchdog timeout is
    /// not overwritten by the later `turn.cancelled` event.
    pub fn automation_run_finish(&self, id: &str, status: &str, reason: Option<&str>) -> Result<Option<Value>, StorageError> {
        if !["completed", "failed", "skipped", "cancelled", "timeout", "interrupted"].contains(&status) { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE automation_runs SET status=?2,reason=?3,finished_at=?4 WHERE id=?1 AND status='running'", params![id, status, reason, Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        if changed == 0 { return Ok(None); }
        Ok(Some(automation_run_dto(&c, id)?))
    }

    pub fn automation_run_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        automation_run_dto(&c, id)
    }

    pub fn automation_run_running_for(&self, automation_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id: Option<String> = c.query_row("SELECT id FROM automation_runs WHERE automation_id=?1 AND status='running' LIMIT 1", [automation_id], |r| r.get(0)).optional()?;
        id.map(|id| automation_run_dto(&c, &id)).transpose()
    }

    /// The run a session belongs to, if it is still running.
    pub fn automation_run_running_for_session(&self, session_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id: Option<String> = c.query_row("SELECT id FROM automation_runs WHERE session_id=?1 AND status='running' ORDER BY started_at DESC LIMIT 1", [session_id], |r| r.get(0)).optional()?;
        id.map(|id| automation_run_dto(&c, &id)).transpose()
    }

    /// Running runs joined with their runtime cap, for the watchdog.
    pub fn automation_runs_running(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT r.id,r.automation_id,r.session_id,r.started_at,a.max_runtime_secs FROM automation_runs r JOIN automations a ON a.id=r.automation_id WHERE r.status='running'")?;
        let rows = q.query_map([], |r| Ok(json!({
            "id":r.get::<_,String>(0)?,"automationId":r.get::<_,String>(1)?,"sessionId":r.get::<_,Option<String>>(2)?,
            "startedAt":r.get::<_,String>(3)?,"maxRuntimeSecs":r.get::<_,i64>(4)?,
        })))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn automation_running_count(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM automation_runs WHERE status='running'", [], |r| r.get(0))?)
    }

    /// After a restart, running runs become `interrupted` (not failures) and
    /// their sessions are left untouched.
    pub fn automation_interrupt_running(&self) -> Result<usize, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE automation_runs SET status='interrupted',finished_at=?1 WHERE status='running'", [Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)])?;
        Ok(changed)
    }

    /// Run history newest first, optionally before a cursor run id.
    pub fn automation_runs_list(&self, automation_id: &str, limit: usize, before: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let cursor: Option<(String, String)> = match before {
            Some(id) => c.query_row("SELECT started_at,id FROM automation_runs WHERE id=?1 AND automation_id=?2", params![id, automation_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?,
            None => None,
        };
        let ids = {
            let mut q = c.prepare(
                "SELECT id FROM automation_runs WHERE automation_id=?1 AND (?2 IS NULL OR started_at<?2 OR (started_at=?2 AND id<?3)) ORDER BY started_at DESC,id DESC LIMIT ?4",
            )?;
            let (started, cursor_id) = cursor.map_or((None, None), |(started, id)| (Some(started), Some(id)));
            let rows = q.query_map(params![automation_id, started, cursor_id, limit as i64], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        ids.iter().map(|id| automation_run_dto(&c, id)).collect()
    }

    pub fn insert_usage(&self, u: &Value) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = u["id"].as_str().unwrap_or("");
        let runtime = u["runtimeId"].as_str().unwrap_or("");
        let session = u["sessionId"].as_str().unwrap_or("");
        let turn = u["turnId"].as_str().unwrap_or("");
        let source = u["source"].as_str().unwrap_or("unknown");
        let session_exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !session_exists { tx.commit()?; return Ok(()); }
        if source == "fallback" && tx.query_row("SELECT EXISTS(SELECT 1 FROM usage_events WHERE turn_id=?1 AND source='terminal')", [turn], |r| r.get::<_, bool>(0))? {
            tx.commit()?;
            return Ok(());
        }
        if let Some(update_id) = u["providerUpdateId"].as_str() {
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM usage_events WHERE runtime_id=?1 AND provider_update_id=?2)", params![runtime, update_id], |r| r.get::<_, bool>(0))? {
                tx.commit()?;
                return Ok(());
            }
        }
        if source == "terminal" {
            tx.execute("DELETE FROM usage_events WHERE turn_id=?1 AND source IN ('terminal','fallback')", [turn])?;
        } else if source == "fallback" {
            tx.execute("DELETE FROM usage_events WHERE turn_id=?1 AND source='fallback'", [turn])?;
        }
        tx.execute("INSERT OR IGNORE INTO usage_events(id,runtime_id,session_id,turn_id,provider,model,timestamp,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,reported_cost_minor,reported_currency,source,raw,agent_id,exec_snapshot_id,provider_update_id,usage_status,context_used,context_size,reported_cost_decimal) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,NULL,NULL,?13,'{}',(SELECT agent_id FROM sessions WHERE id=?3),(SELECT id FROM exec_snapshots WHERE turn_id=?4),?14,COALESCE(?15,'unreported'),?16,?17,NULL)",params![id,runtime,session,u["turnId"].as_str(),u["provider"].as_str().unwrap_or(""),u["model"].as_str(),u["timestamp"].as_str().unwrap_or(""),u["inputTokens"].as_i64(),u["outputTokens"].as_i64(),u["cacheReadTokens"].as_i64(),u["cacheWriteTokens"].as_i64(),u["reasoningTokens"].as_i64(),source,u["providerUpdateId"].as_str(),u["usageStatus"].as_str(),u["contextUsed"].as_i64(),u["contextSize"].as_i64()])?;
        tx.commit()?;
        Ok(())
    }
    #[cfg(test)]
    pub fn reserve_budget(
        &self,
        policy_id: &str,
        turn_id: &str,
        amount: i64,
        limit: i64,
    ) -> Result<bool, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let start = period_start(&Utc::now(), "day");
        let used:i64=tx.query_row("SELECT COALESCE(SUM(CASE WHEN status='active' THEN amount WHEN status='reconciled' THEN COALESCE(reconciled_amount,amount) ELSE 0 END),0) FROM budget_reservations WHERE policy_id=?1 AND created_at>=?2",params![policy_id,start],|r|r.get(0))?;
        if amount < 0 || used.saturating_add(amount) > limit {
            tx.rollback()?;
            return Ok(false);
        }
        tx.execute("INSERT INTO budget_reservations(id,policy_id,turn_id,amount,status,created_at) VALUES(?1,?2,?3,?4,'active',?5)",params![Uuid::new_v4().to_string(),policy_id,turn_id,amount,Utc::now().to_rfc3339()])?;
        tx.commit()?;
        Ok(true)
    }
    #[cfg(test)]
    pub fn reserve_applicable_budgets(
        &self,
        turn_id: &str,
        session_id: &str,
        runtime_id: &str,
        provider: &str,
        project_path: &str,
        amount: i64,
    ) -> Result<bool, StorageError> {
        self.reserve_applicable_budgets_with_demands(
            turn_id,
            session_id,
            runtime_id,
            provider,
            project_path,
            &json!({"tokens": amount, "input_tokens": amount, "turns": 1, "runtime_minutes": 1}),
        )
    }
    /// Atomically reserve each applicable policy against its own metric. A
    /// missing or null demand means that the policy cannot be evaluated safely
    /// and blocks admission; unknown usage is never treated as zero.
    #[cfg(test)]
    pub fn reserve_applicable_budgets_with_demands(
        &self,
        turn_id: &str,
        session_id: &str,
        runtime_id: &str,
        provider: &str,
        project_path: &str,
        demands: &Value,
    ) -> Result<bool, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let session_agent: Option<String> = tx.query_row("SELECT agent_id FROM sessions WHERE id=?1", [session_id], |r| r.get(0)).optional()?.flatten();
        let policies = {
            let mut q = tx.prepare("SELECT id,scope_type,scope_id,period,metric,hard_limit,enabled,currency FROM budget_policies")?;
            let rows = q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, bool>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let now = Utc::now();
        let mut reservations = Vec::new();
        for (id, scope, scope_id, period, metric, limit, enabled, currency) in policies {
            if !enabled {
                continue;
            }
            let applicable = match scope.as_str() {
                "global" => true,
                "host" => scope_id
                    .as_deref()
                    .is_none_or(|s| s == "host_windows_local"),
                "runtime" => scope_id.as_deref().is_none_or(|s| s == runtime_id),
                "agent" => scope_id.as_deref().is_none_or(|s| s == provider),
                "blob" => session_agent.as_deref().is_some_and(|agent| scope_id.as_deref() == Some(agent)),
                "session" => scope_id.as_deref().is_none_or(|s| s == session_id),
                "project" => scope_id.as_deref().is_none_or(|s| s == project_path),
                _ => false,
            };
            if !applicable {
                continue;
            }
            if !matches!(
                metric.as_str(),
                "tokens"
                    | "input_tokens"
                    | "cost_minor"
                    | "estimated_cost_minor"
                    | "actual_cost_minor"
                    | "runtime_minutes"
                    | "turns"
                    | "concurrent_sessions"
            ) {
                tx.rollback()?;
                return Ok(false);
            }
            let start = period_start(&now, &period);
            let blob_scope_id = if scope == "blob" { scope_id.as_deref() } else { None };
            let used: i64 = if period == "turn" {
                tx.query_row("SELECT COALESCE(SUM(CASE WHEN br.status='active' THEN br.amount WHEN br.status='reconciled' THEN COALESCE(br.reconciled_amount,br.amount) ELSE 0 END),0) FROM budget_reservations br WHERE br.policy_id=?1 AND br.turn_id=?2 AND (?3 IS NULL OR EXISTS (SELECT 1 FROM turns t JOIN sessions s ON s.id=t.session_id WHERE t.id=br.turn_id AND s.agent_id=?3))", params![id, turn_id, blob_scope_id], |r| r.get(0))?
            } else {
                tx.query_row("SELECT COALESCE(SUM(CASE WHEN br.status='active' THEN br.amount WHEN br.status='reconciled' THEN COALESCE(br.reconciled_amount,br.amount) ELSE 0 END),0) FROM budget_reservations br WHERE br.policy_id=?1 AND br.created_at>=?2 AND (?3 IS NULL OR EXISTS (SELECT 1 FROM turns t JOIN sessions s ON s.id=t.session_id WHERE t.id=br.turn_id AND s.agent_id=?3))", params![id, start, blob_scope_id], |r| r.get(0))?
            };
            let Some(requested) = demands[&metric].as_i64() else {
                tx.rollback()?;
                return Ok(false);
            };
            if requested < 0 || used >= limit || used.saturating_add(requested) > limit {
                tx.rollback()?;
                return Ok(false);
            }
            reservations.push((id, requested, currency, metric));
        }
        for (policy_id, reservation, _currency, metric) in reservations {
            tx.execute("INSERT INTO budget_reservations(id,policy_id,turn_id,amount,status,created_at,metric) VALUES(?1,?2,?3,?4,'active',?5,?6)", params![Uuid::new_v4().to_string(), policy_id, turn_id, reservation, now.to_rfc3339_opts(SecondsFormat::Millis, true), metric])?;
        }
        tx.commit()?;
        Ok(true)
    }
    #[cfg(test)]
    pub fn reconcile_budget_turn(&self, turn_id: &str, actual: i64) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE budget_reservations SET status='reconciled',reconciled_amount=?2 WHERE turn_id=?1 AND status='active'", params![turn_id, actual.max(0)])?;
        Ok(())
    }
    #[cfg(test)]
    pub fn reconcile_budget_turn_metrics(
        &self,
        turn_id: &str,
        actual_by_metric: &Value,
    ) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let active = {
            let mut q = c.prepare("SELECT id,metric,amount FROM budget_reservations WHERE turn_id=?1 AND status='active'")?;
            let rows = q.query_map([turn_id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?)))?;
            rows.collect::<Result<Vec<_>,_>>()?
        };
        for (id, metric, reserved) in active {
            let actual = actual_by_metric[&metric].as_i64().unwrap_or(reserved).max(0);
            c.execute("UPDATE budget_reservations SET status='reconciled',reconciled_amount=?2 WHERE id=?1 AND status='active'", params![id, actual])?;
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn release_budget_turn(&self, turn_id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE budget_reservations SET status='released' WHERE turn_id=?1 AND status='active'",
            [turn_id],
        )?;
        Ok(())
    }
    #[cfg(test)]
    pub fn budget_usage(&self, policy_id: &str, period: &str) -> Result<(i64, i64), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let start=period_start(&Utc::now(),period);
        c.query_row("SELECT COALESCE(SUM(CASE WHEN status='active' THEN amount ELSE 0 END),0),COALESCE(SUM(CASE WHEN status='reconciled' THEN COALESCE(reconciled_amount,amount) ELSE 0 END),0) FROM budget_reservations WHERE policy_id=?1 AND (?2='turn' OR created_at>=?3)",params![policy_id,period,start],|r|Ok((r.get(0)?,r.get(1)?))).map_err(StorageError::from)
    }
    pub fn latest_turn_tokens(&self, turn_id: &str) -> Result<Option<i64>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        // Four nullable usage counters read from one row; a named type would not add meaning.
        #[allow(clippy::type_complexity)]
        let row: Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)> = c.query_row(
            "SELECT input_tokens,output_tokens,cache_read_tokens,cache_write_tokens FROM usage_events WHERE turn_id=?1 ORDER BY rowid DESC LIMIT 1",
            [turn_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional()?;
        Ok(row.and_then(|(input, output, read, write)| {
            input.zip(output).map(|(input, output)| {
                input
                    .saturating_add(output)
                    .saturating_add(read.unwrap_or(0))
                    .saturating_add(write.unwrap_or(0))
            })
        }))
    }
    #[cfg(test)]
    pub fn latest_turn_budget_metrics(&self, turn_id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(Option<i64>, Option<i64>)> = c.query_row(
            "SELECT input_tokens,output_tokens FROM usage_events WHERE turn_id=?1 ORDER BY rowid DESC LIMIT 1",
            [turn_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional()?;
        let mut metrics = json!({"turns":1,"runtime_minutes":1});
        if let Some((Some(input), Some(output))) = row {
            metrics["input_tokens"] = json!(input.max(0));
            metrics["tokens"] = json!(input.saturating_add(output).max(0));
        }
        Ok(metrics)
    }
    pub fn create_turn(&self, id: &str, session: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(()); }
        c.execute(
            "INSERT INTO turns(id,session_id,state,created_at,started_at) VALUES(?1,?2,'working',?3,?3)",
            params![id, session, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
    pub fn turn_started_at(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COALESCE(started_at,created_at) FROM turns WHERE id=?1", [id], |row| row.get(0)).optional()?)
    }
    /// Discards the saved provider handle. That also starts a new provider
    /// context, so the delivered-prompt count for the old one is reset.
    pub fn clear_session_provider_id(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Ok(()); }
        c.execute(
            "UPDATE sessions SET provider_session_id=NULL,resumable=0,data=json_set(COALESCE(NULLIF(data,''),'{}'),'$.providerTurns',0) WHERE id=?1",
            params![id],
        )?;
        Ok(())
    }
    /// Sets the state without touching `updated_at`: for housekeeping such as
    /// a resume on open, which is not something that happened in the conversation.
    pub fn set_session_state_quietly(&self, id: &str, state: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE sessions SET state=?2 WHERE id=?1", params![id, state])?;
        Ok(())
    }
    #[cfg(test)]
    pub fn record_budget_stopped_turn(&self, id: &str, session: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(()); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute(
            "INSERT INTO turns(id,session_id,state,created_at,started_at,completed_at,failure_class) VALUES(?1,?2,'error',?3,?3,?3,'budget_stop')",
            params![id, session, now],
        )?;
        Ok(())
    }
    /// Reserve one active turn. FIX39 item 18 (owner decision of 18 October
    /// 2026): there is no per-bot cap any more — one bot may run many
    /// conversations at once. The only limit is the global one, passed in from
    /// the setting ("Bots working at once", 1–16, default 4), and a single
    /// conversation still runs one turn at a time.
    pub fn create_reserved_turn(&self, id: &str, session: &str, max_active: i64) -> Result<bool, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let agent: Option<String> = tx.query_row("SELECT agent_id FROM sessions WHERE id=?1", [session], |r| r.get(0))?;
        let active: i64 = tx.query_row("SELECT count(*) FROM active_turn_reservations", [], |r| r.get(0))?;
        if active >= max_active.clamp(1, 16) { return Ok(false); }
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM active_turn_reservations WHERE session_id=?1)", [session], |r| r.get::<_, bool>(0))? { return Ok(false); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        tx.execute("INSERT INTO turns(id,session_id,state,created_at,started_at) VALUES(?1,?2,'working',?3,?3)", params![id, session, now])?;
        tx.execute("INSERT INTO active_turn_reservations(turn_id,session_id,agent_id,created_at) VALUES(?1,?2,?3,?4)", params![id, session, agent, now])?;
        tx.commit()?;
        Ok(true)
    }
    pub fn active_turn_reservation_count(&self) -> Result<u64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT count(*) FROM active_turn_reservations", [], |r| r.get::<_, i64>(0))?.max(0) as u64)
    }
    pub fn update_session_state(&self, id: &str, state: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let previous: Option<String> = c.query_row("SELECT updated_at FROM sessions WHERE id=?1", [id], |r| r.get(0)).optional()?;
        let Some(previous) = previous else { return Ok(()); };
        let now = Utc::now();
        let previous_millis = DateTime::parse_from_rfc3339(&previous).ok().map(|value| value.timestamp_millis());
        let updated_millis = previous_millis.map_or(now.timestamp_millis(), |previous| now.timestamp_millis().max(previous.saturating_add(1)));
        let updated_at = Utc.timestamp_millis_opt(updated_millis).single().unwrap_or(now).to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute(
            "UPDATE sessions SET state=?2,updated_at=?3 WHERE id=?1",
            params![id, state, updated_at],
        )?;
        Ok(())
    }
    /// A session saved as failed after its turn had already completed is a
    /// stale label, not a failed turn: the latest genuine terminal outcome
    /// wins. Only a finished `error`/`failed` row whose newest turn is
    /// `completed` is repaired; a turn that really failed, was cancelled or is
    /// still running is left exactly as it is.
    pub fn repair_stale_failed_sessions(&self) -> Result<Vec<String>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let ids = {
            let mut q = tx.prepare("SELECT s.id FROM sessions s WHERE s.state IN ('error','failed') AND (SELECT t.state FROM turns t WHERE t.session_id=s.id ORDER BY t.created_at DESC, t.rowid DESC LIMIT 1) = 'completed' ORDER BY s.id")?;
            let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        tx.execute("UPDATE sessions SET state='completed',updated_at=?1 WHERE id IN (SELECT s.id FROM sessions s WHERE s.state IN ('error','failed') AND (SELECT t.state FROM turns t WHERE t.session_id=s.id ORDER BY t.created_at DESC, t.rowid DESC LIMIT 1) = 'completed')", [&now])?;
        tx.commit()?;
        Ok(ids)
    }
    /// Convert volatile running state left by an unclean daemon exit into a
    /// resumable offline session. Partial messages and native IDs are retained.
    /// Historical budget rows remain untouched during session recovery.
    ///
    /// Returns the settled session ids only; [`Self::recover_restart_state`] is
    /// the same recovery and also reports the native cards it closed.
    pub fn recover_after_restart(&self) -> Result<Vec<String>, StorageError> {
        Ok(self.recover_restart_state()?.sessions)
    }
    /// The restart recovery boot runs, including the native approval and question
    /// cards it had to close because the adapter that raised them is gone.
    pub fn recover_restart_state(&self) -> Result<RestartRecovery, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().to_rfc3339();
        let ids = {
            let mut q = tx.prepare("SELECT id FROM sessions WHERE state IN ('starting','working','waiting_permission','cancelling') ORDER BY id")?;
            let rows = q
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        tx.execute("UPDATE turns SET state='error',data=json_set(data,'$.watchdogInterrupted',json('true')),started_at=COALESCE(started_at,created_at),completed_at=?1,failure_class='other' WHERE state IN ('starting','working','waiting_permission','cancelling')", [&now])?;
        tx.execute("DELETE FROM active_turn_reservations WHERE turn_id IN (SELECT id FROM turns WHERE state IN ('error','cancelled','completed'))", [])?;
        // An unattended automation run is never continued automatically
        // (`watchdog_enqueue` refuses one), so its session must not carry a
        // continuation flag that can never fire; it simply goes offline.
        tx.execute("UPDATE sessions SET state='offline',continuation_pending=CASE WHEN json_extract(data,'$.link.kind')='automation' THEN 0 ELSE 1 END,updated_at=?1 WHERE state IN ('starting','working','waiting_permission','cancelling')", [&now])?;
        // A native approval or question card was answered by calling the adapter
        // that raised it, and that process and request are gone after a restart.
        // `mcp:` questions are daemon-owned (answered in-process) and a proposal
        // card is decided by `proposal.decide`, so both stay answerable and are
        // left to their own expiry.
        let closed_cards = {
            let mut q = tx.prepare("SELECT id,session_id FROM permission_requests WHERE status IN ('pending','resolving') AND (provider_request_id IS NULL OR (provider_request_id NOT LIKE 'mcp:%' AND provider_request_id NOT LIKE 'proposal:%')) ORDER BY rowid")?;
            let rows = q
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        tx.execute("UPDATE permission_requests SET status='expired',data=json_set(data,'$.status','expired','$.resolution','daemon_restarted') WHERE status IN ('pending','resolving') AND (provider_request_id IS NULL OR (provider_request_id NOT LIKE 'mcp:%' AND provider_request_id NOT LIKE 'proposal:%'))", [])?;
        // A claimed send left `sending` by an unclean exit is resolved from the
        // evidence the conversation already holds, item by item, in this same
        // transaction: the user message row carries the item's `sendId` as
        // `meta.clientMessageId`, and that message's turn carries `data.delivery`.
        //   - row + (acknowledged or a completed turn): the send reached the agent,
        //     so the item is deleted rather than failed;
        //   - row + anything else: it may have arrived, so `failed` + `ambiguous`
        //     with the sentence that says exactly that;
        //   - no row: the prompt was never stored, so nothing can have reached the
        //     agent. `failed` WITHOUT the marker and the fixed "was not sent"
        //     sentence, so a resend needs no confirmation. It is still never sent
        //     automatically: the drain only claims `queued` items;
        //   - no usable id or a failed lookup: treat as ambiguous, never as sent.
        let claimed = {
            let mut q = tx.prepare("SELECT id,session_id,params_json FROM queued_prompts WHERE status='sending' ORDER BY id")?;
            let rows = q
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for (item_id, session_id, params_json) in claimed {
            let params: Value = serde_json::from_str(&params_json).unwrap_or(Value::Null);
            // Older queue senders did not forward clientMessageId to the prompt
            // path. Only an explicitly stored sendId proves this row used the
            // new protocol; legacy claimed rows must remain ambiguous.
            let stored_id = params
                .get("sendId")
                .and_then(Value::as_str)
                .filter(|value| queue_send_id_valid(value))
                .map(str::to_owned);
            let evidence = match &stored_id {
                Some(send_id) => tx.query_row(
                    "SELECT COALESCE(t.state,''),COALESCE(json_extract(t.data,'$.delivery'),'') FROM messages m LEFT JOIN turns t ON t.id=m.turn_id WHERE m.session_id=?1 AND json_extract(m.data,'$.meta.clientMessageId')=?2 ORDER BY m.sequence DESC LIMIT 1",
                    params![session_id, send_id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                ).optional(),
                None => Ok(None),
            };
            match (&stored_id, &evidence) {
                // The message row is there and its turn proves the provider took
                // the prompt, so this item was sent and is not a failure.
                (_, Ok(Some((turn_state, delivery)))) if delivery == "acknowledged" || turn_state == "completed" => {
                    tx.execute("DELETE FROM queued_prompts WHERE id=?1 AND status='sending'", params![item_id])?;
                }
                // The message row is there but delivery is unproven: ambiguous.
                (_, Ok(Some(_))) => {
                    tx.execute("UPDATE queued_prompts SET status='failed',error=?2,params_json=json_set(params_json,'$.ambiguous',json('true')),updated_at=?3 WHERE id=?1 AND status='sending'", params![item_id, QUEUE_AMBIGUOUS_ERROR, &now])?;
                }
                // The id was known and the lookup ran, and no row exists: the
                // prompt was never stored, so nothing can have reached the agent.
                (Some(_), Ok(None)) => {
                    tx.execute("UPDATE queued_prompts SET status='failed',error=?2,params_json=json_remove(params_json,'$.ambiguous'),updated_at=?3 WHERE id=?1 AND status='sending'", params![item_id, QUEUE_NOT_SENT_ERROR, &now])?;
                }
                // No usable id, or the lookup itself failed: never claim "not
                // sent" on evidence that could not be read.
                _ => {
                    tx.execute("UPDATE queued_prompts SET status='failed',error=?2,params_json=json_set(params_json,'$.ambiguous',json('true')),updated_at=?3 WHERE id=?1 AND status='sending'", params![item_id, QUEUE_AMBIGUOUS_ERROR, &now])?;
                }
            }
        }
        // A conversation shown as "retrying" whose retry item did not survive the
        // restart will never continue, so it goes back to the truthful idle state.
        // This runs after the queue rewrite above, which is what makes a claimed
        // retry `failed` rather than pending.
        let idle_again = {
            let mut q = tx.prepare("SELECT id FROM sessions WHERE state='retrying' AND NOT EXISTS(SELECT 1 FROM queued_prompts q WHERE q.session_id=sessions.id AND q.kind='retry' AND q.status IN ('queued','sending')) ORDER BY id")?;
            let rows = q
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        tx.execute("UPDATE sessions SET state='idle',updated_at=?1 WHERE state='retrying' AND NOT EXISTS(SELECT 1 FROM queued_prompts q WHERE q.session_id=sessions.id AND q.kind='retry' AND q.status IN ('queued','sending'))", [&now])?;
        tx.commit()?;
        let mut sessions = ids;
        sessions.extend(idle_again);
        Ok(RestartRecovery {
            sessions,
            closed_cards: closed_cards.into_iter().map(|(id, session_id)| json!({"id":id,"sessionId":session_id})).collect(),
        })
    }
    pub fn append_message(
        &self,
        session: &str,
        turn: &str,
        role: &str,
        content: &str,
    ) -> Result<Value, StorageError> {
        self.append_message_with_data(session, turn, role, content, &json!({}))
    }
    /// Finds the user message a client-supplied id created, so a resent prompt
    /// returns its first outcome instead of starting a second turn. The lookup
    /// is served by `idx_messages_client_id` (an expression index over the same
    /// JSON path), so it never scans a conversation's history.
    ///
    /// The newest row wins. Only a confirmed resend of a send whose delivery is
    /// unknown can leave a second row under one id, and after that the later row
    /// is the message the id means; a first row can never be shadowed otherwise
    /// because the replay check answers before another row is written.
    ///
    /// `turnState` and `delivery` are the stored evidence the replay rule reads:
    /// `delivery` is `acknowledged` once the adapter reported `PromptAccepted`
    /// and `unknown` when a terminal turn ended without it. Both are `""` when
    /// the turn row is missing or the fact was never recorded.
    pub fn message_by_client_id(&self, session: &str, client_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row = c.query_row(
            "SELECT m.id,m.turn_id,m.content,m.role,m.created_at,COALESCE(t.state,''),COALESCE(json_extract(t.data,'$.delivery'),'') FROM messages m LEFT JOIN turns t ON t.id=m.turn_id WHERE m.session_id=?1 AND json_extract(m.data,'$.meta.clientMessageId')=?2 ORDER BY m.sequence DESC LIMIT 1",
            params![session, client_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?)),
        ).optional()?;
        Ok(row.map(|(id, turn, content, role, created_at, turn_state, delivery)| json!({
            "id": id,
            "sessionId": session,
            "turnId": turn.unwrap_or_default(),
            "content": content,
            "role": role,
            "createdAt": created_at,
            "turnState": turn_state,
            "delivery": delivery,
        })))
    }
    /// `data` holds structured message metadata such as attachment names.
    pub fn append_message_with_data(
        &self,
        session: &str,
        turn: &str,
        role: &str,
        content: &str,
        data: &Value,
    ) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(Value::Null); }
        let sequence: i64 = c.query_row(
            "SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",
            [session],
            |r| r.get(0),
        )?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        c.execute("INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at,data) VALUES(?1,?2,NULLIF(?3,''),?4,?5,?6,?7,?8)",params![id,session,turn,sequence,role,content,now,data.to_string()])?;
        let mut message = json!({"id":id,"sessionId":session,"turnId":turn,"sequence":sequence,"role":role,"content":content,"createdAt":now});
        if let Some(attachments) = data.get("attachments") { message["attachments"] = attachments.clone(); }
        if let Some(meta) = data.get("meta") { message["meta"] = meta.clone(); }
        if let Some(references) = data.get("references") { message["references"] = references.clone(); }
        Ok(message)
    }
    /// Appends a notice that must read ABOVE the assistant text its turn has
    /// already produced, such as "Messaged X": the call is what the turn did, the
    /// text after it is what the assistant says about it. The notice takes the
    /// position of the turn's first assistant row and that turn's assistant rows
    /// move below it, in their original order. Returns the notice and the id of
    /// the row it now sits above (None when the turn has no assistant text yet,
    /// in which case this is an ordinary append).
    pub fn append_notice_above_turn_text(
        &self,
        session: &str,
        turn: &str,
        content: &str,
        data: &Value,
    ) -> Result<(Value, Option<String>), StorageError> {
        let rows: Vec<(String, i64)> = {
            let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
            if turn.is_empty() { Vec::new() } else {
                let mut q = c.prepare("SELECT id,sequence FROM messages WHERE session_id=?1 AND role='assistant' AND turn_id=?2 ORDER BY sequence")?;
                let collected = q.query_map(params![session, turn], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
                collected
            }
        };
        let Some((first_id, first_sequence)) = rows.first().cloned() else {
            return Ok((self.append_message_with_data(session, "", "notice", content, data)?, None));
        };
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction()?;
        let base: i64 = tx.query_row("SELECT COALESCE(MAX(sequence),0) FROM messages WHERE session_id=?1", [session], |r| r.get(0))?;
        for (offset, (id, _)) in rows.iter().enumerate() {
            tx.execute("UPDATE messages SET sequence=?2 WHERE id=?1", params![id, base + 1 + offset as i64])?;
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at,data) VALUES(?1,?2,NULL,?3,'notice',?4,?5,?6)",
            params![id, session, first_sequence, content, now, data.to_string()],
        )?;
        tx.commit()?;
        let mut message = json!({"id":id,"sessionId":session,"turnId":"","sequence":first_sequence,"role":"notice","content":content,"createdAt":now});
        if let Some(meta) = data.get("meta") { message["meta"] = meta.clone(); }
        Ok((message, Some(first_id)))
    }
    pub fn append_message_delta(
        &self,
        session: &str,
        turn: &str,
        delta: &str,
    ) -> Result<Value, StorageError> {
        self.append_message_delta_block(session, turn, delta, false)
    }
    /// Appends assistant text. `new_block` starts a new row even when an
    /// assistant row exists: the provider finished a text block (a tool call
    /// came between), so the two blocks never share a paragraph. The split row
    /// is persisted like every other row, so replay keeps the same order.
    pub fn append_message_delta_block(
        &self,
        session: &str,
        turn: &str,
        delta: &str,
        new_block: bool,
    ) -> Result<Value, StorageError> {
        self.append_typed_message_delta_inner(session, turn, "assistant", delta, new_block)
    }
    pub fn append_typed_message_delta(
        &self,
        session: &str,
        turn: &str,
        role: &str,
        delta: &str,
    ) -> Result<Value, StorageError> {
        self.append_typed_message_delta_inner(session, turn, role, delta, false)
    }
    fn append_typed_message_delta_inner(
        &self,
        session: &str,
        turn: &str,
        role: &str,
        delta: &str,
        new_block: bool,
    ) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(Value::Null); }
        // A delegation notice or a steered owner prompt split the turn:
        // assistant text streamed after one belongs to a new row, not the row
        // that came before it. The decision reads persisted rows, so replay
        // keeps the same order. A tool call between two text blocks is the
        // same boundary, but only the live event loop sees it; `new_block`
        // carries it and the resulting split row is persisted too.
        let row:Option<(String,String,i64,String)>= if new_block { None } else { c.query_row("SELECT id,content,sequence,created_at FROM messages WHERE session_id=?1 AND role=?2 AND ((?3='' AND turn_id IS NULL) OR turn_id=?3) AND (?2<>'assistant' OR sequence>COALESCE((SELECT MAX(sequence) FROM messages WHERE session_id=?1 AND ((role='notice' AND json_extract(data,'$.meta.kind')='delegation') OR (role='user' AND json_extract(data,'$.meta.kind')='steer'))),0)) ORDER BY sequence DESC LIMIT 1",params![session,role,turn],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()? };
        if let Some((id, content, sequence, created_at)) = row {
            let content = format!("{content}{delta}");
            c.execute(
                "UPDATE messages SET content=?2 WHERE id=?1",
                params![id, content],
            )?;
            Ok(
                json!({"id":id,"sessionId":session,"turnId":turn,"sequence":sequence,"role":role,"delta":delta,"content":content,"createdAt":created_at}),
            )
        } else {
            let sequence: i64 = c.query_row(
                "SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1",
                [session],
                |r| r.get(0),
            )?;
            let id = Uuid::new_v4().to_string();
            let created = Utc::now().to_rfc3339();
            c.execute("INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,session,turn,sequence,role,delta,created])?;
            Ok(
                json!({"id":id,"sessionId":session,"turnId":turn,"sequence":sequence,"role":role,"delta":delta,"content":delta,"createdAt":created}),
            )
        }
    }
    /// Returns the normalized content of one writable user or assistant
    /// message, scoped to its owning session.
    pub fn message_reply_source(&self, session: &str, message_id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row: Option<(String, String, String, String)> = c.query_row(
            "SELECT id,role,content,created_at FROM messages WHERE session_id=?1 AND id=?2",
            params![session, message_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).optional()?;
        let (id, role, content, created_at) = row.ok_or(StorageError::AgentNotFound)?;
        if !matches!(role.as_str(), "user" | "assistant") { return Err(StorageError::InvalidAgent); }
        Ok(json!({"id":id,"sessionId":session,"role":role,"content":content,"createdAt":created_at}))
    }
    /// The image attachments of one message, read only when the message really
    /// belongs to that conversation. The daemon serves thumbnails from this
    /// record, so the renderer never names a file path.
    pub fn message_attachments(&self, session: &str, message_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let data: Option<String> = c.query_row(
            "SELECT data FROM messages WHERE session_id=?1 AND id=?2",
            params![session, message_id],
            |r| r.get(0),
        ).optional()?;
        let data = data.ok_or(StorageError::AgentNotFound)?;
        if data.trim().is_empty() { return Ok(Vec::new()); }
        let parsed: Value = serde_json::from_str(&data)?;
        Ok(parsed["attachments"].as_array().cloned().unwrap_or_default())
    }
    /// The daemon-owned files of a conversation's image attachments, so they can
    /// be removed with the conversation.
    pub fn session_attachment_files(&self, session: &str) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT data FROM messages WHERE session_id=?1 AND json_extract(data,'$.attachments') IS NOT NULL")?;
        let rows = q.query_map([session], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        let mut files = Vec::new();
        for row in rows {
            let Ok(data) = serde_json::from_str::<Value>(&row) else { continue };
            for attachment in data["attachments"].as_array().into_iter().flatten() {
                if let Some(file) = attachment["file"].as_str().filter(|file| !file.is_empty()) { files.push(file.to_owned()); }
            }
        }
        Ok(files)
    }
    /// The last `limit` user and assistant messages of a session, oldest first,
    /// for a hand-off draft. Thinking, notices, plans and tool output are all
    /// excluded, so only conversation text is ever carried over.
    pub fn handoff_messages(&self, session: &str, limit: usize) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let limit = limit.clamp(1, 50) as i64;
        let mut q = c.prepare("SELECT role,content FROM messages WHERE session_id=?1 AND role IN ('user','assistant') AND trim(content)<>'' ORDER BY sequence DESC LIMIT ?2")?;
        let mut rows = q.query_map(params![session, limit], |r| Ok(json!({"role":r.get::<_,String>(0)?,"content":r.get::<_,String>(1)?})))?.collect::<Result<Vec<_>,_>>()?;
        rows.reverse();
        Ok(rows)
    }
    /// Toggles a local user's allowlisted reaction on a message. The message
    /// and session are checked together in the same write transaction.
    pub fn toggle_message_reaction(&self, session: &str, message_id: &str, emoji: &str) -> Result<Value, StorageError> {
        if !USER_REACTIONS.contains(&emoji) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let role: Option<String> = tx.query_row(
            "SELECT role FROM messages WHERE session_id=?1 AND id=?2",
            params![session, message_id],
            |r| r.get(0),
        ).optional()?;
        let role = role.ok_or(StorageError::AgentNotFound)?;
        if !matches!(role.as_str(), "user" | "assistant") { return Err(StorageError::InvalidAgent); }
        // At most one reaction per message. Toggling the sole reaction removes
        // it; toggling a different one replaces it. A legacy message that still
        // carries several reactions collapses to the chosen one on this toggle.
        let existing: Vec<String> = {
            let mut statement = tx.prepare("SELECT emoji FROM message_reactions WHERE session_id=?1 AND message_id=?2")?;
            let rows = statement.query_map(params![session,message_id], |r| r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;
            rows
        };
        let selected = !(existing.len() == 1 && existing.first().is_some_and(|current| current == emoji));
        tx.execute("DELETE FROM message_reactions WHERE session_id=?1 AND message_id=?2", params![session,message_id])?;
        if selected {
            tx.execute("INSERT INTO message_reactions(session_id,message_id,emoji,created_at) VALUES(?1,?2,?3,?4)", params![session,message_id,emoji,Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true)])?;
        }
        let reactions = if selected { vec![emoji.to_owned()] } else { Vec::new() };
        let payload = json!({"sessionId":session,"messageId":message_id,"emoji":emoji,"selected":selected,"reactions":reactions});
        let event = push_team_event(&tx, "message.reactions.changed", &payload)?;
        tx.commit()?;
        Ok(event)
    }
    pub fn finalize_latest_assistant(
        &self,
        session: &str,
        turn: &str,
        content: &str,
    ) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(Value::Null); }
        // One turn can own several assistant rows when a delegation notice split
        // it; every row keeps the text streamed into it.
        let rows: Vec<(String, String, i64, String)> = {
            let mut q = c.prepare("SELECT id,content,sequence,created_at FROM messages WHERE session_id=?1 AND role='assistant' AND turn_id=?2 ORDER BY sequence")?;
            let collected = q.query_map(params![session, turn], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()?;
            collected
        };
        let Some((last_row, head_rows)) = rows.split_last() else {
            drop(c);
            return self.append_message(session, turn, "assistant", content);
        };
        let (last_id, last_content, last_seq, last_created) = last_row.clone();
        // A delegation notice newer than the newest row means the text produced
        // after the notice was never written: it belongs to a new row.
        let pending_split: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND role='notice' AND json_extract(data,'$.meta.kind')='delegation' AND sequence>?2)", params![session, last_seq], |r| r.get(0))?;
        if pending_split {
            // Strip the text already streamed into the existing rows; what is
            // left is the post-notice text. A final message that does not repeat
            // the earlier text is taken whole.
            let mut remainder = content;
            let mut repeats = true;
            for (_id, row_content, _seq, _created) in &rows {
                match remainder.strip_prefix(row_content.as_str()) {
                    Some(rest) => remainder = rest,
                    None => { repeats = false; break; }
                }
            }
            let new_text = if repeats { remainder } else { content };
            if new_text.is_empty() {
                return Ok(json!({"id":last_id,"sessionId":session,"turnId":turn,"sequence":last_seq,"role":"assistant","content":last_content,"createdAt":last_created}));
            }
            drop(c);
            return self.append_message(session, turn, "assistant", new_text);
        }
        // No pending split: finalize the newest row with the text that belongs to
        // it. When the provider repeats the whole turn, drop the earlier rows'
        // text; when it cannot be partitioned reliably, keep every row as
        // streamed rather than overwrite one with the whole turn.
        let mut head = String::new();
        for (_id, row_content, _seq, _created) in head_rows {
            head.push_str(row_content);
        }
        if let Some(text) = content.strip_prefix(head.as_str()) {
            c.execute("UPDATE messages SET content=?2 WHERE id=?1", params![last_id, text])?;
            Ok(json!({"id":last_id,"sessionId":session,"turnId":turn,"sequence":last_seq,"role":"assistant","content":text,"createdAt":last_created}))
        } else {
            Ok(json!({"id":last_id,"sessionId":session,"turnId":turn,"sequence":last_seq,"role":"assistant","content":last_content,"createdAt":last_created}))
        }
    }
    pub fn update_turn_state(&self, id: &str, state: &str) -> Result<(), StorageError> {
        self.update_turn_outcome(id, state, None)
    }
    pub fn update_turn_outcome(&self, id: &str, state: &str, failure_class: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE turns SET state=?2,completed_at=?3,failure_class=?4,failure_class_v2=?5 WHERE id=?1",
            params![
                id,
                state,
                if state == "working" {
                    None
                } else {
                    Some(Utc::now().to_rfc3339())
                },
                failure_class.filter(|class| matches!(*class, "provider_error" | "permission_denied" | "cancelled" | "timeout" | "budget_stop" | "config_unsupported" | "other")),
                // `failure_class_v2` has no CHECK constraint, so the classes
                // added after the original column (`context`, and the
                // `unauthenticated` class for an expired CLI sign-in) live here.
                failure_class.filter(|class| matches!(*class, "context" | "unauthenticated"))
            ],
        )?;
        if matches!(state, "completed" | "error" | "cancelled") {
            c.execute("DELETE FROM active_turn_reservations WHERE turn_id=?1", [id])?;
            close_open_tool_calls(&c, Some(id))?;
        }
        Ok(())
    }
    pub fn turn_failure_class(&self, id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row("SELECT COALESCE(failure_class_v2,failure_class) FROM turns WHERE id=?1", [id], |row| row.get(0))
            .map_err(StorageError::from)
    }
    /// Merges top-level `fields` into the JSON object stored in `turns.data`,
    /// preserving existing keys and creating the object when it is empty. A
    /// single `json_patch` UPDATE keeps this atomic for the current row.
    pub fn merge_turn_data(&self, id: &str, fields: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let patch = serde_json::to_string(fields)?;
        c.execute(
            "UPDATE turns SET data=json_patch(COALESCE(data,'{}'),?2) WHERE id=?1",
            params![id, patch],
        )?;
        Ok(())
    }
    /// The parsed JSON object stored for a turn, or null when absent.
    pub fn turn_data(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row("SELECT data FROM turns WHERE id=?1", [id], |row| row.get(0)).optional()?;
        Ok(raw.and_then(|value| serde_json::from_str::<Value>(&value).ok()).unwrap_or(Value::Null))
    }
    pub fn upsert_tool(
        &self,
        session: &str,
        id: &str,
        kind: &str,
        title: &str,
        state: &str,
        raw: &Value,
    ) -> Result<Value, StorageError> {
        self.upsert_tool_in_turn(session, None, id, kind, title, state, raw, None)
    }
    /// Records a tool call against its turn, with start/finish times and a
    /// bounded, provider-neutral `detail` (see `tool_detail`). A completion
    /// merges into what the start recorded, so a command keeps its input
    /// once its output arrives. `parent_tool_call_id` names the row that
    /// started this call when the provider ran it inside a sub-agent.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_tool_in_turn(
        &self,
        session: &str,
        turn: Option<&str>,
        id: &str,
        kind: &str,
        title: &str,
        state: &str,
        raw: &Value,
        parent_tool_call_id: Option<&str>,
    ) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let session_exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !session_exists { return Ok(Value::Null); }
        let existing: Option<String> = c
            .query_row("SELECT data FROM tool_calls WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let existing = existing
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null);
        let kind = if kind == "other" {
            existing["kind"].as_str().unwrap_or(kind)
        } else {
            kind
        };
        let title = if matches!(title, "Tool" | "Activity") {
            existing["title"].as_str().unwrap_or(title)
        } else {
            title
        };
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let started_at = existing["startedAt"].as_str().map(str::to_owned).unwrap_or_else(|| now.clone());
        let mut detail = existing["detail"].as_object().cloned().unwrap_or_default();
        if let Value::Object(mut fresh) = tool_detail(kind, raw) {
            if let Some(delta) = raw["outputDelta"].as_str() {
                let prior = detail.get("output").and_then(Value::as_str).unwrap_or_default();
                fresh.insert("output".into(), json!(clip_text(&format!("{prior}{delta}"), DETAIL_TEXT_LIMIT)));
            }
            detail.extend(fresh);
        }
        // The provider's own payload is not stored: `detail` is the bounded,
        // provider-neutral row the window draws, and until 20 November 2026 the
        // raw payload was written beside it, unbounded, and never read back.
        // `payloadBytes` keeps the honest size of what was not kept. Nested
        // through `json!` so the key name can never be mistaken for a string.
        let bytes = payload_bytes(raw).max(existing["payloadBytes"].as_u64().unwrap_or(0));
        let mut v = json!({"id":id,"sessionId":session,"kind":kind,"title":title,"state":state,"startedAt":started_at,"detail":detail,"payloadBytes":bytes});
        // The parent survives a completion that does not repeat it.
        if let Some(parent) = parent_tool_call_id.map(str::trim).filter(|parent| !parent.is_empty()) {
            v["parentToolCallId"] = json!(parent);
        } else if existing["parentToolCallId"].as_str().is_some() {
            v["parentToolCallId"] = existing["parentToolCallId"].clone();
        }
        if matches!(state, "completed" | "failed" | "error" | "cancelled") { v["completedAt"] = json!(now); }
        let row_trimmed = cap_row(&mut v, TOOL_ROW_BYTES);
        if row_trimmed { v["detailTruncated"] = json!(true); }
        c.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET state=excluded.state,data=excluded.data,turn_id=COALESCE(tool_calls.turn_id,excluded.turn_id)",params![id,session,turn,state,v.to_string()])?;
        Ok(v)
    }
    /// Appends text a provider's own sub-agent produced to the row of the tool
    /// call that started it, keeping the row's bounded `detail.output`. Returns
    /// `None` when no such row exists yet, so the caller can hold the text.
    pub fn append_tool_output(&self, id: &str, text: &str) -> Result<Option<Value>, StorageError> {
        let text = text.trim();
        if text.is_empty() { return Ok(None); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let existing: Option<String> = c.query_row("SELECT data FROM tool_calls WHERE id=?1", [id], |r| r.get(0)).optional()?;
        let Some(existing) = existing else { return Ok(None) };
        let mut v: Value = serde_json::from_str(&existing).unwrap_or(Value::Null);
        if !v.is_object() { return Ok(None); }
        let prior = v["detail"]["output"].as_str().unwrap_or_default().trim_end();
        let joined = if prior.is_empty() { text.to_owned() } else { format!("{prior}\n{text}") };
        v["detail"]["output"] = json!(clip_body(&joined, DETAIL_TEXT_LIMIT));
        // A row written before 20 November 2026 still carries its provider
        // payload; touching the row is the moment to drop it.
        if let Some(object) = v.as_object_mut() { object.remove("raw"); }
        if cap_row(&mut v, TOOL_ROW_BYTES) { v["detailTruncated"] = json!(true); }
        c.execute("UPDATE tool_calls SET data=?2 WHERE id=?1", params![id, v.to_string()])?;
        Ok(Some(v))
    }
    pub fn insert_file(&self, session: &str, path: &str, raw: &Value) -> Result<(), StorageError> {
        self.insert_file_in_turn(session, None, path, raw)
    }
    /// A file change, with its turn, time and a bounded detail (path, change kind, diff excerpt).
    pub fn insert_file_in_turn(&self, session: &str, turn: Option<&str>, path: &str, raw: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(()); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        // As for a tool row, the payload's own size is kept and the payload is not.
        let mut data = json!({"payloadBytes":payload_bytes(raw),"createdAt":now,"detail":file_detail(path, raw)});
        if cap_row(&mut data, TOOL_ROW_BYTES) { data["detailTruncated"] = json!(true); }
        c.execute(
            "INSERT INTO file_changes(id,session_id,turn_id,path,data) VALUES(?1,?2,?3,?4,?5)",
            params![Uuid::new_v4().to_string(), session, turn, path, data.to_string()],
        )?;
        Ok(())
    }
    // Permission rows mirror the persisted columns; a struct would only relocate the fields.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_permission(
        &self,
        id: &str,
        session: &str,
        provider_id: &str,
        title: &str,
        detail: Option<&str>,
        choices: &[String],
        raw: &Value,
        marks: &Value,
    ) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(()); }
        // The card carries what it shows; the provider's request body is not kept.
        let mut data = json!({"id":id,"sessionId":session,"title":title,"detail":detail,"choices":choices,"status":"pending","payloadBytes":payload_bytes(raw)});
        // The daemon's own reading of the request travels with the card: the
        // normalized kind and exact target a remembered rule would use, whether
        // it may be remembered at all, and the sentence that rule carries. The
        // snapshot and `permission.requested` both read them back, so the two
        // surfaces can never disagree about what "Always allow" would save.
        if let (Some(target), Some(extra)) = (data.as_object_mut(), marks.as_object()) {
            for (key, value) in extra { target.insert(key.clone(), value.clone()); }
        }
        c.execute("INSERT INTO permission_requests(id,session_id,provider_request_id,status,data) VALUES(?1,?2,?3,'pending',?4)",params![id,session,provider_id,data.to_string()])?;
        Ok(())
    }
    pub fn begin_permission_reply(
        &self,
        id: &str,
        choice: &str,
    ) -> Result<Option<(String, String)>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found:Option<(String,Option<String>,String,Option<String>)>=tx.query_row("SELECT session_id,provider_request_id,data,expires_at FROM permission_requests WHERE id=?1 AND status='pending'",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        let Some((session, provider, data, expires_at)) = found else {
            tx.rollback()?;
            return Ok(None);
        };
        // An expired card can no longer be answered: leave it pending; the
        // periodic sweep marks it expired.
        if expires_at.as_deref().is_some_and(|expiry| expiry <= Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true).as_str()) {
            tx.rollback()?;
            return Ok(None);
        }
        let mut data: Value = serde_json::from_str(&data)?;
        let choices = data["choices"].as_array().cloned().unwrap_or_default();
        if !choices.iter().any(|x| x.as_str() == Some(choice)) {
            tx.rollback()?;
            return Ok(None);
        }
        let n = tx.execute(
            "UPDATE permission_requests SET status='resolving' WHERE id=?1 AND status='pending'",
            [id],
        )?;
        if n != 1 {
            tx.rollback()?;
            return Ok(None);
        }
        data["status"] = json!("resolving");
        data["choice"] = json!(choice);
        // When the claim happened, so a card a failed reply leaves `resolving`
        // can be aged out and returned to the owner instead of holding its
        // assignment open for ever. Stored inside the card's own JSON, so no
        // table migration and an older database needs no change.
        data["resolvingAt"] = json!(task_stamp());
        tx.execute(
            "UPDATE permission_requests SET data=?2 WHERE id=?1",
            params![id, data.to_string()],
        )?;
        tx.commit()?;
        Ok(provider.map(|provider| (session, provider)))
    }
    pub fn finish_permission_reply(&self, id: &str, ok: bool) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let status = if ok { "resolved" } else { "pending" };
        c.execute(
            "UPDATE permission_requests SET status=?2 WHERE id=?1 AND status='resolving'",
            params![id, status],
        )?;
        Ok(())
    }
    /// A card whose provider request is gone (the turn was stopped, or the agent
    /// dropped the request) can never be answered: it expires instead of going
    /// back to pending, so the window clears it. Returns whether a row changed.
    /// Closes, as cancelled, every step of one conversation still marked
    /// running. Only for a conversation with no live turn (Stop on a stale
    /// "Running now" row): nothing there can still be running. Returns the
    /// closed rows' ids so each window can be told.
    pub fn close_session_open_tool_calls(&self, session_id: &str) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut stmt = c.prepare("SELECT id FROM tool_calls WHERE session_id=?1 AND state IN ('running','pending','started')")?;
            let rows = stmt.query_map(params![session_id], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        if ids.is_empty() {
            return Ok(ids);
        }
        let now = Utc::now().to_rfc3339();
        c.execute(
            "UPDATE tool_calls SET state='cancelled', data=json_set(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.state','cancelled','$.completedAt',COALESCE(json_extract(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.completedAt'),?2)) WHERE session_id=?1 AND state IN ('running','pending','started')",
            params![session_id, now],
        )?;
        Ok(ids)
    }
    pub fn expire_permission(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE permission_requests SET status='expired',data=json_set(data,'$.status','expired') WHERE id=?1 AND status IN ('pending','resolving')",
            params![id],
        )?;
        Ok(changed > 0)
    }
    pub fn resolve_permission_policy(&self,id:&str,resolved_by:&str,choice:&str)->Result<(),StorageError>{
        if !["policy:auto","policy:accept_edits","policy:bypass","policy:automation"].contains(&resolved_by) && !resolved_by.starts_with("policy:rule:") {return Err(StorageError::InvalidAgent)}
        let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;
        let changed=c.execute("UPDATE permission_requests SET status='resolved',resolved_by=?2,data=json_set(data,'$.status','resolved','$.choice',?3,'$.resolvedBy',?2) WHERE id=?1 AND status='resolving'",params![id,resolved_by,choice])?;
        if changed!=1{return Err(StorageError::AgentConflict)} Ok(())
    }
    pub fn finish_permission_policy_reply(&self,id:&str,ok:bool,resolved_by:&str,choice:&str)->Result<(),StorageError>{
        if ok {self.resolve_permission_policy(id,resolved_by,choice)} else {self.finish_permission_reply(id,false)}
    }
    pub fn permission_resolved_by(&self,id:&str)->Result<Option<String>,StorageError>{let c=self.conn.lock().map_err(|_|StorageError::Poisoned)?;Ok(c.query_row("SELECT resolved_by FROM permission_requests WHERE id=?1",[id],|r|r.get(0)).optional()?.flatten())}
    // ── "Always allow" approval rules ──────────────────────────────────────
    /// One remembered allow: the bot, the normalized permission kind and the
    /// exact target are the key, so saving the same rule twice keeps one row.
    pub fn permission_rule_create(&self, agent_id: &str, kind: &str, match_key: &str, label: &str, project_id: Option<&str>) -> Result<Value, StorageError> {
        if agent_id.is_empty() || kind.is_empty() || match_key.is_empty() || label.trim().is_empty() { return Err(StorageError::InvalidAgent); }
        let project_id = project_id.filter(|id| !id.is_empty());
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [agent_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO permission_rules(id,agent_id,kind,match_key,label,created_at,project_id) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(agent_id,kind,match_key,COALESCE(project_id,'')) DO UPDATE SET label=excluded.label",
            params![id, agent_id, kind, match_key, label, task_stamp(), project_id],
        )?;
        let raw: String = tx.query_row(
            &format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules WHERE agent_id=?1 AND kind=?2 AND match_key=?3 AND COALESCE(project_id,'')=COALESCE(?4,'')"),
            params![agent_id, kind, match_key, project_id], |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(serde_json::from_str(&raw)?)
    }
    /// Moves a rule between "everywhere" (`None`) and one project. When the bot
    /// already has the same rule at the target scope, the two merge: the moved
    /// row is dropped and the existing one is returned.
    pub fn permission_rule_set_project(&self, id: &str, project_id: Option<&str>) -> Result<Value, StorageError> {
        let project_id = project_id.filter(|id| !id.is_empty());
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (agent_id, kind, match_key): (String, String, String) = tx.query_row("SELECT agent_id,kind,match_key FROM permission_rules WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(StorageError::AgentNotFound)?;
        if let Some(project) = project_id {
            let known: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [project], |r| r.get(0))?;
            if !known { return Err(StorageError::AgentNotFound); }
        }
        let twin: Option<String> = tx.query_row("SELECT id FROM permission_rules WHERE agent_id=?1 AND kind=?2 AND match_key=?3 AND COALESCE(project_id,'')=COALESCE(?4,'') AND id<>?5", params![agent_id, kind, match_key, project_id, id], |r| r.get(0)).optional()?;
        let keep = match twin {
            Some(twin) => { tx.execute("DELETE FROM permission_rules WHERE id=?1", [id])?; twin }
            None => { tx.execute("UPDATE permission_rules SET project_id=?2 WHERE id=?1", params![id, project_id])?; id.to_owned() }
        };
        let raw: String = tx.query_row(&format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules WHERE id=?1"), [&keep], |r| r.get(0))?;
        tx.commit()?;
        Ok(serde_json::from_str(&raw)?)
    }
    /// Every rule, newest first: all of them, or one bot's.
    pub fn permission_rules(&self, agent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        match agent_id.filter(|id| !id.is_empty()) {
            Some(id) => query_jsons(&c, &format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules WHERE agent_id=?1 ORDER BY created_at DESC,rowid DESC"), id),
            None => query_jsons(&c, &format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules ORDER BY created_at DESC,rowid DESC"), ""),
        }
    }
    /// The rule one request matches, so the permission arm can answer it without
    /// the owner: the bot, the kind and the exact target must all agree.
    /// A rule applies when its project is null (everywhere) or the conversation's.
    pub fn permission_rule_find(&self, agent_id: &str, kind: &str, match_key: &str, project_id: Option<&str>) -> Result<Option<Value>, StorageError> {
        if agent_id.is_empty() || kind.is_empty() || match_key.is_empty() { return Ok(None); }
        let project_id = project_id.filter(|id| !id.is_empty());
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(
            &format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules WHERE agent_id=?1 AND kind=?2 AND match_key=?3 AND (project_id IS NULL OR project_id=?4) ORDER BY project_id IS NULL, rowid LIMIT 1"),
            params![agent_id, kind, match_key, project_id], |r| r.get(0),
        ).optional()?;
        Ok(match raw { Some(raw) => Some(serde_json::from_str(&raw)?), None => None })
    }
    pub fn permission_rule_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c.query_row(&format!("SELECT json_object({PERMISSION_RULE_COLUMNS}) FROM permission_rules WHERE id=?1"), [id], |r| r.get(0)).optional()?;
        Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)
    }
    /// Removes one rule; false when it was already gone.
    pub fn permission_rule_delete(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("DELETE FROM permission_rules WHERE id=?1", [id])? == 1)
    }
    // ── Durable team delivery queue ────────────────────────────────────────
    /// Appends one waiting delivery and returns its row id, which the in-memory
    /// queue keeps so the row is removed the moment the delivery leaves. `front`
    /// puts it before everything else in its session with no notice (a refused
    /// retry), `false` behind them (a first arrival).
    pub fn team_queue_add(&self, session_id: &str, text: &str, meta: &Value, depth: u32, front: bool) -> Result<String, StorageError> {
        if session_id.is_empty() || text.trim().is_empty() { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let edge: i64 = if front {
            c.query_row("SELECT COALESCE(MIN(position),0)-1 FROM team_queue WHERE session_id=?1", [session_id], |r| r.get(0))?
        } else {
            c.query_row("SELECT COALESCE(MAX(position),0)+1 FROM team_queue WHERE session_id=?1", [session_id], |r| r.get(0))?
        };
        let id = Uuid::new_v4().to_string();
        c.execute(
            "INSERT INTO team_queue(id,session_id,position,text,meta_json,depth,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, session_id, edge, text, meta.to_string(), depth as i64, task_stamp()],
        )?;
        Ok(id)
    }
    /// Every waiting delivery, for one session or for all of them, in the order
    /// they will be offered: `position`, front first.
    pub fn team_queue_rows(&self, session_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let sql = "SELECT json_object('id',id,'sessionId',session_id,'position',position,'text',text,'meta',json(meta_json),'depth',depth,'createdAt',created_at) FROM team_queue";
        match session_id.filter(|id| !id.is_empty()) {
            Some(id) => query_jsons(&c, &format!("{sql} WHERE session_id=?1 ORDER BY position,rowid"), id),
            None => query_jsons(&c, &format!("{sql} ORDER BY session_id,position,rowid"), ""),
        }
    }
    /// Removes one waiting delivery: it left the queue, was cancelled, or its
    /// session is gone. False when it was already removed.
    pub fn team_queue_remove(&self, id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("DELETE FROM team_queue WHERE id=?1", [id])? == 1)
    }
    /// Drops every waiting delivery of one conversation, used when a session is
    /// deleted rather than archived.
    pub fn team_queue_clear_session(&self, session_id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("DELETE FROM team_queue WHERE session_id=?1", [session_id])?;
        Ok(())
    }
    pub fn default_approval_mode(&self)->Result<String,StorageError>{
        self.read_in(&self.read_conn, |c| {
        let raw:String=c.query_row("SELECT value FROM settings WHERE key='permissions.default_mode'",[],|r|r.get(0)).optional()?.unwrap_or("\"ask\"".into());
        let mode:String=serde_json::from_str(&raw)?; if !["ask","auto","accept_edits","bypass"].contains(&mode.as_str()){return Err(StorageError::InvalidAgent)} Ok(mode)
        })
    }
    /// A whole conversation: its row, every turn, message, tool call and file
    /// change. Read on its own connection (see `detail_conn`) so a cold load of
    /// a large conversation never holds up a save. Every read starts its own
    /// transaction, so it still sees a write that landed a moment earlier.
    pub fn session_detail(&self, id: &str) -> Result<Value, StorageError> {
        self.read_in(&self.detail_conn, |c| self.session_detail_parts(c, id, true))
    }
    /// The conversation's own row and context counters, without its transcript.
    /// A model, effort or permission change decides with this: about a
    /// millisecond, where a whole conversation also reads every tool payload it
    /// holds (2026-11-01). Read on the small-read connection, which no
    /// conversation load uses.
    pub fn session_execution_row(&self, id: &str) -> Result<Value, StorageError> {
        self.read_in(&self.read_conn, |c| session_row_locked(c, id))
    }
    pub fn session_context(&self, id: &str) -> Result<(Option<u64>, Option<u64>), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let (used, size, _, _) = session_context_locked(&c, id)?;
        Ok((used.and_then(|value| u64::try_from(value).ok()), size.and_then(|value| u64::try_from(value).ok())))
    }
    /// Clears the saved context counters after a provider context was replaced
    /// silently. The latest context event becomes a null measurement, which is
    /// what the summary and replay read; it is not a visible reset event.
    pub fn clear_session_context_quietly(&self, id: &str) -> Result<(), StorageError> {
        self.push_event("session.context.updated", &json!({"sessionId":id,"contextUsed":Value::Null,"contextSize":Value::Null,"contextModel":Value::Null,"contextEstimated":false}))?;
        Ok(())
    }
    // Context counters plus the model label and estimated flag; a named type would not add meaning.
    #[allow(clippy::type_complexity)]
    pub fn session_context_state(&self, id: &str) -> Result<(Option<u64>, Option<u64>, Option<String>, bool), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let (used, size, model, estimated) = session_context_locked(&c, id)?;
        Ok((used.and_then(|value| u64::try_from(value).ok()), size.and_then(|value| u64::try_from(value).ok()), model, estimated))
    }
    #[cfg(test)]
    pub fn budget_list(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(json!({"policies":self.budget_list_locked(&c)?}))
    }
    #[cfg(test)]
    pub fn save_budget(&self, p: &Value) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let scope = p["scopeType"].as_str().unwrap_or("global");
        let scope_id = p["scopeId"].as_str();
        if scope == "blob" {
            let Some(agent_id) = scope_id else { return Err(StorageError::InvalidBudget); };
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND archived=0)", [agent_id], |r| r.get(0))?;
            if !exists { return Err(StorageError::InvalidBudget); }
        }
        let metric = p["metric"].as_str().unwrap_or("tokens");
        let id = p["id"].as_str().unwrap_or_else(||p["policyId"].as_str().unwrap_or("")).trim();
        if id.is_empty() { return Err(StorageError::InvalidBudget); }
        if !matches!(
            metric,
            "tokens"
                | "input_tokens"
                | "cost_minor"
                | "estimated_cost_minor"
                | "actual_cost_minor"
                | "runtime_minutes"
                | "turns"
                | "concurrent_sessions"
        ) || p["hardLimit"].as_i64().unwrap_or(0) <= 0
        {
            return Err(StorageError::InvalidBudget);
        }
        let period = p["period"].as_str().unwrap_or("day");
        let prior: Option<(String,Option<String>,String,String)> = tx.query_row("SELECT scope_type,scope_id,period,metric FROM budget_policies WHERE id=?1", [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
        if prior.is_some_and(|(old_scope,old_id,old_period,old_metric)| old_scope != scope || old_id.as_deref() != scope_id || old_period != period || old_metric != metric) {
            tx.execute("DELETE FROM budget_reservations WHERE policy_id=?1", [id])?;
        }
        tx.execute("INSERT INTO budget_policies(id,scope_type,scope_id,period,metric,hard_limit,warning_json,created_at,enabled,currency) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(id) DO UPDATE SET scope_type=excluded.scope_type,scope_id=excluded.scope_id,period=excluded.period,metric=excluded.metric,hard_limit=excluded.hard_limit,warning_json=excluded.warning_json,enabled=excluded.enabled,currency=excluded.currency",params![id,scope,scope_id,period,metric,p["hardLimit"].as_i64().unwrap_or(0),p["warningThresholds"].to_string(),Utc::now().to_rfc3339(),p["enabled"].as_bool().unwrap_or(true),p["currency"].as_str().unwrap_or("USD")])?;
        tx.commit()?;
        Ok(())
    }
    #[cfg(test)]
    pub fn delete_budget(&self, id: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM budget_reservations WHERE policy_id=?1", [id])?;
        tx.execute("DELETE FROM budget_policies WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn settings(&self) -> Result<Value, StorageError> {
        self.read_in(&self.read_conn, |c| {
        let mut q = c.prepare("SELECT key,value FROM settings")?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = serde_json::Map::new();
        for (k, v) in rows {
            out.insert(k, serde_json::from_str(&v)?);
        }
        Ok(Value::Object(out))
        })
    }
    pub fn set_setting(&self, k: &str, v: &Value) -> Result<Vec<Value>, StorageError> {
        validate_setting_value(k, v)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx=c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let events = write_setting(&tx, k, v)?;
        tx.commit()?;Ok(events)
    }
    // ── Remote mode (FIX29 WP6b): paired devices and the activity log ──────
    /// Insert one paired device. `device` carries the DTO fields; the token
    /// itself is never passed here, only its SHA-256 hex digest.
    pub fn remote_device_create(&self, device: &Value, token_sha256: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO remote_devices(id,name,kind,platform,tier,login,token_sha256,paired_at,last_seen_at,revoked_at,signed_out_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,NULL,NULL,NULL)",
            params![
                device["id"].as_str().unwrap_or(""),
                device["name"].as_str().unwrap_or(""),
                device["kind"].as_str().unwrap_or("browser"),
                device["platform"].as_str().unwrap_or(""),
                device["tier"].as_str().unwrap_or("viewer"),
                device["login"].as_str(),
                token_sha256,
                device["pairedAt"].as_str().unwrap_or(""),
            ],
        )?;
        Ok(())
    }
    /// The device whose cookie hashes to `token_sha256`, revoked or not, with
    /// the stored digest so the caller can confirm it in constant time.
    pub fn remote_device_by_token_hash(&self, token_sha256: &str) -> Result<Option<(Value, String)>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row(
            &format!("SELECT {REMOTE_DEVICE_COLUMNS},token_sha256 FROM remote_devices WHERE token_sha256=?1"),
            [token_sha256],
            |row| Ok((remote_device_dto_from_row(row)?, row.get::<_, String>(10)?)),
        )
        .optional()
        .map_err(StorageError::from)
    }
    /// Every device row, newest pairing first. Includes revoked rows: the
    /// caller decides whether to hide them; the token hash is never returned.
    pub fn remote_devices(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!("SELECT {REMOTE_DEVICE_COLUMNS} FROM remote_devices ORDER BY paired_at DESC,id"))?;
        let rows = q.query_map([], remote_device_dto_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn remote_device_get(&self, id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row(
            &format!("SELECT {REMOTE_DEVICE_COLUMNS} FROM remote_devices WHERE id=?1"),
            [id],
            remote_device_dto_from_row,
        )
        .optional()
        .map_err(StorageError::from)
    }
    /// Renames a device or changes its tier; omitted fields are left alone.
    /// Returns `None` when no such device exists.
    pub fn remote_device_update(&self, id: &str, name: Option<&str>, tier: Option<&str>) -> Result<Option<Value>, StorageError> {
        if let Some(tier) = tier {
            if !matches!(tier, "viewer" | "chat" | "operator") { return Err(StorageError::InvalidAgent); }
        }
        let name = match name {
            Some(name) => {
                let trimmed = name.trim();
                if trimmed.is_empty() || trimmed.chars().count() > 80 { return Err(StorageError::InvalidAgent); }
                Some(trimmed.to_owned())
            }
            None => None,
        };
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM remote_devices WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Ok(None); }
        if let Some(name) = name { c.execute("UPDATE remote_devices SET name=?2 WHERE id=?1", params![id, name])?; }
        if let Some(tier) = tier { c.execute("UPDATE remote_devices SET tier=?2 WHERE id=?1", params![id, tier])?; }
        c.query_row(
            &format!("SELECT {REMOTE_DEVICE_COLUMNS} FROM remote_devices WHERE id=?1"),
            [id],
            remote_device_dto_from_row,
        )
        .optional()
        .map_err(StorageError::from)
    }
    /// Marks a device revoked. Its token hash is kept only so later requests
    /// are answered `device_revoked`; it can never authorise again.
    pub fn remote_device_revoke(&self, id: &str, at: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute("UPDATE remote_devices SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL", params![id, at])?;
        Ok(changed > 0)
    }
    /// Marks a device signed out. The token hash is kept only so the stale
    /// cookie is answered `device_revoked` (PROTOCOL §11); it can never
    /// authorise again because the gateway refuses any signed-out row.
    pub fn remote_device_sign_out(&self, id: &str, at: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE remote_devices SET signed_out_at=?2 WHERE id=?1", params![id, at])?;
        Ok(())
    }
    pub fn remote_device_touch(&self, id: &str, at: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE remote_devices SET last_seen_at=?2 WHERE id=?1", params![id, at])?;
        Ok(())
    }
    /// Append one content-free activity row and trim the table to its cap.
    pub fn remote_activity_push(&self, at: &str, device_id: Option<&str>, kind: &str, summary: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO remote_activity(at,device_id,kind,summary) VALUES(?1,?2,?3,?4)",
            params![at, device_id, kind, summary],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            &format!("DELETE FROM remote_activity WHERE id NOT IN (SELECT id FROM remote_activity ORDER BY id DESC LIMIT {REMOTE_ACTIVITY_LIMIT})"),
            [],
        )?;
        let device_name: Option<String> = match device_id {
            Some(device_id) => tx.query_row("SELECT name FROM remote_devices WHERE id=?1", [device_id], |r| r.get::<_, String>(0)).optional()?,
            None => None,
        };
        tx.commit()?;
        Ok(json!({
            "id": id.to_string(),
            "at": at,
            "deviceId": device_id,
            "deviceName": device_name.unwrap_or_default(),
            "kind": kind,
            "summary": summary,
        }))
    }
    pub fn remote_activity_list(&self, limit: usize) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let limit = limit.clamp(1, REMOTE_ACTIVITY_LIMIT) as i64;
        let mut q = c.prepare(
            "SELECT a.id,a.at,a.device_id,d.name,a.kind,a.summary FROM remote_activity a LEFT JOIN remote_devices d ON d.id=a.device_id ORDER BY a.id DESC LIMIT ?1",
        )?;
        let rows = q.query_map([limit], remote_activity_dto_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
    pub fn remote_activity_count(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM remote_activity", [], |r| r.get(0))?)
    }
    pub fn profiles(&self) -> Result<Value, StorageError> {
        self.read_in(&self.read_conn, |c| {
        Ok(
            json!({"profiles":query_column_json(c,"SELECT data FROM runtime_profiles ORDER BY name","")?}),
        )
        })
    }
    pub fn save_profile(&self, p: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("INSERT INTO runtime_profiles(id,name,provider,protocol,executable,args,host_id,working_directory_policy,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(id) DO UPDATE SET name=excluded.name,provider=excluded.provider,protocol=excluded.protocol,executable=excluded.executable,args=excluded.args,data=excluded.data",params![p["id"].as_str().unwrap_or(""),p["name"].as_str().unwrap_or("Custom"),p["provider"].as_str().unwrap_or(""),p["protocolFamily"].as_str().unwrap_or(""),p["executablePath"].as_str().unwrap_or(""),p["args"].to_string(),p["hostId"].as_str().unwrap_or("host_windows_local"),p["workingDirectoryPolicy"].as_str().unwrap_or("per_session"),p.to_string()])?;
        Ok(())
    }
    pub fn delete_profile(&self, id: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("DELETE FROM runtime_profiles WHERE id=?1", [id])?;
        Ok(())
    }
    #[cfg(test)]
    pub fn pricing_list(&self, provider: Option<&str>) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let override_sql = if provider.is_some() {
            "SELECT data FROM user_pricing_rules WHERE provider=?1 ORDER BY model"
        } else {
            "SELECT data FROM user_pricing_rules ORDER BY provider,model"
        };
        let mut override_query = c.prepare(override_sql)?;
        let overrides = match provider {
            Some(provider) => override_query
                .query_map([provider], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?,
            None => override_query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?,
        };
        let mut rules = Vec::with_capacity(overrides.len());
        for data in overrides {
            if let Ok(mut rule) = serde_json::from_str::<Value>(&data) {
                if let Some(object) = rule.as_object_mut() {
                    object.insert("source".to_string(), json!("user_override"));
                }
                rules.push(rule);
            }
        }
        Ok(json!({"rules":rules}))
    }
    #[cfg(test)]
    pub fn save_pricing(&self, p: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if p["remove"].as_bool() == Some(true) {
            let id = p["id"].as_str().unwrap_or("");
            if id.trim().is_empty() { return Err(StorageError::InvalidPricing); }
            c.execute("DELETE FROM user_pricing_rules WHERE id=?1", [id])?;
            return Ok(());
        }
        c.execute(
            "INSERT INTO user_pricing_rules(id,provider,model,aliases,input_rate,output_rate,cache_read_rate,cache_write_rate,currency,effective_from,effective_to,source_url,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13) ON CONFLICT(id) DO UPDATE SET provider=excluded.provider,model=excluded.model,aliases=excluded.aliases,input_rate=excluded.input_rate,output_rate=excluded.output_rate,cache_read_rate=excluded.cache_read_rate,cache_write_rate=excluded.cache_write_rate,currency=excluded.currency,effective_from=excluded.effective_from,effective_to=excluded.effective_to,source_url=excluded.source_url,data=excluded.data",
            params![
                p["id"].as_str().unwrap_or(""),
                p["provider"].as_str().unwrap_or(""),
                p["canonicalModelId"].as_str().unwrap_or(""),
                p["aliases"].to_string(),
                p["inputPerMillion"].as_str(),
                p["outputPerMillion"].as_str(),
                p["cacheReadPerMillion"].as_str(),
                p["cacheWritePerMillion"].as_str(),
                p["currency"].as_str().unwrap_or("USD"),
                p["effectiveFrom"].as_str().unwrap_or(""),
                p["effectiveTo"].as_str(),
                p["sourceUrl"].as_str(),
                p.to_string()
            ],
        )?;
        Ok(())
    }
    #[cfg(test)]
    pub fn subscriptions(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        self.subscriptions_locked(&c)
    }
    #[cfg(test)]
    fn subscriptions_locked(&self, c: &Connection) -> Result<Value, StorageError> {
        let rows = query_column_json(
            c,
            "SELECT data FROM subscription_plans ORDER BY provider",
            "",
        )?;
        Ok(json!({"plans":rows}))
    }
    #[cfg(test)]
    pub fn save_subscription(&self, p: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("INSERT INTO subscription_plans(id,provider,currency,monthly_minor,renewal_day,quota_state,data) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET data=excluded.data,monthly_minor=excluded.monthly_minor,currency=excluded.currency,renewal_day=excluded.renewal_day,quota_state=excluded.quota_state",params![p["id"].as_str().unwrap_or(""),p["provider"].as_str().unwrap_or(""),p["currency"].as_str().unwrap_or("GBP"),p["monthlyMinor"].as_i64(),p["renewalDay"].as_i64(),p["quotaState"].as_str().unwrap_or("unknown"),p.to_string()])?;
        Ok(())
    }
    pub fn usage_summary(&self, p: &Value) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let from = p["from"].as_str().unwrap_or("0000");
        let to = p["to"].as_str().unwrap_or("9999");
        self.usage_summary_locked(&c, from, to)
    }
    fn usage_summary_locked(
        &self,
        c: &Connection,
        from: &str,
        to: &str,
    ) -> Result<Value, StorageError> {
        // Five nullable usage sums read from one row; a named type would not add meaning.
        #[allow(clippy::type_complexity)]
        let (i,o,cr,cw,r):(Option<i64>,Option<i64>,Option<i64>,Option<i64>,Option<i64>)=c.query_row("SELECT SUM(input_tokens),SUM(output_tokens),SUM(cache_read_tokens),SUM(cache_write_tokens),SUM(reasoning_tokens) FROM usage_events WHERE timestamp>=?1 AND timestamp<=?2",params![from,to],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        Ok(json!({"from":from,"to":to,"inputTokens":i,"outputTokens":o,"cacheReadTokens":cr,"cacheWriteTokens":cw,"reasoningTokens":r}))
    }
    pub fn snapshot(&self) -> Result<Value, StorageError> {
        self.snapshot_with(None)
    }
    /// Wave 13 lazy loading: with `Some(keep)`, only the `keep` most recently
    /// updated conversations, and any that is not at rest, come back in full.
    /// Older idle ones come back as `partial: true` summaries carrying their last
    /// three messages (enough for previews); the window loads the rest with
    /// `session.get` when one is opened. `None` keeps the full snapshot.
    pub fn snapshot_with(&self, keep: Option<usize>) -> Result<Value, StorageError> {
        self.read_in(&self.snapshot_reader, |c| {
        let seq: u64 = c.query_row(
            "SELECT COALESCE(MAX(sequence),0) FROM app_events",
            [],
            |r| r.get(0),
        )?;
        let runtimes = {
            let mut s = c.prepare("SELECT data FROM runtimes")?;
            let collected = s
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            collected
                .into_iter()
                .filter_map(|s| serde_json::from_str::<Value>(&s).ok())
                // A runtime discovery replaced or found gone is kept for old
                // conversations but never shown (21 November 2026).
                .filter(|runtime| runtime["retired"] != true)
                .collect::<Vec<_>>()
        };
        let sessions = {
            let mut q = c.prepare("SELECT id,state FROM sessions WHERE archived=0 ORDER BY updated_at DESC")?;
            let collected = q
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        };
        let mut session_values = Vec::new();
        for (index, (id, state)) in sessions.into_iter().enumerate() {
            let at_rest = matches!(state.as_str(), "idle" | "completed" | "error" | "failed" | "cancelled" | "interrupted" | "closed");
            if keep.is_some_and(|keep| index >= keep && at_rest) {
                session_values.push(self.session_partial_locked(c, &id)?)
            } else {
                session_values.push(self.session_detail_locked(c, &id)?)
            }
        }
        let permissions = query_jsons(
            c,
            "SELECT json_object('id',p.id,'sessionId',p.session_id,'runtimeId',s.runtime_id,'title',json_extract(p.data,'$.title'),'detail',json_extract(p.data,'$.detail'),'choices',json_extract(p.data,'$.choices'),'kind',json_extract(p.data,'$.kind'),'questions',json_extract(p.data,'$.questions'),'proposal',json_extract(p.data,'$.proposal'),'status',p.status,'expiresAt',p.expires_at,'rememberable',json(CASE WHEN json_extract(p.data,'$.rememberable')=1 THEN 'true' ELSE 'false' END),'rememberLabel',json_extract(p.data,'$.rememberLabel'),'projectId',json_extract(p.data,'$.projectId'),'projectName',json_extract(p.data,'$.projectName')) FROM permission_requests p JOIN sessions s ON s.id=p.session_id WHERE p.status='pending' AND s.archived=0 ORDER BY p.rowid",
            "",
        )?;
        let usage = self.usage_rows_locked(c)?;
        let settings = self.settings_locked(c)?;
        let agents=self.agent_rows_locked(c,true)?;
        let projects=project_rows(c)?;
        let result=json!({"projects":projects,"snapshotVersion":1,"sequence":seq,"daemon":{"state":"ready"},"hosts":[{"id":"host_windows_local","name":std::env::var("COMPUTERNAME").unwrap_or_else(|_|"Windows Local".into()),"kind":"windows","status":"online"}],"runtimes":runtimes,"sessions":session_values,"agents":agents,"permissions":permissions,"usageSummary":usage,"settings":settings});
        Ok(result)
        })
    }
    fn agent_rows_locked(&self,c:&Connection,include_archived:bool)->Result<Vec<Value>,StorageError>{
        let sql="SELECT json_object('id',id,'name',name,'description',description,'instructions',instructions,'color',color,'outfit',outfit,'runtimeId',runtime_id,'accountId',account_id,'model',model,'thinking',thinking,'serviceTier',service_tier,'approvalMode',approval_mode,'effectiveApprovalMode',COALESCE(approval_mode,(SELECT json_extract(value,'$') FROM settings WHERE key='permissions.default_mode'),'ask'),'customArgs',json(custom_args),'customEnv',json(custom_env),'maxConcurrency',max_concurrency,'defaultProject',default_project,'sortOrder',sort_order,'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at,'projectId',project_id,'role',role,'leader',json(CASE WHEN leader=1 THEN 'true' ELSE 'false' END),'systemRole',system_role,'hidden',json(CASE WHEN hidden=1 THEN 'true' ELSE 'false' END),'parentAgentId',parent_agent_id,'look',json(look),'personality',json(personality),'notificationLevel',COALESCE(notification_level,'all'),'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'computerWorkplace',json(CASE WHEN computer_workplace=1 THEN 'true' ELSE 'false' END),'replyIcons',json(CASE WHEN reply_icons=1 THEN 'true' ELSE 'false' END),'defaultFor',default_for,'lastProjectId',(SELECT COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(s.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=s.project_path LIMIT 1)) FROM sessions s WHERE ((s.agent_id=agents.id AND (json_extract(s.data,'$.link.kind') IS NULL OR json_extract(s.data,'$.link.kind') NOT IN ('automation','handoff'))) OR (json_extract(s.data,'$.link.kind')='side' AND json_extract(s.data,'$.link.peerAgentId')=agents.id)) AND s.archived=0 ORDER BY s.updated_at DESC LIMIT 1)) FROM agents WHERE (?1 OR archived=0) ORDER BY runtime_id,sort_order,created_at,id";
        let mut q=c.prepare(sql)?;let vals=q.query_map([include_archived],|r|r.get::<_,String>(0))?.collect::<Result<Vec<_>,_>>()?;vals.into_iter().map(|v|Ok(serde_json::from_str(&v)?)).collect()
    }
    /// A conversation for a lazy snapshot: what `session_detail_locked` returns
    /// without turns, tools and files, and with only the last three messages.
    fn session_partial_locked(&self, c: &Connection, id: &str) -> Result<Value, StorageError> {
        self.session_detail_parts(c, id, false)
    }
    fn session_detail_locked(&self, c: &Connection, id: &str) -> Result<Value, StorageError> {
        self.session_detail_parts(c, id, true)
    }
    fn session_detail_parts(&self, c: &Connection, id: &str, full: bool) -> Result<Value, StorageError> {
        let mut v = session_row_locked(c, id)?;
        if !full {
            let mut last=query_jsons(c,&SESSION_MESSAGES_SQL.replace("ORDER BY sequence","ORDER BY sequence DESC LIMIT 3"),id)?;
            last.reverse();
            v["messages"] = json!(last);
            v["partial"] = json!(true);
            return Ok(v);
        }
        let mut turns=query_jsons(c,"SELECT json_object('id',t.id,'state',t.state,'createdAt',t.created_at,'completedAt',t.completed_at,'recoveryHandled',json(CASE WHEN json_extract(t.data,'$.recoveryHandled')=1 THEN 'true' ELSE 'false' END),'failureClass',COALESCE(t.failure_class_v2,t.failure_class),'failureMessage',CASE COALESCE(t.failure_class_v2,t.failure_class) WHEN 'context' THEN 'Context window is full. Start a new conversation.' WHEN 'timeout' THEN 'The provider stopped making progress before the turn completed.' WHEN 'permission_denied' THEN 'A required permission was denied.' WHEN 'cancelled' THEN 'The turn was cancelled.' WHEN 'budget_stop' THEN 'The turn stopped because an applicable budget was reached.' WHEN 'config_unsupported' THEN 'Requested execution settings were unsupported.' WHEN 'provider_error' THEN 'The provider reported a turn error.' WHEN 'other' THEN 'The turn could not be completed.' ELSE NULL END,'delivery',json_extract(t.data,'$.delivery'),'plan',json(json_extract(t.data,'$.plan'))) FROM turns t WHERE t.session_id=?1 ORDER BY t.created_at",id)?;
        // A failed turn's detail, one turn at a time with the turn id as a bound
        // value. Written as a correlated subquery inside the statement above,
        // SQLite cannot seek the partial `idx_app_events_turn_error` index for it
        // and scans the whole event log once per turn: measured at 74 ms a turn,
        // 12.3 s for the log's 167 turns, and that was the real reason opening a
        // conversation cost 250 to 400 ms while every statement measured under
        // 10 ms (2026-11-01). The same lookup with the id bound uses the index
        // (SEARCH … USING INDEX) and costs about 0.01 ms.
        {
            let mut detail = c.prepare("SELECT json_extract(payload,'$.detail') FROM app_events WHERE event_type='turn.error' AND json_valid(payload) AND json_extract(payload,'$.turnId')=?1 ORDER BY sequence DESC LIMIT 1")?;
            for turn in turns.iter_mut() {
                let turn_id = turn["id"].as_str().unwrap_or("").to_owned();
                let raw: Option<String> = detail.query_row([&turn_id], |row| row.get::<_, Option<String>>(0)).optional()?.flatten();
                turn["detail"] = match raw {
                    // `json_object` used to embed this column, so valid JSON text
                    // came back as a value and anything else as a string.
                    Some(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
                    None => Value::Null,
                };
            }
        }
        let msgs=query_jsons(c,SESSION_MESSAGES_SQL,id)?;
        v["turns"] = json!(turns);
        v["messages"] = json!(msgs);
        v["tools"] = json!(query_jsons(c,"SELECT json_object('id',id,'sessionId',session_id,'turnId',turn_id,'kind',json_extract(data,'$.kind'),'title',json_extract(data,'$.title'),'state',state,'startedAt',json_extract(data,'$.startedAt'),'completedAt',json_extract(data,'$.completedAt'),'parentToolCallId',json_extract(data,'$.parentToolCallId'),'detail',json(COALESCE(json_extract(data,'$.detail'),'{}'))) FROM tool_calls WHERE session_id=?1 ORDER BY rowid",id)?);
        v["files"] = json!(query_jsons(c,"SELECT json_object('id',id,'turnId',turn_id,'path',path,'createdAt',json_extract(data,'$.createdAt'),'detail',json(COALESCE(json_extract(data,'$.detail'),'{}'))) FROM file_changes WHERE session_id=?1 ORDER BY rowid",id)?);
        Ok(v)
    }
    #[cfg(test)]
    fn budget_list_locked(&self, c: &Connection) -> Result<Value, StorageError> {
        let mut s=c.prepare("SELECT id,scope_type,scope_id,period,metric,hard_limit,warning_json,enabled,currency FROM budget_policies ORDER BY scope_type")?;
        let rows=s.query_map([],|r| {
            let id: String = r.get(0)?;
            let period: String = r.get(3)?;
            let limit: i64 = r.get(5)?;
            let scope_type: String = r.get(1)?;
            let scope_id: Option<String> = r.get(2)?;
            let (consumed,reserved) = budget_totals_locked(c, &id, &period, &scope_type, scope_id.as_deref())?;
            Ok(json!({"id":id,"scopeType":r.get::<_,String>(1)?,"scopeId":r.get::<_,Option<String>>(2)?,"period":period,"metric":r.get::<_,String>(4)?,"hardLimit":limit,"warningThresholds":serde_json::from_str::<Value>(&r.get::<_,String>(6)?).unwrap_or(json!([])),"enabled":r.get::<_,bool>(7)?,"currency":r.get::<_,String>(8)?,"consumed":consumed,"reserved":reserved,"remaining":limit.saturating_sub(consumed).saturating_sub(reserved).max(0)}))
        })?.collect::<Result<Vec<_>,_>>()?;
        Ok(Value::Array(rows))
    }
    fn settings_locked(&self, c: &Connection) -> Result<Value, StorageError> {
        let mut q = c.prepare("SELECT key,value FROM settings")?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = serde_json::Map::new();
        for (k, v) in rows {
            out.insert(k, serde_json::from_str(&v)?);
        }
        Ok(Value::Object(out))
    }
    fn usage_rows_locked(&self, c: &Connection) -> Result<Value, StorageError> {
        self.usage_summary_locked(c, "0000", "9999")
    }

    // ── Memory: durable notes scoped to a blob, a project or everyone ──────
    pub fn memory_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)
    }
    pub fn memory_list(&self, filter: &Value) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let scope = filter.get("scope").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        if let Some(scope) = scope { if !memory_valid_scope(scope) { return Err(StorageError::InvalidAgent); } }
        let scope_id = filter.get("scopeId").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        let status = match filter.get("status") {
            None | Some(Value::Null) => "all",
            Some(Value::String(value)) if value == "all" || value == "unreviewed" => value.as_str(),
            _ => return Err(StorageError::InvalidAgent),
        };
        let include_deleted = match filter.get("includeDeleted") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => return Err(StorageError::InvalidAgent),
        };
        let query = filter.get("query").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        let limit = match filter.get("limit") {
            None | Some(Value::Null) => 100usize,
            Some(value) => value.as_u64().filter(|n| (1..=200).contains(n)).ok_or(StorageError::InvalidAgent)? as usize,
        };
        let ranked = query.map(|query| memory_search_ids(&c, query)).transpose()?;
        let mut rows = memory_all(&c)?;
        rows.retain(|row| {
            if !include_deleted && !row["deletedAt"].is_null() { return false; }
            if status == "unreviewed" && row["reviewed"] == true { return false; }
            if let Some(scope) = scope { if row["scope"] != scope { return false; } }
            if let Some(scope_id) = scope_id { if row["scopeId"].as_str() != Some(scope_id) { return false; } }
            if let Some(ranked) = &ranked { if !ranked.iter().any(|id| Some(id.as_str()) == row["id"].as_str()) { return false; } }
            true
        });
        rows.sort_by(|a, b| {
            b["pinned"].as_bool().unwrap_or(false).cmp(&a["pinned"].as_bool().unwrap_or(false))
                .then_with(|| b["updatedAt"].as_str().unwrap_or("").cmp(a["updatedAt"].as_str().unwrap_or("")))
        });
        rows.truncate(limit);
        Ok(rows)
    }
    /// Every live (not soft-deleted) memory record, oldest first. Used by the
    /// FIX31 backup export, which may exceed the review UI's page limit.
    pub fn memory_all_live(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut rows = memory_all(&c)?;
        rows.retain(|row| row["deletedAt"].is_null());
        rows.sort_by(|a, b| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")));
        Ok(rows)
    }
    pub fn memory_create(&self, input: &Value) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let scope = input["scope"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        if !memory_valid_scope(scope) { return Err(StorageError::InvalidAgent); }
        let kind = input["kind"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        if !memory_valid_kind(kind) { return Err(StorageError::InvalidAgent); }
        let title = memory_validate_title(input["title"].as_str().unwrap_or(""))?;
        let body = memory_validate_body(input["body"].as_str().unwrap_or(""))?;
        let tags = memory_validate_tags(input.get("tags").unwrap_or(&json!([])))?;
        let importance = memory_validate_importance(input.get("importance"))?;
        let pinned = match input.get("pinned") { None | Some(Value::Null) => false, Some(Value::Bool(value)) => *value, _ => return Err(StorageError::InvalidAgent) };
        let origin = match input["origin"].as_str().unwrap_or("user") { "user" => "user", "agent" => "agent", _ => return Err(StorageError::InvalidAgent) };
        let reviewed = match input.get("reviewed") { None | Some(Value::Null) => origin == "user", Some(Value::Bool(value)) => *value, _ => return Err(StorageError::InvalidAgent) };
        let source_session = input.get("sourceSessionId").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        let scope_id = memory_resolve_scope_id(&c, scope, input.get("scopeId").and_then(Value::as_str))?;
        if c.query_row("SELECT COUNT(*) FROM memory_records WHERE deleted_at IS NULL", [], |row| row.get::<_, i64>(0))? >= 1000 {
            return Err(StorageError::InvalidAgent);
        }
        let live_in_scope: i64 = c.query_row(
            "SELECT COUNT(*) FROM memory_records WHERE deleted_at IS NULL AND scope=?1 AND ((scope_id IS NULL AND ?2 IS NULL) OR scope_id=?2)",
            params![scope, scope_id],
            |row| row.get(0),
        )?;
        if live_in_scope >= 300 { return Err(StorageError::InvalidAgent); }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO memory_records(id,scope,scope_id,kind,title,body,tags,importance,pinned,origin,reviewed,source_session_id,version,created_at,updated_at,deleted_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,1,?13,?13,NULL)",
            params![id, scope, scope_id, kind, title, body, tags, importance, pinned, origin, reviewed, source_session, now],
        )?;
        tx.execute("INSERT INTO memory_fts(record_id,title,body,tags) VALUES(?1,?2,?3,?4)", params![id, title, body, tags])?;
        tx.execute("INSERT INTO memory_versions(record_id,version,title,body,changed_by,changed_at) VALUES(?1,1,?2,?3,?4,?5)", params![id, title, body, origin, now])?;
        let record = tx.query_row(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records WHERE id=?1"), [&id], memory_dto_from_row)?;
        tx.commit()?;
        Ok(record)
    }
    pub fn memory_update(&self, id: &str, expected_version: i64, patch: &Value, changed_by: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row = memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)?;
        if !row["deletedAt"].is_null() { return Err(StorageError::AgentConflict); }
        let current = row["version"].as_i64().unwrap_or(1);
        if current != expected_version { return Err(StorageError::AgentConflict); }
        let title = match patch.get("title") { None | Some(Value::Null) => row["title"].as_str().unwrap_or("").to_owned(), Some(_) => memory_validate_title(patch["title"].as_str().unwrap_or(""))? };
        let body = match patch.get("body") { None | Some(Value::Null) => row["body"].as_str().unwrap_or("").to_owned(), Some(_) => memory_validate_body(patch["body"].as_str().unwrap_or(""))? };
        let kind = match patch.get("kind") {
            None | Some(Value::Null) => row["kind"].as_str().unwrap_or("fact").to_owned(),
            Some(Value::String(value)) if memory_valid_kind(value) => value.clone(),
            _ => return Err(StorageError::InvalidAgent),
        };
        let tags = match patch.get("tags") { None | Some(Value::Null) => serde_json::to_string(&row["tags"])?, Some(value) => memory_validate_tags(value)? };
        let importance = match patch.get("importance") { None | Some(Value::Null) => row["importance"].as_i64().unwrap_or(50), Some(value) => memory_validate_importance(Some(value))? };
        let pinned = match patch.get("pinned") { None | Some(Value::Null) => row["pinned"].as_bool().unwrap_or(false), Some(Value::Bool(value)) => *value, _ => return Err(StorageError::InvalidAgent) };
        let version = current + 1;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE memory_records SET title=?2,body=?3,kind=?4,tags=?5,importance=?6,pinned=?7,version=?8,updated_at=?9 WHERE id=?1", params![id, title, body, kind, tags, importance, pinned, version, now])?;
        tx.execute("DELETE FROM memory_fts WHERE record_id=?1", [id])?;
        tx.execute("INSERT INTO memory_fts(record_id,title,body,tags) VALUES(?1,?2,?3,?4)", params![id, title, body, tags])?;
        tx.execute("INSERT INTO memory_versions(record_id,version,title,body,changed_by,changed_at) VALUES(?1,?2,?3,?4,?5,?6)", params![id, version, title, body, changed_by, now])?;
        tx.execute("DELETE FROM memory_versions WHERE record_id=?1 AND version NOT IN (SELECT version FROM memory_versions WHERE record_id=?1 ORDER BY version DESC LIMIT 10)", [id])?;
        let record = tx.query_row(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records WHERE id=?1"), [id], memory_dto_from_row)?;
        tx.commit()?;
        Ok(record)
    }
    pub fn memory_approve(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row = memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)?;
        if !row["deletedAt"].is_null() { return Err(StorageError::AgentConflict); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE memory_records SET reviewed=1,updated_at=?2 WHERE id=?1 AND reviewed=0", params![id, now])?;
        memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)
    }
    pub fn memory_delete(&self, id: &str, expected_version: Option<i64>, changed_by: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row = memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)?;
        if !row["deletedAt"].is_null() { return Err(StorageError::AgentConflict); }
        let version = row["version"].as_i64().unwrap_or(1);
        if let Some(expected) = expected_version { if version != expected { return Err(StorageError::AgentConflict); } }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE memory_records SET deleted_at=?2,updated_at=?2 WHERE id=?1", params![id, now])?;
        tx.execute("DELETE FROM memory_fts WHERE record_id=?1", [id])?;
        tx.execute(
            "INSERT OR REPLACE INTO memory_versions(record_id,version,title,body,changed_by,changed_at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![id, version, row["title"].as_str().unwrap_or(""), row["body"].as_str().unwrap_or(""), changed_by, now],
        )?;
        let record = tx.query_row(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records WHERE id=?1"), [id], memory_dto_from_row)?;
        tx.commit()?;
        Ok(record)
    }
    pub fn memory_restore(&self, id: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let row = memory_read(&c, id)?.ok_or(StorageError::AgentNotFound)?;
        if row["deletedAt"].is_null() { return Err(StorageError::AgentConflict); }
        if c.query_row("SELECT COUNT(*) FROM memory_records WHERE deleted_at IS NULL", [], |r| r.get::<_, i64>(0))? >= 1000 {
            return Err(StorageError::InvalidAgent);
        }
        let tags = serde_json::to_string(&row["tags"])?;
        let title = row["title"].as_str().unwrap_or("").to_owned();
        let body = row["body"].as_str().unwrap_or("").to_owned();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("UPDATE memory_records SET deleted_at=NULL,updated_at=?2 WHERE id=?1", params![id, now])?;
        tx.execute("DELETE FROM memory_fts WHERE record_id=?1", [id])?;
        tx.execute("INSERT INTO memory_fts(record_id,title,body,tags) VALUES(?1,?2,?3,?4)", params![id, title, body, tags])?;
        let record = tx.query_row(&format!("SELECT {MEMORY_COLUMNS} FROM memory_records WHERE id=?1"), [id], memory_dto_from_row)?;
        tx.commit()?;
        Ok(record)
    }
    pub fn memory_visible_catalog(&self, agent_id: &str, project_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut rows = memory_all(&c)?.into_iter()
            .filter(|row| memory_is_live_reviewed(row) && memory_visible_to(row, agent_id, project_id))
            .collect::<Vec<_>>();
        memory_catalog_order(&mut rows);
        Ok(rows)
    }
    pub fn memory_visible_search(&self, agent_id: &str, project_id: Option<&str>, query: &str, limit: usize) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut out = Vec::new();
        for id in memory_search_ids(&c, query)? {
            if out.len() >= limit { break; }
            if let Some(row) = memory_read(&c, &id)? {
                if memory_is_live_reviewed(&row) && memory_visible_to(&row, agent_id, project_id) { out.push(row); }
            }
        }
        Ok(out)
    }
    /// Recall before a turn (wave 2, nod idea 3): the best notes that share any
    /// of `terms` with the message. Each term is OR-ed, so one shared word is
    /// enough; ranking is FTS5's own `bm25`, best first. Visibility is the same
    /// as every other read (live, reviewed, bot/project/shared).
    pub fn memory_visible_recall(&self, agent_id: &str, project_id: Option<&str>, terms: &[String], limit: usize) -> Result<Vec<Value>, StorageError> {
        let expression = terms.iter()
            .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ");
        if expression.is_empty() { return Ok(Vec::new()); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let ids = {
            let mut statement = c.prepare("SELECT record_id FROM memory_fts WHERE memory_fts MATCH ?1 ORDER BY bm25(memory_fts)")?;
            let rows = statement.query_map([expression], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let mut out = Vec::new();
        for id in ids {
            if out.len() >= limit { break; }
            if let Some(row) = memory_read(&c, &id)? {
                if memory_is_live_reviewed(&row) && memory_visible_to(&row, agent_id, project_id) { out.push(row); }
            }
        }
        Ok(out)
    }
    pub fn memory_visible_get(&self, id: &str, agent_id: &str, project_id: Option<&str>) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let Some(row) = memory_read(&c, id)? else { return Ok(None) };
        if memory_is_live_reviewed(&row) && memory_visible_to(&row, agent_id, project_id) { Ok(Some(row)) } else { Ok(None) }
    }
    pub fn memory_versions(&self, id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut statement = c.prepare("SELECT version,title,body,changed_by,changed_at FROM memory_versions WHERE record_id=?1 ORDER BY version")?;
        let rows = statement.query_map([id], |row| Ok(json!({
            "version": row.get::<_, i64>(0)?,
            "title": row.get::<_, String>(1)?,
            "body": row.get::<_, String>(2)?,
            "changedBy": row.get::<_, String>(3)?,
            "changedAt": row.get::<_, String>(4)?,
        })))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ── Skills: the shared pool every bot draws from (FIX32) ──────────────
    pub fn skills_list(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        skill_rows(&c)
    }
    pub fn skills_get(&self, name: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut row = c.query_row(&format!("SELECT {SKILL_COLUMNS} FROM skills WHERE name=?1"), [name], skill_dto_from_row).optional()?.ok_or(StorageError::AgentNotFound)?;
        let disabled = skill_disabled_pairs(&c)?;
        row["disabledFor"] = json!(disabled.into_iter().filter(|(skill, _)| skill == name).map(|(_, agent)| agent).collect::<Vec<_>>());
        let mut rows = vec![row];
        fill_learned_names(&c, &mut rows)?;
        Ok(rows.remove(0))
    }
    pub fn skills_upsert(&self, input: &Value) -> Result<Value, StorageError> {
        let name = input["name"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        if !valid_skill_name(name) { return Err(StorageError::InvalidAgent); }
        let description = input["description"].as_str().ok_or(StorageError::InvalidAgent)?;
        let source = input["source"].as_str().ok_or(StorageError::InvalidAgent)?;
        if !["claude", "codex", "opencode", "folder", "backup"].contains(&source) { return Err(StorageError::InvalidAgent); }
        let source_path = input["sourcePath"].as_str().map(str::trim).filter(|value| !value.is_empty());
        let content_sha256 = input["contentSha256"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        let file_count = input["fileCount"].as_i64().filter(|value| *value >= 0).ok_or(StorageError::InvalidAgent)?;
        let total_bytes = input["totalBytes"].as_i64().filter(|value| *value >= 0).ok_or(StorageError::InvalidAgent)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // A restore never turns a skill a bot learned into an imported one: the
        // row keeps its review state, its bot and the owner's edit lock.
        tx.execute(
            "INSERT INTO skills(name,description,source,source_path,content_sha256,enabled,file_count,total_bytes,imported_at,updated_at) \
             VALUES(?1,?2,?3,?4,?5,1,?6,?7,?8,?8) \
             ON CONFLICT(name) DO UPDATE SET description=excluded.description,\
             source=CASE WHEN skills.source='agent' THEN skills.source ELSE excluded.source END,\
             source_path=excluded.source_path,\
             content_sha256=excluded.content_sha256,file_count=excluded.file_count,total_bytes=excluded.total_bytes,updated_at=excluded.updated_at",
            params![name, description, source, source_path, content_sha256, file_count, total_bytes, now],
        )?;
        let mut row = tx.query_row(&format!("SELECT {SKILL_COLUMNS} FROM skills WHERE name=?1"), [name], skill_dto_from_row)?;
        tx.commit()?;
        row["disabledFor"] = json!([]);
        Ok(row)
    }
    pub fn skills_delete(&self, name: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE name=?1)", [name], |r| r.get::<_, bool>(0))? {
            return Err(StorageError::AgentNotFound);
        }
        tx.execute("DELETE FROM skill_agent_settings WHERE skill_name=?1", [name])?;
        tx.execute("DELETE FROM skills WHERE name=?1", [name])?;
        tx.commit()?;
        Ok(())
    }
    /// `agent_id` present: a per-bot row (an opt-out when `enabled` is false).
    /// `agent_id` absent: the pool-wide switch.
    pub fn skills_toggle(&self, name: &str, enabled: bool, agent_id: Option<&str>) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM skills WHERE name=?1)", [name], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match agent_id.map(str::trim).filter(|value| !value.is_empty()) {
            Some(agent_id) => {
                if !tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [agent_id], |r| r.get::<_, bool>(0))? {
                    return Err(StorageError::InvalidAgent);
                }
                tx.execute(
                    "INSERT INTO skill_agent_settings(skill_name,agent_id,enabled) VALUES(?1,?2,?3) \
                     ON CONFLICT(skill_name,agent_id) DO UPDATE SET enabled=excluded.enabled",
                    params![name, agent_id, enabled],
                )?;
            }
            None => {
                tx.execute("UPDATE skills SET enabled=?2,updated_at=?3 WHERE name=?1", params![name, enabled, now])?;
            }
        }
        let mut row = tx.query_row(&format!("SELECT {SKILL_COLUMNS} FROM skills WHERE name=?1"), [name], skill_dto_from_row)?;
        tx.commit()?;
        let disabled = skill_disabled_pairs(&c)?;
        row["disabledFor"] = json!(disabled.into_iter().filter(|(skill, _)| skill == name).map(|(_, agent)| agent).collect::<Vec<_>>());
        Ok(row)
    }

    // ── Learned skills (wave 3): a bot's own procedure, held for the owner ─
    //
    // A learned skill is an ordinary pool row with `source = 'agent'`. What is
    // new is the review state: `pending` is private to the bot that learned it
    // until the owner approves it, and once the owner edits one the bot may no
    // longer patch it. The files live under `<data>/skills/<name>` beside every
    // other skill, so loading, backup and the per-bot opt-out are unchanged.

    /// Saves a bot's draft, or replaces the text of a draft it saved before.
    /// The row becomes `pending` again, because its text changed.
    pub fn skills_learned_upsert(&self, input: &Value) -> Result<Value, StorageError> {
        let name = input["name"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        if !valid_skill_name(name) { return Err(StorageError::InvalidAgent); }
        let learned_by = input["learnedBy"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        let description = input["description"].as_str().ok_or(StorageError::InvalidAgent)?;
        let content_sha256 = input["contentSha256"].as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or(StorageError::InvalidAgent)?;
        let file_count = input["fileCount"].as_i64().filter(|value| *value >= 0).ok_or(StorageError::InvalidAgent)?;
        let total_bytes = input["totalBytes"].as_i64().filter(|value| *value >= 0).ok_or(StorageError::InvalidAgent)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [learned_by], |r| r.get::<_, bool>(0))? {
            return Err(StorageError::InvalidAgent);
        }
        // An existing row decides: someone else's skill is a conflict, a
        // skill the owner edited is theirs alone.
        let existing = tx
            .query_row("SELECT source,learned_by,owner_edited FROM skills WHERE name=?1", [name], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, bool>(2)?))
            })
            .optional()?;
        if let Some((source, owner, edited)) = existing {
            if source != "agent" || owner.as_deref() != Some(learned_by) || edited {
                return Err(StorageError::AgentConflict);
            }
            tx.execute(
                "UPDATE skills SET description=?2,content_sha256=?3,file_count=?4,total_bytes=?5,review_state='pending',updated_at=?6 WHERE name=?1",
                params![name, description, content_sha256, file_count, total_bytes, now],
            )?;
        } else {
            tx.execute(
                "INSERT INTO skills(name,description,source,source_path,content_sha256,enabled,file_count,total_bytes,imported_at,updated_at,review_state,learned_by,owner_edited,used_at) \
                 VALUES(?1,?2,'agent',NULL,?3,1,?4,?5,?6,?6,'pending',?7,0,NULL)",
                params![name, description, content_sha256, file_count, total_bytes, now, learned_by],
            )?;
        }
        let row = tx.query_row(&format!("SELECT {SKILL_COLUMNS} FROM skills WHERE name=?1"), [name], skill_dto_from_row)?;
        tx.commit()?;
        let mut rows = vec![row];
        fill_learned_names(&c, &mut rows)?;
        Ok(rows.remove(0))
    }

    /// Every learned skill, newest change first, optionally for one bot.
    pub fn skills_learned_list(&self, agent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let agent = agent_id.map(str::trim).filter(|value| !value.is_empty());
        let mut statement = c.prepare(&format!(
            "SELECT {SKILL_COLUMNS} FROM skills WHERE source='agent' AND (?1 IS NULL OR learned_by=?1) ORDER BY updated_at DESC, name"
        ))?;
        let mut rows = statement.query_map([agent], skill_dto_from_row)?.collect::<Result<Vec<_>, _>>()?;
        let disabled = skill_disabled_pairs(&c)?;
        for row in rows.iter_mut() {
            let name = row["name"].as_str().unwrap_or("").to_owned();
            let list = disabled.iter().filter(|(skill, _)| *skill == name).map(|(_, agent)| json!(agent)).collect::<Vec<_>>();
            row["disabledFor"] = json!(list);
        }
        fill_learned_names(&c, &mut rows)?;
        Ok(rows)
    }

    /// The owner's approval: the skill joins the pool every bot may use.
    pub fn skills_learned_approve(&self, name: &str) -> Result<Value, StorageError> {
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        self.skills_learned_update(
            name,
            "UPDATE skills SET review_state='approved',updated_at=?2 WHERE name=?1",
            &[&now as &dyn rusqlite::ToSql],
        )
    }

    /// The owner's edit: the text is theirs now, so the bot may no longer patch
    /// it, and an edited skill counts as approved.
    pub fn skills_learned_owner_edit(&self, name: &str, description: &str, content_sha256: &str, total_bytes: i64) -> Result<Value, StorageError> {
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        self.skills_learned_update(
            name,
            "UPDATE skills SET description=?2,content_sha256=?3,total_bytes=?4,review_state='approved',owner_edited=1,updated_at=?5 WHERE name=?1",
            &[&description as &dyn rusqlite::ToSql, &content_sha256, &total_bytes, &now],
        )
    }

    /// One learned row after an update, with the guards both owner writes need.
    fn skills_learned_update(&self, name: &str, sql: &str, tail: &[&dyn rusqlite::ToSql]) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let source = tx.query_row("SELECT source FROM skills WHERE name=?1", [name], |row| row.get::<_, String>(0)).optional()?;
        match source.as_deref() {
            None => return Err(StorageError::AgentNotFound),
            Some("agent") => {}
            Some(_) => return Err(StorageError::AgentConflict),
        }
        let mut values: Vec<&dyn rusqlite::ToSql> = vec![&name];
        values.extend_from_slice(tail);
        tx.execute(sql, values.as_slice())?;
        let row = tx.query_row(&format!("SELECT {SKILL_COLUMNS} FROM skills WHERE name=?1"), [name], skill_dto_from_row)?;
        tx.commit()?;
        let mut rows = vec![row];
        fill_learned_names(&c, &mut rows)?;
        Ok(rows.remove(0))
    }

    /// Forgets a learned skill: the row and its per-bot rows. The caller removes
    /// the folder.
    pub fn skills_learned_forget(&self, name: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let source = tx.query_row("SELECT source FROM skills WHERE name=?1", [name], |row| row.get::<_, String>(0)).optional()?;
        match source.as_deref() {
            None => return Err(StorageError::AgentNotFound),
            Some("agent") => {}
            Some(_) => return Err(StorageError::AgentConflict),
        }
        tx.execute("DELETE FROM skill_agent_settings WHERE skill_name=?1", [name])?;
        tx.execute("DELETE FROM skills WHERE name=?1", [name])?;
        tx.commit()?;
        Ok(())
    }

    /// Records that a bot loaded a learned skill. Best effort: the caller
    /// ignores a failure, because a missing timestamp must never fail a load.
    pub fn skills_learned_touch(&self, name: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        c.execute("UPDATE skills SET used_at=?2 WHERE name=?1 AND source='agent'", params![name, now])?;
        Ok(())
    }

    /// What a save by this bot would have to evict to stay under `cap` rows:
    /// least recently used first, and never a skill the owner edited.
    /// `AgentConflict` when the cap is reached and nothing may be evicted.
    pub fn skills_learned_evictions(&self, learned_by: &str, cap: usize) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let count: i64 = c.query_row("SELECT COUNT(*) FROM skills WHERE source='agent' AND learned_by=?1", [learned_by], |row| row.get(0))?;
        let over = count + 1 - cap as i64;
        if over <= 0 {
            return Ok(Vec::new());
        }
        let mut statement = c.prepare(
            "SELECT name FROM skills WHERE source='agent' AND learned_by=?1 AND owner_edited=0 ORDER BY COALESCE(used_at, updated_at) ASC, name LIMIT ?2",
        )?;
        let names = statement.query_map(params![learned_by, over], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        if names.len() as i64 != over {
            return Err(StorageError::AgentConflict);
        }
        Ok(names)
    }

    /// FIX31: restore bots, memory, automations and settings in one
    /// transaction. `plan` is fully resolved by the daemon's `backup.rs`: bots
    /// already name a local runtime, memory has been checked for secrets and
    /// project-scope memory carries a local project id, the settings allowlist
    /// has been applied. This method re-checks the invariants that must hold
    /// inside the transaction (name uniqueness, a real runtime, valid rows) and
    /// returns what it imported, what it skipped and the events to broadcast.
    ///
    /// `plan.memory[i].scopeExportId` names the exported bot for blob-scope
    /// notes; the method maps it to the id of the bot it just created or
    /// replaced, so restored notes follow their bot.
    pub fn backup_import(&self, plan: &Value) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut leader_taken: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE leader=1 AND archived=0)", [], |r| r.get(0))?;
        let mut export_to_agent: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        let mut renamed: Vec<Value> = Vec::new();
        let mut events: Vec<Value> = Vec::new();
        let mut bots = 0u64;
        let mut bots_skipped = 0u64;
        let empty: Vec<Value> = Vec::new();

        for bot in plan["bots"].as_array().unwrap_or(&empty) {
            let export_id = bot["exportId"].as_str().unwrap_or("").to_owned();
            let resolution = bot["resolution"].as_str().unwrap_or("rename");
            if resolution == "skip" { bots_skipped += 1; continue; }
            let fields = &bot["fields"];
            if resolution == "replace" {
                let Some(id) = bot["replaceAgentId"].as_str().filter(|id| !id.is_empty()) else { bots_skipped += 1; continue; };
                let existing = agent_read(&tx, id)?;
                if existing["archived"] == true { bots_skipped += 1; continue; }
                let mut next = existing.clone();
                for key in ["name","runtimeId","description","instructions","color","outfit","look","personality","role","model","thinking","serviceTier","approvalMode","customArgs","customEnv","maxConcurrency","notificationLevel","computerWorkplace"] {
                    if let Some(value) = fields.get(key) { next[key] = value.clone(); }
                }
                if validate_agent_fields(&next, false).is_err() { bots_skipped += 1; continue; }
                let runtime = next["runtimeId"].as_str().unwrap_or("").to_owned();
                if !runtime_exists(&tx, &runtime)? { bots_skipped += 1; continue; }
                let name = next["name"].as_str().unwrap_or("").trim().to_owned();
                let key = name.to_lowercase();
                let old_runtime = existing["runtimeId"].as_str().unwrap_or("").to_owned();
                if runtime != old_runtime {
                    let pos: i64 = tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL AND id<>?2", params![runtime, id], |r| r.get(0))?;
                    tx.execute("UPDATE agents SET runtime_id=?2,sort_order=?3 WHERE id=?1", params![id, runtime, pos])?;
                }
                let color = next["color"].as_str().unwrap_or("mint");
                let color = if color.starts_with('#') { color.to_ascii_uppercase() } else { color.to_owned() };
                let leader = bot["leader"].as_bool().unwrap_or(false) && !leader_taken;
                if leader { tx.execute("UPDATE agents SET leader=0 WHERE leader=1 AND id<>?1", [id])?; leader_taken = true; }
                tx.execute("UPDATE agents SET name=?2,name_key=?3,description=?4,instructions=?5,color=?6,outfit=?7,model=?8,thinking=?9,service_tier=?10,approval_mode=?11,custom_args=?12,custom_env=?13,max_concurrency=?14,default_project=NULL,notification_level=?15,role=?16,hidden=?17,leader=?18,updated_at=?19 WHERE id=?1",
                    params![id, name, key, next["description"].as_str().unwrap_or(""), next["instructions"].as_str().unwrap_or(""), color, next["outfit"].as_str().unwrap_or("auto"), nullable(&next["model"]), nullable(&next["thinking"]), nullable(&next["serviceTier"]), nullable(&next["approvalMode"]), next["customArgs"].to_string(), next["customEnv"].to_string(), next["maxConcurrency"].as_i64().unwrap_or(1), nullable(&next["notificationLevel"]), next["role"].as_str().unwrap_or(""), next["hidden"].as_bool().unwrap_or(false), leader, now])?;
                tx.execute("UPDATE agents SET look=?2 WHERE id=?1", params![id, look_column(&next["look"])])?;
                tx.execute("UPDATE agents SET personality=?2 WHERE id=?1", params![id, phase9::personality_column(&next["personality"])])?;
                tx.execute("UPDATE agents SET computer_workplace=?2 WHERE id=?1", params![id, next["computerWorkplace"].as_bool().unwrap_or(false)])?;
                let updated = agent_read(&tx, id)?;
                events.push(push_agent_event(&tx, "updated", &updated)?);
                export_to_agent.insert(export_id, id.to_owned());
                bots += 1;
            } else {
                let base = fields["name"].as_str().unwrap_or("Bot").trim().to_owned();
                let (name, key) = unique_agent_name(&tx, &base)?;
                if name != base { renamed.push(json!({"from": base, "to": name})); }
                let mut value = fields.clone();
                value["name"] = json!(name);
                // FIX36: an imported Manager row becomes an ordinary bot; the
                // local Manager is the only one and backup import keeps it.
                if let Some(object) = value.as_object_mut() { let _ = object.remove("systemRole"); }
                let runtime = value["runtimeId"].as_str().unwrap_or("").to_owned();
                if !runtime_exists(&tx, &runtime)? || validate_agent_fields(&value, true).is_err() { bots_skipped += 1; continue; }
                let id = Uuid::new_v4().to_string();
                let pos: i64 = tx.query_row("SELECT COALESCE(MAX(sort_order)+1,0) FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL", [runtime.as_str()], |r| r.get(0))?;
                insert_agent(&tx, &id, &value, &name, &key, pos, &now)?;
                let leader = bot["leader"].as_bool().unwrap_or(false) && !leader_taken;
                if leader { leader_taken = true; }
                tx.execute("UPDATE agents SET role=?2,hidden=?3,leader=?4,project_id=NULL WHERE id=?1",
                    params![id, value["role"].as_str().unwrap_or(""), value["hidden"].as_bool().unwrap_or(false), leader])?;
                let created = agent_read(&tx, &id)?;
                events.push(push_agent_event(&tx, "created", &created)?);
                export_to_agent.insert(export_id, id);
                bots += 1;
            }
        }

        let mut memory = 0u64;
        let mut memory_skipped = 0u64;
        let mut live: u64 = tx.query_row("SELECT COUNT(*) FROM memory_records WHERE deleted_at IS NULL", [], |r| r.get::<_, i64>(0))? as u64;
        for item in plan["memory"].as_array().unwrap_or(&empty) {
            let scope = item["scope"].as_str().unwrap_or("");
            if !memory_valid_scope(scope) { memory_skipped += 1; continue; }
            let scope_id: Option<String> = match scope {
                "shared" => None,
                "blob" => match item["scopeExportId"].as_str().and_then(|export| export_to_agent.get(export)).cloned() {
                    Some(id) => Some(id),
                    None => { memory_skipped += 1; continue; }
                },
                "project" => match item["scopeId"].as_str() {
                    Some(id) if tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get::<_, bool>(0))? => Some(id.to_owned()),
                    _ => { memory_skipped += 1; continue; }
                },
                _ => { memory_skipped += 1; continue; }
            };
            let kind = item["kind"].as_str().unwrap_or("fact");
            if !memory_valid_kind(kind) { memory_skipped += 1; continue; }
            let Ok(title) = memory_validate_title(item["title"].as_str().unwrap_or("")) else { memory_skipped += 1; continue; };
            let Ok(body) = memory_validate_body(item["body"].as_str().unwrap_or("")) else { memory_skipped += 1; continue; };
            let Ok(tags) = memory_validate_tags(item.get("tags").unwrap_or(&json!([]))) else { memory_skipped += 1; continue; };
            let Ok(importance) = memory_validate_importance(item.get("importance")) else { memory_skipped += 1; continue; };
            let pinned = item["pinned"].as_bool().unwrap_or(false);
            let origin = match item["origin"].as_str() { Some("agent") => "agent", _ => "user" };
            let reviewed = item["reviewed"].as_bool().unwrap_or(origin == "user");
            let source_id = item["sourceId"].as_str().unwrap_or("");
            if let Some(existing) = memory_read(&tx, source_id)? {
                if memory_identical(&existing, scope, scope_id.as_deref(), kind, &title, &body, &tags, importance, pinned, origin, reviewed) {
                    memory_skipped += 1; continue;
                }
            }
            if live >= 1000 { memory_skipped += 1; continue; }
            let id = if source_id.is_empty() || memory_read(&tx, source_id)?.is_some() { Uuid::new_v4().to_string() } else { source_id.to_owned() };
            let created = item["createdAt"].as_str().unwrap_or(&now).to_owned();
            tx.execute(
                "INSERT INTO memory_records(id,scope,scope_id,kind,title,body,tags,importance,pinned,origin,reviewed,source_session_id,version,created_at,updated_at,deleted_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,NULL,1,?12,?12,NULL)",
                params![id, scope, scope_id, kind, title, body, tags, importance, pinned, origin, reviewed, created],
            )?;
            tx.execute("INSERT INTO memory_fts(record_id,title,body,tags) VALUES(?1,?2,?3,?4)", params![id, title, body, tags])?;
            tx.execute("INSERT INTO memory_versions(record_id,version,title,body,changed_by,changed_at) VALUES(?1,1,?2,?3,?4,?5)", params![id, title, body, origin, &now])?;
            memory += 1;
            live += 1;
        }

        let mut restored_automations: Vec<Value> = Vec::new();
        let mut automations_skipped = 0u64;
        for item in plan["automations"].as_array().unwrap_or(&empty) {
            let Some(agent_id) = item["agentExportId"].as_str().and_then(|export| export_to_agent.get(export)).cloned() else { automations_skipped += 1; continue; };
            let name = item["name"].as_str().map(str::trim).unwrap_or("");
            let prompt = item["prompt"].as_str().unwrap_or("");
            if !(1..=80).contains(&name.chars().count()) || prompt.is_empty() || prompt.len() > 8000 { automations_skipped += 1; continue; }
            let Ok(schedule) = cron::parse_schedule(&item["schedule"], None) else { automations_skipped += 1; continue; };
            let session_mode = match item["sessionMode"].as_str() { Some("reuse") => "reuse", _ => "new" };
            let approval_mode = match item["approvalMode"].as_str() { Some("plan") => "plan", _ => "auto" };
            let max_runtime = item["maxRuntimeSecs"].as_i64().filter(|secs| (60..=14_400).contains(secs)).unwrap_or(1800);
            let count: i64 = tx.query_row("SELECT COUNT(*) FROM automations", [], |r| r.get(0))?;
            if count >= 50 { automations_skipped += 1; continue; }
            let id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO automations(id,agent_id,name,prompt,schedule_kind,cron,timezone,once_at,session_mode,approval_mode,max_runtime_secs,enabled,created_by,reuse_session_id,next_run_at,last_run_at,consecutive_failures,pause_reason,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,0,'user',NULL,NULL,NULL,0,'restored',?12,?12)",
                params![id, agent_id, name, prompt, schedule.kind, schedule.cron, schedule.timezone, schedule.once_at, session_mode, approval_mode, max_runtime, now],
            )?;
            restored_automations.push(automation_read(&tx, &id)?);
        }

        let mut settings = 0u64;
        let mut settings_skipped = 0u64;
        for entry in plan["settings"].as_array().unwrap_or(&empty) {
            let Some(key) = entry["key"].as_str().filter(|key| !key.is_empty()) else { settings_skipped += 1; continue; };
            match write_setting(&tx, key, &entry["value"]) {
                Ok(mut produced) => { events.append(&mut produced); settings += 1; }
                Err(_) => settings_skipped += 1,
            }
        }
        // A restored old key lands under its new name, through the same table the
        // database open uses.
        for shim in setting_shims() { move_setting(&tx, shim)?; }

        tx.commit()?;
        Ok(json!({
            "bots": bots,
            "memory": memory,
            "automations": restored_automations,
            "settings": settings,
            "skipped": {"bots": bots_skipped, "memory": memory_skipped, "automations": automations_skipped, "settings": settings_skipped},
            "renamed": renamed,
            "events": events,
        }))
    }
}

/// FIX31: a bot name that is free among non-archived bots, adding " (2)",
/// " (3)"… and staying within the 60-character cap.
fn unique_agent_name(c: &Connection, base: &str) -> Result<(String, String), StorageError> {
    let clean = base.trim();
    let clean = if clean.is_empty() { "Bot" } else { clean };
    let mut candidate = clean.chars().take(60).collect::<String>();
    let mut n = 2u32;
    loop {
        let key = candidate.to_lowercase();
        let taken: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE name_key=?1 AND archived=0)", [key.as_str()], |r| r.get(0))?;
        if !taken { return Ok((candidate, key)); }
        let suffix = format!(" ({n})");
        let keep = 60usize.saturating_sub(suffix.chars().count());
        candidate = format!("{}{}", clean.chars().take(keep).collect::<String>(), suffix);
        n += 1;
    }
}

/// Whether a stored memory record already carries exactly this incoming note,
/// so a re-import can skip it instead of duplicating it.
#[allow(clippy::too_many_arguments)]
fn memory_identical(existing: &Value, scope: &str, scope_id: Option<&str>, kind: &str, title: &str, body: &str, tags: &str, importance: i64, pinned: bool, origin: &str, reviewed: bool) -> bool {
    existing["scope"].as_str() == Some(scope)
        && existing["scopeId"].as_str() == scope_id
        && existing["kind"].as_str() == Some(kind)
        && existing["title"].as_str() == Some(title)
        && existing["body"].as_str() == Some(body)
        && serde_json::to_string(&existing["tags"]).is_ok_and(|stored| stored == tags)
        && existing["importance"].as_i64() == Some(importance)
        && existing["pinned"].as_bool() == Some(pinned)
        && existing["origin"].as_str() == Some(origin)
        && existing["reviewed"].as_bool() == Some(reviewed)
}

/// Hint ids: `[a-z0-9._-]{1,48}`, at most 64 kept, oldest dropped by the caller.
fn valid_hints_seen(value: &Value) -> bool {
    let Some(items) = value.as_array() else { return false; };
    if items.len() > 64 { return false; }
    items.iter().all(|item| item.as_str().is_some_and(valid_hint_id))
}

fn valid_hint_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte))
}

/// `onboarding.tour`: `{ version: 0..=999, done: boolean, step: 0..=20 }`, all fields present.
fn valid_tour_state(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false; };
    matches!(object.get("version").and_then(Value::as_u64), Some(version) if version <= 999)
        && object.get("done").is_some_and(Value::is_boolean)
        && matches!(object.get("step").and_then(Value::as_u64), Some(step) if step <= 20)
}

/// `companion.positions`: at most 8 display-name keys, each `{ x: number, y: number }`.
fn valid_companion_positions(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false; };
    if object.len() > 8 { return false; }
    object.iter().all(|(name, point)| {
        !name.is_empty()
            && name.len() <= 200
            && point.get("x").and_then(Value::as_f64).is_some()
            && point.get("y").and_then(Value::as_f64).is_some()
    })
}

fn valid_usage_tip_dismissals(value: &Value) -> bool {
    let Some(items) = value.as_array() else { return false; };
    if items.len() > 24 { return false; }
    items.iter().all(|item| {
        let provider = item["provider"].as_str().unwrap_or("");
        let window_key = item["windowKey"].as_str().unwrap_or("");
        let reset_at_valid = item["resetAt"].is_null() || item["resetAt"].as_str().is_some_and(|raw| chrono::DateTime::parse_from_rfc3339(raw).is_ok());
        matches!(provider, "claude" | "codex" | "opencode")
            && !window_key.is_empty()
            && window_key.len() <= 100
            && window_key.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.:/".contains(&byte))
            && reset_at_valid
            && matches!(item["threshold"].as_u64(), Some(75 | 90 | 100))
    })
}

/// One conversation's messages, oldest first, as the session DTO carries them.
const SESSION_MESSAGES_SQL: &str = "SELECT json_object('id',id,'turnId',turn_id,'sequence',sequence,'role',role,'content',content,'createdAt',created_at,'attachments',json_extract(data,'$.attachments'),'meta',json_extract(data,'$.meta'),'references',json_extract(data,'$.references'),'reactions',json(COALESCE((SELECT json_group_array(emoji) FROM (SELECT emoji FROM message_reactions mr WHERE mr.session_id=messages.session_id AND mr.message_id=messages.id ORDER BY CASE emoji WHEN '👍' THEN 0 WHEN '👎' THEN 1 WHEN '❤️' THEN 2 WHEN '😂' THEN 3 WHEN '🎉' THEN 4 ELSE 5 END)), '[]'))) FROM messages WHERE session_id=?1 ORDER BY sequence";

/// How far a message search reaches (wave 2, nod idea 7). Every field is
/// optional; the default is every non-archived conversation.
#[derive(Clone, Copy, Default)]
pub struct MessageSearchScope<'a> {
    /// Only this conversation.
    pub session_id: Option<&'a str>,
    /// Only conversations in this project.
    pub project_id: Option<&'a str>,
    /// RFC 3339; matches messages created at or after it.
    pub from: Option<&'a str>,
    /// RFC 3339; matches messages created at or before it.
    pub to: Option<&'a str>,
    /// 1 to 50; the caller clamps.
    pub limit: Option<usize>,
}

/// The rows a message search returns, and whether another page exists.
#[derive(Default)]
pub struct MessageSearchPage {
    pub results: Vec<Value>,
    pub truncated: bool,
}

/// An RFC 3339 bound as the `YYYY-MM-DDTHH:MM:SS` prefix every stored
/// `messages.created_at` starts with, so the comparison is text and timezone
/// independent (stored rows are UTC with either `Z` or `+00:00`).
fn search_date_prefix(raw: &str) -> Option<String> {
    let parsed = chrono::DateTime::parse_from_rfc3339(raw.trim()).ok()?;
    Some(parsed.naive_utc().format("%Y-%m-%dT%H:%M:%S").to_string())
}

/// The `imported` field a session row carries when it is imported history:
/// `{source, conversationId, canResumeWith, readOnly}`. `canResumeWith` is only
/// claimed while the stored row is still resumable and its bot is on the source
/// agent, which is what the read-only guard checks (apart from the file being
/// there). Present only for an import, like `origin`.
fn imported_summary(meta: Value, resumable_now: bool) -> Option<Value> {
    let meta = meta.as_object()?;
    let source = meta.get("source")?.as_str()?;
    Some(json!({
        "source": source,
        "conversationId": meta.get("conversationId").cloned().unwrap_or(Value::Null),
        "canResumeWith": if resumable_now { meta.get("canResumeWith").cloned().unwrap_or(Value::Null) } else { Value::Null },
        "readOnly": !resumable_now,
    }))
}

fn session_event_summary_locked(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let json: Option<String> = c.query_row(
        "SELECT json_object('id',id,'runtimeId',runtime_id,'agentId',agent_id,'provider',provider,'title',COALESCE(title_override,title),'modelLock',json(model_lock_json),'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'state',state,'limitedUntil',limited_until,'limitAutoResume',json(CASE WHEN limit_auto_resume!=0 THEN 'true' ELSE 'false' END),'limitSnoozed',json(CASE WHEN limit_snoozed!=0 THEN 'true' ELSE 'false' END),'snoozed',json(CASE WHEN snoozed_until_needed!=0 THEN 'true' ELSE 'false' END),'resumable',json(CASE WHEN resumable!=0 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at,'workspaceLabel',COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path),'Casual'),'projectId',COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path)),'projectName',COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path)),'fanoutId',(SELECT f.id FROM fanouts f WHERE f.id=json_extract(sessions.data,'$.fanoutId')),'origin',json(json_extract(data,'$.origin')),'projectApprovalMode',(SELECT CASE WHEN json_valid(q.overrides_json) THEN json_extract(q.overrides_json,'$.approvalMode') END FROM projects q WHERE q.id=COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path))),'link',json_extract(data,'$.link'),'importMeta',json_extract(data,'$.import'),'resumableNow',json(CASE WHEN resumable!=0 AND provider_session_id IS NOT NULL AND EXISTS(SELECT 1 FROM agents a JOIN runtimes r ON r.id=a.runtime_id WHERE a.id=sessions.agent_id AND r.provider=sessions.provider) THEN 'true' ELSE 'false' END),'lastMessageAt',(SELECT m.created_at FROM messages m WHERE m.session_id=sessions.id AND m.role IN ('user','assistant') ORDER BY m.sequence DESC LIMIT 1)) FROM sessions WHERE id=?1",
        [id],
        |r| r.get(0),
    ).optional()?;
    let mut summary: Value = serde_json::from_str(&json.ok_or(StorageError::AgentNotFound)?)?;
    // B2: a conversation started in the app has no origin at all, not a null one.
    if summary["origin"].is_null() {
        if let Some(object) = summary.as_object_mut() { object.remove("origin"); }
    }
    // Conversation import (21 November 2026): the row says when it is imported
    // history, so the list, the header and the companion can mark it read-only
    // before a prompt fails.
    let imported = imported_summary(summary.get("importMeta").cloned().unwrap_or(Value::Null), summary["resumableNow"].as_bool() == Some(true));
    if let Some(object) = summary.as_object_mut() { object.remove("importMeta"); object.remove("resumableNow"); }
    if let Some(imported) = imported { summary["imported"] = imported; }
    if summary["state"] != "limited" {
        if let Some(object) = summary.as_object_mut() { object.remove("limitAutoResume"); object.remove("limitSnoozed"); }
    }
    // The owner's snooze is present only while it is set.
    if summary["snoozed"].as_bool() != Some(true) {
        if let Some(object) = summary.as_object_mut() { object.remove("snoozed"); }
    }
    let (context_used, context_size, context_model, context_estimated) = session_context_locked(c, id)?;
    summary["contextUsed"] = json!(context_used);
    summary["contextSize"] = json!(context_size);
    summary["contextModel"] = json!(context_model);
    summary["contextEstimated"] = json!(context_estimated);
    Ok(summary)
}

/// A conversation's own row plus its context counters: the model lock, the
/// provider session, the project, the state and the link, and nothing that grows
/// with the transcript. `session_detail_parts` starts from this, and the
/// execution paths (`session.model.update`, `session.model.plan`,
/// `session.permissions.set`) read only this: they never need a single message
/// or tool payload (2026-11-01).
fn session_row_locked(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let base:Option<String>=c.query_row("SELECT json_object('id',id,'runtimeId',runtime_id,'agentId',agent_id,'provider',provider,'providerSessionId',provider_session_id,'projectPath',project_path,'title',COALESCE(title_override,title),'modelLock',json(model_lock_json),'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'state',state,'limitedUntil',limited_until,'limitAutoResume',json(CASE WHEN limit_auto_resume!=0 THEN 'true' ELSE 'false' END),'limitSnoozed',json(CASE WHEN limit_snoozed!=0 THEN 'true' ELSE 'false' END),'snoozed',json(CASE WHEN snoozed_until_needed!=0 THEN 'true' ELSE 'false' END),'resumable',json(CASE WHEN resumable!=0 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at,'workspaceLabel',COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path),'Casual'),'projectId',COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path)),'projectName',COALESCE((SELECT p.name FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.name FROM projects p WHERE p.path=sessions.project_path)),'fanoutId',(SELECT f.id FROM fanouts f WHERE f.id=json_extract(sessions.data,'$.fanoutId')),'origin',json(json_extract(data,'$.origin')),'projectApprovalMode',(SELECT CASE WHEN json_valid(q.overrides_json) THEN json_extract(q.overrides_json,'$.approvalMode') END FROM projects q WHERE q.id=COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(sessions.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=sessions.project_path))),'link',json_extract(data,'$.link'),'plan',json(json_extract(data,'$.plan')),'lastMessageAt',(SELECT m.created_at FROM messages m WHERE m.session_id=sessions.id AND m.role IN ('user','assistant') ORDER BY m.sequence DESC LIMIT 1)) FROM sessions WHERE id=?1",[id],|r|r.get(0)).optional()?;
    let mut v: Value =
        serde_json::from_str(&base.ok_or(rusqlite::Error::QueryReturnedNoRows)?)?;
    // B2: a conversation started in the app has no origin at all, not a null one.
    if v["origin"].is_null() {
        if let Some(object) = v.as_object_mut() { object.remove("origin"); }
    }
    // Wave 2: the conversation's plan is present only while it has one.
    if v["plan"].is_null() {
        if let Some(object) = v.as_object_mut() { object.remove("plan"); }
    }
    if v["state"] != "limited" {
        if let Some(object) = v.as_object_mut() { object.remove("limitAutoResume"); object.remove("limitSnoozed"); }
    }
    // The owner's snooze is present only while it is set.
    if v["snoozed"].as_bool() != Some(true) {
        if let Some(object) = v.as_object_mut() { object.remove("snoozed"); }
    }
    let (context_used, context_size, context_model, context_estimated) = session_context_locked(c, id)?;
    v["contextUsed"] = json!(context_used);
    v["contextSize"] = json!(context_size);
    v["contextModel"] = json!(context_model);
    v["contextEstimated"] = json!(context_estimated);
    Ok(v)
}

// Context counters plus the model label and estimated flag; a named type would not add meaning.
#[allow(clippy::type_complexity)]
fn session_context_locked(c: &Connection, id: &str) -> Result<(Option<i64>, Option<i64>, Option<String>, bool), StorageError> {
    let event: Option<(String, String)> = c.query_row(
        "SELECT event_type,payload FROM app_events WHERE event_type IN ('session.context.updated','session.context.reset') AND json_valid(payload) AND json_extract(payload,'$.sessionId')=?1 ORDER BY sequence DESC LIMIT 1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    if let Some((event_type, payload)) = event {
        if event_type == "session.context.reset" { return Ok((None, None, None, false)); }
        let payload: Value = serde_json::from_str(&payload)?;
        let context_model_present = payload.as_object().is_some_and(|object| object.contains_key("contextModel"));
        let usage_model: Option<String> = if !context_model_present {
            c.query_row("SELECT model FROM usage_events WHERE session_id=?1 AND (context_used IS NOT NULL OR context_size IS NOT NULL) ORDER BY rowid DESC LIMIT 1", [id], |row| row.get(0)).optional()?.flatten()
        } else { None };
        return Ok((payload["contextUsed"].as_i64(), payload["contextSize"].as_i64(), payload["contextModel"].as_str().map(str::to_owned).or(usage_model), payload["contextEstimated"].as_bool().unwrap_or(false)));
    }
    let context: Option<(Option<i64>, Option<i64>, Option<String>)> = c.query_row(
        "SELECT context_used,context_size,model FROM usage_events WHERE session_id=?1 AND (context_used IS NOT NULL OR context_size IS NOT NULL) ORDER BY rowid DESC LIMIT 1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).optional()?;
    Ok(context.map(|(used,size,model)|(used,size,model,false)).unwrap_or((None, None, None, false)))
}

#[derive(Clone, Default)]
struct AnalyticsAccumulator {
    tokens: [Option<i64>; 5],
    tokens_lower_bound: bool,
    unreported_runs: u64,
    run_time_ms: u64,
    runs: u64,
    failed_runs: u64,
    cancelled_runs: u64,
    active_runs: u64,
}
impl AnalyticsAccumulator {
    fn add_tokens(&mut self, values: [Option<i64>; 5]) {
        for (sum, value) in self.tokens.iter_mut().zip(values) {
            if let Some(value) = value {
                *sum = Some(sum.unwrap_or(0).saturating_add(value.max(0)));
            }
        }
    }
    fn add_run(&mut self, state: &str, started: Option<&str>, completed: Option<&str>) {
        if matches!(state, "starting" | "working" | "waiting_permission" | "cancelling") {
            self.active_runs = 1;
            return;
        }
        if !matches!(state, "completed" | "error" | "cancelled") { return; }
        self.runs = 1;
        self.failed_runs = u64::from(state == "error");
        self.cancelled_runs = u64::from(state == "cancelled");
        if let (Some(start), Some(end)) = (
            started.and_then(|value| DateTime::parse_from_rfc3339(value).ok()),
            completed.and_then(|value| DateTime::parse_from_rfc3339(value).ok()),
        ) {
            self.run_time_ms = end.signed_duration_since(start).num_milliseconds().max(0) as u64;
        }
    }
    fn merge(&mut self, other: &Self) {
        for (sum, value) in self.tokens.iter_mut().zip(other.tokens) {
            if let Some(value) = value { *sum = Some(sum.unwrap_or(0).saturating_add(value)); }
        }
        self.tokens_lower_bound |= other.tokens_lower_bound;
        self.unreported_runs += other.unreported_runs;
        self.run_time_ms = self.run_time_ms.saturating_add(other.run_time_ms);
        self.runs += other.runs;
        self.failed_runs += other.failed_runs;
        self.cancelled_runs += other.cancelled_runs;
        self.active_runs += other.active_runs;
    }
    fn tokens_json(&self) -> Value {
        let total = self.tokens.iter().flatten().copied().fold(None, |sum: Option<i64>, value| Some(sum.unwrap_or(0).saturating_add(value)));
        json!({"input":self.tokens[0],"output":self.tokens[1],"cacheRead":self.tokens[2],"cacheWrite":self.tokens[3],"reasoning":self.tokens[4],"total":total})
    }
    fn point_json(&self) -> Value {
        json!({"tokens":self.tokens_json(),"tokensLowerBound":self.tokens_lower_bound,"runTimeMs":self.run_time_ms,"runs":self.runs,"failedRuns":self.failed_runs,"cancelledRuns":self.cancelled_runs})
    }
    fn totals_json(&self) -> Value {
        let mut result = self.point_json();
        result["activeRuns"] = json!(self.active_runs);
        result["unreportedRuns"] = json!(self.unreported_runs);
        result
    }
}
fn analytics_leader(agent_id: Option<String>, agent_name: Option<String>, runtime_id: String, metrics: AnalyticsAccumulator) -> Value {
    let mut result = metrics.point_json();
    result["agentId"] = json!(agent_id);
    result["agentName"] = json!(agent_name);
    result["runtimeId"] = json!(runtime_id);
    result["tokensLowerBound"] = json!(metrics.tokens_lower_bound);
    result["unreportedRuns"] = json!(metrics.unreported_runs);
    result
}
fn analytics_failure_class(class: Option<&str>) -> &'static str {
    match class.unwrap_or("other") {
        "provider_error" => "provider",
        "permission_denied" => "permission",
        "cancelled" => "cancelled",
        "timeout" => "timeout",
        "budget_stop" => "budget",
        "config_unsupported" => "config",
        "context" => "context",
        _ => "other",
    }
}
fn analytics_failure_message(class: &str) -> &'static str {
    match class {
        "provider" => "Provider reported an error.",
        "permission" => "Permission was denied.",
        "cancelled" => "Turn was cancelled.",
        "timeout" => "Turn timed out.",
        "budget" => "Turn stopped by a budget limit.",
        "config" => "Configuration or capability was unsupported.",
        "context" => "Context window is full. Start a new conversation.",
        _ => "Turn ended with an error.",
    }
}
fn normalize_project_path(value: &str) -> String {
    value.replace('\\', "/").split('/').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("/").to_ascii_lowercase()
}
fn analytics_bucket_start(date: NaiveDate, timezone: Tz, bucket: &str) -> Result<DateTime<Utc>, StorageError> {
    let date = if bucket == "week" { date - Duration::days(i64::from(date.weekday().num_days_from_monday())) } else { date };
    let midnight = date.and_hms_opt(0, 0, 0).ok_or(StorageError::InvalidAnalytics)?;
    let mut local = midnight;
    for _ in 0..=180 {
        match timezone.from_local_datetime(&local) {
            chrono::LocalResult::Single(value) => return Ok(value.with_timezone(&Utc)),
            chrono::LocalResult::Ambiguous(first, second) => return Ok(first.min(second).with_timezone(&Utc)),
            chrono::LocalResult::None => local += Duration::minutes(1),
        }
    }
    Err(StorageError::InvalidAnalytics)
}
fn analytics_bucket_starts(from: DateTime<Utc>, to: DateTime<Utc>, timezone: Tz, bucket: &str) -> Result<Vec<DateTime<Utc>>, StorageError> {
    let mut date = from.with_timezone(&timezone).date_naive();
    if bucket == "week" { date -= Duration::days(i64::from(date.weekday().num_days_from_monday())); }
    let step = if bucket == "week" { 7 } else { 1 };
    let mut starts = Vec::new();
    loop {
        let start = analytics_bucket_start(date, timezone, bucket)?;
        if start >= to { break; }
        starts.push(start);
        date = date.checked_add_signed(Duration::days(step)).ok_or(StorageError::InvalidAnalytics)?;
    }
    Ok(starts)
}
fn validate_agent_id(id:&str)->Result<(),StorageError>{if Uuid::parse_str(id).is_ok_and(|uuid|uuid.hyphenated().to_string()==id){Ok(())}else{Err(StorageError::InvalidAgent)}}
#[cfg(test)]
const DECIMAL_SCALE: i128 = 1_000_000_000_000_000_000;
#[cfg(test)]
fn decimal_units(value: &str) -> Option<i128> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 18
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i128 = whole.parse().ok()?;
    let mut padded_fraction = fraction.to_owned();
    padded_fraction.push_str(&"0".repeat(18 - fraction.len()));
    let fraction: i128 = padded_fraction.parse().ok()?;
    whole
        .checked_mul(DECIMAL_SCALE)?
        .checked_add(fraction)
}

impl Storage {
    pub fn usage_analytics(&self, request: &Value) -> Result<Value, StorageError> {
        let parse_utc = |value: &Value| {
            value
                .as_str()
                .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
                .filter(|value| value.offset().local_minus_utc() == 0)
                .map(|value| value.with_timezone(&Utc))
        };
        let from = parse_utc(&request["from"]).ok_or(StorageError::InvalidAnalytics)?;
        let to = parse_utc(&request["to"]).ok_or(StorageError::InvalidAnalytics)?;
        if from >= to || to.signed_duration_since(from) > Duration::days(400) { return Err(StorageError::InvalidAnalytics); }
        let bucket = request["bucket"].as_str().filter(|s| *s == "day" || *s == "week").ok_or(StorageError::InvalidAnalytics)?;
        let tz_name = request["tz"].as_str().filter(|s| !s.is_empty()).ok_or(StorageError::InvalidAnalytics)?;
        let tz: Tz = tz_name.parse().map_err(|_| StorageError::InvalidAnalytics)?;
        let project_filter = request["projectPath"].as_str().map(normalize_project_path);
        let agent_filter = request["agentId"].as_str();
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if let Some(agent_id) = agent_filter {
            if !c.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1)", [agent_id], |r| r.get::<_, bool>(0))? {
                return Err(StorageError::AgentNotFound);
            }
        }
        let mut buckets = analytics_bucket_starts(from, to, tz, bucket)?;
        let mut totals = AnalyticsAccumulator::default();
        let mut series: Vec<(DateTime<Utc>, AnalyticsAccumulator)> = buckets.drain(..).map(|start| (start, AnalyticsAccumulator::default())).collect();
        let mut leaders: std::collections::BTreeMap<(Option<String>, String), (Option<String>, AnalyticsAccumulator)> = std::collections::BTreeMap::new();
        let mut errors = Vec::new();
        let mut query = c.prepare("SELECT t.id,t.session_id,t.state,t.created_at,t.started_at,t.completed_at,COALESCE(t.failure_class_v2,t.failure_class),s.agent_id,s.project_path,s.runtime_id,COALESCE(a.name,'') FROM turns t JOIN sessions s ON s.id=t.session_id LEFT JOIN agents a ON a.id=s.agent_id ORDER BY COALESCE(t.completed_at,t.started_at,t.created_at)")?;
        let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?, row.get::<_, Option<String>>(4)?, row.get::<_, Option<String>>(5)?, row.get::<_, Option<String>>(6)?, row.get::<_, Option<String>>(7)?, row.get::<_, String>(8)?, row.get::<_, String>(9)?, row.get::<_, String>(10)?)))?.collect::<Result<Vec<_>, _>>()?;
        for (turn_id, session_id, state, created, started, completed, failure_class, agent_id, project_path, runtime_id, agent_name) in rows {
            if agent_filter.is_some_and(|filter| agent_id.as_deref() != Some(filter)) { continue; }
            if project_filter.as_deref().is_some_and(|filter| normalize_project_path(&project_path) != filter) { continue; }
            let at_text = completed.as_deref().or(started.as_deref()).unwrap_or(&created);
            let Some(at) = DateTime::parse_from_rfc3339(at_text).ok().map(|v| v.with_timezone(&Utc)) else { continue; };
            if at < from || at >= to { continue; }
            let mut turn = AnalyticsAccumulator::default();
            turn.add_run(&state, started.as_deref(), completed.as_deref());
            let mut usage = c.prepare("SELECT input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,reasoning_tokens,usage_status FROM usage_events WHERE turn_id=?1 ORDER BY timestamp,rowid")?;
            let usage_rows = usage.query_map([&turn_id], |row| Ok((row.get::<_, Option<i64>>(0)?,row.get::<_, Option<i64>>(1)?,row.get::<_, Option<i64>>(2)?,row.get::<_, Option<i64>>(3)?,row.get::<_, Option<i64>>(4)?,row.get::<_, String>(5)?)))?.collect::<Result<Vec<_>, _>>()?;
            let mut reported = false;
            for (input, output, read, write, reasoning, usage_status) in usage_rows {
                if !matches!(usage_status.as_str(), "reported" | "partial") { continue; }
                reported = true;
                if usage_status == "partial" { turn.tokens_lower_bound = true; }
                turn.add_tokens([input, output, read, write, reasoning]);
            }
            if !reported { turn.unreported_runs = 1; turn.tokens_lower_bound = true; }
            totals.merge(&turn);
            let local_date = at.with_timezone(&tz).date_naive();
            let bucket_start = analytics_bucket_start(local_date, tz, bucket)?;
            if let Some((_, metrics)) = series.iter_mut().find(|(start, _)| *start == bucket_start) { metrics.merge(&turn); }
            let key = (agent_id.clone(), runtime_id.clone());
            let leader = leaders.entry(key).or_insert_with(|| (if agent_name.is_empty() { None } else { Some(agent_name.clone()) }, AnalyticsAccumulator::default()));
            leader.1.merge(&turn);
            if matches!(state.as_str(), "error" | "cancelled") {
                let class = analytics_failure_class(failure_class.as_deref());
                errors.push(json!({"turnId":turn_id,"sessionId":session_id,"agentId":agent_id,"at":at.to_rfc3339_opts(SecondsFormat::Millis,true),"message":analytics_failure_message(class),"failureClass":class}));
            }
        }
        errors.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
        errors.truncate(50);
        let mut leaderboard = leaders.into_iter().map(|((agent_id, runtime_id), (agent_name, metrics))| analytics_leader(agent_id, agent_name, runtime_id, metrics)).collect::<Vec<_>>();
        leaderboard.sort_by(|a, b| {
            let token_order = match (a["tokens"]["total"].as_i64(), b["tokens"]["total"].as_i64()) {
                (Some(left), Some(right)) => right.cmp(&left),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            token_order.then_with(|| b["runs"].as_u64().cmp(&a["runs"].as_u64()))
        });
        Ok(json!({"range":{"from":from.to_rfc3339_opts(SecondsFormat::Millis,true),"to":to.to_rfc3339_opts(SecondsFormat::Millis,true),"bucket":bucket,"tz":tz_name},"totals":totals.totals_json(),"series":series.into_iter().map(|(start,metrics)|{let mut item=metrics.point_json();item["bucketStart"]=json!(start.to_rfc3339_opts(SecondsFormat::Millis,true));item}).collect::<Vec<_>>(),"leaderboard":leaderboard,"errors":errors,"subscriptions":[]}))
    }
}

#[cfg(test)]
fn decimal_to_minor(value: &str, currency: &str) -> Option<i64> {
    retinue_usage::major_currency_decimal_to_minor(value, currency)
}
#[cfg(test)]
fn format_decimal_units(value: i128) -> String {
    let whole = value / DECIMAL_SCALE;
    let fraction = value % DECIMAL_SCALE;
    if fraction == 0 { return whole.to_string(); }
    let fraction = format!("{fraction:018}").trim_end_matches('0').to_owned();
    format!("{whole}.{fraction}")
}
fn nullable(v:&Value)->Option<&str>{ if v.is_null(){None}else{v.as_str()} }
fn trimmed(v:&Value,key:&str)->String{v[key].as_str().unwrap_or("").trim().to_owned()}
fn validate_agent_fields(v:&Value,create:bool)->Result<(),StorageError>{
    for key in ["name","runtimeId","description","instructions","color"] {if v.get(key).is_some_and(|x|!x.is_string()){return Err(StorageError::InvalidAgent)}}
    if v.get("customArgs").is_some_and(|x|!x.is_array()||!x.as_array().unwrap().is_empty())||v.get("customEnv").is_some_and(|x|!x.is_object()||!x.as_object().unwrap().values().all(Value::is_string))||v.get("maxConcurrency").is_some_and(|x|!x.as_i64().is_some_and(|n|(1..=50).contains(&n))){return Err(StorageError::InvalidAgent)}
    for key in ["model","thinking","serviceTier","defaultProject","approvalMode"] { if v.get(key).is_some_and(|x|!x.is_null()&&!x.is_string()){return Err(StorageError::InvalidAgent)} }
    if v.get("approvalMode").and_then(Value::as_str).is_some_and(|s| !["ask","auto","accept_edits","bypass"].contains(&s)){return Err(StorageError::InvalidAgent)}
    if v.get("notificationLevel").is_some_and(|x| !x.is_null() && !x.as_str().is_some_and(|s| ["all","input","muted"].contains(&s))){return Err(StorageError::InvalidAgent)}
    if v.get("outfit").is_some_and(|value| !value.as_str().is_some_and(|s| ["auto","none","party-hat","beanie","crown","sunglasses","round-glasses","bow","scarf","witch-hat","santa-hat","pumpkin","bunny-ears"].contains(&s))) { return Err(StorageError::InvalidAgent); }
    if v.get("role").is_some_and(|x| !x.is_null() && x.as_str().is_none_or(|r| r.trim().chars().count() > 40)) { return Err(StorageError::InvalidAgent); }
    if v.get("systemRole").is_some_and(|x| !x.is_null() && x.as_str() != Some("manager")) { return Err(StorageError::InvalidAgent); }
    if v.get("look").is_some_and(|look| !look.is_null() && !valid_look(look)) { return Err(StorageError::InvalidAgent); }
    if v.get("personality").is_some_and(|personality| !personality.is_null() && !phase9::valid_personality(personality)) { return Err(StorageError::InvalidAgent); }
    // 13 November 2026: an employee who works on the owner's computer. Boolean, null means off.
    if v.get("computerWorkplace").is_some_and(|flag| !flag.is_null() && !flag.is_boolean()) { return Err(StorageError::InvalidAgent); }
    // 14 November 2026: a bot may mark replies with an emoji or a Lucide icon. Boolean, null means off.
    if v.get("replyIcons").is_some_and(|flag| !flag.is_null() && !flag.is_boolean()) { return Err(StorageError::InvalidAgent); }
    // 28 November 2026: the runtime id a bot is the default for, or null. Never
    // anything else, and never longer than a runtime id can be.
    if v.get("defaultFor").is_some_and(|value| !default_agents::default_for_is_valid(value)) { return Err(StorageError::InvalidAgent); }
    if create &&(!v["name"].is_string()||!v["runtimeId"].is_string()){return Err(StorageError::InvalidAgent)}
    if let Some(name)=v["name"].as_str(){let n=name.trim();if n.chars().count()==0||n.chars().count()>60{return Err(StorageError::InvalidAgent)}}
    if v["description"].as_str().is_some_and(|x|x.chars().count()>255)||v["instructions"].as_str().is_some_and(|x|x.contains('\0')){return Err(StorageError::InvalidAgent)}
    if let Some(color)=v["color"].as_str(){let named=["coral","orange","amber","lemon","lime","mint","teal","cyan","sky","blue","violet","pink"].contains(&color);let b=color.as_bytes();let hex=b.len()==7&&b[0]==b'#'&&b[1..].iter().all(u8::is_ascii_hexdigit);if !named&&!hex{return Err(StorageError::InvalidAgent)}}
    if let Some(env)=v["customEnv"].as_object(){for(k,val)in env{let valid=!k.is_empty()&&k.chars().enumerate().all(|(i,c)|if i==0{c=='_'||c.is_ascii_alphabetic()}else{c=='_'||c.is_ascii_alphanumeric()});let upper=k.to_ascii_uppercase();if !valid||!["LANG","LC_ALL","TZ","NO_COLOR","TERM"].contains(&upper.as_str())||["TOKEN","SECRET","PASSWORD","PASSWD","KEY","AUTH","CREDENTIAL","COOKIE"].iter().any(|needle|upper.contains(needle))||val.as_str().is_none_or(|s|s.contains('\0')){return Err(StorageError::InvalidAgent)}}}
    Ok(())
}
/// A blob look: one of the silhouette names, an optional seed and up to 48
/// pinned trait positions in [0, 1], plus an optional art style, painted
/// body and Haze mark. Kept small so it travels in every snapshot.
/// A profile photo: a shipped picture (`photo-NN`) or the owner's own, as a small
/// base64 data URL (the window crops it to 256px; `MAX_UPLOAD_LENGTH` in `photos.ts`).
fn valid_photo(photo: &str) -> bool {
    const MAX_UPLOAD_LENGTH: usize = 160_000;
    if let Some(number) = photo.strip_prefix("photo-") {
        return (2..=3).contains(&number.len()) && number.chars().all(|c| c.is_ascii_digit());
    }
    let Some(rest) = ["data:image/webp;base64,", "data:image/png;base64,", "data:image/jpeg;base64,"].iter().find_map(|prefix| photo.strip_prefix(prefix)) else { return false };
    photo.len() <= MAX_UPLOAD_LENGTH && !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
}

fn valid_look(look: &Value) -> bool {
    const SHAPES: [&str; 13] = ["circle","pebble","squircle","round","organic","boxy","capsule","cloud","droplet","hexagon","sun","triangle","cat"];
    const ARTS: [&str; 3] = ["robot","blob","painted"];
    // Retired on 27 October 2026; still accepted from older clients and backups, and stored as "robot" (`normalize_retired_look`).
    const RETIRED_ARTS: [&str; 3] = ["robot-flat","robot-pop","robot-dot"];
    const PAINTS: [&str; 12] = ["classic","cube","star","flower","pear","peanut","ghost","bunny","kitty","ufo","boxbot","tile"];
    const ICONS: [&str; 32] = ["logo","logo-tint","logo-mono","char-albert-einstein","char-nikola-tesla","char-cleopatra","char-superman","char-sherlock-holmes","char-robin-hood","char-thor","char-hulk","char-marie-curie","char-joan-of-arc","char-amelia-earhart","char-sun-wukong","char-frida-kahlo","char-captain-marvel","char-ada-lovelace","char-ludwig-van-beethoven","char-charlie-chaplin","char-william-shakespeare","char-queen-elizabeth-i","char-master-chief","char-sonic","char-anubis","char-wolfgang-amadeus-mozart","char-arthur-morgan","char-count-dracula","char-hua-mulan","char-gandalf","char-benjamin-franklin","char-kratos"];
    // Pixel icons, retired on 27 October 2026; still accepted, and stored as "logo-tint".
    const RETIRED_ICONS: [&str; 16] = ["px-robot","px-cat","px-ghost","px-alien","px-fox","px-frog","px-owl","px-bunny","px-bear","px-octopus","px-mushroom","px-slime","px-wizard","px-duck","px-rocket","px-bolt"];
    let Some(object) = look.as_object() else { return false };
    if object.keys().any(|key| !["shape","seed","traits","bot","art","paint","icon","photo"].contains(&key.as_str())) { return false; }
    if object.get("photo").is_some_and(|photo| !photo.is_null() && !photo.as_str().is_some_and(valid_photo)) { return false; }
    if object.get("art").is_some_and(|art| !art.is_null() && !art.as_str().is_some_and(|art| ARTS.contains(&art) || RETIRED_ARTS.contains(&art))) { return false; }
    if object.get("paint").is_some_and(|paint| !paint.is_null() && !paint.as_str().is_some_and(|paint| PAINTS.contains(&paint))) { return false; }
    if object.get("icon").is_some_and(|icon| !icon.is_null() && !icon.as_str().is_some_and(|icon| ICONS.contains(&icon) || RETIRED_ICONS.contains(&icon))) { return false; }
    // Retinue theme styling: a robot outline and three colours, all optional.
    if let Some(bot) = object.get("bot").filter(|bot| !bot.is_null()) {
        let Some(bot) = bot.as_object() else { return false };
        const BOT_SHAPES: [&str; 4] = ["rectangle","square","circle","hexagon"];
        if bot.keys().any(|key| !["shape","shell","trim","screen"].contains(&key.as_str())) { return false; }
        if bot.get("shape").is_some_and(|shape| !shape.as_str().is_some_and(|shape| BOT_SHAPES.contains(&shape))) { return false; }
        for key in ["shell","trim","screen"] {
            let ok = bot.get(key).is_none_or(|color| color.as_str().is_some_and(|color| color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit())));
            if !ok { return false; }
        }
    }
    if !object.get("shape").and_then(Value::as_str).is_some_and(|shape| SHAPES.contains(&shape)) { return false; }
    if object.get("seed").is_some_and(|seed| !seed.is_null() && !seed.as_str().is_some_and(|seed| !seed.trim().is_empty() && seed.chars().count() <= 80 && !seed.contains(' '))) { return false; }
    if let Some(traits) = object.get("traits").filter(|traits| !traits.is_null()) {
        let Some(traits) = traits.as_object() else { return false };
        if traits.len() > 48 { return false; }
        for (key, position) in traits {
            let key_ok = !key.is_empty() && key.len() <= 32 && key.starts_with(|c: char| c.is_ascii_lowercase()) && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.');
            if !key_ok || !position.as_f64().is_some_and(|value| (0.0..=1.0).contains(&value)) { return false; }
        }
    }
    true
}
fn look_column(look: &Value) -> Option<String> { (!look.is_null()).then(|| normalize_retired_look(look).to_string()) }
/// A look written by an older client or backup, with retired art moved to what replaced it.
fn normalize_retired_look(look: &Value) -> Value {
    let mut look = look.clone();
    if look["art"].as_str().is_some_and(|art| ["robot-pop","robot-flat","robot-dot"].contains(&art)) { look["art"] = json!("robot"); }
    if look["icon"].as_str().is_some_and(|icon| icon.starts_with("px-")) { look["icon"] = json!("logo-tint"); }
    look
}
const DETAIL_TEXT_LIMIT: usize = 4000;
/// The most one provider field may take as UTF-8. 4,000 characters is at most
/// 16 KB (the limit the tool view reads), and a row keeps at most 64 KB
/// (`TOOL_ROW_BYTES`) however many fields fit under their own limit.
const DETAIL_FIELD_BYTES: usize = 16 * 1024;
/// The most one stored tool or file row may take, `detail` and markers together.
/// The largest `detail` the tool view can use is a command, its output, the
/// tool's input and result and a diff, each already clipped to 16 KB; this is
/// the backstop that keeps a pathological payload (a diff of four-byte
/// characters in every field) bounded.
pub const TOOL_ROW_BYTES: usize = 64 * 1024;
// The per-field limit is a character count, and the smallest UTF-8 character is
// one byte; four bytes is the largest, so this pins the worst case under the
// 16 KB field budget.
const DETAIL_FIELD_CHARS: usize = DETAIL_FIELD_BYTES / 4;
const _: () = assert!(DETAIL_TEXT_LIMIT <= DETAIL_FIELD_CHARS);

/// A short clip for a label: no size note, so the line still reads as a label.
fn clip_text(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit { return text.to_owned(); }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// How much of a clipped value was not kept, in a sentence the owner can read.
fn truncation_note(dropped_bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if dropped_bytes >= MB {
        format!("\n… truncated, {} MB not kept", dropped_bytes.div_ceil(MB))
    } else if dropped_bytes >= KB {
        format!("\n… truncated, {} KB not kept", dropped_bytes.div_ceil(KB))
    } else {
        format!("\n… truncated, {dropped_bytes} bytes not kept")
    }
}

/// A content clip that says how much was dropped, inside the same limit. The
/// note goes on its own line so a diff or a command is never silently cut.
fn clip_body(text: &str, limit: usize) -> String {
    let text = text.trim();
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= limit { return text.to_owned(); }
    let dropped_bytes: u64 = chars[limit..].iter().map(|c| c.len_utf8() as u64).sum();
    let note = truncation_note(dropped_bytes);
    let room = limit.saturating_sub(note.chars().count());
    let kept: String = chars[..room.min(chars.len())].iter().collect();
    format!("{kept}{note}")
}

/// The size a provider payload had, so a row can say what was not kept.
fn payload_bytes(raw: &Value) -> u64 {
    serde_json::to_vec(raw).map(|bytes| bytes.len() as u64).unwrap_or(0)
}

/// Keeps one stored row under `limit` bytes, trimming the longest strings in
/// `detail` first and saying how much it dropped. A row that fits is untouched.
fn cap_row(row: &mut Value, limit: usize) -> bool {
    if serde_json::to_vec(row).map(|bytes| bytes.len()).unwrap_or(0) <= limit { return false; }
    let Some(detail) = row.get("detail").and_then(Value::as_object).cloned() else { return false };
    // Everything except `detail`, measured once. `detail` is measured as JSON so
    // an escaped character counts at its stored size.
    let mut base = row.clone();
    base["detail"] = json!({});
    let base_size = serde_json::to_vec(&base).map(|bytes| bytes.len()).unwrap_or(0);
    let mut detail = detail;
    loop {
        let detail_size = serde_json::to_vec(&Value::Object(detail.clone())).map(|bytes| bytes.len()).unwrap_or(0);
        if base_size + detail_size <= limit { break; }
        let Some((key, _, _)) = detail
            .iter()
            .filter_map(|(key, value)| value.as_str().map(|text| (key.clone(), text.len(), text.chars().count())))
            .max_by_key(|(_, bytes, _)| *bytes)
        else {
            break;
        };
        let text = detail[&key].as_str().unwrap_or("").to_owned();
        let chars: Vec<char> = text.chars().collect();
        let keep = chars.len() / 2;
        let dropped_bytes: u64 = chars[keep..].iter().map(|c| c.len_utf8() as u64).sum();
        if keep == 0 {
            detail.remove(&key);
        } else {
            let note = truncation_note(dropped_bytes);
            let room = keep.saturating_sub(note.chars().count());
            let kept: String = chars[..room].iter().collect();
            detail.insert(key, json!(format!("{kept}{note}")));
        }
    }
    row["detail"] = Value::Object(detail);
    row["detailTruncated"] = json!(true);
    true
}

/// Text from a provider value: a string, or the `text` parts of a content list.
fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let joined = parts.iter().filter_map(|part| part["text"].as_str().or_else(|| part["content"]["text"].as_str()).or_else(|| part.as_str())).collect::<Vec<_>>().join("\n");
            (!joined.trim().is_empty()).then_some(joined)
        }
        Value::Object(object) => object.get("text").and_then(Value::as_str).map(str::to_owned)
            .or_else(|| object.get("content").and_then(value_text))
            .or_else(|| object.get("output").and_then(value_text))
            .or_else(|| object.get("stdout").and_then(value_text)),
        _ => None,
    }
}

/// A small, provider-neutral description of one tool call for the UI: the
/// command and its output, the tool and its arguments/result, the search
/// query or the path. Raw provider payloads stay in the daemon; every text
/// is clipped, so a long output cannot bloat the snapshot.
pub fn tool_detail(kind: &str, raw: &Value) -> Value {
    let mut detail = serde_json::Map::new();
    let mut put = |key: &str, value: Option<String>| {
        if let Some(text) = value.map(|text| clip_body(&text, DETAIL_TEXT_LIMIT)).filter(|text| !text.is_empty()) { detail.insert(key.into(), json!(text)); }
    };
    let input = [&raw["input"], &raw["arguments"], &raw["rawInput"]].into_iter().find(|value| value.is_object()).unwrap_or(raw);
    let field = |keys: &[&str]| keys.iter().find_map(|key| raw[*key].as_str().or_else(|| input[*key].as_str()));
    let command = raw["command"].as_str().map(str::to_owned)
        .or_else(|| raw["command"].as_array().map(|parts| parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")))
        .or_else(|| input["command"].as_str().map(str::to_owned))
        .or_else(|| matches!(kind.to_ascii_lowercase().as_str(), "exec" | "execute" | "shell" | "bash" | "command" | "commandexecution" | "terminal").then(|| raw["rawInput"].as_str().map(str::to_owned)).flatten());
    // Only a shell tool gets a "Ran …" row label. A tool that merely takes a
    // `command` argument (an MCP call) is not renamed into a command.
    if matches!(kind.to_ascii_lowercase().as_str(), "exec" | "execute" | "shell" | "bash" | "command" | "commandexecution" | "terminal") {
        if let Some(command) = &command {
            let line = command.lines().next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
            if !line.is_empty() { put("label", Some(format!("Ran {}", clip_text(&line, 80)))); }
        }
    }
    put("command", command);
    put("output", value_text(&raw["aggregatedOutput"]).or_else(|| value_text(&raw["output"])).or_else(|| value_text(&raw["rawOutput"])).or_else(|| raw["outputDelta"].as_str().map(str::to_owned)).or_else(|| if raw["type"] == "tool_result" { value_text(&raw["content"]) } else { None }));
    let tool = raw["tool"].as_str().or(raw["name"].as_str()).map(|name| match raw["server"].as_str().or(raw["namespace"].as_str()) { Some(server) if !server.is_empty() => format!("{server} · {name}"), _ => name.to_owned() });
    put("tool", tool);
    let arguments = [&raw["arguments"], &raw["input"], &raw["rawInput"]].into_iter().find(|value| value.is_object() && !value.as_object().unwrap().is_empty())
        .map(|value| serde_json::to_string_pretty(value).unwrap_or_default());
    put("input", arguments.map(|text| clip_body(&text, 1500)));
    put("result", value_text(&raw["result"]).or_else(|| value_text(&raw["contentItems"])));
    put("progress", raw["progress"].as_str().or(raw["message"].as_str()).map(str::to_owned));
    put("query", field(&["query"]).or(raw["action"]["query"].as_str()).map(str::to_owned));
    put("pattern", field(&["pattern"]).map(str::to_owned));
    put("url", field(&["url"]).map(str::to_owned));
    put("path", field(&["path", "file_path", "filePath"]).or(raw["changes"][0]["path"].as_str()).or(raw["locations"][0]["path"].as_str()).map(str::to_owned));
    put("error", raw["error"]["message"].as_str().or(raw["error"].as_str()).map(str::to_owned).or_else(|| if raw["is_error"] == true { value_text(&raw["content"]) } else { None }));
    if let Some(code) = raw["exitCode"].as_i64() { detail.insert("exitCode".into(), json!(code)); }
    if let Some(changes) = raw["changes"].as_array() { if changes.len() > 1 { detail.insert("fileCount".into(), json!(changes.len())); } }
    if let Some(status) = raw["status"].as_str().filter(|status| matches!(*status, "inProgress" | "completed" | "failed" | "declined")) { detail.insert("resultStatus".into(), json!(status)); }
    if let Some(success) = raw["success"].as_bool() { detail.insert("success".into(), json!(success)); }
    // A tool that starts a child agent (Claude's `Task`/`Agent`) names it here,
    // so the row can say which sub-agent it is without the provider's
    // transcript. `model` is absent when the call used the provider's default.
    if let Some(subagent_type) = input["subagent_type"].as_str().map(str::trim).filter(|value| !value.is_empty()) {
        let description = input["description"].as_str().map(str::trim).filter(|value| !value.is_empty());
        detail.insert("subagent".into(), json!({
            "type": subagent_type,
            "model": input["model"].as_str().map(str::trim).filter(|value| !value.is_empty()),
            "description": description,
        }));
    }
    // A provider that already knows its child agent (Antigravity's own
    // sub-agents, 3 December 2026) names it here, in the row's own raw event.
    if let Some(subagent) = raw["subagent"].as_object() {
        let field = |key: &str| subagent.get(key).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty());
        if let Some(kind) = field("type") {
            detail.insert("subagent".into(), json!({
                "type": clip_text(kind, 120),
                "model": field("model").map(|model| clip_text(model, 120)),
                "description": field("description").map(|description| clip_text(description, 200)),
            }));
        }
    }
    if !detail.is_empty() { detail.insert("kind".into(), json!(kind)); }
    Value::Object(detail)
}

/// Path, change kind and a diff excerpt for one changed file.
pub fn file_detail(path: &str, raw: &Value) -> Value {
    let change = raw["changes"].as_array().and_then(|changes| changes.iter().find(|change| change["path"].as_str() == Some(path)).or(changes.first())).cloned().unwrap_or(Value::Null);
    let mut detail = json!({"path": path});
    if let Some(kind) = change["kind"].as_str().or(change["kind"]["type"].as_str()).or(raw["kind"].as_str()) { detail["change"] = json!(kind); }
    if let Some(diff) = change["diff"].as_str().or(change["unified_diff"].as_str()).or(raw["diff"].as_str()) { let clipped = diff.chars().count() > DETAIL_TEXT_LIMIT;
        detail["diff"] = json!(if clipped { clip_body(diff, DETAIL_TEXT_LIMIT) } else { diff.to_owned() });
        if clipped || ["clipped", "truncated", "incomplete", "diffClipped"].iter().any(|key| change[*key] == true || raw[*key] == true) || change["complete"] == false || raw["complete"] == false { detail["diffClipped"] = json!(true); } }
    detail
}

fn runtime_exists(c:&Connection,id:&str)->Result<bool,StorageError>{Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM runtimes WHERE id=?1)",[id],|r|r.get(0))?)}
fn ensure_name_free(c:&Connection,key:&str,except:Option<&str>)->Result<(),StorageError>{let n:i64=c.query_row("SELECT count(*) FROM agents WHERE name_key=?1 AND archived=0 AND (?2 IS NULL OR id!=?2)",params![key,except],|r|r.get(0))?;if n>0{Err(StorageError::AgentConflict)}else{Ok(())}}
fn project_rows(c: &Connection) -> Result<Vec<Value>, StorageError> {
    let mut rows = query_jsons(c, "SELECT json_object('id',id,'name',name,'path',path,'description',description,'sortOrder',sort_order,'collapsed',json(CASE WHEN collapsed=1 THEN 'true' ELSE 'false' END),'tags',json(tags),'overrides',json(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END),'repoIdentity',repo_identity,'createdAt',created_at,'updatedAt',updated_at) FROM projects WHERE ?1=?1 ORDER BY sort_order,created_at,id", "")?;
    // The DTO always carries all three keys, whatever an older row or a hand edit left behind.
    for row in &mut rows { row["overrides"] = validate_stored_overrides(&row["overrides"]).unwrap_or_else(|_| empty_project_overrides()); }
    Ok(rows)
}
fn empty_project_overrides() -> Value { json!({"models": {}, "approvalMode": null, "setupScript": null, "copyFiles": [], "initSubmodules": false}) }
/// The per-project overrides, validated and normalised. Anything but `models`, `approvalMode`,
/// `setupScript`, `copyFiles`, `initSubmodules` and `trustedSharedHash` is refused. `models` maps a
/// provider name to a model id (1 to 200 characters); `approvalMode` is a mode or null; `setupScript`
/// is up to 4,000 characters, and a blank one is null; `copyFiles` is up to 50 relative paths of at
/// most 260 characters, each with no `..`, drive, wildcard or leading slash (they are copied into a
/// conversation's worktree, so the main folder is always the source); `initSubmodules` is a boolean.
/// `trustedSharedHash` is the SHA-256 (64 lower-case hex) of a `.retinue.json` the owner trusted; it
/// is carried through only when present, so a project without trust keeps the five usual keys.
/// `icon` is the project's own icon (see `validate_project_icon`), carried through only when present,
/// for the same reason: `project.update` refuses it and `project_set_icon` is its only writer.
/// `lanes` is this project's lane presets (see `validate_lanes`), stored-only and carried through
/// only when present, so `orchestrator.lanes.set {projectId}` is its only writer.
/// The Full access confirmation for `bypass` is the caller's (it belongs to the request, not the data).
pub fn validate_project_overrides(v: &Value) -> Result<Value, StorageError> {
    validate_overrides(v, false)
}

/// A stored row may carry `trustedSharedHash` (see `project_set_trusted_shared_hash`); a caller may
/// not, so only this crate reads it back through `validate_overrides(v, true)`.
fn validate_stored_overrides(v: &Value) -> Result<Value, StorageError> {
    validate_overrides(v, true)
}

/// A project's own icon, validated and normalised to
/// `{"kind": "emoji" | "lucide" | "favicon", "value": string, "color": "#rrggbb" | null}`: `kind` is
/// one of the three, `value` is 1 to 40 characters with no control character and may be empty only
/// for `favicon` (the file `project.favicon` then finds in the project's own folder), and `color` is a
/// six-digit hex colour, stored in lower case, or null. Any other key, kind or shape is refused.
/// Like the trusted `.retinue.json` hash it is not part of a settings save: `validate_project_overrides`
/// refuses the key, so `project_set_icon` is the only writer.
pub fn validate_project_icon(v: &Value) -> Result<Value, StorageError> {
    let map = v.as_object().ok_or(StorageError::InvalidAgent)?;
    if map.keys().any(|key| !["kind", "value", "color"].contains(&key.as_str())) { return Err(StorageError::InvalidAgent); }
    let kind = map.get("kind").and_then(Value::as_str).filter(|kind| ["emoji", "lucide", "favicon"].contains(kind)).ok_or(StorageError::InvalidAgent)?;
    let value = map.get("value").and_then(Value::as_str).ok_or(StorageError::InvalidAgent)?;
    let length = value.chars().count();
    if length > 40 || value.chars().any(char::is_control) || (length == 0 && kind != "favicon") { return Err(StorageError::InvalidAgent); }
    let color = match map.get("color") {
        None | Some(Value::Null) => Value::Null,
        Some(Value::String(color)) if color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|byte| byte.is_ascii_hexdigit()) => json!(color.to_ascii_lowercase()),
        Some(_) => return Err(StorageError::InvalidAgent),
    };
    Ok(json!({"kind": kind, "value": value, "color": color}))
}

fn validate_overrides(v: &Value, stored: bool) -> Result<Value, StorageError> {
    let map = v.as_object().ok_or(StorageError::InvalidAgent)?;
    let allowed: &[&str] = if stored { &["models", "approvalMode", "setupScript", "copyFiles", "initSubmodules", "trustedSharedHash", "icon", "lanes"] } else { &["models", "approvalMode", "setupScript", "copyFiles", "initSubmodules"] };
    if map.keys().any(|key| !allowed.contains(&key.as_str())) { return Err(StorageError::InvalidAgent); }
    let mut out = empty_project_overrides();
    match map.get("models") {
        None | Some(Value::Null) => {}
        Some(Value::Object(models)) => {
            if models.len() > 16 { return Err(StorageError::InvalidAgent); }
            let mut clean = serde_json::Map::new();
            for (provider, model) in models {
                let id = model.as_str().ok_or(StorageError::InvalidAgent)?;
                let valid_provider = (1..=40).contains(&provider.len()) && provider.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
                if !valid_provider || !(1..=200).contains(&id.chars().count()) || id.contains('\0') || id.trim() != id { return Err(StorageError::InvalidAgent); }
                clean.insert(provider.clone(), json!(id));
            }
            out["models"] = Value::Object(clean);
        }
        Some(_) => return Err(StorageError::InvalidAgent),
    }
    match map.get("approvalMode") {
        None | Some(Value::Null) => {}
        Some(Value::String(mode)) if ["ask", "auto", "accept_edits", "bypass"].contains(&mode.as_str()) => out["approvalMode"] = json!(mode),
        Some(_) => return Err(StorageError::InvalidAgent),
    }
    match map.get("setupScript") {
        None | Some(Value::Null) => {}
        Some(Value::String(script)) => {
            if script.chars().count() > 4_000 || script.contains('\0') { return Err(StorageError::InvalidAgent); }
            if !script.trim().is_empty() { out["setupScript"] = json!(script); }
        }
        Some(_) => return Err(StorageError::InvalidAgent),
    }
    match map.get("copyFiles") {
        None | Some(Value::Null) => {}
        Some(Value::Array(files)) => {
            if files.len() > MAX_COPY_FILES { return Err(StorageError::InvalidAgent); }
            let mut clean = Vec::with_capacity(files.len());
            for file in files {
                let path = file.as_str().ok_or(StorageError::InvalidAgent)?;
                if !valid_copy_file(path) { return Err(StorageError::InvalidAgent); }
                clean.push(json!(path));
            }
            out["copyFiles"] = json!(clean);
        }
        Some(_) => return Err(StorageError::InvalidAgent),
    }
    match map.get("initSubmodules") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(init)) => out["initSubmodules"] = json!(init),
        Some(_) => return Err(StorageError::InvalidAgent),
    }
    // Phase 4: the `.retinue.json` the owner trusted, as the SHA-256 of its bytes. Absent means no
    // trust, so the DTO keeps the five usual keys; a hand edit that is not 64 hex digits is refused.
    if let Some(hash) = map.get("trustedSharedHash") {
        let hash = hash.as_str().filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))).ok_or(StorageError::InvalidAgent)?;
        out["trustedSharedHash"] = json!(hash);
    }
    // The project's icon, stored-only like the trust hash: only `project_set_icon` writes it, so a
    // settings save never sets, changes or clears it. Absent means no icon, and the DTO keeps the
    // five usual keys.
    match map.get("icon") {
        None | Some(Value::Null) => {}
        Some(icon) => out["icon"] = validate_project_icon(icon)?,
    }
    // 28 November 2026 (orchestration, B3): this project's lane presets, stored-only like the trust
    // hash and the icon, so a settings save never sets, changes or clears them. Absent means "use
    // the global list", and the DTO keeps the five usual keys.
    match map.get("lanes") {
        None | Some(Value::Null) => {}
        Some(lanes) => out["lanes"] = validate_lanes(lanes)?,
    }
    Ok(out)
}
/// The most files a project may copy into a conversation's worktree.
pub const MAX_COPY_FILES: usize = 50;
/// The longest one copied path may be.
pub const MAX_COPY_FILE_CHARS: usize = 260;
/// A copied path: relative, no `..` segment, no drive, no wildcard, no leading slash, no NUL.
fn valid_copy_file(path: &str) -> bool {
    if path.is_empty() || path.trim().is_empty() || path.chars().count() > MAX_COPY_FILE_CHARS || path.contains('\0') { return false; }
    if path.contains('*') || path.contains('?') || path.chars().any(char::is_control) { return false; }
    if path.starts_with('/') || path.starts_with('\\') { return false; }
    if path.len() >= 2 && path.as_bytes()[1] == b':' { return false; }
    if std::path::Path::new(path).is_absolute() { return false; }
    !path.split(['/', '\\']).any(|part| part == "..")
}
fn profile_rows(c: &Connection) -> Result<Vec<Value>, StorageError> {
    query_jsons(c, "SELECT json_object('id',id,'category',category,'key',key,'value',value,'source',source,'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at) FROM manager_profile WHERE ?1=?1 ORDER BY locked DESC, category, key", "")
}
fn push_team_event(tx: &Transaction<'_>, event_type: &str, payload: &Value) -> Result<Value, StorageError> {
    let id = Uuid::new_v4().to_string();
    let ts = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,?3,?4)", params![id, ts, event_type, payload.to_string()])?;
    Ok(json!({"v":1,"eventId":id,"sequence":tx.last_insert_rowid(),"timestamp":ts,"type":event_type,"payload":payload}))
}
fn agent_read(c:&Connection,id:&str)->Result<Value,StorageError>{let raw:Option<String>=c.query_row("SELECT json_object('id',id,'name',name,'description',description,'instructions',instructions,'color',color,'outfit',outfit,'runtimeId',runtime_id,'accountId',account_id,'model',model,'thinking',thinking,'serviceTier',service_tier,'approvalMode',approval_mode,'effectiveApprovalMode',COALESCE(approval_mode,(SELECT json_extract(value,'$') FROM settings WHERE key='permissions.default_mode'),'ask'),'customArgs',json(custom_args),'customEnv',json(custom_env),'maxConcurrency',max_concurrency,'defaultProject',default_project,'sortOrder',sort_order,'archived',json(CASE WHEN archived=1 THEN 'true' ELSE 'false' END),'createdAt',created_at,'updatedAt',updated_at,'projectId',project_id,'role',role,'leader',json(CASE WHEN leader=1 THEN 'true' ELSE 'false' END),'systemRole',system_role,'hidden',json(CASE WHEN hidden=1 THEN 'true' ELSE 'false' END),'parentAgentId',parent_agent_id,'look',json(look),'personality',json(personality),'notificationLevel',COALESCE(notification_level,'all'),'locked',json(CASE WHEN locked=1 THEN 'true' ELSE 'false' END),'tags',json(tags),'computerWorkplace',json(CASE WHEN computer_workplace=1 THEN 'true' ELSE 'false' END),'replyIcons',json(CASE WHEN reply_icons=1 THEN 'true' ELSE 'false' END),'defaultFor',default_for,'lastProjectId',(SELECT COALESCE((SELECT p.id FROM projects p WHERE p.id=json_extract(s.data,'$.projectId')),(SELECT p.id FROM projects p WHERE p.path=s.project_path LIMIT 1)) FROM sessions s WHERE ((s.agent_id=agents.id AND (json_extract(s.data,'$.link.kind') IS NULL OR json_extract(s.data,'$.link.kind') NOT IN ('automation','handoff'))) OR (json_extract(s.data,'$.link.kind')='side' AND json_extract(s.data,'$.link.peerAgentId')=agents.id)) AND s.archived=0 ORDER BY s.updated_at DESC LIMIT 1)) FROM agents WHERE id=?1",[id],|r|r.get(0)).optional()?;Ok(serde_json::from_str(&raw.ok_or(StorageError::AgentNotFound)?)?)}
fn insert_agent(tx:&Transaction<'_>,id:&str,v:&Value,name:&str,key:&str,pos:i64,now:&str)->Result<(),StorageError>{let color=v["color"].as_str().unwrap_or("mint");let color=if color.starts_with('#'){color.to_ascii_uppercase()}else{color.into()};tx.execute("INSERT INTO agents(id,name,name_key,description,instructions,color,outfit,runtime_id,model,thinking,service_tier,approval_mode,custom_args,custom_env,max_concurrency,default_project,sort_order,archived,created_at,updated_at,notification_level,role,system_role) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,0,?18,?18,?19,?20,?21)",params![id,name,key,v["description"].as_str().unwrap_or(""),v["instructions"].as_str().unwrap_or(""),color,v["outfit"].as_str().unwrap_or("auto"),v["runtimeId"].as_str().unwrap_or(""),nullable(&v["model"]),nullable(&v["thinking"]),nullable(&v["serviceTier"]),nullable(&v["approvalMode"]),v.get("customArgs").cloned().unwrap_or(json!([])).to_string(),v.get("customEnv").cloned().unwrap_or(json!({})).to_string(),v["maxConcurrency"].as_i64().unwrap_or(1),nullable(&v["defaultProject"]),pos,now,nullable(&v["notificationLevel"]),v["role"].as_str().unwrap_or(""),if v["systemRole"].as_str()==Some("manager"){Some("manager")}else{None}])?;tx.execute("UPDATE agents SET look=?2 WHERE id=?1",params![id,look_column(&v["look"])])?;tx.execute("UPDATE agents SET personality=?2 WHERE id=?1",params![id,phase9::personality_column(&v["personality"])])?;tx.execute("UPDATE agents SET account_id=?2 WHERE id=?1",params![id,nullable(&v["accountId"])])?;tx.execute("UPDATE agents SET computer_workplace=?2 WHERE id=?1",params![id,v["computerWorkplace"].as_bool().unwrap_or(false)])?;tx.execute("UPDATE agents SET reply_icons=?2 WHERE id=?1",params![id,v["replyIcons"].as_bool().unwrap_or(false)])?;tx.execute("UPDATE agents SET default_for=?2 WHERE id=?1",params![id,nullable(&v["defaultFor"])])?;Ok(())}
fn push_agent_event(tx:&Transaction<'_>,action:&str,a:&Value)->Result<Value,StorageError>{let payload=json!({"action":action,"agentId":a["id"],"runtimeId":a["runtimeId"],"updatedAt":a["updatedAt"],"archived":a["archived"],"sortOrder":a["sortOrder"],"notificationLevel":a["notificationLevel"]});let id=Uuid::new_v4().to_string();let ts=Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true);tx.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,'agent.changed',?3)",params![id,ts,payload.to_string()])?;Ok(json!({"v":1,"eventId":id,"sequence":tx.last_insert_rowid(),"timestamp":ts,"type":"agent.changed","payload":payload}))}
fn snapshot_requested(v:&Value)->Value{
    let mut result=json!({"model":v["model"],"thinking":v["thinking"],"serviceTier":v["serviceTier"],"approvalMode":v["approvalMode"],"instructionsPresent":v["instructionsPresent"].as_bool().unwrap_or(false),"extraArgs":[],"maxConcurrency":v["maxConcurrency"].as_u64().unwrap_or(1)});
    if let Some(keys)=v["customEnvKeys"].as_array(){result["envKeys"]=json!(keys.iter().filter_map(Value::as_str).collect::<Vec<_>>());}
    result
}
fn snapshot_outcomes(v:&Value)->Value{
    let mut out=serde_json::Map::new();for key in ["model","thinking","serviceTier","approvalMode","instructions","customEnv"]{if let Some(item)=v.get(key){let value=if key=="instructions"||key=="customEnv"{Value::Null}else{item["appliedValue"].as_str().or_else(||item["value"].as_str()).or_else(||item["evidenceValue"].as_str()).map(|s|json!(s.chars().take(256).collect::<String>())).unwrap_or_else(||item["value"].clone())};out.insert(key.into(),json!({"applied":item["applied"].as_bool(),"value":value}));}}Value::Object(out)
}
fn snapshot_evidence(v:&Value)->Value{
    let mut out=serde_json::Map::new();for key in ["model","thinking","serviceTier","approvalMode","instructions","customEnv"]{if let Some(item)=v.get(key){let raw=item.get("value").or_else(||item.get("evidenceValue")).unwrap_or(&Value::Null);let value=match raw{Value::String(s)=>json!(s.chars().take(256).collect::<String>()),Value::Number(_)|Value::Bool(_)=>raw.clone(),_=>Value::Null};let mut evidence=json!({"kind":item["kind"].as_str().or_else(||item["evidenceKind"].as_str()),"value":value});if let Some(reason)=item["reason"].as_str(){evidence["reason"]=json!(reason.chars().take(160).collect::<String>());}out.insert(key.into(),evidence);}}Value::Object(out)
}
fn snapshot_flags(v:&Value)->Value{json!({"adapter":v["adapter"].as_str(),"version":v["version"].as_str(),"gates":v["gates"].as_object().map(|m|m.iter().filter_map(|(k,v)|v.as_bool().map(|b|(k.clone(),json!(b)))).collect::<serde_json::Map<String,Value>>()).unwrap_or_default()})}
fn exec_snapshot_read(c:&Connection,id:&str)->Result<Option<Value>,StorageError>{
    let row:Option<String>=c.query_row("SELECT json_object('id',id,'sessionId',session_id,'turnId',turn_id,'agentId',agent_id,'runtimeId',runtime_id,'provider',provider,'createdAt',created_at,'requested',json(requested_json),'applied',json(applied_json),'evidence',json(evidence_json),'instructionSha256',instruction_sha256,'adapterFlags',json(adapter_flags_json),'status',status) FROM exec_snapshots WHERE id=?1",[id],|r|r.get(0)).optional()?;
    row.map(|s|serde_json::from_str(&s).map_err(StorageError::from)).transpose()
}
fn active_ids(c:&Connection,rt:&str)->Result<Vec<String>,StorageError>{let mut q=c.prepare("SELECT id FROM agents WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL ORDER BY sort_order")?;let rows=q.query_map([rt],|r|r.get(0))?.collect::<Result<Vec<_>,_>>()?;Ok(rows)}
fn active_order(c:&Connection,rt:&str)->Result<Vec<Value>,StorageError>{let ids=active_ids(c,rt)?;ids.iter().map(|id|agent_read(c,id)).collect()}
fn shift_active(tx:&Transaction<'_>,rt:&str)->Result<(),StorageError>{tx.execute("UPDATE agents SET sort_order=sort_order+1000000 WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL",[rt])?;Ok(())}
fn shift_active_except(tx:&Transaction<'_>,rt:&str,excluded:&str)->Result<(),StorageError>{tx.execute("UPDATE agents SET sort_order=sort_order+1000000 WHERE runtime_id=?1 AND archived=0 AND parent_agent_id IS NULL AND id!=?2",params![rt,excluded])?;Ok(())}
fn assign_active_order(tx:&Transaction<'_>,ids:&[String],before:&[Value],now:&str)->Result<(),StorageError>{for(i,id)in ids.iter().enumerate(){let old=before.iter().find(|a|a["id"].as_str()==Some(id.as_str()));let changed=old.and_then(|a|a["sortOrder"].as_i64())!=Some(i as i64);let updated=if changed{now}else{old.and_then(|a|a["updatedAt"].as_str()).unwrap_or(now)};tx.execute("UPDATE agents SET sort_order=?2,updated_at=?3 WHERE id=?1",params![id,i as i64,updated])?;}Ok(())}
fn changed_agents(tx:&Transaction<'_>,rt:&str)->Result<Vec<Value>,StorageError>{active_order(tx,rt)}

#[cfg(test)]
fn period_start(now: &chrono::DateTime<Utc>, period: &str) -> String {
    let date = now.date_naive();
    let start = match period {
        "day" | "daily" => date,
        "week" | "weekly" => date - Duration::days(date.weekday().num_days_from_monday() as i64),
        "month" | "monthly" => date.with_day(1).unwrap_or(date),
        "year" | "yearly" => date.with_ordinal(1).unwrap_or(date),
        _ => chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap(),
    };
    format!("{start}T00:00:00Z")
}

#[cfg(test)]
fn budget_totals_locked(
    c: &Connection,
    policy_id: &str,
    period: &str,
    scope_type: &str,
    scope_id: Option<&str>,
) -> Result<(i64, i64), rusqlite::Error> {
    let start = period_start(&Utc::now(), period);
    if scope_type == "blob" {
        let agent = scope_id.unwrap_or("");
        if period == "turn" {
            return c.query_row(
                "SELECT COALESCE(SUM(CASE WHEN br.status='reconciled' THEN COALESCE(br.reconciled_amount,br.amount) ELSE 0 END),0),COALESCE(SUM(CASE WHEN br.status='active' THEN br.amount ELSE 0 END),0) FROM budget_reservations br JOIN turns t ON t.id=br.turn_id JOIN sessions s ON s.id=t.session_id WHERE br.policy_id=?1 AND s.agent_id=?2 AND br.turn_id=(SELECT br2.turn_id FROM budget_reservations br2 JOIN turns t2 ON t2.id=br2.turn_id JOIN sessions s2 ON s2.id=t2.session_id WHERE br2.policy_id=?1 AND s2.agent_id=?2 ORDER BY br2.created_at DESC,br2.rowid DESC LIMIT 1)",
                params![policy_id, agent], |r| Ok((r.get(0)?, r.get(1)?)),
            );
        }
        return c.query_row(
            "SELECT COALESCE(SUM(CASE WHEN br.status='reconciled' THEN COALESCE(br.reconciled_amount,br.amount) ELSE 0 END),0),COALESCE(SUM(CASE WHEN br.status='active' THEN br.amount ELSE 0 END),0) FROM budget_reservations br JOIN turns t ON t.id=br.turn_id JOIN sessions s ON s.id=t.session_id WHERE br.policy_id=?1 AND s.agent_id=?2 AND br.created_at>=?3",
            params![policy_id, agent, start], |r| Ok((r.get(0)?, r.get(1)?)),
        );
    }
    if period == "turn" {
        c.query_row(
            "SELECT COALESCE(SUM(CASE WHEN status='reconciled' THEN COALESCE(reconciled_amount,amount) ELSE 0 END),0),COALESCE(SUM(CASE WHEN status='active' THEN amount ELSE 0 END),0) FROM budget_reservations WHERE policy_id=?1 AND turn_id=(SELECT turn_id FROM budget_reservations WHERE policy_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT 1)",
            [policy_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    } else {
        c.query_row(
            "SELECT COALESCE(SUM(CASE WHEN status='reconciled' THEN COALESCE(reconciled_amount,amount) ELSE 0 END),0),COALESCE(SUM(CASE WHEN status='active' THEN amount ELSE 0 END),0) FROM budget_reservations WHERE policy_id=?1 AND created_at>=?2",
            params![policy_id, start],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }
}

fn query_column_json(c: &Connection, sql: &str, id: &str) -> Result<Vec<Value>, StorageError> {
    let mut s = c.prepare(sql)?;
    let raw = if sql.contains("?1") {
        s.query_map([id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        s.query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    raw.into_iter()
        .map(|x| Ok(serde_json::from_str(&x)?))
        .collect()
}
fn query_jsons(c: &Connection, sql: &str, id: &str) -> Result<Vec<Value>, StorageError> {
    query_column_json(c, sql, id)
}
#[cfg(test)]
mod pricing_override_removal_tests {
    use super::{decimal_to_minor, Storage, StorageError};
    use rusqlite::Connection;
    use serde_json::json;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn lists_user_overrides_only_and_ignores_legacy_shipped_rows() {
        let db = Storage::open_in_memory().unwrap();
        {
            let connection = db.conn.lock().unwrap();
            connection.execute(
                "INSERT INTO pricing_rules(id,provider,model,currency,input_per_million,output_per_million,effective_from,aliases) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                rusqlite::params!["shipped-1", "codex", "model-a", "USD", 50, 100, "2026-01-01T00:00:00Z", "[]"],
            ).unwrap();
        }
        db.save_pricing(&json!({
            "id": "override-1",
            "provider": "codex",
            "canonicalModelId": "model-a",
            "aliases": ["alias-a"],
            "inputPerMillion": "1.00",
            "outputPerMillion": null,
            "cacheReadPerMillion": null,
            "cacheWritePerMillion": null,
            "currency": "USD",
            "effectiveFrom": "2026-10-01T00:00:00Z"
        })).unwrap();
        let listed = db.pricing_list(None).unwrap();
        assert_eq!(listed["rules"].as_array().unwrap().len(), 1);
        assert_eq!(listed["rules"][0]["source"], "user_override");

        db.save_pricing(&json!({
            "id": "override-1",
            "provider": "claude",
            "canonicalModelId": "model-b",
            "aliases": ["alias-b"],
            "inputPerMillion": "2.50",
            "outputPerMillion": "5.00",
            "cacheReadPerMillion": null,
            "cacheWritePerMillion": null,
            "currency": "EUR",
            "effectiveFrom": "2026-10-02T00:00:00Z"
        })).unwrap();
        assert_eq!(db.pricing_list(Some("codex")).unwrap()["rules"].as_array().unwrap().len(), 0);
        let edited = db.pricing_list(Some("claude")).unwrap();
        assert_eq!(edited["rules"].as_array().unwrap().len(), 1);
        assert_eq!(edited["rules"][0]["canonicalModelId"], "model-b");
        assert_eq!(edited["rules"][0]["inputPerMillion"], "2.50");
        assert_eq!(edited["rules"][0]["currency"], "EUR");
        assert_eq!(edited["rules"][0]["aliases"][0], "alias-b");

        assert!(matches!(
            db.save_pricing(&json!({ "id": "", "remove": true })),
            Err(StorageError::InvalidPricing)
        ));
        assert!(matches!(
            db.save_pricing(&json!({ "id": "  ", "remove": true })),
            Err(StorageError::InvalidPricing)
        ));
        db.save_pricing(&json!({ "id": "override-1", "remove": true })).unwrap();
        let remaining = db.pricing_list(None).unwrap();
        assert_eq!(remaining["rules"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn reported_decimal_costs_use_the_shared_half_up_minor_unit_rounder() {
        assert_eq!(decimal_to_minor("0.005", "USD"), Some(1));
        assert_eq!(decimal_to_minor("0.015", "USD"), Some(2));
        assert_eq!(decimal_to_minor("1.5", "JPY"), Some(2));
    }
    #[test]
    fn removed_theme_preferences_migrate_without_removing_bots_or_conversations() {
        // Frost was retired on 27 October 2026, after Legacy, Pop and Dot; all of them land on Haze.
        for old in ["legacy", "pop", "dot", "frost"] {
            let db = Storage::open_in_memory().unwrap();
            db.upsert_runtime(&json!({"id":"theme-runtime","provider":"codex","status":"online"})).unwrap();
            let agent = db.agent_create(&json!({"name":"Keep me","runtimeId":"theme-runtime"})).unwrap().0;
            db.create_session_for_agent("theme-session", "theme-runtime", "codex", ".", "Keep this conversation", agent["id"].as_str()).unwrap();
            db.conn.lock().unwrap().execute("INSERT INTO settings(key,value) VALUES('appearance.style',?1)", [json!(old).to_string()]).unwrap();
            let db = db.normalize_removed_theme().unwrap();
            assert_eq!(db.settings().unwrap()["appearance.style"], "haze");
            assert!(db.agent_get(agent["id"].as_str().unwrap()).is_ok());
            assert!(db.session_exists("theme-session").unwrap());
            assert!(db.set_setting("appearance.style", &json!(old)).is_err());
        }
    }

    /// Phase 1, Lane B (30 October 2026): renamed setting keys move once, at every
    /// open and on import. No real key has ever been renamed, so these use the
    /// test-only entries in `TEST_ONLY_SETTING_SHIMS`.
    #[test]
    fn an_old_setting_moves_to_its_new_key() {
        let root = std::env::temp_dir().join(format!("retinue-setting-shims-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.conn.lock().unwrap().execute("INSERT INTO settings(key,value) VALUES('test.oldKey',?1)", [json!("kept").to_string()]).unwrap();
            db.conn.lock().unwrap().execute_batch("INSERT INTO settings(key,value) VALUES('test.oldCount','7')").unwrap();
        }
        // Reopening runs the shims, as every open does.
        let db = Storage::open(&path).unwrap();
        let settings = db.settings().unwrap();
        assert_eq!(settings["test.newKey"], "kept");
        assert!(settings.get("test.oldKey").is_none(), "the old key goes");
        assert_eq!(settings["test.newCount"], 14, "the value mapping runs while moving");
        assert!(settings.get("test.oldCount").is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_new_value_wins_when_both_exist() {
        let db = Storage::open_in_memory().unwrap();
        db.conn.lock().unwrap().execute_batch("INSERT INTO settings(key,value) VALUES('test.oldKey','\"old\"'),('test.newKey','\"new\"')").unwrap();
        let db = db.apply_setting_shims().unwrap();
        let settings = db.settings().unwrap();
        assert_eq!(settings["test.newKey"], "new", "an existing new value wins");
        assert!(settings.get("test.oldKey").is_none(), "and the old key still goes");
    }

    #[test]
    fn the_shim_is_idempotent() {
        let db = Storage::open_in_memory().unwrap();
        db.conn.lock().unwrap().execute_batch("INSERT INTO settings(key,value) VALUES('test.oldCount','7')").unwrap();
        let db = db.apply_setting_shims().unwrap();
        assert_eq!(db.settings().unwrap()["test.newCount"], 14);
        let db = db.apply_setting_shims().unwrap();
        let settings = db.settings().unwrap();
        assert_eq!(settings["test.newCount"], 14, "a second run does not map the value twice");
        assert!(settings.get("test.oldCount").is_none());
        // Nothing to move is not an error and changes nothing.
        let before = settings.clone();
        let db = db.apply_setting_shims().unwrap();
        assert_eq!(db.settings().unwrap(), before);
    }

    #[test]
    fn backup_import_uses_the_shims() {
        let db = Storage::open_in_memory().unwrap();
        let outcome = db.backup_import(&json!({"settings": [{"key":"test.oldKey","value":"restored"}]})).unwrap();
        assert_eq!(outcome["settings"], 1);
        let settings = db.settings().unwrap();
        assert_eq!(settings["test.newKey"], "restored", "a restored old key lands under its new name");
        assert!(settings.get("test.oldKey").is_none(), "and the old key is not stored");
    }

    #[test]
    fn retired_robot_art_and_pixel_icons_migrate_and_are_rewritten_on_write() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"art-runtime","provider":"codex","status":"online"})).unwrap();
        // Written by an older client: accepted, and stored as the 3D robot and the tinted logo.
        let agent = db.agent_create(&json!({"name":"Old look","runtimeId":"art-runtime","look":{"shape":"circle","art":"robot-pop","icon":"px-cat"}})).unwrap().0;
        let id = agent["id"].as_str().unwrap().to_owned();
        assert_eq!(db.agent_get(&id).unwrap()["look"], json!({"shape":"circle","art":"robot","icon":"logo-tint"}));
        // Already stored before the change: the startup pass rewrites it.
        db.conn.lock().unwrap().execute("UPDATE agents SET look=?2 WHERE id=?1", rusqlite::params![id, json!({"shape":"circle","art":"robot-dot","icon":"px-owl"}).to_string()]).unwrap();
        let db = db.normalize_removed_theme().unwrap();
        assert_eq!(db.agent_get(&id).unwrap()["look"], json!({"shape":"circle","art":"robot","icon":"logo-tint"}));
    }

    #[test]
    fn v7_integer_minor_rate_overrides_migrate_losslessly_to_decimal_strings() {
        let dir = std::env::temp_dir().join(format!("retinue-price-override-v8-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        drop(Storage::open(&path).unwrap());
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch("PRAGMA foreign_keys=OFF; DROP TABLE IF EXISTS message_reactions; DROP INDEX IF EXISTS idx_messages_session_id_id; ALTER TABLE sessions DROP COLUMN model_lock_json; DROP TABLE IF EXISTS quota_snapshots; DROP TABLE user_pricing_rules; CREATE TABLE user_pricing_rules(id TEXT PRIMARY KEY,provider TEXT NOT NULL,model TEXT NOT NULL,aliases TEXT NOT NULL,input_rate INTEGER,output_rate INTEGER,cache_read_rate INTEGER,cache_write_rate INTEGER,currency TEXT NOT NULL,effective_from TEXT NOT NULL,effective_to TEXT,source_url TEXT,data TEXT NOT NULL); DELETE FROM schema_migrations WHERE version IN (8,9,10,11,12); PRAGMA user_version=7;").unwrap();
            c.execute("INSERT INTO user_pricing_rules(id,provider,model,aliases,input_rate,output_rate,cache_read_rate,cache_write_rate,currency,effective_from,data) VALUES('old-usd','codex','gpt-old','[]',3,125,0,NULL,'USD','2026-10-01T00:00:00Z',?1)", [r#"{"id":"old-usd","provider":"codex","canonicalModelId":"gpt-old","aliases":[],"inputPerMillion":3,"outputPerMillion":125,"cacheReadPerMillion":0,"cacheWritePerMillion":null,"currency":"USD","effectiveFrom":"2026-10-01T00:00:00Z"}"#]).unwrap();
            c.execute("INSERT INTO user_pricing_rules(id,provider,model,aliases,input_rate,output_rate,cache_read_rate,cache_write_rate,currency,effective_from,data) VALUES('old-kwd','opencode','model-kwd','[]',3,NULL,NULL,NULL,'KWD','2026-10-01T00:00:00Z',?1)", [r#"{"id":"old-kwd","provider":"opencode","canonicalModelId":"model-kwd","aliases":[],"inputPerMillion":3,"outputPerMillion":null,"cacheReadPerMillion":null,"cacheWritePerMillion":null,"currency":"KWD","effectiveFrom":"2026-10-01T00:00:00Z"}"#]).unwrap();
        }
        let db = Storage::open(&path).unwrap();
        let listed = db.pricing_list(None).unwrap();
        let rules = listed["rules"].as_array().unwrap();
        let usd = rules.iter().find(|rule| rule["id"] == "old-usd").unwrap();
        assert_eq!(usd["inputPerMillion"], "0.03");
        assert_eq!(usd["outputPerMillion"], "1.25");
        assert_eq!(usd["cacheReadPerMillion"], "0");
        let kwd = rules.iter().find(|rule| rule["id"] == "old-kwd").unwrap();
        assert_eq!(kwd["inputPerMillion"], "0.003");
        let c = db.conn.lock().unwrap();
        assert_eq!(c.query_row("SELECT typeof(input_rate) FROM user_pricing_rules WHERE id='old-usd'", [], |r| r.get::<_, String>(0)).unwrap(), "text");
        assert!(!c.query_row("SELECT applied_at FROM schema_migrations WHERE version=7", [], |r| r.get::<_, String>(0)).unwrap().is_empty());
        assert!(c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit')", [], |r| r.get::<_, bool>(0)).unwrap());
        assert_eq!(c.query_row("SELECT COUNT(*) FROM schema_migrations WHERE version=8", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
            assert_eq!(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 12);
        drop(c);
        drop(db);
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Step 1, piece 3: the mark joins link instead of replacing it, keeps a
    /// side conversation's kind, and refuses a conversation that isn't there.
    #[test]
    fn a_started_from_mark_joins_the_link_and_keeps_it() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session_for_agent("s1", "rt", "codex", ".", "One", None).unwrap();
        db.set_session_started_from("s1", &json!({"deviceId":"d1","deviceKind":"machine","machineName":"Laptop"})).unwrap();
        assert_eq!(db.session_brief("s1").unwrap()["link"]["startedFrom"]["machineName"], "Laptop");
        db.set_session_link("s1", &json!({"kind":"side","startedFrom":{"deviceId":"d1","deviceKind":"machine","machineName":"Laptop"}})).unwrap();
        db.set_session_started_from("s1", &json!({"deviceId":"d2","deviceKind":"phone","machineName":"Pixel"})).unwrap();
        let link = db.session_brief("s1").unwrap()["link"].clone();
        assert_eq!(link["kind"], "side", "the rest of the link is kept");
        assert_eq!(link["startedFrom"]["deviceKind"], "phone");
        assert_eq!(link["startedFrom"]["machineName"], "Pixel");
        assert!(db.set_session_started_from("nope", &json!({})).is_err(), "an unknown conversation is an error");
    }

    #[test]
    fn appearance_values_validate() {
        for style in ["haze", "stone"] { assert!(validate_setting_value("appearance.style", &json!(style)).is_ok()); }
        assert!(validate_setting_value("appearance.style", &json!("frost")).is_err());
        for wallpaper in ["lake", "dusk", "bloom", "sand", "custom"] { assert!(validate_setting_value("appearance.wallpaper", &json!(wallpaper)).is_ok()); }
        for glass in ["solid", "balanced", "clear"] { assert!(validate_setting_value("appearance.glass", &json!(glass)).is_ok()); }
        for key in ["appearance.font", "appearance.monoFont"] { for font in ["", "space-grotesk", "jersey-10"] { assert!(validate_setting_value(key, &json!(font)).is_ok()); } }
        for (key, value) in [("appearance.style", json!("unknown")), ("appearance.wallpaper", json!("nope")), ("appearance.glass", json!("opaque")), ("appearance.font", json!("Font Name")), ("appearance.monoFont", json!("_bad")), ("appearance.font", json!("x".repeat(41)))] { assert!(validate_setting_value(key, &value).is_err(), "{key}: {value}"); }
    }
    /// Phase 1, Lane B: the storage validator holds the new keys to the same rule
    /// the daemon does, because a backup restore goes through it.
    #[test]
    fn shortcut_and_sign_in_settings_validate() {
        for choice in ["enter", "ctrl+enter", "shift+enter"] { assert!(validate_setting_value("composer.sendShortcut", &json!(choice)).is_ok()); }
        for choice in [json!("return"), json!("Enter"), json!(""), json!(1)] { assert!(validate_setting_value("composer.sendShortcut", &choice).is_err(), "{choice}"); }
        assert!(validate_setting_value("shortcuts.bindings", &json!({"app.commandPalette":"Ctrl+K","app.search":null})).is_ok());
        assert!(validate_setting_value("shortcuts.bindings", &json!({})).is_ok());
        for refused in [json!({"has space":"Ctrl+K"}), json!({"":"Ctrl+K"}), json!({"ok":7}), json!({"ok":"é"}), json!("Ctrl+K"), json!([])] {
            assert!(validate_setting_value("shortcuts.bindings", &refused).is_err(), "{refused}");
        }
        let forty = (0..40).map(|index| (format!("action.{index}"), json!("Ctrl+Alt+K"))).collect::<serde_json::Map<_, _>>();
        assert!(validate_setting_value("shortcuts.bindings", &Value::Object(forty.clone())).is_ok());
        let mut too_many = forty;
        too_many.insert("action.40".into(), json!("Ctrl+K"));
        assert!(validate_setting_value("shortcuts.bindings", &Value::Object(too_many)).is_err());
        assert!(validate_setting_value("usage.readCliSignIns", &json!(true)).is_ok());
        for refused in [json!("true"), json!(1), json!(null)] { assert!(validate_setting_value("usage.readCliSignIns", &refused).is_err()); }
    }
    fn remove_session_controls_migration(c: &Connection) {
        c.execute_batch("DROP TABLE IF EXISTS message_reactions; DROP INDEX IF EXISTS idx_messages_session_id_id; ALTER TABLE sessions DROP COLUMN model_lock_json; DROP TABLE IF EXISTS quota_snapshots; DELETE FROM schema_migrations WHERE version IN (6,7,8,9,10,11,12); PRAGMA user_version=5; ALTER TABLE sessions DROP COLUMN archived; ALTER TABLE sessions DROP COLUMN title_override; ALTER TABLE agents DROP COLUMN outfit; DROP TABLE user_pricing_rules; CREATE TABLE user_pricing_rules(id TEXT PRIMARY KEY,provider TEXT NOT NULL,model TEXT NOT NULL,aliases TEXT NOT NULL,input_rate INTEGER,output_rate INTEGER,cache_read_rate INTEGER,cache_write_rate INTEGER,currency TEXT NOT NULL,effective_from TEXT NOT NULL,effective_to TEXT,source_url TEXT,data TEXT NOT NULL);").unwrap();
    }
    #[test]
    fn steer_gate_migration_opens_a_seeded_closed_gate_once() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);").unwrap();
        c.execute("INSERT INTO settings(key,value) VALUES('exec_gate.codex.steer','false')", []).unwrap();
        ensure_steer_gate_open(&c).unwrap();
        assert_eq!(c.query_row("SELECT value FROM settings WHERE key='exec_gate.codex.steer'", [], |r| r.get::<_, String>(0)).unwrap(), "true");
        assert!(c.query_row("SELECT EXISTS(SELECT 1 FROM settings WHERE key='migration.steerGateOpened')", [], |r| r.get::<_, bool>(0)).unwrap());
        // A later operator choice is kept: the marker stops a second run.
        c.execute("UPDATE settings SET value='false' WHERE key='exec_gate.codex.steer'", []).unwrap();
        ensure_steer_gate_open(&c).unwrap();
        assert_eq!(c.query_row("SELECT value FROM settings WHERE key='exec_gate.codex.steer'", [], |r| r.get::<_, String>(0)).unwrap(), "false");
    }

    #[test]
    fn a_new_database_seeds_the_steer_gate_open() {
        let db = Storage::open_in_memory().unwrap();
        assert_eq!(db.settings().unwrap()["exec_gate.codex.steer"], json!(true), "FIX39 P13: the gate follows the adapter capability");
    }

    #[test]
    fn quota_cache_migration_preserves_v9_history_and_keeps_last_good_on_failure() {
        let root = std::env::temp_dir().join(format!("retinue-quota-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-codex","provider":"codex"})).unwrap();
            db.create_session("s-history", "rt-codex", "codex", ".", "History").unwrap();
            db.create_turn("t-history", "s-history").unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute("INSERT INTO budget_policies(id,scope_type,period,metric,hard_limit,created_at) VALUES('old-budget','global','month','tokens',100,?1)", [Utc::now().to_rfc3339()]).unwrap();
            conn.execute("INSERT INTO pricing_rules(id,provider,model,currency,input_per_million,effective_from) VALUES('old-price','codex','old-model','USD',123,'2026-01-01')", []).unwrap();
            conn.execute("INSERT INTO subscription_plans(id,provider,currency,monthly_minor,data) VALUES('old-sub','codex','USD',2000,'{}')", []).unwrap();
            conn.execute("INSERT INTO usage_events(id,runtime_id,session_id,turn_id,provider,model,timestamp,input_tokens,reported_cost_minor,reported_currency,source,raw) VALUES('old-usage','rt-codex','s-history','t-history','codex','old-model','2026-01-02T00:00:00Z',9,77,'USD','terminal','{}')", []).unwrap();
            conn.execute("INSERT INTO usage_valuations(usage_event_id,basis,amount_minor,currency,status,valued_at) VALUES('old-usage','api_rate_estimate',55,'USD','estimated','2026-01-02T00:00:00Z')", []).unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("DROP TABLE message_reactions; DROP INDEX idx_messages_session_id_id; ALTER TABLE sessions DROP COLUMN model_lock_json; DROP TABLE quota_snapshots; DELETE FROM schema_migrations WHERE version IN (10,11,12); PRAGMA user_version=9;").unwrap();
            assert!(schema_v9_valid(&conn).unwrap());
        }
        let _ = fs::remove_dir_all(root.join("backups"));
        {
            let db = Storage::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            assert_eq!(conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 12);
            assert_eq!(conn.query_row("SELECT hard_limit FROM budget_policies WHERE id='old-budget'", [], |r| r.get::<_, i64>(0)).unwrap(), 100);
            assert_eq!(conn.query_row("SELECT input_per_million FROM pricing_rules WHERE id='old-price'", [], |r| r.get::<_, i64>(0)).unwrap(), 123);
            assert_eq!(conn.query_row("SELECT monthly_minor FROM subscription_plans WHERE id='old-sub'", [], |r| r.get::<_, i64>(0)).unwrap(), 2000);
            assert_eq!(conn.query_row("SELECT input_tokens FROM usage_events WHERE id='old-usage'", [], |r| r.get::<_, i64>(0)).unwrap(), 9);
            assert_eq!(conn.query_row("SELECT reported_cost_minor FROM usage_events WHERE id='old-usage'", [], |r| r.get::<_, i64>(0)).unwrap(), 77);
            assert_eq!(conn.query_row("SELECT amount_minor FROM usage_valuations WHERE usage_event_id='old-usage'", [], |r| r.get::<_, i64>(0)).unwrap(), 55);
            drop(conn);
            let summary = db.usage_summary(&json!({"from":"2026-01-01T00:00:00Z","to":"2026-01-03T00:00:00Z"})).unwrap();
            assert_eq!(summary["inputTokens"], 9);
            assert!(summary.get("providerReportedCostMinor").is_none());
            assert!(summary.get("valuations").is_none());
            assert!(summary.get("subscriptions").is_none());
            assert!(db.snapshot().unwrap().get("budgets").is_none());
        }
        {
            let db = Storage::open(&path).unwrap();
            let first = json!({"provider":"codex","status":"available","limits":[]});
            db.save_quota_snapshot("codex", "rt-codex", &first, "2026-01-03T00:00:00Z").unwrap();
            db.record_quota_failure("codex", "rt-codex", "2026-01-03T00:05:00Z", 1, "2026-01-03T00:05:10Z", "timeout").unwrap();
            let cache = db.quota_snapshots().unwrap();
            assert_eq!(cache[0]["snapshot"], first);
            assert_eq!(cache[0]["fetchedAt"], "2026-01-03T00:00:00Z");
            assert_eq!(cache[0]["failureCount"], 1);
            assert_eq!(cache[0]["lastError"], "timeout");
        }
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn context_model_null_is_persisted_and_legacy_missing_key_may_fallback() {
        let root = std::env::temp_dir().join(format!("retinue-context-model-null-{}", Uuid::new_v4()));
        let path = root.join("usage.db");
        fs::create_dir_all(&root).unwrap();
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-context-null","provider":"claude"})).unwrap();
            db.create_session("s-context-null", "rt-context-null", "claude", ".", "Context").unwrap();
            db.insert_usage(&json!({"id":"u-context-null","runtimeId":"rt-context-null","sessionId":"s-context-null","provider":"claude","timestamp":"2026-10-12T00:00:00Z","usageStatus":"reported","contextUsed":420,"contextSize":1000,"model":"claude-sonnet-5-5"})).unwrap();
            db.push_event("session.context.updated", &json!({"sessionId":"s-context-null","contextUsed":null,"contextSize":null,"contextModel":null,"contextEstimated":false})).unwrap();
            let cleared = db.session_detail("s-context-null").unwrap();
            assert!(cleared["contextUsed"].is_null());
            assert!(cleared["contextSize"].is_null());
            assert!(cleared["contextModel"].is_null(), "an explicit null must not be replaced by an older usage model");
            drop(db);
        }
        {
            let db = Storage::open(&path).unwrap();
            assert!(db.session_detail("s-context-null").unwrap()["contextModel"].is_null(), "explicit unknown attribution must survive reconnect hydration");
            db.push_event("session.context.updated", &json!({"sessionId":"s-context-null","contextUsed":420,"contextSize":1000})).unwrap();
            assert_eq!(db.session_detail("s-context-null").unwrap()["contextModel"], "claude-sonnet-5-5", "only a legacy event with a missing key may use the historical usage model");
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn session_metadata_migration_rename_archive_and_delete_are_durable_and_scoped() {
        let path = std::env::temp_dir().join(format!("retinue-session-controls-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let version: i64 = db.conn.lock().unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(version, 12);
            db.upsert_runtime(&json!({"id":"rt-controls","provider":"codex"})).unwrap();
            db.create_session("s-controls", "rt-controls", "codex", ".", "Original").unwrap();
            assert!(matches!(db.session_delete("s-controls"), Err(StorageError::SessionActive)));
            db.update_session_state("s-controls", "idle").unwrap();
            let provider_title = db.session_provider_title("s-controls", "Generated by Codex").unwrap().unwrap();
            assert_eq!(provider_title["title"], "Generated by Codex");
            let renamed = db.session_rename("s-controls", "  Renamed chat  ").unwrap();
            assert_eq!(renamed["title"], "Renamed chat");
            assert!(db.session_provider_title("s-controls", "A later provider title").unwrap().is_none());
            assert!(renamed.get("messages").is_none());
            assert!(matches!(db.session_rename("s-controls", "  "), Err(StorageError::InvalidAgent)));
            let archived = db.session_archive("s-controls", true).unwrap();
            assert_eq!(archived["archived"], true);
            assert!(archived.get("messages").is_none());
            assert!(db.sessions().unwrap().iter().all(|session| session["id"] != "s-controls"));
            assert_eq!(db.session_list(true).unwrap().iter().find(|session| session["id"] == "s-controls").unwrap()["archived"], true);
            db.session_archive("s-controls", false).unwrap();
            db.create_turn("t-controls", "s-controls").unwrap();
            db.append_message("s-controls", "t-controls", "user", "private test text").unwrap();
            db.insert_usage(&json!({"id":"u-controls","runtimeId":"rt-controls","sessionId":"s-controls","turnId":"t-controls","provider":"codex","timestamp":"2026-10-02T00:00:00Z","usageStatus":"reported","contextUsed":420,"contextSize":1000})).unwrap();
            assert_eq!(db.session_detail("s-controls").unwrap()["contextUsed"], 420);
            assert_eq!(db.session_event_summary("s-controls").unwrap()["contextSize"], 1000);
            db.push_event("session.context.updated", &json!({"sessionId":"s-controls","contextUsed":520,"contextSize":1200})).unwrap();
            assert_eq!(db.session_detail("s-controls").unwrap()["contextUsed"], 520);
            db.push_event("session.context.updated", &json!({"sessionId":"s-controls","contextUsed":17340,"contextSize":1000000,"contextModel":"claude-sonnet-5-5","contextEstimated":true})).unwrap();
            assert_eq!(db.session_detail("s-controls").unwrap()["contextEstimated"], true);
            assert_eq!(db.session_event_summary("s-controls").unwrap()["contextModel"], "claude-sonnet-5-5");
            db.push_event("session.context.updated", &json!({"sessionId":"s-controls","contextUsed":500,"contextSize":1000000,"contextModel":"claude-sonnet-5-5","contextEstimated":false})).unwrap();
            assert_eq!(db.session_detail("s-controls").unwrap()["contextEstimated"], false);
            db.push_event("session.context.reset", &json!({"sessionId":"s-controls"})).unwrap();
            assert!(db.session_detail("s-controls").unwrap()["contextUsed"].is_null());
            assert_eq!(db.session_detail("s-controls").unwrap()["contextEstimated"], false);
            assert!(db.session_event_summary("s-controls").unwrap()["contextSize"].is_null());
            db.upsert_tool("s-controls", "tool-controls", "command", "test", "completed", &json!({})).unwrap();
            db.insert_file("s-controls", "local-file", &json!({"operation":"edited"})).unwrap();
            db.conn.lock().unwrap().execute("INSERT INTO exec_snapshots(id,session_id,turn_id,runtime_id,provider,created_at,requested_json,applied_json,evidence_json,adapter_flags_json,status) VALUES('snap-controls','s-controls','t-controls','rt-controls','codex','now','{}','{}','{}','{}','applied')", []).unwrap();
            db.push_event("message.completed", &json!({"sessionId":"s-controls","content":"private test message"})).unwrap();
            db.create_session("s-provider-title", "rt-controls", "codex", ".", "New chat").unwrap();
            db.update_session_state("s-provider-title", "idle").unwrap();
            db.session_provider_title("s-provider-title", "Generated provider title").unwrap();
            drop(db);
        }
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.session_detail("s-controls").unwrap()["title"], "Renamed chat");
            assert!(db.session_detail("s-controls").unwrap()["contextUsed"].is_null());
            assert!(db.session_detail("s-controls").unwrap()["contextSize"].is_null());
            assert_eq!(db.session_detail("s-provider-title").unwrap()["title"], "Generated provider title");
            assert!(db.session_provider_title("s-provider-title", "Later provider title").unwrap().is_some());
            assert_eq!(db.session_detail("s-provider-title").unwrap()["title"], "Later provider title");
            db.session_delete("s-controls").unwrap();
            let replay = db.replay_events(0, 100).unwrap();
            assert!(replay.iter().all(|event| event["payload"]["sessionId"] != "s-controls"));
            assert!(!serde_json::to_string(&replay).unwrap().contains("private test message"));
            assert_eq!(db.append_message("s-controls", "late-turn", "assistant", "late output").unwrap(), Value::Null);
            assert_eq!(db.upsert_tool("s-controls", "late-tool", "command", "late", "completed", &json!({})).unwrap(), Value::Null);
            db.insert_file("s-controls", "late-file", &json!({})).unwrap();
            db.insert_permission("late-permission", "s-controls", "late-request", "late", None, &[], &json!({}), &json!({})).unwrap();
            db.insert_usage(&json!({"id":"late-usage","runtimeId":"rt-controls","sessionId":"s-controls","provider":"codex","timestamp":"now","source":"stream","raw":{}})).unwrap();
            let c = db.conn.lock().unwrap();
            for (table, column) in [("sessions", "id"), ("messages", "session_id"), ("turns", "session_id"), ("tool_calls", "session_id"), ("file_changes", "session_id"), ("permission_requests", "session_id"), ("usage_events", "session_id"), ("exec_snapshots", "session_id")] {
                let count: i64 = c.query_row(&format!("SELECT count(*) FROM {table} WHERE {column}='s-controls'"), [], |r| r.get(0)).unwrap();
                assert_eq!(count, 0, "{table} should be deleted");
            }
        }
        let _ = fs::remove_file(&path);
    }
    #[test]
    fn snapshot_after_reopen_excludes_archived_conversations() {
        let path = std::env::temp_dir().join(format!("retinue-archive-reconnect-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-archive","provider":"codex"})).unwrap();
            db.create_session("s-archived-reconnect", "rt-archive", "codex", ".", "Archived").unwrap();
            db.update_session_state("s-archived-reconnect", "idle").unwrap();
            db.session_archive("s-archived-reconnect", true).unwrap();
        }
        let db = Storage::open(&path).unwrap();
        assert!(db.snapshot().unwrap()["sessions"].as_array().unwrap().iter().all(|session| session["id"] != "s-archived-reconnect"));
        assert_eq!(db.session_list(true).unwrap().iter().find(|session| session["id"] == "s-archived-reconnect").unwrap()["archived"], true);
        let _ = fs::remove_file(&path);
    }
    #[test]
    fn budget_stop_is_persisted_as_a_classified_failed_turn() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("s-budget", "rt", "codex", ".", "Budget").unwrap();
        db.record_budget_stopped_turn("t-budget", "s-budget").unwrap();
        let c = db.conn.lock().unwrap();
        let (state, class): (String, Option<String>) = c.query_row(
            "SELECT state,failure_class FROM turns WHERE id='t-budget'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(state, "error");
        assert_eq!(class.as_deref(), Some("budget_stop"));
    }
    #[test]
    fn dst_day_boundaries_and_week_monday_use_local_calendar_time() {
        let timezone: Tz = "Europe/London".parse().unwrap();
        let spring_from = DateTime::parse_from_rfc3339("2026-03-28T00:00:00Z").unwrap().with_timezone(&Utc);
        let spring_to = DateTime::parse_from_rfc3339("2026-03-31T00:00:00Z").unwrap().with_timezone(&Utc);
        let spring = analytics_bucket_starts(spring_from, spring_to, timezone, "day").unwrap();
        assert_eq!(spring[2].signed_duration_since(spring[1]).num_hours(), 23);
        let autumn_from = DateTime::parse_from_rfc3339("2026-10-24T00:00:00Z").unwrap().with_timezone(&Utc);
        let autumn_to = DateTime::parse_from_rfc3339("2026-10-27T00:00:00Z").unwrap().with_timezone(&Utc);
        let autumn = analytics_bucket_starts(autumn_from, autumn_to, timezone, "day").unwrap();
        assert_eq!(autumn[2].signed_duration_since(autumn[1]).num_hours(), 25);
        let week = analytics_bucket_start(NaiveDate::from_ymd_opt(2026, 5, 31).unwrap(), timezone, "week").unwrap();
        assert_eq!(week.with_timezone(&timezone).date_naive(), NaiveDate::from_ymd_opt(2026, 5, 25).unwrap());
    }
    #[test]
    fn legacy_decimal_helpers_remain_deterministic() {
        assert_eq!(format_decimal_units(decimal_units("0.001637988").unwrap() - decimal_units("0.0015894").unwrap()), "0.000048588");
        assert_eq!(decimal_to_minor("0.005", "USD"), Some(1));
        assert_eq!(decimal_to_minor("0.004", "USD"), Some(0));
    }
    #[test]
    fn reported_money_is_ignored_and_duplicate_usage_updates_are_ignored() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("s-cumulative", "rt", "opencode", ".", "Cumulative").unwrap();
        db.create_turn("t-first", "s-cumulative").unwrap();
        let report = |id: &str, turn: &str, update: &str, amount: &str| json!({
            "id": id, "runtimeId": "rt", "sessionId": "s-cumulative", "turnId": turn,
            "provider": "opencode", "timestamp": "2026-10-02T00:00:00Z",
            "providerUpdateId": update, "usageStatus": "reported", "source": "terminal",
            "reportedCostDecimal": amount, "costIsCumulative": true
        });
        db.insert_usage(&report("u-first", "t-first", "event-1", "0.0015894")).unwrap();
        db.insert_usage(&report("u-duplicate", "t-first", "event-1", "0.0015894")).unwrap();
        db.insert_usage(&report("u-first-update", "t-first", "event-2", "0.001637988")).unwrap();
        db.create_turn("t-second", "s-cumulative").unwrap();
        db.insert_usage(&report("u-second", "t-second", "event-3", "0.001686576")).unwrap();

        let c = db.conn.lock().unwrap();
        let first: Option<String> = c.query_row("SELECT reported_cost_decimal FROM usage_events WHERE turn_id='t-first'", [], |r| r.get(0)).unwrap();
        let second: Option<String> = c.query_row("SELECT reported_cost_decimal FROM usage_events WHERE turn_id='t-second'", [], |r| r.get(0)).unwrap();
        let rows: i64 = c.query_row("SELECT count(*) FROM usage_events WHERE provider_update_id='event-2'", [], |r| r.get(0)).unwrap();
        let total: Option<String> = c.query_row("SELECT opencode_cost_total FROM sessions WHERE id='s-cumulative'", [], |r| r.get(0)).unwrap();
        assert_eq!(first, None);
        assert_eq!(second, None);
        assert_eq!(rows, 1);
        assert_eq!(total, None);
    }
    #[test]
    fn terminal_usage_replaces_fallback_for_the_same_turn() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("s-reconcile", "rt", "codex", ".", "Reconcile").unwrap();
        db.create_turn("t-reconcile", "s-reconcile").unwrap();
        let base = json!({"runtimeId":"rt","sessionId":"s-reconcile","turnId":"t-reconcile","provider":"codex","timestamp":"2026-10-02T00:00:00Z","usageStatus":"reported"});
        let mut fallback = base.clone();
        fallback["id"] = json!("u-fallback");
        fallback["source"] = json!("fallback");
        fallback["inputTokens"] = json!(2);
        db.insert_usage(&fallback).unwrap();
        let mut terminal = base;
        terminal["id"] = json!("u-terminal");
        terminal["source"] = json!("terminal");
        terminal["inputTokens"] = json!(3);
        db.insert_usage(&terminal).unwrap();
        terminal["id"] = json!("u-terminal-latest");
        terminal["inputTokens"] = json!(4);
        db.insert_usage(&terminal).unwrap();
        let c = db.conn.lock().unwrap();
        let row: (i64, String, i64) = c.query_row("SELECT input_tokens,source,(SELECT count(*) FROM usage_events WHERE turn_id='t-reconcile') FROM usage_events WHERE turn_id='t-reconcile'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(row, (4, "terminal".into(), 1));
    }
    #[test]
    fn durable_turn_reservations_survive_open_and_release_on_recovery() {
        let path = std::env::temp_dir().join(format!("retinue-reservation-{}.sqlite", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            db.create_session("reserve-session", "rt", "codex", ".", "Reserve").unwrap();
            assert!(db.create_reserved_turn("reserve-turn", "reserve-session", 4).unwrap());
            assert_eq!(db.active_turn_reservation_count().unwrap(), 1);
        }
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.active_turn_reservation_count().unwrap(), 1);
        db.recover_after_restart().unwrap();
        assert_eq!(db.active_turn_reservation_count().unwrap(), 0);
        let _ = fs::remove_file(path);
    }
    #[test]
    fn durable_reservations_enforce_the_global_cap() {
        let db = Storage::open_in_memory().unwrap();
        for index in 0..5 {
            let session = format!("s-cap-{index}");
            db.create_session(&session, "rt", "codex", ".", "Cap").unwrap();
        }
        for index in 0..4 {
            assert!(db.create_reserved_turn(&format!("t-cap-{index}"), &format!("s-cap-{index}"), 4).unwrap());
        }
        assert!(!db.create_reserved_turn("t-cap-4", "s-cap-4", 4).unwrap());
        assert_eq!(db.active_turn_reservation_count().unwrap(), 4);
    }
    /// FIX39 item 18 (owner decision): the per-bot cap is gone. One bot may hold
    /// several active turns at once; only the global limit (here raised to 8)
    /// refuses the next one.
    #[test]
    fn one_bot_may_run_many_turns_and_only_the_global_cap_refuses() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-many","provider":"codex"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name":"Many","runtimeId":"rt-many","maxConcurrency":1})).unwrap();
        let agent_id = agent["id"].as_str().unwrap();
        for index in 0..4 {
            let session = format!("s-many-{index}");
            db.create_session_for_agent(&session, "rt-many", "codex", ".", "Many", Some(agent_id)).unwrap();
            assert!(db.create_reserved_turn(&format!("t-many-{index}"), &session, 8).unwrap(), "turn {index} of one bot with maxConcurrency 1");
        }
        let fifth = "s-many-4";
        db.create_session_for_agent(fifth, "rt-many", "codex", ".", "Many", Some(agent_id)).unwrap();
        assert!(db.create_reserved_turn("t-many-4", fifth, 8).unwrap(), "a fifth conversation of the same bot starts");
        // Two conversations of the same bot are independent: the global limit is
        // what refuses, and only at its own number (8 here).
        for index in 5..8 {
            let session = format!("s-many-{index}");
            db.create_session_for_agent(&session, "rt-many", "codex", ".", "Many", Some(agent_id)).unwrap();
            assert!(db.create_reserved_turn(&format!("t-many-{index}"), &session, 8).unwrap());
        }
        let ninth = "s-many-9";
        db.create_session_for_agent(ninth, "rt-many", "codex", ".", "Many", Some(agent_id)).unwrap();
        assert!(!db.create_reserved_turn("t-many-9", ninth, 8).unwrap(), "the global cap of 8 refuses the ninth");
    }
    /// FIX39 item 21: tags round-trip on projects and bots, validate, and an
    /// empty array clears them.
    #[test]
    fn tags_round_trip_and_validate_on_projects_and_bots() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-tags","provider":"codex"})).unwrap();
        let (project, _) = db.project_create("Tagged", None).unwrap();
        let project_id = project["id"].as_str().unwrap();
        assert_eq!(project["tags"], json!([]), "a new project starts with no tags");
        let (updated, events) = db.project_update(project_id, &json!({"tags":["UI"," ui ","Backend"]})).unwrap();
        assert_eq!(updated["tags"], json!(["ui","backend"]), "trimmed, lower-cased and de-duplicated");
        assert!(events.iter().any(|event| event["type"] == "project.changed"));
        let (cleared, _) = db.project_update(project_id, &json!({"tags":[]})).unwrap();
        assert_eq!(cleared["tags"], json!([]));
        assert!(db.project_update(project_id, &json!({"tags":"ui"})).is_err(), "a non-array is refused");
        assert!(db.project_update(project_id, &json!({"tags":[1,2]})).is_err());
        assert!(db.project_update(project_id, &json!({"tags":["x".repeat(25)]})).is_err());
        assert!(db.project_update(project_id, &json!({"tags":["a","b","c","d","e","f","g","h","i"]})).is_err(), "at most eight");
        let (agent, _) = db.agent_create(&json!({"name":"Taggable","runtimeId":"rt-tags"})).unwrap();
        let agent_id = agent["id"].as_str().unwrap();
        let (tagged, events) = db.agent_set_team(agent_id, &json!({"tags":["research","Research"]})).unwrap();
        assert_eq!(tagged["tags"], json!(["research"]));
        assert!(events.iter().any(|event| event["type"] == "agent.changed"));
        assert_eq!(db.agent_list(false, None).unwrap()[0]["tags"], json!(["research"]), "agent_list carries tags");
    }
    /// FIX39 item 21: an old database (no `tags` column on either table) must
    /// open, gain the column defaulted to `[]`, and keep tags set afterwards.
    #[test]
    fn a_pre_fix39_database_gains_the_tags_columns() {
        let root = std::env::temp_dir().join(format!("retinue-tags-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-tags-mig","provider":"codex"})).unwrap();
            db.project_create("Old", None).unwrap();
            db.agent_create(&json!({"name":"OldBot","runtimeId":"rt-tags-mig"})).unwrap();
        }
        // Rewind the schema to the previous version: no `tags` column anywhere.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("ALTER TABLE agents DROP COLUMN tags; ALTER TABLE projects DROP COLUMN tags;").unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let projects = db.project_list().unwrap();
            assert_eq!(projects[0]["tags"], json!([]), "an old project reads with no tags");
            let agents = db.agent_list(false, None).unwrap();
            assert_eq!(agents[0]["tags"], json!([]), "an old bot reads with no tags");
            let (project, _) = db.project_update(projects[0]["id"].as_str().unwrap(), &json!({"tags":["kept"]})).unwrap();
            assert_eq!(project["tags"], json!(["kept"]));
            let (agent, _) = db.agent_set_team(agents[0]["id"].as_str().unwrap(), &json!({"tags":["kept"]})).unwrap();
            assert_eq!(agent["tags"], json!(["kept"]));
        }
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.project_list().unwrap()[0]["tags"], json!(["kept"]), "project tags survive a reopen");
            assert_eq!(db.agent_list(false, None).unwrap()[0]["tags"], json!(["kept"]), "bot tags survive a reopen");
        }
        let _ = fs::remove_dir_all(root.join("backups"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn analytics_reconciles_reported_tokens_filters_paths_and_omits_legacy_money() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("analytics-session", "rt", "codex", "C:\\Project\\", "Analytics").unwrap();
        db.create_turn("analytics-turn", "analytics-session").unwrap();
        {
            let c = db.conn.lock().unwrap();
            c.execute("UPDATE turns SET state='error',started_at='2026-03-29T00:10:00Z',completed_at='2026-03-29T01:10:00Z',failure_class='provider_error' WHERE id='analytics-turn'", []).unwrap();
        }
        db.insert_usage(&json!({"id":"analytics-usage","runtimeId":"rt","sessionId":"analytics-session","turnId":"analytics-turn","provider":"codex","model":"model-x","timestamp":"2026-03-29T01:00:00Z","inputTokens":12,"usageStatus":"partial","source":"terminal"})).unwrap();
        let result = db.usage_analytics(&json!({"from":"2026-03-28T00:00:00Z","to":"2026-03-31T00:00:00Z","bucket":"day","tz":"Europe/London","projectPath":"c:/project/"})).unwrap();
        assert_eq!(result["totals"]["runs"], 1);
        assert_eq!(result["totals"]["failedRuns"], 1);
        assert_eq!(result["totals"]["tokens"]["input"], 12);
        assert!(result["totals"]["tokens"]["output"].is_null());
        assert!(result["totals"].get("cost").is_none());
        assert!(result["totals"].get("unpricedModels").is_none());
        assert!(result["series"][0].get("cost").is_none());
        assert!(result["leaderboard"][0].get("cost").is_none());
        assert!(result["leaderboard"][0].get("unpricedModels").is_none());
        assert_eq!(result["errors"][0]["failureClass"], "provider");
        assert!(!result.to_string().contains("raw-provider"));
        assert_eq!(result["series"].as_array().unwrap().len(), 4);
    }
    #[test]
    fn snapshot_evidence_keeps_numeric_usage_effect_and_instruction_reason(){let value=snapshot_evidence(&json!({"thinking":{"evidenceKind":"usage_effect","evidenceValue":37},"instructions":{"evidenceKind":"none","evidenceValue":null,"reason":"instructions_change_requires_new_thread"}}));assert_eq!(value["thinking"]["value"],37);assert_eq!(value["thinking"]["kind"],"usage_effect");assert_eq!(value["instructions"]["reason"],"instructions_change_requires_new_thread");}
    #[test]
    fn migration_3_to_4_preserves_rows_seeds_default_and_is_idempotent(){
        let dir=std::env::temp_dir().join(format!("retinue-v4-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");
        let agent_id;
        {let db=Storage::open(&path).unwrap();db.upsert_runtime(&json!({"id":"rt-v4","provider":"codex"})).unwrap();let (agent,_)=db.agent_create(&json!({"name":"Existing","runtimeId":"rt-v4"})).unwrap();agent_id=agent["id"].as_str().unwrap().to_owned();db.create_session_for_agent("session-v4","rt-v4","codex","C:/project","Existing",Some(&agent_id)).unwrap();db.insert_permission("perm-v4","session-v4","request-v4","Read file",None,&["allow".into(),"deny".into()],&json!({"toolCall":{"kind":"read"},"path":"README.md"}),&json!({})).unwrap();}
        {let c=Connection::open(&path).unwrap();remove_session_controls_migration(&c);c.execute_batch("DELETE FROM schema_migrations WHERE version=5; PRAGMA user_version=4; ALTER TABLE turns DROP COLUMN failure_class; ALTER TABLE turns DROP COLUMN started_at; DELETE FROM schema_migrations WHERE version=4; PRAGMA user_version=3; ALTER TABLE agents DROP COLUMN approval_mode; ALTER TABLE permission_requests DROP COLUMN resolved_by; DELETE FROM settings WHERE key='permissions.default_mode';").unwrap();}
        {let db=Storage::open(&path).unwrap();assert_eq!(db.default_approval_mode().unwrap(),"ask");let agent=db.agent_get(&agent_id).unwrap();assert!(agent["approvalMode"].is_null());assert_eq!(agent["effectiveApprovalMode"],"ask");let c=Connection::open(&path).unwrap();assert_eq!(c.query_row("SELECT status FROM permission_requests WHERE id='perm-v4'",[],|r|r.get::<_,String>(0)).unwrap(),"pending");assert!(c.query_row("SELECT resolved_by FROM permission_requests WHERE id='perm-v4'",[],|r|r.get::<_,Option<String>>(0)).unwrap().is_none());assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),12);}
        let backups=fs::read_dir(dir.join("backups")).unwrap().count();drop(Storage::open(&path).unwrap());assert_eq!(fs::read_dir(dir.join("backups")).unwrap().count(),backups);
        {let c=Connection::open(&path).unwrap();c.pragma_update(None,"user_version",3).unwrap();}assert!(matches!(Storage::open(&path),Err(StorageError::InvalidAgent)));let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn approval_mode_check_migrates_an_old_database(){
        let dir=std::env::temp_dir().join(format!("retinue-accept-edits-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");
        let (agent_id,columns_before);
        {let db=Storage::open(&path).unwrap();db.upsert_runtime(&json!({"id":"rt-ae","provider":"codex"})).unwrap();let (agent,_)=db.agent_create(&json!({"name":"Keeper","runtimeId":"rt-ae","approvalMode":"bypass","instructions":"stay"})).unwrap();agent_id=agent["id"].as_str().unwrap().to_owned();db.agent_create(&json!({"name":"Plain","runtimeId":"rt-ae"})).unwrap();db.create_session_for_agent("s-ae","rt-ae","codex","C:/project","Keeper",Some(&agent_id)).unwrap();}
        {let c=Connection::open(&path).unwrap();
            // Put the table back in the old shape: the old CHECK, and an extra index the rebuild must keep.
            let ddl:String=c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'",[],|r|r.get(0)).unwrap();
            assert!(ddl.contains("'accept_edits'"),"a fresh database already has the new check");
            let old=ddl.replace(AGENT_MODE_CHECK_NEW,AGENT_MODE_CHECK_OLD);let start=old.find('(').unwrap();
            let indexes:Vec<String>={let mut q=c.prepare("SELECT sql FROM sqlite_master WHERE type='index' AND tbl_name='agents' AND sql IS NOT NULL").unwrap();let rows=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();rows};
            c.pragma_update(None,"foreign_keys","OFF").unwrap();
            c.execute_batch(&format!("CREATE TABLE agents_old {}; INSERT INTO agents_old SELECT * FROM agents; DROP TABLE agents; ALTER TABLE agents_old RENAME TO agents; CREATE INDEX idx_agents_probe ON agents(name_key);",&old[start..])).unwrap();
            for sql in &indexes{c.execute_batch(sql).unwrap();}
            assert!(!c.query_row::<String,_,_>("SELECT sql FROM sqlite_master WHERE name='agents'",[],|r|r.get(0)).unwrap().contains("'accept_edits'"));
            assert!(c.execute("UPDATE agents SET approval_mode='accept_edits' WHERE id=?1",[&agent_id]).is_err(),"the old shape refuses the new mode");
            columns_before=c.prepare("SELECT name FROM pragma_table_info('agents') ORDER BY cid").unwrap().query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
        }
        let rows_before={let c=Connection::open(&path).unwrap();c.query_row("SELECT count(*) FROM agents",[],|r|r.get::<_,i64>(0)).unwrap()};
        let backups=|d:&Path|fs::read_dir(d.join("backups")).map(|r|r.count()).unwrap_or(0);let backups_before=backups(&dir);
        {let db=Storage::open(&path).unwrap();
            assert!(backups(&dir)>backups_before,"the rebuild takes a verified backup first");
            let kept=db.agent_get(&agent_id).unwrap();assert_eq!(kept["approvalMode"],"bypass");assert_eq!(kept["instructions"],"stay");
            let (updated,_)=db.agent_update(&agent_id,&json!({"approvalMode":"accept_edits"})).unwrap();assert_eq!(updated["approvalMode"],"accept_edits");
            assert!(db.agent_create(&json!({"name":"Fresh","runtimeId":"rt-ae","approvalMode":"accept_edits"})).is_ok());
            assert_eq!(db.session_detail("s-ae").unwrap()["agentId"],json!(agent_id));
            db.set_setting("permissions.default_mode",&json!("accept_edits")).unwrap();assert_eq!(db.default_approval_mode().unwrap(),"accept_edits");}
        {let c=Connection::open(&path).unwrap();
            assert_eq!(c.query_row("SELECT count(*) FROM agents",[],|r|r.get::<_,i64>(0)).unwrap(),rows_before+1);
            let columns_after=c.prepare("SELECT name FROM pragma_table_info('agents') ORDER BY cid").unwrap().query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();assert_eq!(columns_after,columns_before);
            assert_eq!(c.query_row("SELECT count(*) FROM sqlite_master WHERE name='idx_agents_probe'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
            assert_eq!(c.query_row("SELECT count(*) FROM pragma_foreign_key_check",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            assert_eq!(c.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0)).unwrap(),"ok");
            assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),12);}
        let after_first=backups(&dir);drop(Storage::open(&path).unwrap());assert_eq!(backups(&dir),after_first,"a current database is not rebuilt or backed up again");
        let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn project_overrides_column_is_added_to_an_old_database_and_defaults_cleanly(){
        let dir=std::env::temp_dir().join(format!("retinue-overrides-col-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");
        let id;
        {let db=Storage::open(&path).unwrap();let (project,_)=db.project_create("Old",Some("C:/old")).unwrap();id=project["id"].as_str().unwrap().to_owned();}
        {let c=Connection::open(&path).unwrap();c.execute_batch("ALTER TABLE projects DROP COLUMN overrides_json;").unwrap();}
        {let db=Storage::open(&path).unwrap();let project=db.project_get(&id).unwrap();assert_eq!(project["name"],"Old");assert_eq!(project["overrides"],json!({"models":{},"approvalMode":null,"setupScript":null,"copyFiles":[],"initSubmodules":false}));
            let (updated,_)=db.project_update_with_overrides(&id,&json!({}),Some(&json!({"setupScript":"echo hi","models":{"codex":"m"}}))).unwrap();assert_eq!(updated["overrides"]["setupScript"],"echo hi");
            // A damaged cell reads back as the defaults rather than failing the project list.
            db.conn.lock().unwrap().execute("UPDATE projects SET overrides_json='not json'",[]).unwrap();assert_eq!(db.project_get(&id).unwrap()["overrides"],json!({"models":{},"approvalMode":null,"setupScript":null,"copyFiles":[],"initSubmodules":false}));}
        let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn old_projects_read_as_no_copy_and_no_submodules(){
        let dir=std::env::temp_dir().join(format!("retinue-overrides-old-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");
        let id;
        {let db=Storage::open(&path).unwrap();
            id=db.project_create("Older",Some("C:/older")).unwrap().0["id"].as_str().unwrap().to_owned();
            // Exactly what a Phase 1 row holds: the three keys it knew about.
            db.conn.lock().unwrap().execute("UPDATE projects SET overrides_json=?2 WHERE id=?1",rusqlite::params![id,"{\"models\":{},\"approvalMode\":null,\"setupScript\":null}"]).unwrap();
            let project=db.project_get(&id).unwrap();
            assert_eq!(project["overrides"]["copyFiles"],json!([]),"a project with no copy files reads as an empty list");
            assert_eq!(project["overrides"]["initSubmodules"],json!(false),"and no submodule setup");
            assert_eq!(db.project_list().unwrap()[0]["overrides"]["copyFiles"],json!([]),"the list carries the same defaults");}
        {let db=Storage::open(&path).unwrap();
            // A new value round-trips; the whole set is validated every time.
            let (updated,_)=db.project_update_with_overrides(&id,&json!({}),Some(&json!({"copyFiles":["note.txt","docs/readme.md"],"initSubmodules":true}))).unwrap();
            assert_eq!(updated["overrides"]["copyFiles"],json!(["note.txt","docs/readme.md"]));
            assert_eq!(updated["overrides"]["initSubmodules"],json!(true));
            for bad in [json!({"copyFiles":"note.txt"}), json!({"copyFiles":[1]}), json!({"copyFiles":["../note.txt"]}), json!({"copyFiles":["C:/note.txt"]}), json!({"copyFiles":["/note.txt"]}), json!({"copyFiles":["note*"]}), json!({"copyFiles":[""]}), json!({"copyFiles":[&"a".repeat(261)]}), json!({"copyFiles":vec!["a.txt";51]}), json!({"initSubmodules":"yes"}), json!({"initSubmodules":1})] {
                assert!(db.project_update_with_overrides(&id,&json!({}),Some(&bad)).is_err(),"{bad}");
            }
            assert_eq!(db.project_get(&id).unwrap()["overrides"]["copyFiles"],json!(["note.txt","docs/readme.md"]),"a refused write changes nothing");}
        let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn lane_presets_are_validated_and_normalised(){
        // The shapes the daemon stores: an employee lane, a model lane with and
        // without an effort, and an empty list (back to no lanes).
        for good in [
            json!({"version":1,"lanes":[{"id":"research","label":"Research","agentId":"ag_grey"}]}),
            json!({"version":1,"lanes":[{"id":"implementation","label":"Implementation","runtimeId":"rt_codex","provider":"codex","model":"gpt-6-luna","thinking":"high"}]}),
            json!({"version":1,"lanes":[{"id":"docs","label":"Docs","runtimeId":"rt_c","provider":"claude","model":"claude-sonnet-5-5"}]}),
            json!({"version":1,"lanes":[]}),
        ] { assert!(validate_lanes(&good).is_ok(),"{good}"); }
        assert_eq!(
            validate_lanes(&json!({"version":1,"lanes":[{"id":"research","label":"Research","agentId":"ag_grey"}]})).unwrap(),
            json!({"version":1,"lanes":[{"id":"research","label":"Research","agentId":"ag_grey","runtimeId":null,"provider":null,"model":null,"thinking":null}]}),
            "the stored shape carries every key, null where the lane says nothing",
        );
        for bad in [
            json!({"version":2,"lanes":[]}),                                                    // wrong version
            json!({"lanes":[]}),                                                                // version missing
            json!({"version":1}),                                                               // lanes missing
            json!({"version":1,"lanes":{}}),                                                    // lanes not a list
            json!({"version":1,"lanes":[{"id":"Implementation","label":"I","agentId":"a"}]}),   // id charset
            json!({"version":1,"lanes":[{"id":"two words","label":"I","agentId":"a"}]}),
            json!({"version":1,"lanes":[{"id":"a","label":"I","agentId":"x"},{"id":"a","label":"J","agentId":"y"}]}), // duplicate id
            json!({"version":1,"lanes":[{"id":"a","label":"I"}]}),                              // neither agent nor model
            json!({"version":1,"lanes":[{"id":"a","label":"I","agentId":"x","model":"m"}]}),    // both
            json!({"version":1,"lanes":[{"id":"a","label":"I","agentId":"x","thinking":"high"}]}), // effort on an employee lane
            json!({"version":1,"lanes":[{"id":"a","label":"I","runtimeId":"rt","provider":"codex"}]}), // no model
            json!({"version":1,"lanes":[{"id":"a","label":"I","runtimeId":"rt","provider":"Codex","model":"m"}]}), // provider charset
            json!({"version":1,"lanes":vec![json!({"id":"lane","label":"L","agentId":"a"});21]}), // more than twenty
            json!({"version":1,"lanes":[{"id":"a","label":"","agentId":"x"}]}),                  // empty label
            json!({"version":1,"lanes":[],"extra":true}),                                        // unknown key
        ] { assert!(validate_lanes(&bad).is_err(),"{bad}"); }
    }
    #[test]
    fn project_lane_presets_are_stored_only_and_survive_a_settings_save(){
        let db=Storage::open_in_memory().unwrap();
        let id=db.project_create("Lanes",Some("C:/lanes")).unwrap().0["id"].as_str().unwrap().to_owned();
        let lanes=json!({"version":1,"lanes":[{"id":"backend","label":"Backend","agentId":"ag_ada"}]});
        let (updated,_)=db.project_set_lanes(&id,Some(&lanes)).unwrap();
        assert_eq!(updated["overrides"]["lanes"]["lanes"][0]["id"],"backend");
        assert!(validate_project_overrides(&updated["overrides"]).is_err(),"project.update refuses the stored key");
        // A settings save keeps the project's lanes exactly as stored, and writes its own keys.
        let (saved,_)=db.project_update_with_overrides(&id,&json!({}),Some(&json!({"models":{"codex":"gpt-6-luna"}}))).unwrap();
        assert_eq!(saved["overrides"]["lanes"]["lanes"][0]["id"],"backend","a settings save never clears the lanes");
        assert_eq!(saved["overrides"]["models"]["codex"],"gpt-6-luna");
        // Clearing goes back to the global list, and a bad list is refused.
        let (cleared,_)=db.project_set_lanes(&id,None).unwrap();
        assert!(cleared["overrides"].get("lanes").is_none());
        assert!(db.project_set_lanes(&id,Some(&json!({"version":1,"lanes":[{"id":"A","label":"x","agentId":"a"}]}))).is_err());
    }
    #[test]
    fn an_assignment_records_its_lane_what_ran_and_the_child_reply(){
        let db=Storage::open_in_memory().unwrap();
        db.create_session_for_agent("d-origin","rt","codex",".","Origin",None).unwrap();
        db.create_session_for_agent("d-side","rt","codex",".","Side",None).unwrap();
        let input=json!({"originSessionId":"d-origin","sideSessionId":"d-side","fromAgentId":"a","targetAgentId":"b","topic":"Work","briefPreview":"Do it","workspacePath":".","role":"backend","provider":"codex","model":"gpt-6-luna","thinking":"high"});
        let (row,created)=db.delegation_create(&input).unwrap();
        assert!(created);
        assert_eq!(row["role"],"backend");
        assert_eq!(row["provider"],"codex");
        assert_eq!(row["model"],"gpt-6-luna");
        assert_eq!(row["thinking"],"high");
        assert_eq!(row["replyPreview"],Value::Null,"a live row has no reply to show");
        let done=db.delegation_mark_terminal(row["id"].as_str().unwrap(),"completed",None,Some("  Done.\n\nThe parser passes.  ")).unwrap();
        assert_eq!(done["replyPreview"],"Done. The parser passes.","one line, trimmed");
        let second=db.delegation_create(&json!({"originSessionId":"d-origin","sideSessionId":"d-side","fromAgentId":"a","targetAgentId":"b","topic":"Long","briefPreview":"Go","workspacePath":"."})).unwrap().0;
        let long="x".repeat(400);
        let cut=db.delegation_mark_terminal(second["id"].as_str().unwrap(),"completed",None,Some(&long)).unwrap();
        assert_eq!(cut["replyPreview"].as_str().unwrap().chars().count(),280,"a long reply is cut");
        // A lane id is never prose: a bad one is refused before any row exists.
        let mut bad=input.clone(); bad["role"]=json!("Backend Work");
        assert!(matches!(db.delegation_create(&bad),Err(StorageError::InvalidAgent)));
    }
    #[test]
    fn an_unrecognised_agents_check_does_not_block_opening(){
        let dir=std::env::temp_dir().join(format!("retinue-odd-check-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");
        let agent_id;
        {let db=Storage::open(&path).unwrap();db.upsert_runtime(&json!({"id":"rt-odd","provider":"codex"})).unwrap();agent_id=db.agent_create(&json!({"name":"Odd","runtimeId":"rt-odd"})).unwrap().0["id"].as_str().unwrap().to_owned();}
        let odd="approval_mode IN ('ask','auto','bypass','plan')";
        {let c=Connection::open(&path).unwrap();
            let ddl:String=c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'",[],|r|r.get(0)).unwrap();
            let changed=ddl.replace(AGENT_MODE_CHECK_NEW,odd);let start=changed.find('(').unwrap();
            let indexes:Vec<String>={let mut q=c.prepare("SELECT sql FROM sqlite_master WHERE type='index' AND tbl_name='agents' AND sql IS NOT NULL").unwrap();let rows=q.query_map([],|r|r.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();rows};
            c.pragma_update(None,"foreign_keys","OFF").unwrap();
            c.execute_batch(&format!("CREATE TABLE agents_odd {}; INSERT INTO agents_odd SELECT * FROM agents; DROP TABLE agents; ALTER TABLE agents_odd RENAME TO agents;",&changed[start..])).unwrap();
            for sql in &indexes{c.execute_batch(sql).unwrap();}}
        for _ in 0..2{
            let db=Storage::open(&path).expect("an unrecognised check must not stop the database opening");
            assert_eq!(db.agent_get(&agent_id).unwrap()["name"],"Odd");
            assert!(db.agent_update(&agent_id,&json!({"approvalMode":"accept_edits"})).is_err(),"only saving the new mode fails");
            assert!(db.agent_update(&agent_id,&json!({"approvalMode":"auto"})).is_ok());
            let ddl:String=db.conn.lock().unwrap().query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='agents'",[],|r|r.get(0)).unwrap();
            assert!(ddl.contains(odd)&&!ddl.contains("'accept_edits'"),"the table was left alone");
        }
        let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn automatic_permission_resolution_is_conditional_and_persists_policy_source(){
        let db=Storage::open_in_memory().unwrap();assert_eq!(db.default_approval_mode().unwrap(),"ask");assert!(matches!(db.set_setting("permissions.default_mode",&json!("yolo")),Err(StorageError::InvalidAgent)));db.upsert_runtime(&json!({"id":"rt-policy","provider":"codex"})).unwrap();db.create_session_for_agent("s-policy","rt-policy","codex",".","Policy",None).unwrap();db.insert_permission("p-policy","s-policy","provider-request","Check",None,&["allow".into(),"deny".into()],&json!({}),&json!({})).unwrap();assert_eq!(db.begin_permission_reply("p-policy","allow").unwrap().unwrap().1,"provider-request");db.finish_permission_policy_reply("p-policy",true,"policy:auto","allow").unwrap();assert_eq!(db.permission_resolved_by("p-policy").unwrap().as_deref(),Some("policy:auto"));assert!(db.begin_permission_reply("p-policy","allow").unwrap().is_none());
    }
    #[test]
    fn migration_5_backup_failure_keeps_v4_schema_untouched(){
        let dir=std::env::temp_dir().join(format!("retinue-v5-backup-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("db.sqlite");drop(Storage::open(&path).unwrap());
        {let c=Connection::open(&path).unwrap();remove_session_controls_migration(&c);c.execute_batch("DELETE FROM schema_migrations WHERE version=5; PRAGMA user_version=4; ALTER TABLE turns DROP COLUMN failure_class; ALTER TABLE turns DROP COLUMN started_at;").unwrap();}
        let before=Connection::open(&path).unwrap().query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap();fs::remove_dir_all(dir.join("backups")).unwrap();fs::write(dir.join("backups"),b"not a directory").unwrap();assert!(Storage::open(&path).is_err());let c=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(c.query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap(),before);assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),4);assert_eq!(c.query_row("SELECT MAX(version) FROM schema_migrations",[],|r|r.get::<_,i64>(0)).unwrap(),4);assert!(c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='approval_mode')",[],|r|r.get::<_,bool>(0)).unwrap());drop(c);let _=fs::remove_dir_all(dir);
    }
    fn v1_fixture() -> (PathBuf,PathBuf) {
        let dir=std::env::temp_dir().join(format!("retinue-phase2a-{}",Uuid::new_v4()));fs::create_dir_all(&dir).unwrap();let path=dir.join("retinue.db");drop(Storage::open(&path).unwrap());
        let c=Connection::open(&path).unwrap();c.pragma_update(None,"foreign_keys","OFF").unwrap();remove_session_controls_migration(&c);c.execute_batch("DELETE FROM schema_migrations WHERE version=5; PRAGMA user_version=4; ALTER TABLE turns DROP COLUMN failure_class; ALTER TABLE turns DROP COLUMN started_at; DELETE FROM schema_migrations WHERE version=4; PRAGMA user_version=3; ALTER TABLE agents DROP COLUMN approval_mode; ALTER TABLE permission_requests DROP COLUMN resolved_by; DELETE FROM settings WHERE key='permissions.default_mode'; DROP INDEX idx_usage_provider_update; DROP INDEX idx_usage_exec_snapshot; DROP INDEX idx_active_reservations_session; DROP INDEX idx_active_reservations_agent; DROP INDEX idx_exec_snapshots_session_time; DROP INDEX idx_exec_snapshots_agent_time; DROP INDEX idx_exec_snapshots_runtime_time; DROP TABLE active_turn_reservations; DROP TABLE exec_snapshots; ALTER TABLE sessions DROP COLUMN first_exec_snapshot_id; ALTER TABLE sessions DROP COLUMN latest_exec_snapshot_id; ALTER TABLE sessions DROP COLUMN claude_instruction_sha256; ALTER TABLE sessions DROP COLUMN codex_thread_instruction_sha256; ALTER TABLE sessions DROP COLUMN opencode_cost_total; ALTER TABLE usage_events DROP COLUMN exec_snapshot_id; ALTER TABLE usage_events DROP COLUMN provider_update_id; ALTER TABLE usage_events DROP COLUMN usage_status; ALTER TABLE usage_events DROP COLUMN context_used; ALTER TABLE usage_events DROP COLUMN context_size; ALTER TABLE usage_events DROP COLUMN reported_cost_decimal; DELETE FROM app_events WHERE event_type='settings.changed'; DELETE FROM settings WHERE key LIKE 'exec_gate.%'; DELETE FROM schema_migrations WHERE version=3; PRAGMA user_version=2; DROP INDEX idx_sessions_agent_updated; DROP INDEX idx_usage_agent_time; DROP INDEX idx_agents_active_name; DROP INDEX idx_agents_active_runtime_order; DROP INDEX idx_agents_runtime_archived_order; ALTER TABLE sessions DROP COLUMN agent_id; ALTER TABLE usage_events DROP COLUMN agent_id; DROP TABLE agents; DELETE FROM schema_migrations WHERE version=2; PRAGMA user_version=0;").unwrap();
        c.execute_batch("DELETE FROM schema_migrations WHERE version IN (7,8,9); INSERT INTO runtimes(id,host_id,provider,protocol,executable,status,data) VALUES('rt-a','h','codex','codex_app_server','codex','online','{}'),('rt-b','h','claude','claude_stream','claude','offline','{}'); INSERT INTO sessions(id,runtime_id,provider,project_path,title,state,created_at,updated_at) VALUES('s-a','rt-a','codex','C:/a','A','idle','2026-01-02T00:00:00.000Z','2026-01-03T00:00:00.000Z'),('s-missing','rt-missing','other','C:/b','B','idle','2026-01-02T00:00:00.000Z','2026-01-03T00:00:00.000Z'); INSERT INTO usage_events(id,runtime_id,session_id,provider,timestamp,source,raw) VALUES('u-a','rt-a','s-a','codex','2026-01-03T00:00:00.000Z','stream','{}'),('u-missing','rt-missing','absent','other','2026-01-03T00:00:00.000Z','stream','{}');").unwrap();drop(c);let _=fs::remove_dir_all(dir.join("backups"));(dir,path)
    }
    fn v2_fixture()->(PathBuf,PathBuf){
        let(dir,path)=v1_fixture();drop(Storage::open(&path).unwrap());
        let c=Connection::open(&path).unwrap();c.pragma_update(None,"foreign_keys","OFF").unwrap();
        remove_session_controls_migration(&c);
        c.execute_batch("DELETE FROM schema_migrations WHERE version=5; PRAGMA user_version=4; ALTER TABLE turns DROP COLUMN failure_class; ALTER TABLE turns DROP COLUMN started_at; DELETE FROM schema_migrations WHERE version=4; PRAGMA user_version=3; ALTER TABLE agents DROP COLUMN approval_mode; ALTER TABLE permission_requests DROP COLUMN resolved_by; DELETE FROM settings WHERE key='permissions.default_mode'; DROP INDEX idx_usage_provider_update; DROP INDEX idx_usage_exec_snapshot; DROP INDEX idx_active_reservations_session; DROP INDEX idx_active_reservations_agent; DROP INDEX idx_exec_snapshots_session_time; DROP INDEX idx_exec_snapshots_agent_time; DROP INDEX idx_exec_snapshots_runtime_time; DROP TABLE active_turn_reservations; DROP TABLE exec_snapshots; ALTER TABLE sessions DROP COLUMN first_exec_snapshot_id; ALTER TABLE sessions DROP COLUMN latest_exec_snapshot_id; ALTER TABLE sessions DROP COLUMN claude_instruction_sha256; ALTER TABLE sessions DROP COLUMN codex_thread_instruction_sha256; ALTER TABLE sessions DROP COLUMN opencode_cost_total; ALTER TABLE usage_events DROP COLUMN exec_snapshot_id; ALTER TABLE usage_events DROP COLUMN provider_update_id; ALTER TABLE usage_events DROP COLUMN usage_status; ALTER TABLE usage_events DROP COLUMN context_used; ALTER TABLE usage_events DROP COLUMN context_size; ALTER TABLE usage_events DROP COLUMN reported_cost_decimal; DELETE FROM app_events WHERE event_type='settings.changed'; DELETE FROM settings WHERE key LIKE 'exec_gate.%'; DELETE FROM schema_migrations WHERE version=3; PRAGMA user_version=2;").unwrap();
        c.execute("INSERT INTO settings(key,value) VALUES('exec_gate.codex.model','false')",[]).unwrap();drop(c);let _=fs::remove_dir_all(dir.join("backups"));(dir,path)
    }
    #[test]
    fn migrations_create_idempotent_database_and_events_replay() {
        let db = Storage::open_in_memory().unwrap();
        db.push_event("x", &json!({"n":1})).unwrap();
        let ev = db.replay_events(0, 20).unwrap();
        assert!(ev.iter().any(|e|e["type"]=="x"));
        assert_eq!(db.snapshot().unwrap()["sequence"], ev.last().unwrap()["sequence"]);
    }
    #[test]
    fn restart_recovery_keeps_native_resume_identity_and_expires_approvals() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("s", "rt", "codex", "C:/repo", "restart test")
            .unwrap();
        db.set_session_provider_id("s", "thread-native", true)
            .unwrap();
        db.create_turn("t", "s").unwrap();
        db.update_session_state("s", "working").unwrap();
        db.conn.lock().unwrap().execute(
            "INSERT INTO budget_reservations(id,policy_id,turn_id,amount,status,created_at) VALUES('legacy-reservation','legacy-policy','t',5,'active',?1)",
            [Utc::now().to_rfc3339()],
        ).unwrap();
        db.append_message("s", "t", "user", "keep this prompt")
            .unwrap();
        db.insert_permission(
            "p",
            "s",
            "request",
            "Run command",
            Some("command"),
            &["allow_once".into(), "deny".into()],
            &json!({}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(db.recover_after_restart().unwrap(), vec!["s"]);
        let detail = db.session_detail("s").unwrap();
        assert_eq!(detail["state"], "offline");
        assert_eq!(detail["providerSessionId"], "thread-native");
        assert_eq!(detail["resumable"], true);
        assert_eq!(detail["messages"][0]["content"], "keep this prompt");
        assert_eq!(detail["turns"][0]["state"], "error");
        let reservation = db.conn.lock().unwrap().query_row(
            "SELECT status,amount FROM budget_reservations WHERE id='legacy-reservation'",
            [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        ).unwrap();
        assert_eq!(reservation, ("active".into(), 5));
        assert!(db.snapshot().unwrap()["permissions"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    #[test]
    fn budget_reservations_are_atomic_and_enforce_limit() {
        let db = Storage::open_in_memory().unwrap();
        assert!(db.reserve_budget("p", "t1", 7, 10).unwrap());
        assert!(!db.reserve_budget("p", "t2", 4, 10).unwrap());
    }

    #[test]
    fn budget_admission_uses_metric_specific_known_demands_atomically() {
        let db = Storage::open_in_memory().unwrap();
        db.save_budget(&json!({"id":"tokens","scopeType":"global","period":"day","metric":"tokens","hardLimit":100,"enabled":true})).unwrap();
        db.save_budget(&json!({"id":"estimate","scopeType":"global","period":"day","metric":"estimated_cost_minor","hardLimit":500,"currency":"USD","enabled":true})).unwrap();
        // Unknown price cannot be treated as a zero-cost reservation. Because
        // admission is one transaction, the known token demand is rolled back.
        assert!(!db.reserve_applicable_budgets_with_demands(
            "t1", "s1", "r1", "codex", "C:/repo", &json!({"tokens":20})
        ).unwrap());
        assert_eq!(db.budget_usage("tokens", "day").unwrap(), (0, 0));
        assert!(db.reserve_applicable_budgets_with_demands(
            "t2", "s1", "r1", "codex", "C:/repo", &json!({"tokens":20,"estimated_cost_minor":42})
        ).unwrap());
        assert_eq!(db.budget_usage("tokens", "day").unwrap(), (20, 0));
        assert_eq!(db.budget_usage("estimate", "day").unwrap(), (42, 0));
        db.reconcile_budget_turn_metrics("t2", &json!({"tokens":12,"estimated_cost_minor":17})).unwrap();
        assert_eq!(db.budget_usage("tokens", "day").unwrap(), (0, 12));
        assert_eq!(db.budget_usage("estimate", "day").unwrap(), (0, 17));
    }
    #[test]
    fn archive_preserves_legacy_budget_rows_without_enforcing_them() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-blob","provider":"codex"})).unwrap();
        let gojo = db.agent_create(&json!({"name":"Gojo","runtimeId":"rt-blob"})).unwrap().0;
        let other = db.agent_create(&json!({"name":"Other","runtimeId":"rt-blob"})).unwrap().0;
        let gojo_id = gojo["id"].as_str().unwrap();
        db.create_session_for_agent("s-gojo","rt-blob","codex",".","Gojo",Some(gojo_id)).unwrap();
        db.create_session_for_agent("s-other","rt-blob","codex",".","Other",other["id"].as_str()).unwrap();
        db.create_turn("t-gojo","s-gojo").unwrap();
        db.create_turn("t-other","s-other").unwrap();
        db.save_budget(&json!({"id":"blob-cap","scopeType":"blob","scopeId":gojo_id,"period":"day","metric":"tokens","hardLimit":10,"enabled":true})).unwrap();
        assert!(db.reserve_applicable_budgets("t-gojo","s-gojo","rt-blob","codex",".",6).unwrap());
        assert!(!db.reserve_applicable_budgets("t-gojo-extra","s-gojo","rt-blob","codex",".",5).unwrap());
        assert!(db.reserve_applicable_budgets("t-other","s-other","rt-blob","codex",".",9).unwrap());
        {
            let c = db.conn.lock().unwrap();
            c.execute("INSERT INTO budget_reservations(id,policy_id,turn_id,amount,status,created_at,metric) VALUES('other-agent','blob-cap','t-other',9,'active',?1,'tokens')", [Utc::now().to_rfc3339()]).unwrap();
        }
        db.create_turn("t-gojo-next", "s-gojo").unwrap();
        assert!(db.reserve_applicable_budgets("t-gojo-next","s-gojo","rt-blob","codex",".",4).unwrap());
        let listed = &db.budget_list().unwrap()["policies"][0];
        assert_eq!(listed["scopeType"], "blob");
        assert_eq!(listed["scopeId"], gojo_id);
        assert_eq!(listed["reserved"], 10);
        db.agent_archive(gojo_id).unwrap();
        assert_eq!(db.budget_list().unwrap()["policies"].as_array().unwrap().len(), 1);
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM budget_reservations WHERE policy_id='blob-cap'", [], |r| r.get::<_,i64>(0)).unwrap(), 3);
        assert!(db.save_budget(&json!({"id":"bad","scopeType":"blob","scopeId":gojo_id,"period":"day","metric":"tokens","hardLimit":10})).is_err());
    }
    #[test]
    fn retargeted_budget_policy_drops_old_active_reservations_before_reconcile() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-budget","provider":"codex"})).unwrap();
        let agent = db.agent_create(&json!({"name":"Budget owner","runtimeId":"rt-budget"})).unwrap().0;
        let agent_id = agent["id"].as_str().unwrap();
        db.create_session_for_agent("budget-session","rt-budget","codex",".","Budget owner",Some(agent_id)).unwrap();
        db.create_turn("old-turn","budget-session").unwrap();
        db.save_budget(&json!({"id":"reused-policy","scopeType":"global","period":"day","metric":"tokens","hardLimit":100,"enabled":true})).unwrap();
        assert!(db.reserve_applicable_budgets("old-turn","budget-session","rt-budget","codex",".",60).unwrap());
        db.save_budget(&json!({"id":"reused-policy","scopeType":"blob","scopeId":agent_id,"period":"day","metric":"tokens","hardLimit":10,"enabled":true})).unwrap();
        assert_eq!(db.conn.lock().unwrap().query_row("SELECT count(*) FROM budget_reservations WHERE policy_id='reused-policy'", [], |r| r.get::<_,i64>(0)).unwrap(), 0);
        db.create_turn("new-turn","budget-session").unwrap();
        assert!(db.reserve_applicable_budgets("new-turn","budget-session","rt-budget","codex",".",10).unwrap());
        db.reconcile_budget_turn_metrics("old-turn", &json!({"tokens":99})).unwrap();
        let listed = &db.budget_list().unwrap()["policies"][0];
        assert_eq!(listed["reserved"], 10);
        assert_eq!(listed["consumed"], 0);
    }
    #[test]
    fn turn_budget_totals_report_only_the_latest_turn() {
        let db = Storage::open_in_memory().unwrap();
        db.save_budget(&json!({"id":"turn","scopeType":"global","period":"turn","metric":"tokens","hardLimit":10,"enabled":true})).unwrap();
        assert!(db.reserve_applicable_budgets("turn-a", "s", "rt", "codex", "C:/repo", 7).unwrap());
        db.reconcile_budget_turn_metrics("turn-a", &json!({"tokens":7})).unwrap();
        assert!(db.reserve_applicable_budgets("turn-b", "s", "rt", "codex", "C:/repo", 3).unwrap());

        let policy = &db.budget_list().unwrap()["policies"][0];
        assert_eq!(policy["consumed"], 0);
        assert_eq!(policy["reserved"], 3);
        assert_eq!(policy["remaining"], 7);
    }
    #[test]
    fn multi_policy_budget_admission_rolls_back_and_reconciles() {
        let db = Storage::open_in_memory().unwrap();
        for (id, scope, scope_id, limit) in [
            ("global", "global", Value::Null, 10),
            ("session", "session", json!("s"), 5),
        ] {
            db.save_budget(&json!({"id":id,"scopeType":scope,"scopeId":scope_id,"period":"day","metric":"tokens","hardLimit":limit,"enabled":true})).unwrap();
        }
        assert!(!db
            .reserve_applicable_budgets("blocked", "s", "rt", "codex", "C:/repo", 7)
            .unwrap());
        assert!(db
            .reserve_applicable_budgets("accepted", "s", "rt", "codex", "C:/repo", 5)
            .unwrap());
        db.reconcile_budget_turn("accepted", 3).unwrap();
        assert!(db
            .reserve_applicable_budgets("next", "other-session", "rt", "codex", "C:/repo", 7)
            .unwrap());
        db.release_budget_turn("next").unwrap();
        assert!(db
            .reserve_applicable_budgets("final", "s", "rt", "codex", "C:/repo", 2)
            .unwrap());
    }
    #[test]
    fn racing_persistent_admissions_cannot_double_spend() {
        let db = std::sync::Arc::new(Storage::open_in_memory().unwrap());
        db.save_budget(&json!({"id":"global","scopeType":"global","period":"day","metric":"tokens","hardLimit":10,"enabled":true})).unwrap();
        let workers = (0..20)
            .map(|n| {
                let db = db.clone();
                std::thread::spawn(move || {
                    db.reserve_applicable_budgets(
                        &format!("t{n}"),
                        "s",
                        "rt",
                        "codex",
                        "C:/repo",
                        1,
                    )
                    .unwrap()
                })
            })
            .collect::<Vec<_>>();
        let accepted = workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .filter(|ok| *ok)
            .count();
        assert_eq!(accepted, 10);
    }
    #[test]
    fn agents_reorder_rotate_archive_and_usage_follow_session_owner() {
        let db=Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-agent","provider":"codex","status":"offline"})).unwrap();
        let make=|name:&str|db.agent_create(&json!({"name":name,"runtimeId":"rt-agent","instructions":"private instructions","customEnv":{"TERM":"xterm-256color"}})).unwrap().0;
        let a=make("Alpha");let b=make("Beta");let c=make("Gamma");
        let ids=vec![c["id"].as_str().unwrap().to_owned(),a["id"].as_str().unwrap().to_owned(),b["id"].as_str().unwrap().to_owned()];
        let (swapped,ev)=db.agent_reorder("rt-agent",&ids).unwrap();assert_eq!(swapped.iter().map(|x|x["id"].as_str().unwrap()).collect::<Vec<_>>(),ids.iter().map(String::as_str).collect::<Vec<_>>());assert_eq!(ev.len(),3);
        assert!(matches!(db.agent_reorder("rt-agent",&ids[..2]),Err(StorageError::InvalidAgent)));assert_eq!(db.agent_list(false,Some("rt-agent")).unwrap().iter().map(|x|x["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>(),ids);
        let rotated=vec![ids[1].clone(),ids[2].clone(),ids[0].clone()];let (order,_)=db.agent_reorder("rt-agent",&rotated).unwrap();assert_eq!(order.iter().map(|x|x["id"].as_str().unwrap()).collect::<Vec<_>>(),rotated.iter().map(String::as_str).collect::<Vec<_>>());
        let archived_before=db.agent_get(&rotated[1]).unwrap()["sortOrder"].as_i64().unwrap();let (archived,archive_events)=db.agent_archive(&rotated[1]).unwrap();assert!(archive_events.iter().any(|e|e["payload"]["action"]=="archived"));assert_eq!(archived["sortOrder"],archived_before);
        let active=db.agent_list(false,Some("rt-agent")).unwrap();assert_eq!(active.len(),2);assert_eq!(active[0]["sortOrder"],0);assert_eq!(active[1]["sortOrder"],1);
        assert_eq!(db.agent_list(true,Some("rt-agent")).unwrap().len(),3);
        let picked=db.agent_get(&rotated[0]).unwrap();db.create_session_for_agent("owned","rt-agent","codex","C:/tmp","title",Some(picked["id"].as_str().unwrap())).unwrap();
        db.insert_usage(&json!({"id":"u-owned","runtimeId":"rt-agent","sessionId":"owned","provider":"codex","timestamp":"2026-10-02T00:00:00.000Z","raw":{},"agentId":"wrong"})).unwrap();
        let c=db.conn.lock().unwrap();let attribution:String=c.query_row("SELECT agent_id FROM usage_events WHERE id='u-owned'",[],|r|r.get(0)).unwrap();assert_eq!(attribution,picked["id"]);drop(c);
        let snapshot=db.snapshot().unwrap();assert_eq!(snapshot["agents"].as_array().unwrap().len(),3);let cursor=snapshot["sequence"].as_u64().unwrap();assert!(cursor>0);let replay=db.replay_events(0,100).unwrap();assert!(replay.iter().any(|e|e["type"]=="agent.changed"));let (_,later)=db.agent_update(picked["id"].as_str().unwrap(),&json!({"description":"after snapshot"})).unwrap();assert_eq!(later.len(),1);let after=db.replay_events(cursor,100).unwrap();assert_eq!(after.len(),1);assert_eq!(after[0]["type"],"agent.changed");
        db.upsert_runtime(&json!({"id":"rt-next","provider":"codex"})).unwrap();let(moved,moved_events)=db.agent_update(picked["id"].as_str().unwrap(),&json!({"runtimeId":"rt-next"})).unwrap();assert_eq!(moved["sortOrder"],0);assert!(moved_events.iter().any(|e|e["payload"]["action"]=="updated"));assert_eq!(db.session_detail("owned").unwrap()["runtimeId"],"rt-agent");let remaining=db.agent_list(false,Some("rt-agent")).unwrap();for (index,agent) in remaining.iter().enumerate(){assert_eq!(agent["sortOrder"],index as i64);}
    }
    #[test]
    fn agent_validation_archived_session_noops_and_legacy_null_attribution(){
        let db=Storage::open_in_memory().unwrap();db.upsert_runtime(&json!({"id":"rt","provider":"codex"})).unwrap();db.upsert_runtime(&json!({"id":"other","provider":"claude"})).unwrap();
        let agent=db.agent_create(&json!({"name":"Agent","runtimeId":"rt"})).unwrap().0;let agent_id=agent["id"].as_str().unwrap();let second=db.agent_create(&json!({"name":"Second","runtimeId":"rt"})).unwrap().0;let second_id=second["id"].as_str().unwrap().to_owned();
        db.create_session("legacy","rt","codex",".","legacy").unwrap();db.create_session_for_agent("unassigned","rt","codex",".","unassigned",None).unwrap();
        for id in ["legacy","unassigned"]{assert!(db.session_detail(id).unwrap()["agentId"].is_null());assert!(db.sessions().unwrap().iter().find(|s|s["id"]==id).unwrap()["agentId"].is_null());}
        db.agent_archive(&second_id).unwrap();assert!(matches!(db.create_session_for_agent("archived","rt","codex",".","archived",Some(&second_id)),Err(StorageError::AgentConflict)));
        assert!(matches!(db.create_session_for_agent("mismatch","other","claude",".","mismatch",Some(agent_id)),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.create_session_for_agent("unknown","rt","codex",".","unknown",Some(&Uuid::new_v4().to_string())),Err(StorageError::AgentNotFound)));
        let canonical="123e4567-e89b-12d3-a456-426614174000";let forms=[format!("urn:uuid:{canonical}"),format!("{{{canonical}}}"),canonical.to_ascii_uppercase(),canonical.replace("-","")];for form in forms{assert!(matches!(db.agent_get(&form),Err(StorageError::InvalidAgent)),"accepted noncanonical UUID {form}");}
        db.agent_archive(&second_id).unwrap();let count=||{let c=db.conn.lock().unwrap();c.query_row("SELECT count(*) FROM app_events WHERE event_type='agent.changed'",[],|r|r.get::<_,i64>(0)).unwrap()};let before=count();
        let (_,updated_events)=db.agent_update(agent_id,&json!({"name":agent["name"],"runtimeId":agent["runtimeId"],"description":agent["description"],"instructions":agent["instructions"],"color":agent["color"],"model":agent["model"],"thinking":agent["thinking"],"serviceTier":agent["serviceTier"],"customArgs":agent["customArgs"],"customEnv":agent["customEnv"],"maxConcurrency":agent["maxConcurrency"],"defaultProject":agent["defaultProject"]})).unwrap();assert!(updated_events.is_empty());assert_eq!(count(),before);
        let order=db.agent_list(false,Some("rt")).unwrap().iter().map(|a|a["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();let(_,reorder_events)=db.agent_reorder("rt",&order).unwrap();assert!(reorder_events.is_empty());assert_eq!(count(),before);
        let(_,archive_events)=db.agent_archive(&second_id).unwrap();assert!(archive_events.is_empty());assert_eq!(count(),before);
    }

    #[test]
    fn outfit_storage_defaults_validates_updates_and_survives_snapshot() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-outfit","provider":"codex"})).unwrap();
        let legacy = db.agent_create(&json!({"name":"Legacy","runtimeId":"rt-outfit"})).unwrap().0;
        assert_eq!(legacy["outfit"], "auto");
        let id = legacy["id"].as_str().unwrap();
        for outfit in ["round-glasses", "pumpkin", "bunny-ears"] {
            let (updated, events) = db.agent_update(id, &json!({"outfit":outfit})).unwrap();
            assert_eq!(updated["outfit"], outfit);
            assert_eq!(events.len(), 1);
        }
        assert!(matches!(db.agent_update(id, &json!({"outfit":"unknown-outfit"})), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Invalid","runtimeId":"rt-outfit","outfit":5})), Err(StorageError::InvalidAgent)));
        assert_eq!(db.snapshot().unwrap()["agents"][0]["outfit"], "bunny-ears");
        let c = db.conn.lock().unwrap();
        assert_eq!(c.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 12);
    }

    // FIX44: the snapshot is the one place the UI learns a bot's permission mode,
    // so it must carry it; otherwise a reload shows the global default instead.
    #[test]
    fn snapshot_agents_carry_the_permission_mode_and_its_effective_value() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-perm","provider":"codex"})).unwrap();
        let agent = db.agent_create(&json!({"name":"Perm","runtimeId":"rt-perm"})).unwrap().0;
        let id = agent["id"].as_str().unwrap();
        db.agent_update(id, &json!({"approvalMode":"bypass"})).unwrap();
        let snap = db.snapshot().unwrap();
        let row = &snap["agents"][0];
        assert_eq!(row["approvalMode"], "bypass");
        assert_eq!(row["effectiveApprovalMode"], "bypass");
        // Clearing the bot's own setting falls back to the global default for display.
        db.agent_update(id, &json!({"approvalMode":Value::Null})).unwrap();
        db.set_setting("permissions.default_mode", &json!("auto")).unwrap();
        let row = &db.snapshot().unwrap()["agents"][0].clone();
        assert!(row["approvalMode"].is_null());
        assert_eq!(row["effectiveApprovalMode"], "auto");
    }

    #[test]
    fn outfit_migration_from_six_backs_up_and_defaults_existing_records() {
        let dir = std::env::temp_dir().join(format!("retinue-outfit-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let old = Storage::open_in_memory().unwrap();
        old.upsert_runtime(&json!({"id":"rt-old","provider":"codex"})).unwrap();
        old.agent_create(&json!({"name":"Old","runtimeId":"rt-old"})).unwrap();
        {
            let source = old.conn.lock().unwrap();
            source.execute_batch("PRAGMA foreign_keys=OFF; DROP TABLE IF EXISTS message_reactions; DROP INDEX IF EXISTS idx_messages_session_id_id; ALTER TABLE sessions DROP COLUMN model_lock_json; ALTER TABLE agents DROP COLUMN outfit; DROP TABLE IF EXISTS quota_snapshots; DELETE FROM schema_migrations WHERE version IN (7,8,9,10,11,12); PRAGMA user_version=6; DROP TABLE user_pricing_rules; CREATE TABLE user_pricing_rules(id TEXT PRIMARY KEY,provider TEXT NOT NULL,model TEXT NOT NULL,aliases TEXT NOT NULL,input_rate INTEGER,output_rate INTEGER,cache_read_rate INTEGER,cache_write_rate INTEGER,currency TEXT NOT NULL,effective_from TEXT NOT NULL,effective_to TEXT,source_url TEXT,data TEXT NOT NULL);").unwrap();
            let mut destination = Connection::open(&path).unwrap();
            Backup::new(&source, &mut destination).unwrap().run_to_completion(128, std::time::Duration::from_millis(10), None).unwrap();
        }
        drop(old);
        let backup_dir = dir.join("backups");
        assert!(!backup_dir.exists());
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.agent_list(false, None).unwrap()[0]["outfit"], "auto");
        }
        let after_migration = fs::read_dir(&backup_dir).unwrap().map(|entry| entry.unwrap().path()).collect::<Vec<_>>();
        let v6_database = after_migration.iter().find(|item| item.file_name().unwrap().to_string_lossy().starts_with("retinue-pre-v6-") && item.extension().is_some_and(|extension| extension == "db")).unwrap();
        let v6_stem = v6_database.file_stem().unwrap().to_string_lossy();
        let v6_manifest = backup_dir.join(format!("{v6_stem}.manifest.json"));
        assert!(after_migration.iter().any(|item| item == &v6_manifest));
        let backup_read = Connection::open_with_flags(v6_database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(backup_read.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 6);
        assert_eq!(backup_read.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| row.get::<_, i64>(0)).unwrap(), 6);
        assert!(!backup_read.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit')", [], |row| row.get::<_, bool>(0)).unwrap());
        drop(backup_read);
        let manifest: Value = serde_json::from_slice(&fs::read(&v6_manifest).unwrap()).unwrap();
        assert_eq!(manifest["schemaVersion"], 6);
        assert_eq!(manifest["integrity"], "ok");
        let v7_database = after_migration.iter().find(|item| item.file_name().unwrap().to_string_lossy().starts_with("retinue-pre-v7-") && item.extension().is_some_and(|extension| extension == "db")).unwrap();
        let v7_stem = v7_database.file_stem().unwrap().to_string_lossy();
        let v7_manifest = backup_dir.join(format!("{v7_stem}.manifest.json"));
        assert!(after_migration.iter().any(|item| item == &v7_manifest));
        let backup_v7 = Connection::open_with_flags(v7_database, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(backup_v7.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 7);
        assert_eq!(backup_v7.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| row.get::<_, i64>(0)).unwrap(), 7);
        assert!(backup_v7.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='outfit')", [], |row| row.get::<_, bool>(0)).unwrap());
        assert_eq!(backup_v7.query_row("SELECT type FROM pragma_table_info('user_pricing_rules') WHERE name='input_rate'", [], |row| row.get::<_, String>(0)).unwrap(), "INTEGER");
        drop(backup_v7);
        let manifest: Value = serde_json::from_slice(&fs::read(&v7_manifest).unwrap()).unwrap();
        assert_eq!(manifest["schemaVersion"], 7);
        assert_eq!(manifest["integrity"], "ok");
        let before_reopen = after_migration.iter().map(|item| item.file_name().unwrap().to_string_lossy().into_owned()).collect::<std::collections::BTreeSet<_>>();
        {
            let read = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(read.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 12);
            assert_eq!(read.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| row.get::<_, i64>(0)).unwrap(), 12);
            assert_eq!(read.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| row.get::<_, i64>(0)).unwrap(), 12);
        }
        drop(Storage::open(&path).unwrap());
        let after_reopen = fs::read_dir(&backup_dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(after_reopen, before_reopen);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn v10_model_lock_migration_preserves_sessions_and_accepts_session_lock_updates() {
        let root = std::env::temp_dir().join(format!("retinue-model-lock-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-lock","provider":"codex"})).unwrap();
            db.create_session("s-lock", "rt-lock", "codex", "C:/project", "Saved title").unwrap();
            db.update_session_state("s-lock", "idle").unwrap();
            db.create_turn("t-lock", "s-lock").unwrap();
            db.append_message("s-lock", "t-lock", "user", "saved message").unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("DROP TABLE message_reactions; DROP INDEX idx_messages_session_id_id; ALTER TABLE sessions DROP COLUMN model_lock_json; DELETE FROM schema_migrations WHERE version IN (11,12); PRAGMA user_version=10;").unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.conn.lock().unwrap().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 12);
            let before = db.session_detail("s-lock").unwrap();
            assert_eq!(before["title"], "Saved title");
            assert_eq!(before["messages"][0]["content"], "saved message");
            assert!(before["modelLock"].is_null());
            let lock = json!({"model":"gpt-5.6-luna","thinking":"high"});
            let updated = db.set_session_model_lock("s-lock", &lock).unwrap();
            assert_eq!(updated["modelLock"], lock);
            assert_eq!(db.session_detail("s-lock").unwrap()["modelLock"], lock);
            assert!(db.set_session_model_lock("missing", &lock).is_err());
            assert!(db.set_session_model_lock("s-lock", &json!({"model":12,"thinking":null})).is_err());
        }
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn agent_validation_is_safe_and_duplicate_names_are_conflicts() {
        let db=Storage::open_in_memory().unwrap();db.upsert_runtime(&json!({"id":"rt","provider":"codex"})).unwrap();
        let created=db.agent_create(&json!({"name":" Name ","runtimeId":"rt","color":"#aabbcc"})).unwrap().0;assert_eq!(created["color"],"#AABBCC");
        assert!(matches!(db.agent_create(&json!({"name":"name","runtimeId":"rt"})),Err(StorageError::AgentConflict)));
        let active=db.agent_list(false,None).unwrap().remove(0);db.agent_archive(active["id"].as_str().unwrap()).unwrap();assert!(db.agent_create(&json!({"name":"NAME","runtimeId":"rt"})).is_ok());
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","color":"#abc"})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","customEnv":{"API_TOKEN":"x"}})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","customArgs":["--dangerous"]})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","customEnv":{"LANG":"nul\u{0000}value"}})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","customEnv":{"SAFE_MODE":"yes"}})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"x".repeat(61),"runtimeId":"rt"})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"missing"})),Err(StorageError::AgentNotFound)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","description":"x".repeat(256)})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","instructions":"nul\u{0000}text"})),Err(StorageError::InvalidAgent)));
        assert!(matches!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt","maxConcurrency":51})),Err(StorageError::InvalidAgent)));
    }
    #[test]
    fn runtime_discovery_never_creates_blobs_and_preserves_existing_blobs(){
        let db=Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-claude","provider":"claude"})).unwrap();
        db.upsert_runtime(&json!({"id":"rt-codex","provider":"codex"})).unwrap();
        assert!(db.agent_list(true,None).unwrap().is_empty());
        let gojo=db.agent_create(&json!({"name":"Gojo","runtimeId":"rt-codex"})).unwrap().0;
        db.upsert_runtime(&json!({"id":"rt-codex-2","provider":"codex"})).unwrap();
        assert_eq!(db.agent_list(true,None).unwrap(), vec![gojo]);
    }
    #[test]
    fn v1_migration_backfills_once_creates_verified_backup_and_rolls_back_in_temp_paths(){
        let(dir,path)=v1_fixture();
        let baseline={let db=Storage::open(&path).unwrap();let s= db.sessions().unwrap();assert_eq!(s.len(),2);assert!(s.iter().find(|x|x["id"]=="s-missing").unwrap()["agentId"].is_null());assert_eq!(db.agent_list(true,None).unwrap().len(),2);(db.agent_list(true,None).unwrap(),s)};
        let backup_dir=dir.join("backups");let paths=fs::read_dir(&backup_dir).unwrap().map(|x|x.unwrap().path()).collect::<Vec<_>>();assert_eq!(paths.len(),22);assert_eq!(paths.iter().filter(|x|x.extension().is_some_and(|e|e=="db")).count(),11);assert!(paths.iter().all(|x|!x.file_name().unwrap().to_string_lossy().ends_with("-wal")&&!x.file_name().unwrap().to_string_lossy().ends_with("-shm")));let backup=paths.iter().find(|x|x.extension().is_some_and(|e|e=="db")&&x.file_name().unwrap().to_string_lossy().contains("v1")).unwrap().clone();let manifest_path=paths.iter().find(|x|x.file_name().unwrap().to_string_lossy().ends_with("manifest.json")&&x.file_name().unwrap().to_string_lossy().contains("v1")).unwrap();let manifest:Value=serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();assert_eq!(manifest["integrity"],"ok");assert_eq!(manifest["schemaVersion"],1);assert_eq!(manifest["tableRowCounts"]["sessions"],2);
        {let db=Storage::open(&path).unwrap();assert_eq!(db.agent_list(true,None).unwrap(),baseline.0);assert_eq!(db.sessions().unwrap(),baseline.1);}
        let read=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(read.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),12);assert_eq!(read.query_row("SELECT MAX(version) FROM schema_migrations",[],|r|r.get::<_,i64>(0)).unwrap(),12);assert_eq!(read.query_row("SELECT count(*) FROM usage_events WHERE agent_id IS NOT NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1);assert_eq!(read.query_row("SELECT agent_id FROM usage_events WHERE id='u-a'",[],|r|r.get::<_,Option<String>>(0)).unwrap(),Some(read.query_row("SELECT agent_id FROM sessions WHERE id='s-a'",[],|r|r.get::<_,String>(0)).unwrap()));assert_eq!(read.query_row("SELECT created_at FROM sessions WHERE id='s-a'",[],|r|r.get::<_,String>(0)).unwrap(),"2026-01-02T00:00:00.000Z");assert_eq!(read.query_row("SELECT a.color FROM agents a JOIN runtimes r ON r.id=a.runtime_id WHERE r.provider='codex'",[],|r|r.get::<_,String>(0)).unwrap(),"#82AAFF");assert_eq!(read.query_row("SELECT a.color FROM agents a JOIN runtimes r ON r.id=a.runtime_id WHERE r.provider='claude'",[],|r|r.get::<_,String>(0)).unwrap(),"#F38C6F");for (table,column) in [("sessions","agent_id"),("usage_events","agent_id"),("sessions","first_exec_snapshot_id"),("usage_events","usage_status"),("agents","approval_mode"),("permission_requests","resolved_by"),("sessions","title_override"),("sessions","archived"),("sessions","model_lock_json")] {assert!(read.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info(?1) WHERE name=?2)",params![table,column],|r|r.get::<_,bool>(0)).unwrap());}for index in ["idx_agents_active_name","idx_agents_active_runtime_order","idx_agents_runtime_archived_order","idx_sessions_agent_updated","idx_usage_agent_time","idx_usage_provider_update"]{assert!(read.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)",[index],|r|r.get::<_,bool>(0)).unwrap());}drop(read);
        let failed=restore_verified_backup(&backup,&path,1).unwrap();assert!(failed.exists());let restored=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(restored.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),0);assert_eq!(restored.query_row("SELECT count(*) FROM sessions",[],|r|r.get::<_,i64>(0)).unwrap(),2);assert!(!restored.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='agent_id')",[],|r|r.get::<_,bool>(0)).unwrap());drop(restored);let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn backup_failure_aborts_before_schema_ddl(){
        let(dir,path)=v1_fixture();let before=Connection::open(&path).unwrap().query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap();let blocker=dir.join("backups");fs::write(&blocker,b"not a directory").unwrap();
        assert!(Storage::open(&path).is_err());let c=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(c.query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap(),before);
        assert!(!c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='agent_id')",[],|r|r.get::<_,bool>(0)).unwrap());
        assert_eq!(c.query_row("SELECT MAX(version) FROM schema_migrations",[],|r|r.get::<_,i64>(0)).unwrap(),1);drop(c);let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn opencode_effort_gate_is_opened_once_for_databases_seeded_closed() {
        let db = Storage::open_in_memory().unwrap();
        // A database seeded closed by an older build, before the marker existed.
        {
            let c = db.conn.lock().unwrap();
            c.execute("UPDATE settings SET value='false' WHERE key='exec_gate.opencode.thinking'", []).unwrap();
            c.execute("DELETE FROM settings WHERE key='migration.opencodeEffortGateOpened'", []).unwrap();
            ensure_opencode_effort_gate_open(&c).unwrap();
        }
        assert_eq!(db.settings().unwrap()["exec_gate.opencode.thinking"], true);
        // After the marker, a deliberate operator choice is kept.
        db.set_setting("exec_gate.opencode.thinking", &json!(false)).unwrap();
        {
            let c = db.conn.lock().unwrap();
            ensure_opencode_effort_gate_open(&c).unwrap();
        }
        assert_eq!(db.settings().unwrap()["exec_gate.opencode.thinking"], false);
    }
    #[test]
    fn migration_2_to_3_seeds_gates_preserves_operator_values_and_reopens_without_backup_or_sidecars(){
        let(dir,path)=v2_fixture();
        {let db=Storage::open(&path).unwrap();let settings=db.settings().unwrap();assert_eq!(settings["exec_gate.codex.model"],false);for key in ["exec_gate.claude.model","exec_gate.claude.thinking","exec_gate.claude.instructions","exec_gate.codex.thinking","exec_gate.codex.serviceTier","exec_gate.codex.instructions","exec_gate.opencode.model","exec_gate.opencode.thinking","exec_gate.opencode.instructions"]{assert_eq!(settings[key],true);}}
        let backup_dir=dir.join("backups");let before=fs::read_dir(&backup_dir).unwrap().count();assert_eq!(before,20);
        {let c=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),12);assert_eq!(c.query_row("SELECT MAX(version) FROM schema_migrations",[],|r|r.get::<_,i64>(0)).unwrap(),12);assert_eq!(c.query_row("SELECT COUNT(*) FROM usage_events WHERE usage_status='unreported' AND exec_snapshot_id IS NULL AND provider_update_id IS NULL AND context_used IS NULL AND context_size IS NULL AND reported_cost_decimal IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),2);assert_eq!(c.query_row("SELECT count(*) FROM app_events WHERE event_type='settings.changed'",[],|r|r.get::<_,i64>(0)).unwrap(),10);for (table,column) in [("sessions","claude_instruction_sha256"),("sessions","codex_thread_instruction_sha256"),("sessions","opencode_cost_total"),("usage_events","reported_cost_decimal")] {assert_eq!(c.query_row("SELECT type FROM pragma_table_info(?1) WHERE name=?2",params![table,column],|r|r.get::<_,String>(0)).unwrap(),"TEXT");}assert!(!c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='cumulative_cost_micros')",[],|r|r.get::<_,bool>(0)).unwrap());}
        drop(Storage::open(&path).unwrap());assert_eq!(fs::read_dir(&backup_dir).unwrap().count(),before);
        let c=Connection::open(&path).unwrap();c.pragma_update(None,"foreign_keys","OFF").unwrap();remove_session_controls_migration(&c);c.execute_batch("DELETE FROM schema_migrations WHERE version=5; PRAGMA user_version=4; ALTER TABLE turns DROP COLUMN failure_class; ALTER TABLE turns DROP COLUMN started_at; DELETE FROM schema_migrations WHERE version=4; PRAGMA user_version=3; ALTER TABLE agents DROP COLUMN approval_mode; ALTER TABLE permission_requests DROP COLUMN resolved_by; DELETE FROM settings WHERE key='permissions.default_mode'; DELETE FROM schema_migrations WHERE version=3; PRAGMA user_version=2;").unwrap();drop(c);drop(Storage::open(&path).unwrap());
        let entries=fs::read_dir(&dir).unwrap().map(|e|e.unwrap().file_name().to_string_lossy().to_string()).collect::<Vec<_>>();assert!(entries.iter().all(|n|!n.ends_with("-wal")&&!n.ends_with("-shm")));let backup_entries=fs::read_dir(&backup_dir).unwrap().map(|e|e.unwrap().file_name().to_string_lossy().to_string()).collect::<Vec<_>>();assert!(backup_entries.iter().all(|n|!n.ends_with("-wal")&&!n.ends_with("-shm")));let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn snapshots_keep_only_normalized_option_data_and_link_first_latest_and_usage(){
        let db=Storage::open_in_memory().unwrap();db.create_session("s","rt","codex","C:/repo","Snapshot").unwrap();db.create_turn("t1","s").unwrap();
        let first=db.create_exec_snapshot("s","t1","snap1",&json!({"model":"gpt-6","thinking":"high","serviceTier":"priority","instructions":"do-not-store-this","instructionsPresent":true,"maxConcurrency":3,"customEnvKeys":["LANG"],"customEnv":{"LANG":"private-value"}}),&json!({"model":{"requested":"gpt-6","applied":true}}),&json!({"model":{"evidenceKind":"provider_echo","evidenceValue":"gpt-6"},"raw":"provider-json-must-not-be-here"}),Some("sha256-safe"),&json!({"adapter":"codex","version":"0.1"}),"applied").unwrap();
        let stored=first.to_string();assert!(!stored.contains("do-not-store-this"));assert!(!stored.contains("private-value"));assert!(!stored.contains("provider-json-must-not-be-here"));assert_eq!(first["requested"]["envKeys"][0],"LANG");assert_eq!(first["requested"]["extraArgs"],json!([]));
        db.insert_usage(&json!({"id":"u1","runtimeId":"rt","sessionId":"s","turnId":"t1","provider":"codex","timestamp":"2026-10-02T00:00:00Z","providerUpdateId":"update-1","usageStatus":"reported","contextUsed":12,"contextSize":100,"reportedCostDecimal":"0.000048588","raw":{"private":"raw-provider-data"}})).unwrap();
        let c=db.conn.lock().unwrap();
        // Flat tuple of the queried usage-event columns; a named type would only rename them.
        #[allow(clippy::type_complexity)]
        let row:(Option<String>,Option<String>,String,Option<i64>,Option<i64>,Option<String>,String)=c.query_row("SELECT exec_snapshot_id,provider_update_id,usage_status,context_used,context_size,reported_cost_decimal,raw FROM usage_events WHERE id='u1'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap();assert_eq!(row,(Some("snap1".into()),Some("update-1".into()),"reported".into(),Some(12),Some(100),None,"{}".into()));drop(c);
        db.create_turn("t2","s").unwrap();db.create_exec_snapshot("s","t2","snap2",&json!({"maxConcurrency":1}),&json!({}),&json!({}),None,&json!({}),"runtime_default").unwrap();assert_eq!(db.exec_snapshot_latest("s").unwrap().unwrap()["id"],"snap2");let (items,next)=db.exec_snapshot_list("s",Some("snap1"),10).unwrap();assert_eq!(items.len(),1);assert_eq!(items[0]["id"],"snap2");assert!(next.is_none());db.set_session_exec_snapshot("s","snap2",true).unwrap();let (_,event)=db.update_exec_snapshot_evidence("t2",&json!({"model":{"requested":"gpt-6","applied":true,"evidenceKind":"provider_echo","evidenceValue":"gpt-6"}})).unwrap();assert_eq!(event["type"],"exec.options.changed");let updated=db.exec_snapshot_get("snap2").unwrap().unwrap();assert_eq!(updated["applied"]["model"]["applied"],true);assert_eq!(updated["evidence"]["model"]["kind"],"provider_echo");let c=db.conn.lock().unwrap();let ptrs:(String,String)=c.query_row("SELECT first_exec_snapshot_id,latest_exec_snapshot_id FROM sessions WHERE id='s'",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();assert_eq!(ptrs,("snap1".into(),"snap2".into()));
    }
    #[test]
    fn claude_instruction_baseline_advances_only_after_successful_turn_evidence(){
        let db=Storage::open_in_memory().unwrap();db.create_session("s-instructions","rt","claude",".","instructions").unwrap();assert_eq!(db.claude_instruction_sha256("s-instructions").unwrap(),None);
        db.create_turn("t-success","s-instructions").unwrap();db.create_exec_snapshot("s-instructions","t-success","snap-success",&json!({"instructionsPresent":true}),&json!({}),&json!({}),Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),&json!({}),"partial").unwrap();
        let (_,event)=db.update_exec_snapshot_evidence("t-success",&json!({"instructions":{"requested":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","applied":true,"evidenceKind":"successful_turn","evidenceValue":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}})).unwrap();assert!(!event.to_string().contains("instruction text"));assert!(!event.to_string().contains("secret"));
        assert_eq!(db.claude_instruction_sha256("s-instructions").unwrap().as_deref(),Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        db.create_turn("t-failed","s-instructions").unwrap();db.create_exec_snapshot("s-instructions","t-failed","snap-failed",&json!({"instructionsPresent":true}),&json!({}),&json!({}),Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),&json!({}),"partial").unwrap();
        db.update_exec_snapshot_evidence("t-failed",&json!({"instructions":{"requested":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","applied":null,"evidenceKind":"none","reason":"failed_turn"}})).unwrap();
        assert_eq!(db.claude_instruction_sha256("s-instructions").unwrap().as_deref(),Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
        db.create_turn("t-empty","s-instructions").unwrap();db.create_exec_snapshot("s-instructions","t-empty","snap-empty",&json!({"instructionsPresent":false}),&json!({}),&json!({}),None,&json!({}),"runtime_default").unwrap();
        db.update_exec_snapshot_evidence("t-empty",&json!({"instructions":{"requested":null,"applied":true,"evidenceKind":"successful_turn","evidenceValue":null}})).unwrap();
        assert_eq!(db.claude_instruction_sha256("s-instructions").unwrap(),None);
        db.create_session("s-codex-instructions","rt","codex",".","codex").unwrap();db.create_turn("t-codex","s-codex-instructions").unwrap();db.create_exec_snapshot("s-codex-instructions","t-codex","snap-codex",&json!({}),&json!({}),&json!({}),Some("cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"),&json!({}),"partial").unwrap();db.update_exec_snapshot_evidence("t-codex",&json!({"instructions":{"applied":true}})).unwrap();assert_eq!(db.claude_instruction_sha256("s-codex-instructions").unwrap(),None);assert_eq!(db.codex_thread_instruction_sha256("s-codex-instructions").unwrap().as_deref(),Some("cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"));
    }
    #[test]
    fn codex_thread_instruction_hash_advances_only_with_provider_echo_evidence(){
        let db=Storage::open_in_memory().unwrap();
        db.create_session("s-codex-echo","rt","codex",".","codex").unwrap();
        let first="a".repeat(64);let second="b".repeat(64);let third="c".repeat(64);
        // First write on a new thread keeps the COALESCE path.
        db.create_turn("e1","s-codex-echo").unwrap();
        db.create_exec_snapshot("s-codex-echo","e1","se1",&json!({}),&json!({}),&json!({}),Some(first.as_str()),&json!({}),"partial").unwrap();
        db.update_exec_snapshot_evidence("e1",&json!({"instructions":{"applied":true,"evidenceKind":"successful_turn"}})).unwrap();
        assert_eq!(db.codex_thread_instruction_sha256("s-codex-echo").unwrap().as_deref(),Some(first.as_str()));
        // Applied-with-evidence overwrites the stored thread hash.
        db.create_turn("e2","s-codex-echo").unwrap();
        db.create_exec_snapshot("s-codex-echo","e2","se2",&json!({}),&json!({}),&json!({}),Some(second.as_str()),&json!({}),"partial").unwrap();
        db.update_exec_snapshot_evidence("e2",&json!({"instructions":{"applied":true,"evidenceKind":"provider_echo"}})).unwrap();
        assert_eq!(db.codex_thread_instruction_sha256("s-codex-echo").unwrap().as_deref(),Some(second.as_str()));
        // An unverified (resumed) turn never changes it.
        db.create_turn("e3","s-codex-echo").unwrap();
        db.create_exec_snapshot("s-codex-echo","e3","se3",&json!({}),&json!({}),&json!({}),Some(third.as_str()),&json!({}),"partial").unwrap();
        db.update_exec_snapshot_evidence("e3",&json!({"instructions":{"applied":null,"evidenceKind":"none","reason":"instructions_sent_unverified"}})).unwrap();
        assert_eq!(db.codex_thread_instruction_sha256("s-codex-echo").unwrap().as_deref(),Some(second.as_str()));
    }
    #[test]
    fn rejected_turn_writes_error_message_snapshot_and_event_atomically_without_reservation(){
        let db=Storage::open_in_memory().unwrap();db.upsert_runtime(&json!({"id":"rt","provider":"claude"})).unwrap();db.create_session("s","rt","claude",".","test").unwrap();
        let (snapshot,event)=db.reject_exec_turn("s","t","snap","user turn text",&json!({"model":"custom","instructions":"secret instruction text","instructionsPresent":true,"customEnv":{"LANG":"secret env"},"customEnvKeys":["LANG"],"maxConcurrency":1}),&json!({"model":{"applied":false}}),&json!({"raw":"must-not-persist"}),None,&json!({"adapter":"claude"}),&json!({"agentId":null,"runtimeId":"rt","setting":"model","code":"unsupported","reason":"safe"})).unwrap();
        assert_eq!(snapshot["status"],"rejected");assert_eq!(snapshot["requested"]["instructionsPresent"],true);assert!(!snapshot.to_string().contains("secret instruction text"));assert!(!snapshot.to_string().contains("secret env"));assert!(!snapshot.to_string().contains("must-not-persist"));assert_eq!(event["type"],"exec.options.rejected");
        let c=db.conn.lock().unwrap();assert_eq!(c.query_row("SELECT state FROM turns WHERE id='t'",[],|r|r.get::<_,String>(0)).unwrap(),"error");assert_eq!(c.query_row("SELECT content FROM messages WHERE turn_id='t'",[],|r|r.get::<_,String>(0)).unwrap(),"user turn text");assert_eq!(c.query_row("SELECT count(*) FROM active_turn_reservations",[],|r|r.get::<_,i64>(0)).unwrap(),0);assert_eq!(c.query_row("SELECT count(*) FROM app_events WHERE event_type='exec.options.rejected'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    fn exec_gate_setting_audit_is_atomic_and_suppresses_noop_events(){
        let db=Storage::open_in_memory().unwrap();let initial=db.set_setting("exec_gate.codex.model",&json!(false)).unwrap();assert_eq!(initial.len(),1);assert_eq!(initial[0]["type"],"settings.changed");assert_eq!(initial[0]["payload"],json!({"key":"exec_gate.codex.model","enabled":false}));assert!(db.set_setting("exec_gate.codex.model",&json!(false)).unwrap().is_empty());assert!(db.set_setting("ui.theme",&json!("dark")).unwrap().is_empty());assert_eq!(db.replay_events(initial[0]["sequence"].as_u64().unwrap()-1,5).unwrap().len(),1);
    }
    #[test]
    fn context_failure_class_round_trips_in_additive_storage_column() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"runtime","provider":"codex"})).unwrap();
        db.create_session("session", "runtime", "codex", ".", "Context").unwrap();
        db.create_turn("turn", "session").unwrap();
        db.update_turn_outcome("turn", "error", Some("context")).unwrap();
        assert_eq!(db.turn_failure_class("turn").unwrap().as_deref(), Some("context"));
        assert_eq!(analytics_failure_class(Some("context")), "context");
    }
    #[test]
    fn unauthenticated_failure_class_round_trips_in_the_additive_column() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"runtime","provider":"claude"})).unwrap();
        db.create_session("session", "runtime", "claude", ".", "Sign-in").unwrap();
        db.create_turn("turn", "session").unwrap();
        db.update_turn_outcome("turn", "error", Some("unauthenticated")).unwrap();
        assert_eq!(db.turn_failure_class("turn").unwrap().as_deref(), Some("unauthenticated"));
        let detail = db.session_detail("session").unwrap();
        let turn = detail["turns"].as_array().unwrap().iter().find(|turn| turn["id"] == "turn").unwrap().clone();
        assert_eq!(turn["failureClass"], "unauthenticated");
    }

    // Wave 13 lazy loading: recent and busy conversations stay full, older idle ones are partial.
    #[test]
    fn lazy_snapshot_sends_older_idle_conversations_as_partial_summaries() {
        let db = Storage::open_in_memory().unwrap();
        for (id, state) in [("old-idle", "idle"), ("old-busy", "working"), ("newest", "idle")] {
            db.create_session(id, "runtime", "codex", ".", id).unwrap();
            db.update_session_state(id, state).unwrap();
            for n in 0..5 { db.append_message(id, "turn", if n % 2 == 0 { "user" } else { "assistant" }, &format!("{id} message {n}")).unwrap(); }
            db.create_turn(&format!("{id}-turn"), id).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let full = db.snapshot().unwrap();
        assert!(full["sessions"].as_array().unwrap().iter().all(|session| session["partial"].is_null() && session["messages"].as_array().unwrap().len() == 5), "the default snapshot is unchanged");
        let lazy = db.snapshot_with(Some(1)).unwrap();
        let find = |id: &str| lazy["sessions"].as_array().unwrap().iter().find(|session| session["id"] == id).unwrap().clone();
        assert!(find("newest")["partial"].is_null(), "the most recent conversation is full");
        assert!(find("old-busy")["partial"].is_null(), "a working conversation is full whatever its age");
        assert_eq!(find("old-busy")["messages"].as_array().unwrap().len(), 5);
        let partial = find("old-idle");
        assert_eq!(partial["partial"], true);
        assert_eq!(partial["messages"].as_array().unwrap().iter().map(|m| m["content"].as_str().unwrap().to_owned()).collect::<Vec<_>>(), vec!["old-idle message 2", "old-idle message 3", "old-idle message 4"], "the last three, oldest first");
        assert!(partial.get("turns").is_none() && partial.get("tools").is_none() && partial.get("files").is_none());
        assert_eq!(partial["title"], "old-idle");
        assert!(partial.get("link").is_some() && partial.get("projectPath").is_some(), "lists keep what they need");
    }

    #[test]
    fn session_turn_dto_includes_nullable_class_and_safe_failure_message() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("session", "runtime", "codex", ".", "Turn DTO").unwrap();
        db.create_turn("failed", "session").unwrap();
        db.update_turn_outcome("failed", "error", Some("timeout")).unwrap();
        db.push_event("turn.error", &json!({"sessionId":"session","turnId":"failed","detail":"429 rate limit exceeded"})).unwrap();
        db.create_turn("successful", "session").unwrap();
        db.update_turn_outcome("successful", "completed", None).unwrap();
        let turns = db.session_detail("session").unwrap()["turns"].as_array().unwrap().clone();
        let failed = turns.iter().find(|turn| turn["id"] == "failed").unwrap();
        assert_eq!(failed["failureClass"], "timeout");
        assert_eq!(failed["failureMessage"], "The provider stopped making progress before the turn completed.");
        assert_eq!(failed["detail"], "429 rate limit exceeded");
        let successful = turns.iter().find(|turn| turn["id"] == "successful").unwrap();
        assert!(successful["failureClass"].is_null());
        assert!(successful["failureMessage"].is_null());
    }

    #[test]
    fn a_turns_error_detail_is_the_newest_one_and_keeps_its_json_shape() {
        // The detail used to come from a correlated subquery inside the turns
        // statement, which made SQLite scan the whole event log once per turn.
        // It is now one indexed lookup per turn; this pins what it answers.
        let db = Storage::open_in_memory().unwrap();
        db.create_session("detail-session", "runtime", "codex", ".", "Turn detail").unwrap();
        db.create_turn("first-turn", "detail-session").unwrap();
        db.update_turn_outcome("first-turn", "error", Some("provider_error")).unwrap();
        db.push_event("turn.error", &json!({"sessionId":"detail-session","turnId":"first-turn","detail":"first"})).unwrap();
        db.push_event("turn.error", &json!({"sessionId":"detail-session","turnId":"first-turn","detail":"second"})).unwrap();
        db.create_turn("object-turn", "detail-session").unwrap();
        db.push_event("turn.error", &json!({"sessionId":"detail-session","turnId":"object-turn","detail":{"kind":"rate_limit","retryAfter":30}})).unwrap();
        let turns = db.session_detail("detail-session").unwrap()["turns"].as_array().unwrap().clone();
        assert_eq!(turns.iter().find(|turn| turn["id"] == "first-turn").unwrap()["detail"], "second", "the newest error wins");
        assert_eq!(turns.iter().find(|turn| turn["id"] == "object-turn").unwrap()["detail"], json!({"kind":"rate_limit","retryAfter":30}), "a structured detail keeps its shape");
    }

    #[test]
    fn a_turns_plan_round_trips_to_session_detail_and_an_absent_plan_stays_null() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("plan-session", "runtime", "codex", ".", "Plan").unwrap();
        db.create_turn("plan-turn", "plan-session").unwrap();
        let plan = json!({"items":[{"text":"Read the parser","status":"completed"},{"text":"Fix the floats","status":"in_progress"}],"updatedAt":"2026-11-14T10:00:00.000Z"});
        db.merge_turn_data("plan-turn", &json!({"plan":plan})).unwrap();
        // The task list in the turn's own data is the same list `session.get` answers.
        assert_eq!(db.turn_data("plan-turn").unwrap()["plan"], plan);
        assert_eq!(db.session_detail("plan-session").unwrap()["turns"][0]["plan"], plan);
        // Replacing the list replaces it whole; a turn that never had one is null.
        db.merge_turn_data("plan-turn", &json!({"plan":{"items":[{"text":"Fix the floats","status":"completed"}],"updatedAt":"2026-11-14T10:01:00.000Z"}})).unwrap();
        assert_eq!(db.session_detail("plan-session").unwrap()["turns"][0]["plan"]["items"].as_array().unwrap().len(), 1);
        db.create_turn("no-plan-turn", "plan-session").unwrap();
        assert!(db.session_detail("plan-session").unwrap()["turns"][1]["plan"].is_null());
    }

    /// Wave 2 (nod idea 4): the conversation keeps its own plan, and a cleared
    /// one leaves no field on the session DTO.
    #[test]
    fn a_conversations_plan_round_trips_and_clears() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("carry-session", "runtime", "codex", ".", "Carry").unwrap();
        assert!(db.session_plan("carry-session").unwrap().is_none());
        let plan = json!({"items":[{"text":"Read the parser","status":"completed"}],"updatedAt":"2026-11-17T10:00:00.000Z","turnId":"turn-1"});
        db.merge_session_data("carry-session", &json!({"plan":plan})).unwrap();
        assert_eq!(db.session_plan("carry-session").unwrap().unwrap(), plan);
        assert_eq!(db.session_detail("carry-session").unwrap()["plan"], plan);
        // RFC 7396: a null removes the key, so the window sees no plan at all.
        db.merge_session_data("carry-session", &json!({"plan": Value::Null})).unwrap();
        assert!(db.session_plan("carry-session").unwrap().is_none());
        assert!(db.session_detail("carry-session").unwrap().get("plan").is_none());
    }

    /// Wave 2 (nod idea 7): one search, narrowed to a conversation, a project or
    /// a date window, and never widened by a conversation that is archived.
    #[test]
    fn message_search_narrows_by_conversation_project_and_date() {
        let db = Storage::open_in_memory().unwrap();
        let project = db.project_create("Search project", None).unwrap().0;
        let other = db.project_create("Other project", None).unwrap().0;
        db.create_session("search-a", "runtime", "codex", ".", "A").unwrap();
        db.create_session("search-b", "runtime", "codex", ".", "B").unwrap();
        db.merge_session_data("search-a", &json!({"projectId": project["id"]})).unwrap();
        db.merge_session_data("search-b", &json!({"projectId": other["id"]})).unwrap();
        db.append_message("search-a", "", "user", "We keep the retry budget under 30 seconds.").unwrap();
        db.append_message("search-b", "", "user", "The retry budget is unbounded here.").unwrap();
        let all = db.search_messages("retry budget").unwrap();
        assert_eq!(all.len(), 2);
        let one = db.search_messages_scoped("retry budget", MessageSearchScope { session_id: Some("search-a"), ..Default::default() }).unwrap();
        assert_eq!(one.results.len(), 1);
        assert!(!one.truncated);
        assert_eq!(one.results[0]["sessionId"], "search-a");
        let by_project = db.search_messages_scoped("retry budget", MessageSearchScope { project_id: Some(project["id"].as_str().unwrap()), ..Default::default() }).unwrap();
        assert_eq!(by_project.results.len(), 1);
        assert_eq!(by_project.results[0]["sessionId"], "search-a");
        // A limit reports that more matches exist.
        let limited = db.search_messages_scoped("retry budget", MessageSearchScope { limit: Some(1), ..Default::default() }).unwrap();
        assert_eq!((limited.results.len(), limited.truncated), (1, true));
        // A date window, in either direction.
        let now = chrono::Utc::now().to_rfc3339();
        assert_eq!(db.search_messages_scoped("retry budget", MessageSearchScope { from: Some(now.as_str()), ..Default::default() }).unwrap().results.len(), 2);
        let later = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
        assert_eq!(db.search_messages_scoped("retry budget", MessageSearchScope { from: Some(later.as_str()), ..Default::default() }).unwrap().results.len(), 0);
        assert_eq!(db.search_messages_scoped("retry budget", MessageSearchScope { to: Some(later.as_str()), ..Default::default() }).unwrap().results.len(), 2);
        // An archived conversation is never searched.
        db.session_archive("search-a", true).unwrap();
        let after = db.search_messages("retry budget").unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0]["sessionId"], "search-b");
        // Like-pattern characters in the query are escaped, not wildcards.
        assert!(db.search_messages("%").unwrap().is_empty());
    }

    /// Wave 3: a skill a bot learned carries its review state, its bot and the
    /// owner's edit lock, and a database from before wave 3 is rebuilt with its
    /// rows intact so the `agent` source is accepted.
    #[test]
    fn learned_skills_round_trip_and_an_older_pool_is_rebuilt() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-test","provider":"codex","status":"offline"})).unwrap();
        let bot = db.agent_create(&json!({"name":"Learner","runtimeId":"rt-test"})).unwrap().0;
        let bot_id = bot["id"].as_str().unwrap().to_owned();
        let other = db.agent_create(&json!({"name":"Reader","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        let saved = db
            .skills_learned_upsert(&json!({"name":"release-gates","description":"How to check a release.","contentSha256":"a".repeat(64),"fileCount":1,"totalBytes":10,"learnedBy":bot_id}))
            .unwrap();
        assert_eq!(saved["source"], "agent");
        assert_eq!(saved["reviewState"], "pending");
        assert_eq!(saved["learnedBy"], bot_id.as_str());
        assert_eq!(saved["learnedByName"], "Learner");
        assert_eq!(saved["ownerEdited"], false);
        // The same bot may replace its own draft; the row goes back to pending.
        db.skills_learned_approve("release-gates").unwrap();
        let again = db
            .skills_learned_upsert(&json!({"name":"release-gates","description":"How to check a release.","contentSha256":"b".repeat(64),"fileCount":1,"totalBytes":10,"learnedBy":bot_id}))
            .unwrap();
        assert_eq!(again["reviewState"], "pending", "a changed text needs the owner's eye again");
        // Another bot, an owner edit and an imported row are all conflicts.
        assert!(db.skills_learned_upsert(&json!({"name":"release-gates","description":"Mine.","contentSha256":"c".repeat(64),"fileCount":1,"totalBytes":1,"learnedBy":other})).is_err());
        db.skills_learned_owner_edit("release-gates", "The owner's words.", &"d".repeat(64), 12).unwrap();
        let edited = db.skills_get("release-gates").unwrap();
        assert_eq!((edited["ownerEdited"].clone(), edited["reviewState"].clone()), (json!(true), json!("approved")));
        assert!(db.skills_learned_upsert(&json!({"name":"release-gates","description":"Mine now.","contentSha256":"e".repeat(64),"fileCount":1,"totalBytes":1,"learnedBy":bot_id})).is_err());
        // Only learned rows appear in the queue, and only for their bot.
        db.skills_upsert(&json!({"name":"imported","description":"Imported.","source":"folder","contentSha256":"f".repeat(64),"fileCount":1,"totalBytes":4})).unwrap();
        assert_eq!(db.skills_learned_list(None).unwrap().len(), 1);
        assert_eq!(db.skills_learned_list(Some(&other)).unwrap().len(), 0);
        assert_eq!(db.skills_learned_list(Some(&bot_id)).unwrap().len(), 1);
        assert!(db.skills_learned_approve("imported").is_err(), "an imported skill has no review state to approve");
        // The cap counts this bot's rows and never evicts an owner-edited one.
        assert!(db.skills_learned_evictions(&bot_id, 40).unwrap().is_empty());
        assert!(db.skills_learned_evictions(&bot_id, 1).is_err(), "nothing is evictable when the one row is owner-edited");
        db.skills_learned_touch("release-gates").unwrap();
        assert!(db.skills_get("release-gates").unwrap()["usedAt"].is_string());
        db.skills_learned_forget("release-gates").unwrap();
        assert!(db.skills_get("release-gates").is_err());
        assert!(db.skills_learned_forget("imported").is_err(), "only a learned skill can be forgotten this way");

        // An older pool table, without the `agent` source, is rebuilt and keeps
        // its rows.
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE skills(
                name TEXT PRIMARY KEY NOT NULL CHECK(name GLOB '[a-z0-9]*'),
                description TEXT NOT NULL,
                source TEXT NOT NULL CHECK(source IN ('claude','codex','opencode','folder','backup')),
                source_path TEXT,
                content_sha256 TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
                file_count INTEGER NOT NULL,
                total_bytes INTEGER NOT NULL,
                imported_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT INTO skills VALUES('legacy','A legacy skill.','folder',NULL,'a',1,1,10,'2026-11-01T00:00:00.000Z','2026-11-01T00:00:00.000Z');",
        ).unwrap();
        ensure_skills_schema(&conn).unwrap();
        let kept: String = conn.query_row("SELECT description FROM skills WHERE name='legacy'", [], |row| row.get(0)).unwrap();
        assert_eq!(kept, "A legacy skill.", "the rebuild keeps every row");
        let review: String = conn.query_row("SELECT review_state FROM skills WHERE name='legacy'", [], |row| row.get(0)).unwrap();
        assert_eq!(review, "approved", "an older row is an approved skill, not a pending one");
        conn.execute("INSERT INTO skills(name,description,source,content_sha256,file_count,total_bytes,imported_at,updated_at) VALUES('learned','Learned.','agent','b',1,1,'x','x')", []).unwrap();
        assert!(conn.execute("INSERT INTO skills(name,description,source,content_sha256,file_count,total_bytes,imported_at,updated_at) VALUES('bogus','Bogus.','bogus','c',1,1,'x','x')", []).is_err(), "the CHECK still refuses an unknown source");
    }

    #[test]
    fn analytics_output_contains_usage_metrics_without_monetary_fields() {
        let metrics = AnalyticsAccumulator::default();
        let totals = metrics.totals_json();
        assert!(totals.get("cost").is_none());
        assert!(totals.get("unpricedModels").is_none());
    }

    #[test]
    fn provider_session_pointer_clears_only_when_explicitly_requested() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"runtime","provider":"codex"})).unwrap();
        db.create_session("session", "runtime", "codex", ".", "Resume").unwrap();
        db.set_session_provider_id("session", "native-id", true).unwrap();
        assert_eq!(db.session_detail("session").unwrap()["providerSessionId"], "native-id");
        db.clear_session_provider_id("session").unwrap();
        let row = db.session_detail("session").unwrap();
        assert!(row["providerSessionId"].is_null());
        assert_eq!(row["resumable"], false);
    }
    #[test]
    fn v2_backup_failure_and_corrupt_backup_both_fail_before_schema_changes(){
        let(dir,path)=v2_fixture();let before=Connection::open(&path).unwrap().query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap();if dir.join("backups").exists(){fs::remove_dir_all(dir.join("backups")).unwrap();}fs::write(dir.join("backups"),b"cannot create backup directory").unwrap();
        assert!(Storage::open(&path).is_err());let c=Connection::open_with_flags(&path,OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();assert_eq!(c.query_row("PRAGMA schema_version",[],|r|r.get::<_,i64>(0)).unwrap(),before);assert_eq!(c.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),2);assert!(!c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='first_exec_snapshot_id')",[],|r|r.get::<_,bool>(0)).unwrap());drop(c);
        let corrupted=dir.join("corrupt.db");fs::write(&corrupted,b"not a SQLite backup").unwrap();assert!(verify_backup_file(&corrupted,2,&std::collections::BTreeMap::new()).is_err());let _=fs::remove_dir_all(dir);
    }
    #[test]
    fn team_projects_leader_side_sessions_and_questions_round_trip() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-team","provider":"codex"})).unwrap();
        let lead = db.agent_create(&json!({"name":"Lead","runtimeId":"rt-team"})).unwrap().0;
        let mate = db.agent_create(&json!({"name":"Mate","runtimeId":"rt-team"})).unwrap().0;
        let (lead_id, mate_id) = (lead["id"].as_str().unwrap().to_owned(), mate["id"].as_str().unwrap().to_owned());
        assert_eq!(lead["leader"], false);
        assert!(lead["projectId"].is_null());

        assert!(matches!(db.project_create("  ", None), Err(StorageError::InvalidAgent)));
        let (board, events) = db.project_create(" Board ", Some("C:/work/board")).unwrap();
        assert_eq!((board["name"].as_str(), board["path"].as_str(), board["sortOrder"].as_i64()), (Some("Board"), Some("C:/work/board"), Some(0)));
        assert_eq!(events[0]["type"], "project.changed");
        let side = db.project_create("Side", None).unwrap().0;
        assert_eq!(side["sortOrder"], 1);
        let board_id = board["id"].as_str().unwrap().to_owned();
        let renamed = db.project_update(&board_id, &json!({"name":"Board 2","path":null,"collapsed":true})).unwrap().0;
        assert_eq!((renamed["name"].as_str(), renamed["path"].is_null()), (Some("Board 2"), true));
        assert_eq!(db.project_list().unwrap().len(), 2);
        assert!(db.snapshot().unwrap()["projects"].as_array().is_some_and(|projects| projects.len() == 2));

        let placed = db.agent_set_team(&lead_id, &json!({"projectId":board_id,"role":" CTO ","leader":true})).unwrap().0;
        assert_eq!((placed["projectId"].as_str(), placed["role"].as_str(), placed["leader"].as_bool()), (Some(board_id.as_str()), Some("CTO"), Some(true)));
        assert!(matches!(db.agent_set_team(&mate_id, &json!({"projectId":"missing"})), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.agent_set_team(&mate_id, &json!({"role":"x".repeat(41)})), Err(StorageError::InvalidAgent)));
        // Only one leader at a time.
        db.agent_set_team(&mate_id, &json!({"leader":true,"hidden":true})).unwrap();
        assert_eq!(db.leader_agent().unwrap().unwrap()["id"], mate_id.as_str());
        assert_eq!(db.agent_list(false, None).unwrap().iter().filter(|agent| agent["leader"] == true).count(), 1);
        db.agent_set_team(&mate_id, &json!({"leader":false})).unwrap();
        assert!(db.leader_agent().unwrap().is_none());

        // Deleting a project keeps its blobs as casual blobs.
        db.project_delete(&board_id).unwrap();
        assert!(db.agent_list(false, None).unwrap().iter().find(|agent| agent["id"] == lead_id.as_str()).unwrap()["projectId"].is_null());
        assert!(matches!(db.project_delete(&board_id), Err(StorageError::AgentNotFound)));

        db.create_session_for_agent("main", "rt-team", "codex", ".", "Main", Some(&lead_id)).unwrap();
        db.create_session_for_agent("side", "rt-team", "codex", ".", "Side", Some(&mate_id)).unwrap();
        assert_eq!(db.main_session(&mate_id).unwrap().as_deref(), Some("side"));
        let link = json!({"kind":"side","peerAgentId":lead_id,"peerName":"Lead","originSessionId":"main"});
        db.set_session_link("side", &link).unwrap();
        assert!(matches!(db.set_session_link("missing", &link), Err(StorageError::AgentNotFound)));
        assert_eq!(db.side_session(&mate_id, &lead_id).unwrap().as_deref(), Some("side"));
        assert!(db.side_session(&lead_id, &mate_id).unwrap().is_none());
        assert!(db.main_session(&mate_id).unwrap().is_none());
        assert_eq!(db.main_session(&lead_id).unwrap().as_deref(), Some("main"));
        assert_eq!(db.session_detail("side").unwrap()["link"]["originSessionId"], "main");

        db.create_turn("turn", "side").unwrap();
        db.append_message("side", "turn", "thinking", "hidden").unwrap();
        db.append_message("side", "turn", "assistant", "First part").unwrap();
        db.append_message("side", "turn", "assistant", "second part").unwrap();
        assert_eq!(db.turn_reply("side", "turn").unwrap().as_deref(), Some("First part\n\nsecond part"));
        assert!(db.turn_reply("side", "other").unwrap().is_none());

        let questions = json!([{"id":"q1","header":"Scope","question":"Which?","options":[{"label":"A","description":""}],"multiSelect":false,"allowOther":true}]);
        db.insert_question("perm-q", "main", "provider-q", "Questions", &questions, None).unwrap();
        db.insert_question("perm-ghost", "missing", "provider-q", "Questions", &questions, None).unwrap();
        assert_eq!(db.permission_kind("perm-q").unwrap().as_deref(), Some("question"));
        assert!(db.permission_kind("perm-ghost").unwrap().is_none());
        let pending = db.snapshot().unwrap()["permissions"].as_array().unwrap().iter().find(|perm| perm["id"] == "perm-q").cloned().unwrap();
        assert_eq!((pending["kind"].as_str(), pending["questions"][0]["id"].as_str()), (Some("question"), Some("q1")));
    }
    #[test]
    fn a_look_may_carry_bitbot_styling_but_only_valid_styling() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-bot","provider":"codex"})).unwrap();
        let styled = json!({"shape":"round","seed":"blob-1","bot":{"shape":"hexagon","shell":"#2b49a3","trim":"#93a6c8","screen":"#e8f2ff"}});
        let made = db.agent_create(&json!({"name":"Botty","runtimeId":"rt-bot","look":styled})).unwrap().0;
        assert_eq!(made["look"], styled);
        for bad in [
            json!({"shape":"round","bot":{"shape":"triangle"}}),
            json!({"shape":"round","bot":{"shell":"blue"}}),
            json!({"shape":"round","bot":{"antenna":true}}),
            json!({"shape":"round","bot":{"speed":2}}),
            json!({"shape":"round","bot":"yes"}),
        ] {
            assert!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt-bot","look":bad})).is_err(), "{bad}");
        }
    }
    #[test]
    fn blob_look_is_validated_saved_updated_and_cleared() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-look","provider":"codex"})).unwrap();
        let plain = db.agent_create(&json!({"name":"Plain","runtimeId":"rt-look"})).unwrap().0;
        assert!(plain["look"].is_null());
        let look = json!({"shape":"sun","seed":"blob-1","traits":{"sun.n":0.5,"eye.rx":1}});
        let made = db.agent_create(&json!({"name":"Sunny","runtimeId":"rt-look","look":look})).unwrap().0;
        assert_eq!(made["look"], look);
        let id = made["id"].as_str().unwrap();
        let (updated, events) = db.agent_update(id, &json!({"look":{"shape":"triangle"}})).unwrap();
        assert_eq!(updated["look"], json!({"shape":"triangle"}));
        assert!(!events.is_empty());
        let (same, none) = db.agent_update(id, &json!({"look":{"shape":"triangle"}})).unwrap();
        assert_eq!(same["look"], json!({"shape":"triangle"}));
        assert!(none.is_empty(), "an unchanged look is not an update");
        assert!(db.agent_update(id, &json!({"look":null})).unwrap().0["look"].is_null());
        for bad in [
            json!("round"), json!({"shape":"star"}), json!({"shape":"round","extra":1}), json!({"shape":"round","seed":""}),
            json!({"shape":"round","traits":{"eye.rx":1.5}}), json!({"shape":"round","traits":{"Eye":0.2}}), json!({"shape":"round","traits":[0.1]}),
        ] {
            assert!(matches!(db.agent_update(id, &json!({"look":bad.clone()})), Err(StorageError::InvalidAgent)), "{bad}");
        }
        let many = (0..49).map(|i| (format!("k{i}"), json!(0.5))).collect::<serde_json::Map<_, _>>();
        assert!(matches!(db.agent_create(&json!({"name":"Many","runtimeId":"rt-look","look":{"shape":"round","traits":many}})), Err(StorageError::InvalidAgent)));
        let listed = db.agent_list(false, None).unwrap();
        assert!(listed.iter().all(|agent| agent.get("look").is_some()));
        assert!(db.snapshot().unwrap()["agents"].as_array().unwrap().iter().all(|agent| agent.get("look").is_some()));
    }
    // 22 November 2026: a turn that ends leaves no tool step "running" behind; the
    // window showed an idle employee as working because of one.
    #[test]
    fn a_finished_turn_closes_its_unfinished_tool_steps() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-open","provider":"opencode"})).unwrap();
        db.create_session("s-open", "rt-open", "opencode", ".", "Open tools").unwrap();
        for (turn, call) in [("t-error", "c-error"), ("t-cancel", "c-cancel"), ("t-live", "c-live")] {
            db.create_turn(turn, "s-open").unwrap();
            db.upsert_tool_in_turn("s-open", Some(turn), call, "commandExecution", "cargo test", "running", &json!({"command":"cargo test"}), None).unwrap();
        }
        db.update_turn_outcome("t-error", "error", Some("provider_error")).unwrap();
        db.update_turn_outcome("t-cancel", "cancelled", Some("cancelled")).unwrap();
        let tools = db.session_detail("s-open").unwrap()["tools"].as_array().unwrap().clone();
        let state = |id: &str| tools.iter().find(|tool| tool["id"] == id).unwrap()["state"].clone();
        assert_eq!(state("c-error"), "failed");
        assert_eq!(state("c-cancel"), "cancelled");
        assert_eq!(state("c-live"), "running", "a turn still working keeps its running step");
        // Rows left behind before this fix are swept when the database opens.
        let c = db.conn.lock().unwrap();
        c.execute("UPDATE tool_calls SET state='running' WHERE id='c-error'", []).unwrap();
        assert_eq!(close_open_tool_calls(&c, None).unwrap(), 1);
        let swept: String = c.query_row("SELECT state FROM tool_calls WHERE id='c-error'", [], |row| row.get(0)).unwrap();
        assert_eq!(swept, "failed");
    }

    #[test]
    fn tool_details_are_bounded_provider_neutral_and_merge_start_with_completion() {
        let codex_command = tool_detail("commandExecution", &json!({"type":"commandExecution","command":"npm test","aggregatedOutput":"2 passing","exitCode":0}));
        assert_eq!(codex_command, json!({"command":"npm test","label":"Ran npm test","output":"2 passing","exitCode":0,"kind":"commandExecution"}));
        let mcp = tool_detail("mcpToolCall", &json!({"server":"retinue","tool":"message_blob","arguments":{"blob":"Gogo"},"result":{"content":[{"type":"text","text":"Sent to Gogo."}]}}));
        assert_eq!(mcp["tool"], "retinue · message_blob");
        assert!(mcp["input"].as_str().unwrap().contains("\"blob\": \"Gogo\""));
        assert_eq!(mcp["result"], "Sent to Gogo.");
        let modern_mcp = tool_detail("mcpToolCall", &json!({"type":"mcpToolCall","server":"retinue","tool":"message_blob","arguments":{"blob":"Gogo"},"status":"completed","result":{"content":[{"type":"text","text":"Sent to Gogo."}]}}));
        assert_eq!(modern_mcp["resultStatus"], "completed");
        assert_eq!(modern_mcp["result"], "Sent to Gogo.");
        let modern_command = tool_detail("commandExecution", &json!({"type":"commandExecution","command":"cargo test","aggregatedOutput":"2 passing","exitCode":0,"status":"completed"}));
        assert_eq!(modern_command["resultStatus"], "completed");
        assert_eq!(modern_command["output"], "2 passing");
        let progress = tool_detail("mcpToolCall", &json!({"type":"mcpToolCall","progress":"Waiting for teammate"}));
        assert_eq!(progress["progress"], "Waiting for teammate");
        let dynamic = tool_detail("dynamicToolCall", &json!({"type":"dynamicToolCall","namespace":"search","tool":"find_page","arguments":{"query":"quota docs"},"contentItems":[{"type":"inputText","text":"Found usage documentation."}],"success":true,"status":"completed"}));
        assert_eq!(dynamic["tool"], "search · find_page");
        assert!(dynamic["input"].as_str().unwrap().contains("quota docs"));
        assert_eq!(dynamic["result"], "Found usage documentation.");
        assert_eq!(dynamic["success"], true);
        let claude = tool_detail("Bash", &json!({"type":"tool_use","name":"Bash","input":{"command":"ls"}}));
        assert_eq!((claude["command"].as_str(), claude["tool"].as_str()), (Some("ls"), Some("Bash")));
        let claude_result = tool_detail("other", &json!({"type":"tool_result","content":[{"type":"text","text":"a.txt"}],"is_error":false}));
        assert_eq!(claude_result["output"], "a.txt");
        assert_eq!(tool_detail("reasoning", &json!({"type":"reasoning","summary":[],"content":[]})), json!({}));
        let long = "x".repeat(DETAIL_TEXT_LIMIT + 50);
        assert!(tool_detail("exec", &json!({"command":"cat big","aggregatedOutput":long}))["output"].as_str().unwrap().chars().count() <= DETAIL_TEXT_LIMIT + 1);
        let file = file_detail("src/a.ts", &json!({"changes":[{"path":"src/a.ts","kind":{"type":"update"},"diff":"+line"}]}));
        assert_eq!(file, json!({"path":"src/a.ts","change":"update","diff":"+line"}));

        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-tools","provider":"codex"})).unwrap();
        db.create_session("s-tools", "rt-tools", "codex", ".", "Tools").unwrap();
        db.create_turn("t-tools", "s-tools").unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "call", "commandExecution", "npm test", "running", &json!({"command":"npm test"}), None).unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "call", "other", "Tool", "completed", &json!({"aggregatedOutput":"ok","exitCode":0}), None).unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "stream", "commandExecution", "cargo test", "running", &json!({"command":"cargo test"}), None).unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "stream", "other", "Activity", "running", &json!({"type":"commandExecution","outputDelta":"first "}), None).unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "stream", "other", "Activity", "running", &json!({"type":"commandExecution","outputDelta":"second"}), None).unwrap();
        db.upsert_tool_in_turn("s-tools", Some("t-tools"), "stream", "other", "Activity", "completed", &json!({"type":"commandExecution","aggregatedOutput":"first second","exitCode":0,"status":"completed"}), None).unwrap();
        db.insert_file_in_turn("s-tools", Some("t-tools"), "src/a.ts", &json!({"changes":[{"path":"src/a.ts","diff":"+x"}]})).unwrap();
        let detail = db.session_detail("s-tools").unwrap();
        let tool = &detail["tools"][0];
        assert_eq!((tool["turnId"].as_str(), tool["title"].as_str(), tool["state"].as_str()), (Some("t-tools"), Some("npm test"), Some("completed")));
        assert_eq!(tool["detail"]["command"], "npm test", "the command from the start survives the completion");
        assert_eq!(tool["detail"]["label"], "Ran npm test", "the short label also survives completion");
        assert_eq!(tool["detail"]["output"], "ok");
        let stream = detail["tools"].as_array().unwrap().iter().find(|item| item["id"] == "stream").unwrap();
        assert_eq!(stream["detail"]["command"], "cargo test");
        assert_eq!(stream["detail"]["output"], "first second");
        assert_eq!(stream["detail"]["resultStatus"], "completed");
        assert!(tool["startedAt"].is_string() && tool["completedAt"].is_string());
        assert!(tool.get("raw").is_none(), "raw provider payloads stay in the daemon");
        assert_eq!(detail["files"][0]["turnId"], "t-tools");
        assert_eq!(detail["files"][0]["detail"]["diff"], "+x");
    }

    #[test]
    fn message_reactions_and_reply_sources_are_scoped_and_persisted() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-message","provider":"codex"})).unwrap();
        db.create_session("s-message", "rt-message", "codex", ".", "Message actions").unwrap();
        db.create_session("s-other", "rt-message", "codex", ".", "Other").unwrap();
        db.create_turn("t-message", "s-message").unwrap();
        let source = db.append_message_with_data("s-message", "t-message", "assistant", "**A real reply** with details.", &json!({})).unwrap();
        let message_id = source["id"].as_str().unwrap();
        assert_eq!(db.message_reply_source("s-message", message_id).unwrap()["content"], "**A real reply** with details.");
        assert!(db.message_reply_source("s-other", message_id).is_err(), "a message id from another session cannot be silently resolved");
        let added = db.toggle_message_reaction("s-message", message_id, "👍").unwrap();
        assert_eq!(added["type"], "message.reactions.changed");
        assert_eq!(added["payload"]["reactions"], json!(["👍"]));
        let detail = db.session_detail("s-message").unwrap();
        assert_eq!(detail["messages"][0]["reactions"], json!(["👍"]));
        let removed = db.toggle_message_reaction("s-message", message_id, "👍").unwrap();
        assert_eq!(removed["payload"]["reactions"], json!([]));
        assert!(db.toggle_message_reaction("s-message", message_id, "🔥").is_err(), "only the bounded curated palette is accepted");
        assert!(db.toggle_message_reaction("s-message", "missing", "❤️").is_err());
        assert!(db.toggle_message_reaction("s-other", message_id, "❤️").is_err());
        let notice = db.append_message_with_data("s-message", "t-message", "notice", "Internal notice", &json!({})).unwrap();
        assert!(db.message_reply_source("s-message", notice["id"].as_str().unwrap()).is_err(), "only visible user and assistant messages can be quoted");
        db.update_session_state("s-message", "idle").unwrap();
        db.session_delete("s-message").unwrap();
        let conn = db.conn.lock().unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM message_reactions WHERE session_id='s-message'", [], |r| r.get::<_,i64>(0)).unwrap(), 0, "deleting a conversation removes its reactions");
    }

    #[test]
    fn a_message_keeps_at_most_one_reaction_and_toggling_replaces_or_removes_it() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-reaction","provider":"codex"})).unwrap();
        db.create_session("s-react", "rt-reaction", "codex", ".", "Reactions").unwrap();
        db.create_turn("t-react", "s-react").unwrap();
        let message = db.append_message("s-react", "t-react", "assistant", "A reply").unwrap();
        let id = message["id"].as_str().unwrap();
        let first = db.toggle_message_reaction("s-react", id, "👍").unwrap();
        assert_eq!(first["payload"]["reactions"], json!(["👍"]));
        assert_eq!(first["payload"]["selected"], true);
        let replaced = db.toggle_message_reaction("s-react", id, "❤️").unwrap();
        assert_eq!(replaced["payload"]["reactions"], json!(["❤️"]), "a different emoji replaces the previous one");
        assert_eq!(replaced["payload"]["selected"], true);
        assert_eq!(db.session_detail("s-react").unwrap()["messages"][0]["reactions"], json!(["❤️"]));
        let removed = db.toggle_message_reaction("s-react", id, "❤️").unwrap();
        assert_eq!(removed["payload"]["reactions"], json!([]), "toggling the sole reaction removes it");
        assert_eq!(removed["payload"]["selected"], false);
        assert_eq!(db.session_detail("s-react").unwrap()["messages"][0]["reactions"], json!([]));
        // A legacy message that still carries several reactions collapses to the chosen one.
        {
            let conn = db.conn.lock().unwrap();
            for emoji in ["👍", "😂"] {
                conn.execute("INSERT INTO message_reactions(session_id,message_id,emoji,created_at) VALUES(?1,?2,?3,?4)", params!["s-react", id, emoji, "2026-01-01T00:00:00Z"]).unwrap();
            }
        }
        let collapsed = db.toggle_message_reaction("s-react", id, "😂").unwrap();
        assert_eq!(collapsed["payload"]["reactions"], json!(["😂"]), "several reactions collapse to the chosen one");
        assert_eq!(collapsed["payload"]["selected"], true);
        assert_eq!(db.session_detail("s-react").unwrap()["messages"][0]["reactions"], json!(["😂"]));
    }

    #[test]
    fn schema_v11_upgrades_add_reactions_and_survives_reopen_without_losing_messages() {
        let root = std::env::temp_dir().join(format!("retinue-message-reactions-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("isolated.db");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-upgrade","provider":"codex"})).unwrap();
            db.create_session("s-upgrade", "rt-upgrade", "codex", ".", "Upgrade").unwrap();
            db.create_turn("t-upgrade", "s-upgrade").unwrap();
            db.append_message("s-upgrade", "t-upgrade", "assistant", "Keep this message").unwrap();
        }
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("DROP TABLE message_reactions; DROP INDEX idx_messages_session_id_id; DELETE FROM schema_migrations WHERE version=12; PRAGMA user_version=11;").unwrap();
            assert!(schema_v11_valid(&conn).unwrap());
        }
        {
            let db = Storage::open(&path).unwrap();
            let detail = db.session_detail("s-upgrade").unwrap();
            let message_id = detail["messages"][0]["id"].as_str().unwrap();
            assert_eq!(detail["messages"][0]["content"], "Keep this message");
            assert_eq!(db.toggle_message_reaction("s-upgrade", message_id, "🎉").unwrap()["payload"]["reactions"], json!(["🎉"]));
        }
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.session_detail("s-upgrade").unwrap()["messages"][0]["reactions"], json!(["🎉"]));
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ui_preference_settings_validate_default_and_announce_their_changes() {
        let db = Storage::open_in_memory().unwrap();
        // Unset: the daemon stores nothing until the user changes a value.
        let initial = db.settings().unwrap();
        assert!(initial.get("appearance.density").is_none());
        assert!(initial.get("hints.seen").is_none());
        assert!(initial.get("onboarding.tour").is_none());
        // Valid: each key is stored and broadcast as settings.changed.
        assert_eq!(db.set_setting("appearance.density", &json!("compact")).unwrap()[0]["payload"], json!({"key":"appearance.density","value":"compact"}));
        assert!(db.set_setting("appearance.density", &json!("compact")).unwrap().is_empty(), "an unchanged value is not announced");
        assert_eq!(db.set_setting("hints.seen", &json!(["companion.drag"])).unwrap()[0]["payload"], json!({"key":"hints.seen","value":["companion.drag"]}));
        let tour = json!({"version":1,"done":false,"step":2});
        assert_eq!(db.set_setting("onboarding.tour", &tour).unwrap()[0]["payload"], json!({"key":"onboarding.tour","value":tour}));
        let saved = db.settings().unwrap();
        assert_eq!(saved["appearance.density"], "compact");
        assert_eq!(saved["hints.seen"], json!(["companion.drag"]));
        assert_eq!(saved["onboarding.tour"], tour);
        // Invalid: density, hint ids and the tour shape are all rejected.
        assert!(db.set_setting("appearance.density", &json!("tiny")).is_err());
        assert!(db.set_setting("appearance.density", &json!(2)).is_err());
        assert!(db.set_setting("hints.seen", &json!("companion.drag")).is_err());
        assert!(db.set_setting("hints.seen", &json!(["Companion drag"])).is_err());
        assert!(db.set_setting("hints.seen", &json!(["ok", "x".repeat(49)])).is_err());
        let too_many: Vec<String> = (0..65).map(|index| format!("hint-{index}")).collect();
        assert!(db.set_setting("hints.seen", &json!(too_many)).is_err());
        assert!(db.set_setting("onboarding.tour", &json!({"version":1,"done":false})).is_err());
        assert!(db.set_setting("onboarding.tour", &json!({"version":1000,"done":false,"step":0})).is_err());
        assert!(db.set_setting("onboarding.tour", &json!({"version":0,"done":"yes","step":0})).is_err());
        assert!(db.set_setting("onboarding.tour", &json!({"version":0,"done":true,"step":21})).is_err());
    }

    #[test]
    fn experimental_and_companion_settings_announce_their_changes() {
        let db = Storage::open_in_memory().unwrap();
        let events = db.set_setting("experimental.activityDetails", &json!(true)).unwrap();
        assert_eq!(events[0]["type"], "settings.changed");
        assert_eq!(events[0]["payload"], json!({"key":"experimental.activityDetails","value":true}));
        assert!(db.set_setting("experimental.activityDetails", &json!(true)).unwrap().is_empty(), "an unchanged value is not announced");
        assert_eq!(db.set_setting("companion.chatSize", &json!("large")).unwrap()[0]["payload"]["value"], "large");
        assert_eq!(db.set_setting("speech.enabled", &json!(false)).unwrap()[0]["payload"], json!({"key":"speech.enabled","value":false}));
        assert_eq!(db.set_setting("experimental.usageTips", &json!(true)).unwrap()[0]["payload"], json!({"key":"experimental.usageTips","value":true}));
        let dismissal = json!([{"provider":"codex","windowKey":"weekly-primary","resetAt":"2026-10-12T12:00:00Z","threshold":75}]);
        assert_eq!(db.set_setting("experimental.usageTipDismissals", &dismissal).unwrap()[0]["payload"]["value"], dismissal);
        assert!(db.set_setting("experimental.usageTipDismissals", &json!((0..25).map(|index| json!({"provider":"codex","windowKey":format!("weekly-{index}"),"resetAt":null,"threshold":75})).collect::<Vec<_>>())).is_err());
        assert!(db.set_setting("experimental.usageTipDismissals", &json!([{"provider":"codex","windowKey":"bad key","resetAt":null,"threshold":75}])).is_err());
        // C7/C8 companion preferences: a boolean Focus mode and a small map of
        // per-display positions.
        assert_eq!(db.set_setting("companion.focusMode", &json!(true)).unwrap()[0]["payload"], json!({"key":"companion.focusMode","value":true}));
        assert!(db.set_setting("companion.focusMode", &json!("true")).is_err());
        assert!(db.set_setting("companion.focusMode", &json!(1)).is_err());
        let positions = json!({"\\\\.\\DISPLAY1":{"x":120,"y":900},"\\\\.\\DISPLAY2":{"x":-40,"y":12}});
        assert_eq!(db.set_setting("companion.positions", &positions).unwrap()[0]["payload"]["value"], positions);
        assert!(db.set_setting("companion.positions", &json!({"M":{"x":1}})).is_err());
        assert!(db.set_setting("companion.positions", &json!({"M":{"x":"1","y":2}})).is_err());
        assert!(db.set_setting("companion.positions", &json!({"":{"x":1,"y":2}})).is_err());
        let mut too_many_positions = serde_json::Map::new();
        for index in 0..9 { too_many_positions.insert(format!("M{index}"), json!({"x":index,"y":index})); }
        assert!(db.set_setting("companion.positions", &Value::Object(too_many_positions)).is_err());
        assert!(db.set_setting("profile.name", &json!("Sam")).unwrap().is_empty());
    }

    #[test]
    fn queued_prompts_order_reorder_update_and_delete_follow_state_rules() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-queue","provider":"codex"})).unwrap();
        db.create_session("s-queue", "rt-queue", "codex", ".", "Queue").unwrap();
        {
            let c = db.conn.lock().unwrap();
            ensure_queue_schema(&c).unwrap();
            ensure_queue_schema(&c).unwrap();
        }
        assert!(matches!(db.queue_add("missing", &json!({"text":"x"}), "user", None), Err(StorageError::AgentNotFound)));
        let first = db.queue_add("s-queue", &json!({"text":"first","attachments":[]}), "user", None).unwrap();
        let second = db.queue_add("s-queue", &json!({"text":"second","attachments":[]}), "user", None).unwrap();
        let due = "2026-01-01T00:00:05.000Z";
        let scheduled = db.queue_add("s-queue", &json!({"text":"later","attachments":[],"conversationRefs":["ref"],"replyTo":{"sourceSessionId":"s-queue","messageId":"m"}}), "send_later", Some(due)).unwrap();
        let items = db.queue_list("s-queue").unwrap();
        assert_eq!(items.iter().map(|item| item["text"].as_str().unwrap()).collect::<Vec<_>>(), vec!["later","first","second"]);
        assert_eq!(items[0]["kind"], "send_later");
        assert_eq!(items[0]["dueAt"], due);
        assert_eq!(items[0]["conversationRefs"], json!(["ref"]));
        assert_eq!(items[0]["replyTo"]["messageId"], "m");
        let first_id = first["id"].as_str().unwrap().to_owned();
        let second_id = second["id"].as_str().unwrap().to_owned();
        let scheduled_id = scheduled["id"].as_str().unwrap().to_owned();
        assert!(matches!(db.queue_reorder("s-queue", std::slice::from_ref(&second_id)), Err(StorageError::InvalidAgent)), "a partial set is invalid");
        assert!(matches!(db.queue_reorder("s-queue", &[second_id.clone(), second_id.clone()]), Err(StorageError::InvalidAgent)), "duplicates are invalid");
        db.queue_reorder("s-queue", &[second_id.clone(), first_id.clone()]).unwrap();
        let items = db.queue_list("s-queue").unwrap();
        assert_eq!(items.iter().map(|item| item["text"].as_str().unwrap()).collect::<Vec<_>>(), vec!["later","second","first"]);
        let converted = db.queue_update("s-queue", &scheduled_id, Some("scheduled"), Some(None)).unwrap();
        assert_eq!((converted["kind"].as_str(), converted["text"].as_str()), (Some("user"), Some("scheduled")));
        assert!(converted["dueAt"].is_null());
        let claimed = db.queue_claim_next("s-queue", "9999-01-01T00:00:00.000Z", true, true).unwrap().unwrap();
        let claimed_id = claimed["id"].as_str().unwrap().to_owned();
        assert_eq!(claimed["status"], "sending");
        assert!(matches!(db.queue_update("s-queue", &claimed_id, Some("x"), None), Err(StorageError::AgentConflict)), "only queued items can be edited");
        assert!(matches!(db.queue_delete("s-queue", &claimed_id), Err(StorageError::AgentConflict)), "a sending item cannot be deleted");
        db.queue_mark_failed(&claimed_id, "no longer available").unwrap();
        let failed = db.queue_get("s-queue", &claimed_id).unwrap();
        assert_eq!((failed["status"].as_str(), failed["error"].as_str()), (Some("failed"), Some("no longer available")));
        db.queue_delete("s-queue", &claimed_id).unwrap();
        assert!(matches!(db.queue_delete("s-queue", "missing"), Err(StorageError::AgentNotFound)));
        assert_eq!(db.queue_count_queued("s-queue").unwrap(), 2);
    }

    #[test]
    fn session_delete_cascades_the_prompt_queue_and_restart_fails_interrupted_sends() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-queue2","provider":"codex"})).unwrap();
        db.create_session("s-queue2", "rt-queue2", "codex", ".", "Queue").unwrap();
        let item = db.queue_add("s-queue2", &json!({"text":"x","attachments":[]}), "user", None).unwrap();
        let id = item["id"].as_str().unwrap().to_owned();
        let claimed = db.queue_claim("s-queue2", &id, "2026-01-01T00:00:00.000Z").unwrap().unwrap();
        assert_eq!(claimed["status"], "sending");
        db.recover_after_restart().unwrap();
        let settled = db.queue_get("s-queue2", &id).unwrap();
        assert_eq!(settled["status"], "failed");
        // queue_add gave it a send id and no message row carries it, so it was not sent.
        assert_eq!(settled["error"], QUEUE_NOT_SENT_ERROR);
        assert_eq!(settled["ambiguous"], false, "{settled}");
        db.update_session_state("s-queue2", "idle").unwrap();
        db.session_delete("s-queue2").unwrap();
        assert!(matches!(db.queue_get("s-queue2", &id), Err(StorageError::AgentNotFound)));
    }

    fn split_fixture() -> Storage {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-split","provider":"codex"})).unwrap();
        db.create_session("split", "rt-split", "codex", ".", "Split").unwrap();
        db.create_turn("turn-split", "split").unwrap();
        db
    }

    fn delegation_notice(db: &Storage, session: &str, content: &str) {
        db.append_message_with_data(session, "", "notice", content, &json!({"meta":{"kind":"delegation","direction":"sent"}})).unwrap();
    }

    fn message_shape(db: &Storage, session: &str) -> Vec<(String, String)> {
        db.session_detail(session).unwrap()["messages"].as_array().unwrap().iter()
            .map(|m| (m["role"].as_str().unwrap_or("").to_owned(), m["content"].as_str().unwrap_or("").to_owned()))
            .collect()
    }

    #[test]
    fn a_delegation_notice_sits_above_the_text_its_turn_already_streamed() {
        let db = split_fixture();
        db.append_message("split", "turn-split", "user", "Ask Mate what model they are").unwrap();
        let streamed = db.append_message_delta("split", "turn-split", "I asked Mate. ").unwrap();
        let meta = json!({"meta":{"kind":"delegation","direction":"sent"}});
        let (notice, before) = db.append_notice_above_turn_text("split", "turn-split", "Messaged Mate", &meta).unwrap();
        assert_eq!(before.as_deref(), streamed["id"].as_str(), "the event names the row the notice sits above");
        assert!(notice["sequence"].as_i64() < db.session_detail("split").unwrap()["messages"][2]["sequence"].as_i64());
        // Text that follows the call keeps landing on the same assistant row, below the notice.
        db.append_message_delta("split", "turn-split", "They will reply here.").unwrap();
        // The relayed answer arrives later and reads below.
        db.append_message_with_data("split", "", "notice", "Message from Mate", &json!({"meta":{"kind":"delegation","direction":"received"}})).unwrap();
        assert_eq!(message_shape(&db, "split"), vec![
            ("user".to_owned(), "Ask Mate what model they are".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "I asked Mate. They will reply here.".to_owned()),
            ("notice".to_owned(), "Message from Mate".to_owned()),
        ]);
    }

    #[test]
    fn a_delegation_notice_with_no_turn_text_is_an_ordinary_append() {
        let db = split_fixture();
        db.append_message("split", "turn-split", "user", "Ask Mate").unwrap();
        let meta = json!({"meta":{"kind":"delegation","direction":"sent"}});
        let (_, before) = db.append_notice_above_turn_text("split", "turn-split", "Messaged Mate", &meta).unwrap();
        assert!(before.is_none());
        db.append_message_delta("split", "turn-split", "Asked.").unwrap();
        assert_eq!(message_shape(&db, "split"), vec![
            ("user".to_owned(), "Ask Mate".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Asked.".to_owned()),
        ]);
    }

    #[test]
    fn an_above_notice_keeps_a_split_turn_in_order_and_survives_reopen() {
        let dir = std::env::temp_dir().join(format!("retinue-above-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-above","provider":"codex"})).unwrap();
            db.create_session("above", "rt-above", "codex", ".", "Above").unwrap();
            db.create_turn("turn-above", "above").unwrap();
            db.append_message("above", "turn-above", "user", "Ask").unwrap();
            db.append_message_delta("above", "turn-above", "Preface. ").unwrap();
            let meta = json!({"meta":{"kind":"delegation","direction":"sent"}});
            db.append_notice_above_turn_text("above", "turn-above", "Messaged A", &meta).unwrap();
            db.append_notice_above_turn_text("above", "turn-above", "Messaged B", &meta).unwrap();
            db.append_message_delta("above", "turn-above", "Both asked.").unwrap();
        }
        let db = Storage::open(&path).unwrap();
        let shape = message_shape(&db, "above");
        assert_eq!(shape.iter().map(|(role, content)| format!("{role}:{content}")).collect::<Vec<_>>(), vec![
            "user:Ask".to_owned(), "notice:Messaged A".to_owned(), "notice:Messaged B".to_owned(), "assistant:Preface. Both asked.".to_owned(),
        ]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delegation_notice_splits_assistant_rows_in_sequence_order() {
        let db = split_fixture();
        let first = db.append_message_delta("split", "turn-split", "I asked Mate. ").unwrap();
        delegation_notice(&db, "split", "Messaged Mate");
        let second = db.append_message_delta("split", "turn-split", "Mate could not answer.").unwrap();
        assert_ne!(first["id"], second["id"]);
        assert!(first["sequence"].as_i64() < second["sequence"].as_i64());
        assert_eq!(message_shape(&db, "split"), vec![
            ("assistant".to_owned(), "I asked Mate. ".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Mate could not answer.".to_owned()),
        ]);
        // Later deltas of the same turn keep appending to the split row.
        db.append_message_delta("split", "turn-split", " Waiting.").unwrap();
        assert_eq!(message_shape(&db, "split")[2].1, "Mate could not answer. Waiting.");
    }

    #[test]
    fn non_delegation_notices_keep_a_single_assistant_row() {
        let db = split_fixture();
        db.append_message_delta("split", "turn-split", "First").unwrap();
        db.append_message_with_data("split", "", "notice", "Context reset", &json!({"meta":{"kind":"context_reset"}})).unwrap();
        db.append_message_delta("split", "turn-split", " second").unwrap();
        assert_eq!(message_shape(&db, "split"), vec![
            ("assistant".to_owned(), "First second".to_owned()),
            ("notice".to_owned(), "Context reset".to_owned()),
        ]);
    }

    #[test]
    fn two_delegation_notices_split_a_turn_into_three_rows() {
        let db = split_fixture();
        db.append_message_delta("split", "turn-split", "One").unwrap();
        delegation_notice(&db, "split", "Messaged Mate");
        db.append_message_delta("split", "turn-split", "Two").unwrap();
        delegation_notice(&db, "split", "Reply from Mate");
        db.append_message_delta("split", "turn-split", "Three").unwrap();
        assert_eq!(message_shape(&db, "split"), vec![
            ("assistant".to_owned(), "One".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Two".to_owned()),
            ("notice".to_owned(), "Reply from Mate".to_owned()),
            ("assistant".to_owned(), "Three".to_owned()),
        ]);
    }

    #[test]
    fn split_turn_order_and_text_survive_reopen() {
        let root = std::env::temp_dir().join(format!("retinue-split-reopen-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-split-file","provider":"codex"})).unwrap();
            db.create_session("split-file", "rt-split-file", "codex", ".", "Split").unwrap();
            db.create_turn("turn-file", "split-file").unwrap();
            db.append_message_delta("split-file", "turn-file", "One").unwrap();
            delegation_notice(&db, "split-file", "Messaged Mate");
            db.append_message_delta("split-file", "turn-file", "Two").unwrap();
        }
        // A reload reads the persisted rows, not any in-memory ordering.
        let db = Storage::open(&path).unwrap();
        assert_eq!(message_shape(&db, "split-file"), vec![
            ("assistant".to_owned(), "One".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Two".to_owned()),
        ]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn finalize_partitions_the_full_turn_text_across_split_rows() {
        let db = split_fixture();
        let first = db.append_message_delta("split", "turn-split", "Alpha").unwrap();
        delegation_notice(&db, "split", "Messaged Mate");
        let second = db.append_message_delta("split", "turn-split", "Beta").unwrap();
        // The provider repeats the whole turn: the pre-split text stays on the
        // first row and only the remainder lands on the split row.
        let done = db.finalize_latest_assistant("split", "turn-split", "AlphaBeta").unwrap();
        assert_eq!(done["id"], second["id"]);
        assert_eq!(done["content"], "Beta");
        assert_eq!(message_shape(&db, "split"), vec![
            ("assistant".to_owned(), "Alpha".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Beta".to_owned()),
        ]);
        // A final message that does not repeat the earlier text cannot be
        // partitioned, so every row keeps what it streamed.
        db.finalize_latest_assistant("split", "turn-split", "Gamma").unwrap();
        assert_eq!(db.session_detail("split").unwrap()["messages"][2]["content"], "Beta");
        assert_ne!(done["id"], first["id"]);
    }

    #[test]
    fn finalize_after_a_notice_starts_the_post_notice_row() {
        let db = split_fixture();
        db.append_message_delta("split", "turn-split", "I asked Mate.").unwrap();
        delegation_notice(&db, "split", "Messaged Mate");
        // The provider never streamed the post-notice text: finalization puts it
        // in a new row after the notice instead of rewriting the earlier one.
        db.finalize_latest_assistant("split", "turn-split", "I asked Mate.Mate replied.").unwrap();
        assert_eq!(message_shape(&db, "split"), vec![
            ("assistant".to_owned(), "I asked Mate.".to_owned()),
            ("notice".to_owned(), "Messaged Mate".to_owned()),
            ("assistant".to_owned(), "Mate replied.".to_owned()),
        ]);
    }

    #[test]
    fn finalize_without_a_split_still_replaces_the_single_row() {
        let db = split_fixture();
        db.append_message_delta("split", "turn-split", "Draft").unwrap();
        let done = db.finalize_latest_assistant("split", "turn-split", "Final text").unwrap();
        assert_eq!(done["content"], "Final text");
        assert_eq!(message_shape(&db, "split"), vec![("assistant".to_owned(), "Final text".to_owned())]);
    }

    /// FIX39 item 13: an old database (no `locked` column, as the previous
    /// version wrote it) must open, gain the column defaulted to false, and keep
    /// a lock set afterwards across a full close and reopen.
    #[test]
    fn a_pre_fix39_database_gains_the_locked_column_and_keeps_a_lock() {
        let root = std::env::temp_dir().join(format!("retinue-lock-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        let id = {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-lock","provider":"codex"})).unwrap();
            let (agent, _) = db.agent_create(&json!({"name":"Freezer","runtimeId":"rt-lock"})).unwrap();
            agent["id"].as_str().unwrap().to_owned()
        };
        // Rewind the schema to the previous version: no `locked` column.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch("ALTER TABLE agents DROP COLUMN locked").unwrap();
            assert!(!conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='locked')", [], |r| r.get::<_, bool>(0)).unwrap());
        }
        {
            let db = Storage::open(&path).unwrap();
            let agent = db.agent_get(&id).unwrap();
            assert_eq!(agent["locked"], json!(false), "an old bot reads as unlocked");
            assert!(!db.agent_list(false, None).unwrap().iter().any(|row| row["locked"] != json!(false)));
            let (updated, events) = db.agent_set_locked(&id, true).unwrap();
            assert_eq!(updated["locked"], json!(true));
            assert!(!events.is_empty());
        }
        {
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.agent_get(&id).unwrap()["locked"], json!(true), "the lock survives a reopen");
            let (again, events) = db.agent_set_locked(&id, true).unwrap();
            assert_eq!(again["locked"], json!(true));
            assert!(events.is_empty(), "setting the same lock again broadcasts nothing");
            let (open, _) = db.agent_set_locked(&id, false).unwrap();
            assert_eq!(open["locked"], json!(false));
        }
        let _ = fs::remove_dir_all(root.join("backups"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_manager_can_never_be_locked() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-mgr","provider":"codex"})).unwrap();
        let (manager, _) = db.agent_create(&json!({"name":"Manager","runtimeId":"rt-mgr","systemRole":"manager"})).unwrap();
        let id = manager["id"].as_str().unwrap();
        assert!(matches!(db.agent_set_locked(id, true), Err(StorageError::AgentConflict)));
        assert_eq!(db.agent_get(id).unwrap()["locked"], json!(false));
    }

    /// FIX39 item 19: a database written by the previous version has a
    /// `proposals.kind` CHECK that omits `permission`; opening it must rebuild
    /// the table, keep every existing row, and then accept the new kind.
    #[test]
    fn a_pre_fix39_proposals_table_gains_the_permission_kind() {
        let root = std::env::temp_dir().join(format!("retinue-proposal-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-prop","provider":"codex"})).unwrap();
            db.create_session("s-prop", "rt-prop", "codex", ".", "Chat").unwrap();
            db.insert_proposal(
                &json!({"id":"old-task","sessionId":"s-prop","agentId":Value::Null,"kind":"task","payload":{"bot":"Mate","project":"","brief":"do it"}}),
                &json!({"id":"old-task","sessionId":"s-prop","kind":"proposal","status":"pending"}),
                "2026-01-01T00:00:00.000Z", "2026-12-31T00:00:00.000Z",
            ).unwrap();
            // Rewind the kind CHECK to the previous version's definition.
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "BEGIN IMMEDIATE;
                 ALTER TABLE proposals RENAME TO proposals_old;
                 CREATE TABLE proposals(
                     id TEXT PRIMARY KEY NOT NULL,
                     session_id TEXT NOT NULL,
                     agent_id TEXT,
                     kind TEXT NOT NULL CHECK(kind IN ('project','bot','task','playbook','profile')),
                     payload TEXT NOT NULL CHECK(json_valid(payload)),
                     status TEXT NOT NULL CHECK(status IN ('pending','approved','rejected','expired')),
                     result TEXT CHECK(result IS NULL OR json_valid(result)),
                     created_at TEXT NOT NULL,
                     decided_at TEXT
                 );
                 INSERT INTO proposals SELECT * FROM proposals_old;
                 DROP TABLE proposals_old;
                 COMMIT;",
            ).unwrap();
            assert!(!conn.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='proposals'", [], |r| r.get::<_, String>(0)).unwrap().contains("'permission'"));
        }
        {
            let db = Storage::open(&path).unwrap();
            db.insert_proposal(
                &json!({"id":"new-permission","sessionId":"s-prop","agentId":Value::Null,"kind":"permission","payload":{"conversation":"side-1","mode":"auto"}}),
                &json!({"id":"new-permission","sessionId":"s-prop","kind":"proposal","status":"pending"}),
                "2026-01-02T00:00:00.000Z", "2026-12-31T00:00:00.000Z",
            ).unwrap();
            // FIX39 P10 widens the CHECK again with `merge`; a rebuilt table takes it too.
            db.insert_proposal(
                &json!({"id":"new-merge","sessionId":"s-prop","agentId":Value::Null,"kind":"merge","payload":{"branch":"retinue/x","baseBranch":"main"}}),
                &json!({"id":"new-merge","sessionId":"s-prop","kind":"proposal","status":"pending"}),
                "2026-01-03T00:00:00.000Z", "2026-12-31T00:00:00.000Z",
            ).unwrap();
            let kinds = db.proposals_pending().unwrap().into_iter().filter_map(|p| p["kind"].as_str().map(str::to_owned)).collect::<Vec<_>>();
            assert!(kinds.contains(&"task".to_owned()) && kinds.contains(&"permission".to_owned()) && kinds.contains(&"merge".to_owned()), "{kinds:?}");
        }
        let _ = fs::remove_dir_all(root.join("backups"));
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod automation_tests {
    use super::*;
    use chrono::{Duration, SecondsFormat};

    fn fixture() -> (Storage, String) {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-auto","provider":"codex"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name":"Timer","runtimeId":"rt-auto"})).unwrap();
        (db, agent["id"].as_str().unwrap().to_owned())
    }

    fn now_text() -> String {
        chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    fn cron_task(agent_id: &str, name: &str, enabled: bool) -> Value {
        json!({"agentId":agent_id,"name":name,"prompt":"p","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"Europe/Berlin"},"enabled":enabled})
    }

    #[test]
    fn automation_create_defaults_validates_and_persists() {
        let (db, agent_id) = fixture();
        let created = db
            .automation_create(&json!({"agentId":agent_id,"name":"Morning","prompt":"Say hi","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"Europe/Berlin"}}))
            .unwrap();
        assert_eq!(created["enabled"], false, "new automations default disabled");
        assert_eq!(created["approvalMode"], "auto");
        assert_eq!(created["sessionMode"], "new");
        assert_eq!(created["maxRuntimeSecs"], 1800);
        assert_eq!(created["createdBy"], "user");
        assert_eq!(created["running"], false);
        assert!(created["nextRunAt"].is_string());
        let id = created["id"].as_str().unwrap();
        assert_eq!(db.automation_get(id).unwrap()["name"], "Morning");
        assert_eq!(db.automation_list(Some(&agent_id)).unwrap().len(), 1);
        assert_eq!(db.automation_count().unwrap(), 1);

        let future = (chrono::Utc::now() + Duration::days(1)).to_rfc3339();
        assert_eq!(db.automation_create(&json!({"agentId":agent_id,"name":"Once","prompt":"x","schedule":{"kind":"once","at":future}})).unwrap()["enabled"], false);
        assert_eq!(db.automation_count().unwrap(), 2);

        for bad in [
            json!({"agentId":agent_id,"name":"","prompt":"x","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"}}),
            json!({"agentId":agent_id,"name":"x","prompt":"","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"}}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"Nope/Nope"}}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"cron","cron":"bogus","timezone":"UTC"}}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"},"approvalMode":"bypass"}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"},"approvalMode":"ask"}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"},"maxRuntimeSecs":10}),
            json!({"agentId":agent_id,"name":"x","prompt":"y","schedule":{"kind":"once","at":(chrono::Utc::now()+Duration::seconds(10)).to_rfc3339()}}),
            json!({"agentId":"missing","name":"x","prompt":"y","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"}}),
        ] {
            assert!(db.automation_create(&bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn automation_update_pause_resume_and_delete_behave() {
        let (db, agent_id) = fixture();
        let created = db.automation_create(&cron_task(&agent_id, "First", true)).unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(created["enabled"], true);
        let updated = db.automation_update(&id, &json!({"name":"Renamed","maxRuntimeSecs":600})).unwrap();
        assert_eq!(updated["name"], "Renamed");
        assert_eq!(updated["maxRuntimeSecs"], 600);
        assert!(db.automation_update(&id, &json!({"approvalMode":"bypass"})).is_err());
        let paused = db.automation_pause(&id).unwrap();
        assert_eq!(paused["enabled"], false);
        assert_eq!(paused["pauseReason"], "user");
        let resumed = db.automation_resume(&id, None).unwrap();
        assert_eq!(resumed["enabled"], true);
        assert_eq!(resumed["pauseReason"], Value::Null);
        assert_eq!(resumed["consecutiveFailures"], 0);
        for index in 0..49 {
            db.automation_create(&cron_task(&agent_id, &format!("Task {index}"), false)).unwrap();
        }
        assert!(db.automation_create(&cron_task(&agent_id, "Overflow", false)).is_err(), "50 automation cap");
        db.automation_run_insert("run-keep", &id, Some("sess-keep"), "completed", None, None, &now_text()).unwrap();
        db.automation_delete(&id).unwrap();
        assert!(db.automation_get(&id).is_err());
        assert_eq!(db.automation_run_get("run-keep").unwrap()["status"], "completed", "run history survives deletion");
        assert!(db.automation_delete("missing").is_err());
    }

    #[test]
    fn automation_runs_are_single_flight_and_ordered_newest_first() {
        let (db, agent_id) = fixture();
        let created = db.automation_create(&cron_task(&agent_id, "Runs", true)).unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        db.automation_run_insert("r1", &id, Some("s1"), "running", None, None, "2026-01-01T00:00:00.000Z").unwrap();
        assert_eq!(db.automation_running_count().unwrap(), 1);
        assert!(db.automation_run_running_for(&id).unwrap().is_some());
        assert!(db.automation_run_insert("r2", &id, Some("s2"), "running", None, None, &now_text()).is_err(), "single-flight unique index");
        assert!(db.automation_run_finish("r1", "completed", Some("late:120")).unwrap().is_some());
        assert!(db.automation_run_finish("r1", "failed", None).unwrap().is_none(), "already finished");
        db.automation_run_insert("r2", &id, Some("s2"), "failed", Some("provider_error"), None, "2026-01-02T00:00:00.000Z").unwrap();
        db.automation_run_insert("r3", &id, Some("s3"), "skipped", Some("still_running"), None, "2026-01-03T00:00:00.000Z").unwrap();
        let runs = db.automation_runs_list(&id, 10, None).unwrap();
        assert_eq!(runs[0]["id"], "r3", "newest first");
        assert_eq!(runs[2]["id"], "r1");
        let page = db.automation_runs_list(&id, 10, Some("r3")).unwrap();
        assert_eq!(page[0]["id"], "r2");
        assert_eq!(page.len(), 2);
        assert_eq!(db.automation_interrupt_running().unwrap(), 0);
        db.automation_run_insert("r4", &id, Some("s4"), "running", None, None, &now_text()).unwrap();
        assert_eq!(db.automation_interrupt_running().unwrap(), 1);
        assert_eq!(db.automation_run_get("r4").unwrap()["status"], "interrupted");
    }

    #[test]
    fn automation_settings_and_agent_pause_are_validated() {
        let (db, agent_id) = fixture();
        assert!(db.set_setting("automations.paused", &json!("yes")).is_err());
        assert!(db.set_setting("automations.maxConcurrent", &json!(0)).is_err());
        assert!(db.set_setting("automations.maxConcurrent", &json!(4)).is_err());
        assert_eq!(db.set_setting("automations.paused", &json!(true)).unwrap()[0]["payload"], json!({"key":"automations.paused","value":true}));
        assert_eq!(db.set_setting("automations.maxConcurrent", &json!(2)).unwrap()[0]["type"], "settings.changed");
        let created = db.automation_create(&cron_task(&agent_id, "Agent task", true)).unwrap();
        assert_eq!(created["enabled"], true);
        let paused = db.automation_pause_for_agent(&agent_id).unwrap();
        assert_eq!(paused.len(), 1);
        assert_eq!(paused[0]["enabled"], false);
        assert_eq!(paused[0]["pauseReason"], "user");
        assert!(db.automation_pause_for_agent(&agent_id).unwrap().is_empty(), "already paused");
    }

    #[test]
    fn automation_costs_add_exactly_and_unknown_stays_unknown() {
        let (db, agent_id) = fixture();
        let created = db.automation_create(&cron_task(&agent_id, "Priced", true)).unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        let run = db.automation_run_insert("run-cost", &id, Some("s-cost"), "completed", None, None, &now_text()).unwrap();
        assert_eq!(run["cost"]["amount"], Value::Null, "no report yet is null, never zero");
        assert_eq!(run["cost"]["reported"], 0);
        db.automation_cost_add("run-cost", &id, Some("0.0015894"), "USD").unwrap();
        db.automation_cost_add("run-cost", &id, None, "USD").unwrap();
        db.automation_cost_add("run-cost", &id, Some("0.000048588"), "USD").unwrap();
        let cost = db.automation_run_cost("run-cost").unwrap();
        assert_eq!(cost["amount"], "0.001637988", "exact decimal addition, no rounding to cents");
        assert_eq!(cost["reported"], 2);
        assert_eq!(cost["unreported"], 1);
        assert_eq!(db.automation_run_get("run-cost").unwrap()["cost"]["amount"], "0.001637988");
        assert!(db.automation_run_cost_at_least("run-cost", "0.0016").unwrap());
        assert!(!db.automation_run_cost_at_least("run-cost", "0.002").unwrap());
        let recent = db.automation_costs_recent(&id, 20).unwrap();
        assert_eq!(recent["pricedRuns"], 1);
        assert_eq!(recent["total"], "0.001637988");
        assert_eq!(recent["currency"], "USD");
        // A run that reported nothing never reaches a check-in.
        let quiet = db.automation_run_insert("run-quiet", &id, Some("s-quiet"), "completed", None, None, &now_text()).unwrap();
        assert_eq!(quiet["cost"]["amount"], Value::Null);
        assert!(!db.automation_run_cost_at_least("run-quiet", "0.0001").unwrap());
        assert_eq!(db.automation_costs_recent(&id, 20).unwrap()["pricedRuns"], 1, "an unreported run is not averaged in as zero");
    }

    #[test]
    fn automation_provenance_records_who_authorised_and_a_waiting_row_is_not_enabled_by_an_edit() {
        let (db, agent_id) = fixture();
        // A bot proposal: a bot, no approved definition until the owner acts.
        let proposed = db.automation_create(&json!({"agentId":agent_id,"name":"Proposed","prompt":"p","schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"},"enabled":false,"createdBy":"agent","pauseReason":"needs_approval","sourceMessageId":"message-1"})).unwrap();
        assert_eq!(proposed["authorisedBy"], "bot");
        assert_eq!(proposed["authorisedMessageId"], "message-1");
        assert_eq!(proposed["approvedAt"], Value::Null);
        let id = proposed["id"].as_str().unwrap().to_owned();
        // Editing a waiting row changes it but never approves it.
        let edited = db.automation_update(&id, &json!({"name":"Proposed again"})).unwrap();
        assert_eq!(edited["definitionChanged"], true);
        assert_eq!(edited["pauseReason"], "needs_approval");
        assert_eq!(edited["approvedAt"], Value::Null);
        assert_eq!(edited["authorisedBy"], "bot");
        // The owner approves it.
        let approved = db.automation_resume(&id, Some("message-2")).unwrap();
        assert_eq!(approved["authorisedBy"], "owner");
        assert_eq!(approved["authorisedMessageId"], "message-2");
        assert!(approved["approvedAt"].is_string());
        // A later edit by the owner re-records the definition and the authoriser.
        let changed = db.automation_update(&id, &json!({"prompt":"do something else"})).unwrap();
        assert_eq!(changed["definitionChanged"], true);
        assert_eq!(changed["authorisedBy"], "owner");
        assert!(changed["approvedAt"].is_string(), "a definition change re-records the owner's approval");
        // An identical save is not a change.
        let same = db.automation_update(&id, &json!({"prompt":"do something else"})).unwrap();
        assert_eq!(same["definitionChanged"], false);
        // The owner's `approve` turns a proposal on.
        let second = db.automation_create(&json!({"agentId":agent_id,"name":"Second","prompt":"p","schedule":{"kind":"cron","cron":"0 10 * * *","timezone":"UTC"},"enabled":false,"createdBy":"agent","pauseReason":"needs_approval"})).unwrap();
        let second_id = second["id"].as_str().unwrap().to_owned();
        let approved = db.automation_update(&second_id, &json!({"approve":true})).unwrap();
        assert_eq!(approved["enabled"], true);
        assert_eq!(approved["pauseReason"], Value::Null);
        assert_eq!(approved["authorisedBy"], "owner");
        assert!(approved["approvedAt"].is_string());
    }

    #[test]
    fn automation_spend_check_is_a_bounded_decimal() {
        let (db, agent_id) = fixture();
        for bad in [json!("-1"), json!("1.234"), json!("10001"), json!("abc"), json!(2)] {
            let mut input = cron_task(&agent_id, "Check", false);
            input["spendCheckUsd"] = bad.clone();
            assert!(db.automation_create(&input).is_err(), "should reject {bad}");
        }
        let mut input = cron_task(&agent_id, "Check", false);
        input["spendCheckUsd"] = json!("2.5");
        let created = db.automation_create(&input).unwrap();
        assert_eq!(created["spendCheckUsd"], "2.50");
        let cleared = db.automation_update(created["id"].as_str().unwrap(), &json!({"spendCheckUsd":null})).unwrap();
        assert_eq!(cleared["spendCheckUsd"], Value::Null);
        let skip = db.automation_update(created["id"].as_str().unwrap(), &json!({"skipUnchanged":true})).unwrap();
        assert_eq!(skip["skipUnchanged"], true);
        assert_eq!(skip["definitionChanged"], true, "the skip setting is part of the approved definition");
        db.automation_set_fingerprint(created["id"].as_str().unwrap(), Some("abc123")).unwrap();
        assert_eq!(db.automation_get(created["id"].as_str().unwrap()).unwrap()["lastFingerprint"], "abc123");
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    fn fixture() -> (Storage, String, String) {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-mem","provider":"codex","status":"online"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name":"Memory","runtimeId":"rt-mem"})).unwrap();
        let (project, _) = db.project_create("Proj", None).unwrap();
        (db, agent["id"].as_str().unwrap().to_owned(), project["id"].as_str().unwrap().to_owned())
    }
    fn note(scope: &str, scope_id: Option<&str>, title: &str, body: &str) -> Value {
        let mut input = json!({"scope":scope,"kind":"fact","title":title,"body":body});
        if let Some(id) = scope_id { input["scopeId"] = json!(id); }
        input
    }

    #[test]
    fn fts5_is_available_and_schema_is_idempotent() {
        let (db, agent, _) = fixture();
        {
            let c = db.conn.lock().unwrap();
            ensure_memory_schema(&c).unwrap();
            ensure_memory_schema(&c).unwrap();
            let fts: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='memory_fts')", [], |r| r.get(0)).unwrap();
            assert!(fts, "bundled rusqlite must provide FTS5");
        }
        db.memory_create(&note("blob", Some(&agent), "Deploy notes", "The release runs on staging first")).unwrap();
        let hits = db.memory_visible_search(&agent, None, "release", 8).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["title"], "Deploy notes");
    }

    #[test]
    fn a_query_is_ranked_by_relevance() {
        let (db, agent, _) = fixture();
        db.memory_create(&note("blob", Some(&agent), "Second", "ranking appears once")).unwrap();
        db.memory_create(&note("blob", Some(&agent), "First", "ranking ranking ranking")).unwrap();
        let hits = db.memory_visible_search(&agent, None, "ranking", 8).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0]["title"], "First", "the denser match ranks first");
    }

    #[test]
    fn crud_and_optimistic_versions() {
        let (db, agent, _) = fixture();
        let created = db.memory_create(&note("blob", Some(&agent), "Coffee", "The user prefers oat milk")).unwrap();
        assert_eq!(created["version"], 1);
        assert_eq!(created["reviewed"], true);
        assert_eq!(created["origin"], "user");
        let id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(db.memory_get(&id).unwrap()["title"], "Coffee");
        let updated = db.memory_update(&id, 1, &json!({"body":"The user prefers oat milk, no sugar"}), "user").unwrap();
        assert_eq!(updated["version"], 2);
        assert_eq!(updated["body"], "The user prefers oat milk, no sugar");
        assert!(matches!(db.memory_update(&id, 1, &json!({"title":"Stale"}), "user"), Err(StorageError::AgentConflict)));
        assert!(matches!(db.memory_update(&id, 2, &json!({"importance":200}), "user"), Err(StorageError::InvalidAgent)));
        assert_eq!(db.memory_list(&json!({})).unwrap().len(), 1);
        assert_eq!(db.memory_list(&json!({"scope":"blob","scopeId":agent})).unwrap().len(), 1);
        assert_eq!(db.memory_list(&json!({"scope":"project"})).unwrap().len(), 0);
        assert_eq!(db.memory_list(&json!({"query":"oat"})).unwrap().len(), 1);
        assert_eq!(db.memory_list(&json!({"query":"missing-term"})).unwrap().len(), 0);
    }

    #[test]
    fn soft_delete_restore_and_version_history() {
        let (db, agent, _) = fixture();
        let created = db.memory_create(&note("blob", Some(&agent), "Note", "initial body")).unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        let deleted = db.memory_delete(&id, Some(1), "user").unwrap();
        assert!(deleted["deletedAt"].is_string());
        assert_eq!(db.memory_list(&json!({})).unwrap().len(), 0, "soft-deleted records leave the list");
        assert_eq!(db.memory_list(&json!({"includeDeleted":true})).unwrap().len(), 1);
        assert_eq!(db.memory_visible_search(&agent, None, "initial", 8).unwrap().len(), 0, "deleted rows leave the index");
        assert!(matches!(db.memory_delete(&id, None, "user"), Err(StorageError::AgentConflict)));
        let restored = db.memory_restore(&id).unwrap();
        assert!(restored["deletedAt"].is_null());
        assert_eq!(db.memory_visible_search(&agent, None, "initial", 8).unwrap().len(), 1);
        for index in 0..15 {
            db.memory_update(&id, index + 1, &json!({"body": format!("body {index}")}), "user").unwrap();
        }
        let c = db.conn.lock().unwrap();
        let versions: i64 = c.query_row("SELECT COUNT(*) FROM memory_versions WHERE record_id=?1", [&id], |r| r.get(0)).unwrap();
        assert_eq!(versions, 10, "only the ten newest versions are kept");
    }

    #[test]
    fn catalog_orders_pinned_then_importance_then_recency() {
        let (db, agent, _) = fixture();
        db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"A","body":"aaa","importance":10})).unwrap();
        db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"B","body":"bbb","importance":1,"pinned":true})).unwrap();
        db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"C","body":"ccc","importance":90})).unwrap();
        let order = db.memory_visible_catalog(&agent, None).unwrap().iter().map(|record| record["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(order, ["B", "C", "A"]);
    }

    #[test]
    fn caps_are_enforced_per_scope() {
        let (db, agent, _) = fixture();
        for index in 0..300 {
            db.memory_create(&note("blob", Some(&agent), &format!("Note {index}"), "body")).unwrap();
        }
        assert!(matches!(db.memory_create(&note("blob", Some(&agent), "Overflow", "body")), Err(StorageError::InvalidAgent)));
    }

    #[test]
    fn visibility_is_scoped_to_blob_project_and_shared() {
        let (db, agent_a, project) = fixture();
        let (agent_b, _) = db.agent_create(&json!({"name":"Other","runtimeId":"rt-mem"})).unwrap();
        let agent_b = agent_b["id"].as_str().unwrap().to_owned();
        db.memory_create(&note("blob", Some(&agent_a), "A private", "only agent a")).unwrap();
        db.memory_create(&note("blob", Some(&agent_b), "B private", "only agent b")).unwrap();
        db.memory_create(&note("project", Some(&project), "Project", "shared within the project")).unwrap();
        db.memory_create(&note("shared", None, "Shared", "everyone")).unwrap();
        let catalog = db.memory_visible_catalog(&agent_a, Some(&project)).unwrap();
        let titles = catalog.iter().filter_map(|row| row["title"].as_str()).collect::<Vec<_>>();
        assert!(titles.contains(&"A private") && titles.contains(&"Project") && titles.contains(&"Shared"));
        assert!(!titles.contains(&"B private"), "another blob's private notes are never visible");
        let b_catalog = db.memory_visible_catalog(&agent_b, None).unwrap();
        let b_titles = b_catalog.iter().filter_map(|row| row["title"].as_str()).collect::<Vec<_>>();
        assert!(!b_titles.contains(&"A private") && !b_titles.contains(&"Project"), "no project when the blob has none");
        assert!(db.memory_visible_get(catalog[0]["id"].as_str().unwrap(), &agent_a, Some(&project)).unwrap().is_some());
    }

    #[test]
    fn unreviewed_records_are_hidden_until_approved() {
        let (db, agent, _) = fixture();
        let mut input = note("blob", Some(&agent), "Agent note", "written by the agent");
        input["origin"] = json!("agent");
        input["reviewed"] = json!(false);
        let created = db.memory_create(&input).unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(created["reviewed"], false);
        assert_eq!(db.memory_visible_search(&agent, None, "agent", 8).unwrap().len(), 0, "unreviewed records are not searchable");
        assert!(db.memory_visible_get(&id, &agent, None).unwrap().is_none());
        assert_eq!(db.memory_visible_catalog(&agent, None).unwrap().len(), 0);
        assert_eq!(db.memory_list(&json!({"status":"unreviewed"})).unwrap().len(), 1, "the review list still sees it");
        let approved = db.memory_approve(&id).unwrap();
        assert_eq!(approved["reviewed"], true);
        assert_eq!(db.memory_visible_search(&agent, None, "agent", 8).unwrap().len(), 1);
        assert!(db.memory_visible_get(&id, &agent, None).unwrap().is_some());
        assert_eq!(db.memory_visible_catalog(&agent, None).unwrap().len(), 1);
    }

    #[test]
    fn create_validates_scope_scope_id_kind_and_lengths() {
        let (db, agent, _) = fixture();
        assert!(db.memory_create(&json!({"scope":"galaxy","kind":"fact","title":"t","body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":"missing","kind":"fact","title":"t","body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"project","scopeId":"missing","kind":"fact","title":"t","body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"rumour","title":"t","body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"","body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":&"t".repeat(121),"body":"b"})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"t","body":&"b".repeat(2001)})).is_err());
        assert!(db.memory_create(&json!({"scope":"blob","scopeId":agent,"kind":"fact","title":"t","body":"b","tags":["a","b","c","d","e","f","g","h","i"]})).is_err());
        assert!(db.memory_create(&json!({"scope":"shared","kind":"fact","title":"t","body":"b","tags":[]})).is_ok());
    }

    #[test]
    fn notification_level_column_is_idempotent_and_round_trips_in_dtos_and_events() {
        let root = std::env::temp_dir().join(format!("retinue-notify-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("db.sqlite");
        let kept_id;
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-notify","provider":"codex"})).unwrap();
            let (agent, events) = db.agent_create(&json!({"name":"Quiet","runtimeId":"rt-notify","notificationLevel":"muted"})).unwrap();
            assert_eq!(agent["notificationLevel"], "muted");
            assert_eq!(events[0]["payload"]["notificationLevel"], "muted");
            kept_id = agent["id"].as_str().unwrap().to_owned();
            let (default_agent, _) = db.agent_create(&json!({"name":"Loud","runtimeId":"rt-notify"})).unwrap();
            assert_eq!(default_agent["notificationLevel"], "all", "a missing level normalises to all");
            assert!(db.agent_list(false, None).unwrap()[0]["notificationLevel"].is_string());
            let columns: i64 = db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM pragma_table_info('agents') WHERE name='notification_level'", [], |r| r.get(0)).unwrap();
            assert_eq!(columns, 1);
            assert!(db.agent_create(&json!({"name":"Bad","runtimeId":"rt-notify","notificationLevel":"loud"})).is_err());
            let (updated, events) = db.agent_update(&kept_id, &json!({"notificationLevel":"input"})).unwrap();
            assert_eq!(updated["notificationLevel"], "input");
            assert_eq!(events[0]["payload"]["notificationLevel"], "input");
            let (cleared, _) = db.agent_update(&kept_id, &json!({"notificationLevel":null})).unwrap();
            assert_eq!(cleared["notificationLevel"], "all");
            assert!(db.agent_update(&kept_id, &json!({"notificationLevel":"loud"})).is_err());
        }
        {
            // Reopening an existing database re-runs the additive column ensure.
            let db = Storage::open(&path).unwrap();
            assert_eq!(db.agent_get(&kept_id).unwrap()["notificationLevel"], "all");
            let columns: i64 = db.conn.lock().unwrap().query_row("SELECT COUNT(*) FROM pragma_table_info('agents') WHERE name='notification_level'", [], |r| r.get(0)).unwrap();
            assert_eq!(columns, 1);
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn session_project_backfill_is_idempotent() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-p","provider":"codex"})).unwrap();
        let project = db.project_create("Repo", Some("C:/repo")).unwrap().0;
        let project_id = project["id"].as_str().unwrap().to_owned();
        db.create_session("old", "rt-p", "codex", "C:/repo", "Old").unwrap();
        // Clear the marker and run the one-off backfill as an older database would.
        {
            let c = db.conn.lock().unwrap();
            c.execute("DELETE FROM settings WHERE key='migration.sessionProjectBackfill'", []).unwrap();
            ensure_session_project_backfill(&c).unwrap();
            let stamp: Option<String> = c.query_row("SELECT json_extract(data,'$.projectId') FROM sessions WHERE id='old'", [], |r| r.get(0)).unwrap();
            assert_eq!(stamp.as_deref(), Some(project_id.as_str()));
        }
        // With the marker set, a later run rewrites nothing.
        db.conn.lock().unwrap().execute("UPDATE sessions SET data=json_remove(data,'$.projectId') WHERE id='old'", []).unwrap();
        {
            let c = db.conn.lock().unwrap();
            ensure_session_project_backfill(&c).unwrap();
            let stamp: Option<String> = c.query_row("SELECT json_extract(data,'$.projectId') FROM sessions WHERE id='old'", [], |r| r.get(0)).unwrap();
            assert_eq!(stamp, None, "the marker keeps the backfill to a single run");
        }
        // A session outside every project stays unstamped.
        db.create_session("elsewhere", "rt-p", "codex", "C:/elsewhere", "Other").unwrap();
        {
            let c = db.conn.lock().unwrap();
            c.execute("DELETE FROM settings WHERE key='migration.sessionProjectBackfill'", []).unwrap();
            ensure_session_project_backfill(&c).unwrap();
            let stamp: Option<String> = c.query_row("SELECT json_extract(data,'$.projectId') FROM sessions WHERE id='elsewhere'", [], |r| r.get(0)).unwrap();
            assert_eq!(stamp, None);
        }
    }
    #[test]
    fn manager_migration_demotes_every_leader_once_and_is_marked() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-manager","provider":"codex"})).unwrap();
        let (leader, _) = db.agent_create(&json!({"name":"Old Lead","runtimeId":"rt-manager"})).unwrap();
        let id = leader["id"].as_str().unwrap().to_owned();
        assert!(leader["systemRole"].is_null(), "an ordinary bot carries no system role");
        // The open that built this database already stamped the marker.
        assert_eq!(db.settings().unwrap()["migration.managerIntroduced"], true);
        // Simulate a database from before the migration: no marker, one leader.
        {
            let c = db.conn.lock().unwrap();
            c.execute("DELETE FROM settings WHERE key='migration.managerIntroduced'", []).unwrap();
            c.execute("UPDATE agents SET leader=1 WHERE id=?1", [id.as_str()]).unwrap();
            ensure_team_schema(&c).unwrap();
        }
        assert_eq!(db.agent_get(&id).unwrap()["leader"], false, "the one-time migration clears every leader flag");
        assert_eq!(db.settings().unwrap()["migration.managerIntroduced"], true);
        // With the marker back, a later leader choice survives a re-run.
        db.agent_set_team(&id, &json!({"leader":true})).unwrap();
        ensure_team_schema(&db.conn.lock().unwrap()).unwrap();
        assert_eq!(db.agent_get(&id).unwrap()["leader"], true, "the marker keeps the migration to a single run");
    }
    #[test]
    fn manager_ensure_is_singular_and_the_unique_index_holds() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-manager","provider":"codex"})).unwrap();
        assert!(db.manager_agent().unwrap().is_none());
        let (manager, events) = db.agent_create(&json!({"name":"Manager","runtimeId":"rt-manager","role":"Manager","description":"Runs your team.","systemRole":"manager"})).unwrap();
        assert_eq!(events[0]["type"], "agent.changed");
        assert_eq!((manager["systemRole"].as_str(), manager["role"].as_str(), manager["projectId"].is_null()), (Some("manager"), Some("Manager"), true));
        assert_eq!(db.manager_agent().unwrap().unwrap()["id"], manager["id"]);
        // Ordinary bots and the snapshot both carry the field; only one is a manager.
        db.agent_create(&json!({"name":"Worker","runtimeId":"rt-manager"})).unwrap();
        assert_eq!(db.agent_list(false, None).unwrap().iter().filter(|agent| agent["systemRole"].as_str() == Some("manager")).count(), 1);
        assert_eq!(db.snapshot().unwrap()["agents"].as_array().unwrap().iter().filter(|agent| agent["systemRole"].as_str() == Some("manager")).count(), 1);
        // A second manager row is refused both by the storage guard ...
        assert!(matches!(db.agent_create(&json!({"name":"Second","runtimeId":"rt-manager","systemRole":"manager"})), Err(StorageError::AgentConflict)));
        // ... and by the partial unique index itself.
        assert!(db.conn.lock().unwrap().execute("INSERT INTO agents(id,name,name_key,runtime_id,sort_order,created_at,updated_at,system_role) VALUES('row-2','Row 2','row 2','rt-manager',0,'now','now','manager')", []).is_err());
    }
    #[test]
    fn the_manager_cannot_be_removed_given_a_project_or_demoted() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-manager","provider":"codex"})).unwrap();
        let (manager, _) = db.agent_create(&json!({"name":"Manager","runtimeId":"rt-manager","role":"Manager","systemRole":"manager"})).unwrap();
        let id = manager["id"].as_str().unwrap().to_owned();
        let (mate, _) = db.agent_create(&json!({"name":"Mate","runtimeId":"rt-manager"})).unwrap();
        let project_id = db.project_create("Board", None).unwrap().0["id"].as_str().unwrap().to_owned();
        assert!(matches!(db.agent_set_team(&id, &json!({"projectId":project_id})), Err(StorageError::AgentConflict)));
        assert!(matches!(db.agent_set_team(&id, &json!({"leader":false})), Err(StorageError::AgentConflict)));
        assert!(matches!(db.agent_archive(&id), Err(StorageError::AgentConflict)));
        // A null project, a role and a hidden flag are still fine.
        db.agent_set_team(&id, &json!({"projectId":null,"role":"Chief","hidden":true})).unwrap();
        assert_eq!(db.agent_get(&id).unwrap()["role"], "Chief");
        // Its name, instructions and model change through the normal update path;
        // the system role is not updatable, so it cannot be demoted.
        let (updated, _) = db.agent_update(&id, &json!({"name":"Chief","model":"gpt-6.1-sol","thinking":"high","instructions":"New style."})).unwrap();
        assert_eq!((updated["name"].as_str(), updated["model"].as_str(), updated["systemRole"].as_str()), (Some("Chief"), Some("gpt-6.1-sol"), Some("manager")));
        assert_eq!(db.manager_agent().unwrap().unwrap()["id"], manager["id"]);
        // The guard only protects the Manager: an ordinary bot still archives.
        db.agent_archive(mate["id"].as_str().unwrap()).unwrap();
    }
    #[test]
    fn backup_import_never_creates_a_second_manager() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-manager","provider":"codex"})).unwrap();
        let (manager, _) = db.agent_create(&json!({"name":"Manager","runtimeId":"rt-manager","role":"Manager","systemRole":"manager"})).unwrap();
        let manager_id = manager["id"].as_str().unwrap().to_owned();
        let plan = json!({"bots":[{"exportId":"export-1","resolution":"rename","leader":false,"fields":{"name":"Imported Chief","runtimeId":"rt-manager","role":"","description":"","instructions":"","color":"mint","systemRole":"manager"}}],"memory":[],"automations":[],"settings":[]});
        assert_eq!(db.backup_import(&plan).unwrap()["bots"], 1);
        let imported = db.agent_list(false, None).unwrap().into_iter().find(|agent| agent["name"] == "Imported Chief").expect("imported bot");
        assert!(imported["systemRole"].is_null(), "an imported manager row becomes an ordinary bot");
        assert_eq!(db.manager_agent().unwrap().unwrap()["id"], manager_id.as_str(), "backup import keeps the local Manager");
        // Replacing the local Manager with an incoming row leaves its role alone.
        let replaced = json!({"bots":[{"exportId":"export-2","resolution":"replace","replaceAgentId":manager_id,"leader":false,"fields":{"name":"Manager","runtimeId":"rt-manager","description":"Still runs the team."}}],"memory":[],"automations":[],"settings":[]});
        assert_eq!(db.backup_import(&replaced).unwrap()["bots"], 1);
        assert_eq!(db.agent_get(&manager_id).unwrap()["systemRole"], "manager");
    }

    #[test]
    fn proposals_are_cards_the_question_sweep_ignores_and_a_decision_resolves_them() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-prop","provider":"codex","status":"online"})).unwrap();
        db.create_session_for_agent("s-prop","rt-prop","codex",".","Manager",None).unwrap();
        // A proposal is written to both tables: the durable record and the card.
        let permission = json!({"id":"prop-1","sessionId":"s-prop","kind":"proposal","category":"proposal","title":"Create the project X","detail":null,"risk":"none","choices":["approve","reject"],"proposal":{"id":"prop-1","kind":"project","payload":{"name":"X"}},"status":"pending"});
        db.insert_proposal(&json!({"id":"prop-1","sessionId":"s-prop","agentId":null,"kind":"project","payload":{"name":"X"}}),&permission,"2026-01-01T00:00:00.000Z","2000-01-01T00:00:00.000Z").unwrap();
        assert_eq!(db.proposal_get("prop-1").unwrap()["status"].as_str(), Some("pending"));
        assert_eq!(db.permission_kind("prop-1").unwrap().as_deref(), Some("proposal"));
        assert_eq!(db.snapshot().unwrap()["permissions"][0]["proposal"]["kind"], "project");
        // An expired proposal card is not a lapsed *question*: the question sweep
        // leaves it for `expire_due_proposals`.
        assert!(db.expire_due_questions("2030-01-01T00:00:00.000Z").unwrap().is_empty());
        db.insert_question("q-1","s-prop","mcp:x","Old",&json!([]),Some("2000-01-01T00:00:00.000Z")).unwrap();
        assert_eq!(db.expire_due_questions("2030-01-01T00:00:00.000Z").unwrap().len(), 1);
        // The 24-hour cutoff lapses the proposal and its card together.
        let expired = db.expire_due_proposals("2026-06-01T00:00:00.000Z","2026-06-01T00:00:00.000Z").unwrap();
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0]["id"].as_str(), Some("prop-1"));
        assert_eq!(db.proposal_get("prop-1").unwrap()["status"].as_str(), Some("expired"));
        assert_eq!(db.permission_get("prop-1").unwrap()["status"].as_str(), Some("expired"));
        // Only a pending proposal can be decided, and a decision resolves the card.
        assert!(!db.proposal_decide("prop-1","approved",Some(&json!({})),"approve","2026-07-01T00:00:00.000Z").unwrap());
        db.insert_proposal(&json!({"id":"prop-2","sessionId":"s-prop","agentId":null,"kind":"bot","payload":{"name":"Scout"}}),&json!({"id":"prop-2","kind":"proposal","choices":["approve","reject"]}),"2026-06-01T00:00:00.000Z","2026-07-01T00:00:00.000Z").unwrap();
        assert!(db.proposal_decide("prop-2","approved",Some(&json!({"agentId":"a"})),"approve","2026-06-02T00:00:00.000Z").unwrap());
        let row = db.proposal_get("prop-2").unwrap();
        assert_eq!(row["status"].as_str(), Some("approved"));
        assert_eq!(row["result"]["agentId"], "a");
        assert_eq!(db.permission_get("prop-2").unwrap()["choice"], "approve");
        assert!(!db.proposal_decide("prop-2","rejected",None,"reject","2026-06-03T00:00:00.000Z").unwrap(), "the second decision loses");
    }

    #[test]
    fn the_proposal_kind_check_widens_to_profile_and_keeps_old_rows() {
        let db = Storage::open_in_memory().unwrap();
        // Rebuild the D2 shape (no `profile`) and store a row in it, then run the
        // D3 ensure again: the CHECK must widen without losing the row.
        {
            let c = db.conn.lock().unwrap();
            c.execute_batch(
                "DROP TABLE proposals;
                 CREATE TABLE proposals(
                     id TEXT PRIMARY KEY NOT NULL,
                     session_id TEXT NOT NULL,
                     agent_id TEXT,
                     kind TEXT NOT NULL CHECK(kind IN ('project','bot','task','playbook')),
                     payload TEXT NOT NULL CHECK(json_valid(payload)),
                     status TEXT NOT NULL CHECK(status IN ('pending','approved','rejected','expired')),
                     result TEXT CHECK(result IS NULL OR json_valid(result)),
                     created_at TEXT NOT NULL,
                     decided_at TEXT
                 );
                 CREATE INDEX idx_proposals_status ON proposals(status, created_at);",
            ).unwrap();
            c.execute("INSERT INTO proposals(id,session_id,agent_id,kind,payload,status,created_at) VALUES('p-old','s','a','project','{\"name\":\"X\"}','pending','2026-01-01T00:00:00.000Z')", []).unwrap();
            ensure_proposal_schema(&c).unwrap();
            let ddl: String = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='proposals'", [], |r| r.get(0)).unwrap();
            assert!(ddl.contains("'profile'"), "the rebuilt CHECK accepts profile");
            let kept: i64 = c.query_row("SELECT COUNT(*) FROM proposals WHERE id='p-old'", [], |r| r.get(0)).unwrap();
            assert_eq!(kept, 1, "the rebuild copies every existing row");
        }
        db.upsert_runtime(&json!({"id":"rt-prof","provider":"codex","status":"online"})).unwrap();
        db.create_session_for_agent("s-prof","rt-prof","codex",".","Manager",None).unwrap();
        assert!(db.insert_proposal(&json!({"id":"p-profile","sessionId":"s-prof","agentId":null,"kind":"profile","payload":{"op":"set"}}),&json!({"id":"p-profile","kind":"proposal"}),"2026-01-01T00:00:00.000Z","2000-01-01T00:00:00.000Z").is_ok());
    }

    #[test]
    fn manager_profile_is_unique_per_category_and_key_and_can_be_locked() {
        let db = Storage::open_in_memory().unwrap();
        let first = db.manager_profile_put("identity", "name", "Sico", "said", None).unwrap();
        assert_eq!(first["locked"], false);
        assert_eq!(first["source"], "said");
        // A second write with the same (category, key) updates in place.
        let updated = db.manager_profile_put("identity", "name", "Sico Vibes", "corrected", Some(true)).unwrap();
        assert_eq!(updated["id"], first["id"], "the unique pair is one row");
        assert_eq!(updated["value"], "Sico Vibes");
        assert_eq!(updated["locked"], true);
        // A lock is kept when a later write does not speak to it.
        let kept = db.manager_profile_put("identity", "name", "Sico V", "learned", None).unwrap();
        assert_eq!(kept["locked"], true);
        db.manager_profile_put("style", "tone", "direct", "learned", None).unwrap();
        let list = db.manager_profile_list().unwrap();
        assert_eq!(list.len(), 2, "two distinct keys, one category");
        assert_eq!(list[0]["key"], "name", "locked rows sort first");
        assert_eq!(db.manager_profile_get("identity", "name").unwrap().unwrap()["value"], "Sico V");
        assert!(db.manager_profile_delete(first["id"].as_str().unwrap()).unwrap());
        assert!(!db.manager_profile_delete(first["id"].as_str().unwrap()).unwrap());
        assert!(db.manager_profile_delete_key("style", "tone").unwrap());
        assert!(db.manager_profile_list().unwrap().is_empty());
        // Bad shapes are refused before they reach SQLite.
        assert!(matches!(db.manager_profile_put("nope", "k", "v", "said", None), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.manager_profile_put("identity", "k", "v", "guessed", None), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.manager_profile_put("identity", "", "v", "said", None), Err(StorageError::InvalidAgent)));
    }

    #[test]
    fn manager_playbook_is_seeded_and_versions_append() {
        let db = Storage::open_in_memory().unwrap();
        let seeded = db.manager_playbook_current().unwrap();
        assert_eq!(seeded["version"], 1);
        assert_eq!(seeded["author"], "default");
        assert!(seeded["text"].as_str().unwrap().contains("playbook"));
        assert!(seeded["text"].as_str().unwrap().chars().count() <= 6000, "the seed stays small");
        let appended = db.manager_playbook_append("Edited by the user.", "user").unwrap();
        assert_eq!(appended["version"], 2);
        assert_eq!(db.manager_playbook_current().unwrap()["version"], 2);
        db.manager_playbook_append("Edited by the Manager.", "manager").unwrap();
        let history = db.manager_playbook_history().unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0]["version"], 3, "newest first");
        assert_eq!(db.manager_playbook_get(1).unwrap()["author"], "default");
        assert!(matches!(db.manager_playbook_append("x", "default"), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.manager_playbook_append("", "user"), Err(StorageError::InvalidAgent)));
    }

    #[test]
    fn the_manager_handover_flag_round_trips_on_a_session() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-ho","provider":"codex","status":"online"})).unwrap();
        db.create_session_for_agent("s-ho","rt-ho","codex",".","Manager",None).unwrap();
        assert!(!db.session_manager_handover("s-ho").unwrap());
        db.set_session_manager_handover("s-ho", true).unwrap();
        assert!(db.session_manager_handover("s-ho").unwrap());
        db.set_session_manager_handover("s-ho", false).unwrap();
        assert!(!db.session_manager_handover("s-ho").unwrap());
    }
}

#[cfg(test)]
mod phase8_subagent_tests {
    use super::*;

    #[test]
    fn the_task_row_says_which_subagent() {
        // Claude's Agent tool (formerly Task) names the sub-agent it starts in
        // its input; the row keeps that, so it need not read the provider's
        // private transcript.
        let started = tool_detail("Agent", &json!({"type":"tool_use","name":"Agent","input":{"description":"Count lines in a.txt","prompt":"read it","subagent_type":"general-purpose"}}));
        assert_eq!(started["subagent"], json!({"type":"general-purpose","model":null,"description":"Count lines in a.txt"}));
        let named = tool_detail("Agent", &json!({"input":{"description":"Search","subagent_type":"explore","model":"claude-haiku-5-5"}}));
        assert_eq!(named["subagent"], json!({"type":"explore","model":"claude-haiku-5-5","description":"Search"}));
        assert!(tool_detail("Bash", &json!({"input":{"command":"ls"}})).get("subagent").is_none(), "an ordinary tool starts no sub-agent");
    }

    #[test]
    fn an_antigravity_subagent_row_says_which_worker_it_started() {
        // Antigravity's own sub-agents (3 December 2026): the adapter names the
        // worker in the row's raw event, because the provider's launch input has
        // no `subagent_type`. The window groups steps on `detail.subagent`.
        let row = tool_detail("other", &json!({"name": "invoke_subagent", "subagent": {"type": "researcher", "model": null, "description": "Audit the tests"}}));
        assert_eq!(row["subagent"], json!({"type": "researcher", "model": null, "description": "Audit the tests"}));
        // A quiet management row carries none, so it never becomes a group.
        let quiet = tool_detail("other", &json!({"name": "manage_subagents", "input": {"Action": "list"}}));
        assert!(quiet.get("subagent").is_none());
    }

    #[test]
    fn a_subagent_row_keeps_its_parent_and_its_output() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-sub","provider":"claude"})).unwrap();
        db.create_session("s-sub", "rt-sub", "claude", ".", "Sub").unwrap();
        db.create_turn("t-sub", "s-sub").unwrap();
        db.upsert_tool_in_turn("s-sub", Some("t-sub"), "parent-row", "Agent", "Agent", "running", &json!({"name":"Agent","input":{"subagent_type":"general-purpose","description":"Count lines"}}), None).unwrap();
        db.upsert_tool_in_turn("s-sub", Some("t-sub"), "child-row", "Read", "Read a.txt", "running", &json!({"name":"Read","input":{"file_path":"a.txt"}}), Some("parent-row")).unwrap();
        assert_eq!(db.append_tool_output("unknown-row", "text").unwrap(), None, "an unknown row is reported, never invented");
        assert_eq!(db.append_tool_output("parent-row", "4").unwrap().expect("the parent row exists")["detail"]["output"], "4");
        db.append_tool_output("parent-row", "and a second line").unwrap();
        // The tool result that finishes the child does not repeat the parent.
        db.upsert_tool_in_turn("s-sub", Some("t-sub"), "child-row", "other", "Tool", "completed", &json!({"type":"tool_result","tool_use_id":"child-row","content":[{"type":"text","text":"ok"}]}), None).unwrap();
        let detail = db.session_detail("s-sub").unwrap();
        let rows = detail["tools"].as_array().unwrap();
        let child = rows.iter().find(|row| row["id"] == "child-row").unwrap();
        assert_eq!(child["parentToolCallId"], "parent-row", "a completion that does not repeat the parent keeps it");
        let parent = rows.iter().find(|row| row["id"] == "parent-row").unwrap();
        assert!(parent["parentToolCallId"].is_null(), "the parent's own row has none");
        assert_eq!(parent["detail"]["output"], "4\nand a second line");
        assert_eq!(parent["detail"]["subagent"]["type"], "general-purpose");
    }

    #[test]
    fn a_subagent_output_stays_bounded() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-sub2","provider":"claude"})).unwrap();
        db.create_session("s-sub2", "rt-sub2", "claude", ".", "Sub").unwrap();
        db.upsert_tool_in_turn("s-sub2", None, "row", "Agent", "Agent", "running", &json!({"input":{"subagent_type":"general-purpose"}}), None).unwrap();
        for _ in 0..4 { db.append_tool_output("row", &"x".repeat(DETAIL_TEXT_LIMIT / 2)).unwrap(); }
        let detail = db.session_detail("s-sub2").unwrap();
        let output = detail["tools"][0]["detail"]["output"].as_str().unwrap();
        assert!(output.chars().count() <= DETAIL_TEXT_LIMIT + 1, "{}", output.chars().count());
    }
}

#[cfg(test)]
mod fix39_activity_tests {
    use super::*;

    #[test]
    fn valid_look_accepts_new_and_legacy_shapes() {
        for shape in ["circle", "pebble", "squircle", "round", "organic", "boxy", "capsule", "cloud", "droplet", "hexagon", "sun", "triangle", "cat"] {
            assert!(valid_look(&json!({"shape":shape,"seed":"stable"})), "{shape}");
        }
        assert!(!valid_look(&json!({"shape":"unknown"})));
    }

    #[test]
    fn valid_look_accepts_only_known_art_and_paint() {
        for art in ["robot", "robot-flat", "robot-pop", "robot-dot", "blob", "painted"] {
            assert!(valid_look(&json!({"shape":"circle","art":art})), "{art}");
        }
        for paint in ["classic", "cube", "star", "flower", "pear", "peanut", "ghost", "bunny", "kitty", "ufo", "boxbot", "tile"] {
            assert!(valid_look(&json!({"shape":"circle","paint":paint})), "{paint}");
        }
        assert!(valid_look(&json!({"shape":"circle","art":null,"paint":null})));
        assert!(valid_look(&json!({"shape":"circle","art":"robot-flat","paint":"ufo","bot":{"shape":"square"}})));
        assert!(!valid_look(&json!({"shape":"circle","art":"glossy"})));
        assert!(!valid_look(&json!({"shape":"circle","paint":"round"})));
        assert!(!valid_look(&json!({"shape":"circle","art":"robot","extra":true})));
    }

    #[test]
    fn valid_look_accepts_shipped_and_uploaded_photos_only() {
        assert!(valid_look(&json!({"shape":"circle","photo":"photo-17"})));
        assert!(valid_look(&json!({"shape":"circle","photo":"data:image/webp;base64,UklGRg=="})));
        assert!(valid_look(&json!({"shape":"circle","photo":null})));
        for bad in [json!("photo-x"), json!("photo-1234"), json!("https://example.com/a.png"), json!("data:image/svg+xml;base64,PHN2Zz4="), json!("data:image/png;base64,<script>"), json!(7)] {
            assert!(!valid_look(&json!({"shape":"circle","photo":bad})), "{bad}");
        }
        let huge = format!("data:image/webp;base64,{}", "A".repeat(160_000));
        assert!(!valid_look(&json!({"shape":"circle","photo":huge})));
    }

    #[test]
    fn valid_look_accepts_only_known_icons() {
        for icon in ["logo", "logo-tint", "logo-mono", "px-robot", "px-cat", "px-ghost", "px-alien", "px-fox", "px-frog", "px-owl", "px-bunny", "px-bear", "px-octopus", "px-mushroom", "px-slime", "px-wizard", "px-duck", "px-rocket", "px-bolt", "char-albert-einstein", "char-nikola-tesla", "char-cleopatra", "char-superman", "char-sherlock-holmes", "char-robin-hood", "char-thor", "char-hulk", "char-marie-curie", "char-joan-of-arc", "char-amelia-earhart", "char-sun-wukong", "char-frida-kahlo", "char-captain-marvel", "char-ada-lovelace", "char-ludwig-van-beethoven", "char-charlie-chaplin", "char-william-shakespeare", "char-queen-elizabeth-i", "char-master-chief", "char-sonic", "char-anubis", "char-wolfgang-amadeus-mozart", "char-arthur-morgan", "char-count-dracula", "char-hua-mulan", "char-gandalf", "char-benjamin-franklin", "char-kratos"] {
            assert!(valid_look(&json!({"shape":"circle","icon":icon})), "{icon}");
        }
        assert!(valid_look(&json!({"shape":"circle","icon":null})));
        assert!(valid_look(&json!({"shape":"circle","art":"robot-flat","icon":"logo-tint"})));
        assert!(!valid_look(&json!({"shape":"circle","icon":"px-unknown"})));
        assert!(!valid_look(&json!({"shape":"circle","icon":"char-lara-croft"})));
        assert!(!valid_look(&json!({"shape":"circle","icon":"char-samus-aran"})));
        assert!(!valid_look(&json!({"shape":"circle","icon":"char-unknown"})));
        assert!(!valid_look(&json!({"shape":"circle","icon":7})));
    }

    #[test]
    fn tool_detail_extracts_targets_before_clipping_input() {
        let glob = tool_detail("Glob", &json!({"name":"Glob","input":{"pattern":"**/*.ts","path":"src"}}));
        assert_eq!(glob["pattern"], "**/*.ts");
        assert_eq!(glob["path"], "src");
        let clipped = tool_detail("Glob", &json!({"input":{"aaa":"x".repeat(1600),"pattern":"**/*.rs"}}));
        assert!(!clipped["input"].as_str().unwrap().contains("pattern"));
        assert_eq!(clipped["pattern"], "**/*.rs", "targets survive input clipping");
        let fetch = tool_detail("WebFetch", &json!({"input":{"url":"https://example.com/docs"}}));
        assert_eq!(fetch["url"], "https://example.com/docs");
        let command = "cargo test\nWrite-Output done";
        let bash = tool_detail("Bash", &json!({"input":{"command":command}}));
        assert_eq!(bash["command"], command);
        assert_eq!(bash["label"], "Ran cargo test");
        let read = tool_detail("read", &json!({"rawInput":{"filePath":"README.md"}}));
        assert_eq!(read["path"], "README.md");
    }

    #[test]
    fn audit_followups_label_only_commands_and_count_files() {
        // F4: a non-shell tool with a `command` argument gets no "Ran …" label.
        let mcp = tool_detail("mcpToolCall", &json!({"arguments":{"command":"rm -rf /"}}));
        assert!(mcp.get("label").is_none(), "{mcp}");
        // F6: an empty command line produces no label.
        let empty = tool_detail("Bash", &json!({"input":{"command":"   \n  "}}));
        assert!(empty.get("label").is_none(), "{empty}");
        // F5: a multi-file change records how many files it touched.
        let changes = tool_detail("fileChange", &json!({"changes":[{"path":"a.ts"},{"path":"b.ts"}]}));
        assert_eq!(changes["fileCount"], 2);
        let single = tool_detail("fileChange", &json!({"changes":[{"path":"a.ts"}]}));
        assert!(single.get("fileCount").is_none(), "{single}");
    }
}

#[cfg(test)]
mod p8_watchdog_tests {
    use super::*;
    #[test]
    fn p8_previous_database_migrates_and_recovery_is_claimed_once() {
        let dir = std::env::temp_dir().join(format!("p8-v12-{}",Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prior.db");
        let db = Storage::open(&path).unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        db.create_session("s","r","codex",".","Saved chat").unwrap();
        {
            let c = db.conn.lock().unwrap();
            for column in ["limited_until", "continuation_pending", "recovery_count"] {
                c.execute_batch(&format!("ALTER TABLE sessions DROP COLUMN {column}")).unwrap();
            }
        }
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert!(db.set_setting("experimental.resumeAfterUsageLimits", &json!("yes")).is_err());
        assert_eq!(db.session_detail("s").unwrap()["title"], "Saved chat");
        db.watchdog_limit("s", Some("2026-10-18T12:00:00.000Z")).unwrap();
        assert_eq!(db.session_detail("s").unwrap()["limitedUntil"], "2026-10-18T12:00:00.000Z");
        assert_eq!(db.session_event_summary("s").unwrap()["state"], "limited");
        assert_eq!(db.sessions().unwrap()[0]["limitedUntil"], "2026-10-18T12:00:00.000Z");
        assert!(!db.watchdog_enqueue("s", true, "2026-10-18T11:00:00.000Z").unwrap());
        assert!(db.watchdog_enqueue("s", true, "2026-10-18T12:00:01.000Z").unwrap());
        assert!(!db.watchdog_enqueue("s", true, "2026-10-18T12:00:01.000Z").unwrap());
        assert_eq!(db.queue_list("s").unwrap().len(), 1);
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.queue_list("s").unwrap().len(),1,"recovery survives another restart");
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }
    /// The per-conversation choice column starts at 1. An older database's
    /// already-limited conversations must follow the experiment they were
    /// limited under: off means they do not start resuming.
    #[test]
    fn the_limit_choice_column_does_not_start_resuming_an_old_limited_conversation() {
        let dir = std::env::temp_dir().join(format!("p8-limit-choice-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("prior.db");
        let db = Storage::open(&path).unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        db.create_session("s", "r", "codex", ".", "Saved chat").unwrap();
        db.set_setting("experimental.resumeAfterUsageLimits", &json!(false)).unwrap();
        db.watchdog_limit("s", Some("2026-10-18T12:00:00.000Z")).unwrap();
        {
            let c = db.conn.lock().unwrap();
            for column in ["limit_auto_resume", "limit_snoozed"] {
                c.execute_batch(&format!("ALTER TABLE sessions DROP COLUMN {column}")).unwrap();
            }
        }
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.session_limit_flags("s").unwrap(), (false, false), "already limited, experiment off: it does not start resuming");

        // With the experiment on, the same column addition resumes as it did before.
        {
            let c = db.conn.lock().unwrap();
            for column in ["limit_auto_resume", "limit_snoozed"] {
                c.execute_batch(&format!("ALTER TABLE sessions DROP COLUMN {column}")).unwrap();
            }
        }
        db.set_setting("experimental.resumeAfterUsageLimits", &json!(true)).unwrap();
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.session_limit_flags("s").unwrap(), (true, false), "already limited, experiment on: it resumes");
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }
    /// The owner's snooze (11 November 2026) is its own column: it is present on
    /// every session row only while set, and it never moves the usage-limit
    /// snooze, which belongs to the limit state.
    #[test]
    fn the_owner_snooze_travels_on_every_session_row_and_is_not_the_limit_snooze() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        db.create_session("s","r","codex",".","Chat").unwrap();
        assert!(!db.session_snoozed("s").unwrap());
        assert!(!db.session_snoozed("missing").unwrap(), "a missing conversation is simply not snoozed");
        assert!(db.session_set_snoozed("s", true).unwrap(), "a real change is reported");
        assert!(!db.session_set_snoozed("s", true).unwrap(), "setting it twice changes nothing");
        assert!(db.session_snoozed("s").unwrap());
        let row = db.session_list(false).unwrap().into_iter().find(|row| row["id"]=="s").unwrap();
        assert_eq!(row["snoozed"], json!(true));
        assert!(row.get("limitSnoozed").is_none(), "the limit snooze stays with the limit state");
        assert_eq!(db.session_event_summary("s").unwrap()["snoozed"], json!(true));
        assert_eq!(db.session_detail("s").unwrap()["snoozed"], json!(true));
        assert_eq!(db.session_execution_row("s").unwrap()["snoozed"], json!(true));
        assert!(!db.session_limit_flags("s").unwrap().1, "the two snoozes are separate columns");
        assert!(db.session_set_snoozed("s", false).unwrap());
        for cleared in [db.session_list(false).unwrap()[0].clone(), db.session_event_summary("s").unwrap(), db.session_detail("s").unwrap(), db.session_execution_row("s").unwrap()] {
            assert!(cleared.get("snoozed").is_none(), "{cleared}");
        }
    }
    /// A failure saved after its turn had already completed is a stale label:
    /// the newest turn is the truth. A turn that really failed, was cancelled
    /// or is still running keeps its session exactly as it was.
    #[test]
    fn a_stale_failed_label_is_repaired_from_the_newest_turn_only() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        for id in ["recovered", "failed", "cancelled", "no-turns", "unfinished"] {
            db.create_session(id,"r","codex",".","Chat").unwrap();
        }
        // The late adapter error landed after the turn completed.
        db.create_turn("recovered-1","recovered").unwrap();
        db.update_turn_state("recovered-1","completed").unwrap();
        db.update_session_state("recovered","error").unwrap();
        // A turn that really failed is not a success.
        db.create_turn("failed-1","failed").unwrap();
        db.update_turn_outcome("failed-1","error",Some("provider_error")).unwrap();
        db.update_session_state("failed","error").unwrap();
        // Cancellation keeps its own outcome.
        db.create_turn("cancelled-1","cancelled").unwrap();
        db.update_turn_outcome("cancelled-1","cancelled",Some("cancelled")).unwrap();
        db.update_session_state("cancelled","cancelled").unwrap();
        // A conversation with no turn at all has nothing to infer from.
        db.update_session_state("no-turns","failed").unwrap();
        // A turn still running is not a finished outcome either.
        db.create_turn("unfinished-1","unfinished").unwrap();
        db.update_session_state("unfinished","error").unwrap();
        assert_eq!(db.repair_stale_failed_sessions().unwrap(), vec!["recovered".to_owned()]);
        assert_eq!(db.session_state("recovered").unwrap().as_deref(), Some("completed"));
        assert_eq!(db.session_state("failed").unwrap().as_deref(), Some("error"));
        assert_eq!(db.session_state("cancelled").unwrap().as_deref(), Some("cancelled"));
        assert_eq!(db.session_state("no-turns").unwrap().as_deref(), Some("failed"));
        assert_eq!(db.session_state("unfinished").unwrap().as_deref(), Some("error"));
        assert_eq!(db.session_detail("recovered").unwrap()["turns"][0]["state"], "completed");
        // The repair runs once.
        assert!(db.repair_stale_failed_sessions().unwrap().is_empty());
    }
    #[test]
    fn p8_restart_arms_bounded_continuation_without_changing_saved_context() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        db.create_session("s","r","codex",".","Chat").unwrap();
        db.set_session_provider_id("s","saved-provider",true).unwrap();
        for _ in 0..3 {
            db.update_session_state("s","working").unwrap();
            db.recover_after_restart().unwrap();
            assert!(db.watchdog_enqueue("s",false,"2026-10-18T12:00:01.000Z").unwrap());
            db.queue_delete_retries("s").unwrap();
        }
        db.update_session_state("s","working").unwrap();
        db.recover_after_restart().unwrap();
        assert!(!db.watchdog_enqueue("s",false,"2026-10-18T12:00:01.000Z").unwrap());
        assert_eq!(db.session_detail("s").unwrap()["providerSessionId"], "saved-provider");
    }
    /// F5: the one-second sweep must see only sessions whose window is due, not
    /// every session. This is the small query that replaces the full list read.
    #[test]
    fn p8_sweep_only_sees_due_limited_sessions() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        for id in ["due","future","unknown","idle","archived"] {
            db.create_session(id,"r","codex",".","Chat").unwrap();
        }
        db.watchdog_limit("due", Some("2026-10-18T12:00:00.000Z")).unwrap();
        db.watchdog_limit("future", Some("2026-10-18T13:00:00.000Z")).unwrap();
        db.watchdog_limit("unknown", None).unwrap();
        db.update_session_state("idle","ready").unwrap();
        db.watchdog_limit("archived", Some("2026-10-18T12:00:00.000Z")).unwrap();
        db.session_archive("archived", true).unwrap();
        let due = db.watchdog_due_sessions("2026-10-18T12:00:01.000Z").unwrap();
        assert_eq!(due, vec!["due".to_string()], "only a due, unarchived limited session is swept");
        assert!(db.watchdog_due_sessions("2026-10-18T11:59:59.000Z").unwrap().is_empty(), "a window that has not opened is not swept");
    }
}

#[cfg(test)]
mod task_ledger_tests {
    use super::*;

    fn ledger() -> (Storage, String, String) {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"r","provider":"codex"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name":"Worker","runtimeId":"r"})).unwrap();
        let agent_id = agent["id"].as_str().unwrap().to_owned();
        (db, "r".into(), agent_id)
    }

    fn draft(db: &Storage, extra: Value) -> Value {
        let mut input = json!({"title":"Review the ledger","brief":"Inspect the files","doneGoal":"Find the issue","reportBack":"Summarise"});
        if let (Some(dst), Some(src)) = (input.as_object_mut(), extra.as_object()) { for (key, value) in src { dst.insert(key.clone(), value.clone()); } }
        db.task_create(&input).unwrap()
    }

    fn bind(db: &Storage, run_id: &str, agent_id: &str, session: &str) {
        db.create_session_for_agent(session, "r", "codex", ".", "Task", Some(agent_id)).unwrap();
        db.task_run_bind_session(run_id, session).unwrap();
    }

    #[test]
    fn task_draft_is_unassigned_editable_and_invents_no_timestamps() {
        let (db, _, _) = ledger();
        let task = draft(&db, json!({"estimateMinutes":30}));
        let id = task["id"].as_str().unwrap();
        assert_eq!(task["state"], "unassigned");
        assert_eq!(task["version"], 1);
        assert_eq!(task["assigneeAgentId"], Value::Null);
        assert_eq!(task["estimateMinutes"], 30);
        assert_eq!(task["maxRuntimeSecs"], 1800);
        assert_eq!(task["supervisionPolicy"], "report_only");
        assert_eq!(task["rootTaskId"], id);
        for field in ["assignedAt", "startedAt", "completedAt"] { assert_eq!(task[field], Value::Null, "{field} is unknown until observed"); }
        assert!(db.task_runs_list(id).unwrap().is_empty(), "a draft has no run");
        // Draft edits bump the version; a stale edit conflicts.
        let edited = db.task_update(id, 1, &json!({"title":"Edited"})).unwrap();
        assert_eq!(edited["title"], "Edited");
        assert_eq!(edited["version"], 2);
        assert!(matches!(db.task_update(id, 1, &json!({"title":"Stale"})), Err(StorageError::AgentConflict)));
        assert!(matches!(db.task_update(id, 2, &json!({"title":" "})), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.task_update(id, 2, &json!({"projectId":"missing-project"})), Err(StorageError::AgentNotFound)));
        assert_eq!(db.task_list(Some("unassigned"), None, None, None).unwrap().len(), 1);
        assert!(matches!(db.task_list(Some("bogus"), None, None, None), Err(StorageError::InvalidAgent)));
        let child = draft(&db, json!({"parentTaskId":id}));
        assert_eq!(child["rootTaskId"], id);
        assert_eq!(db.task_list(None, None, None, Some(id)).unwrap().len(), 1);
    }

    #[test]
    fn task_dispatch_is_idempotent_and_queues_in_order() {
        let (db, _, agent) = ledger();
        let first = draft(&db, json!({}));
        let id = first["id"].as_str().unwrap();
        let (claimed, run, replayed) = db.task_dispatch_claim(id, &agent, 1, "drop-1", false, None).unwrap();
        assert!(!replayed);
        assert_eq!(claimed["state"], "running");
        assert_eq!(run["state"], "claimed");
        assert_eq!(run["attempt"], 1);
        assert_eq!(run["startedAt"], Value::Null, "a claim is not a start");
        assert!(claimed["assignedAt"].is_string());
        assert_eq!(claimed["startedAt"], Value::Null);
        // The same key returns the same run and never claims twice.
        let (again, same_run, replayed) = db.task_dispatch_claim(id, &agent, 1, "drop-1", false, None).unwrap();
        assert!(replayed);
        assert_eq!(again["id"], id);
        assert_eq!(same_run["id"], run["id"]);
        assert_eq!(db.task_runs_list(id).unwrap().len(), 1);
        // A key already used for another task conflicts.
        let other = draft(&db, json!({}));
        assert!(matches!(db.task_dispatch_claim(other["id"].as_str().unwrap(), &agent, 1, "drop-1", false, None), Err(StorageError::AgentConflict)));
        // Binding is the observed start.
        bind(&db, run["id"].as_str().unwrap(), &agent, "s-start");
        let started = db.task_get(id).unwrap();
        assert_eq!(started["state"], "running");
        assert_eq!(started["queuePosition"], Value::Null);
        assert!(started["startedAt"].is_string());
        assert!(db.task_run_latest(id).unwrap().unwrap()["startedAt"].is_string());
        // Queued drops take positions in order.
        let queued_a = db.task_create(&json!({"title":"Queued A"})).unwrap();
        let (_, run_a, _) = db.task_dispatch_claim(queued_a["id"].as_str().unwrap(), &agent, 1, "drop-a", true, Some("bot_busy")).unwrap();
        assert_eq!(run_a["state"], "queued");
        assert_eq!(db.task_get(queued_a["id"].as_str().unwrap()).unwrap()["queuePosition"], 0);
        let queued_b = db.task_create(&json!({"title":"Queued B"})).unwrap();
        db.task_dispatch_claim(queued_b["id"].as_str().unwrap(), &agent, 1, "drop-b", true, Some("bot_busy")).unwrap();
        assert_eq!(db.task_get(queued_b["id"].as_str().unwrap()).unwrap()["queuePosition"], 1);
        // Reorder moves B above A and bumps every touched card's version.
        let moved = db.task_reorder(queued_b["id"].as_str().unwrap(), Some(queued_a["id"].as_str().unwrap()), 2).unwrap();
        assert_eq!(moved["queuePosition"], 0);
        assert_eq!(moved["version"], 3);
        assert_eq!(db.task_get(queued_a["id"].as_str().unwrap()).unwrap()["queuePosition"], 1);
        assert_eq!(db.task_get(queued_a["id"].as_str().unwrap()).unwrap()["version"], 3, "a shifted card is re-read before it is moved");
        assert_eq!(db.task_queued(Some(&agent)).unwrap()[0]["id"], queued_b["id"]);
        // Only one caller can start a queued run.
        let (started_task, started_run) = db.task_run_claim_queued(run_a["id"].as_str().unwrap()).unwrap().unwrap();
        assert_eq!(started_run["state"], "claimed");
        assert_eq!(started_task["state"], "running");
        assert!(db.task_run_claim_queued(run_a["id"].as_str().unwrap()).unwrap().is_none());
        assert_eq!(db.task_running_count().unwrap(), 2, "claimed and running both hold a slot");
    }

    #[test]
    fn task_unassign_cancel_and_stop_follow_the_state_rules() {
        let (db, _, agent) = ledger();
        let queued = draft(&db, json!({}));
        let queued_id = queued["id"].as_str().unwrap();
        let (_, queued_run, _) = db.task_dispatch_claim(queued_id, &agent, 1, "unassign-key", true, Some("global_limit")).unwrap();
        let unassigned = db.task_unassign(queued_id, 2).unwrap();
        assert_eq!(unassigned["state"], "unassigned");
        assert_eq!(unassigned["assigneeAgentId"], Value::Null);
        assert_eq!(unassigned["queuePosition"], Value::Null);
        assert_eq!(db.task_run_latest(queued_id).unwrap().unwrap()["state"], "cancelled");
        assert!(matches!(db.task_unassign(queued_id, 3), Err(StorageError::AgentConflict)), "nothing is assigned any more");
        assert_eq!(queued_run["id"], db.task_runs_list(queued_id).unwrap()[0]["id"]);
        // Cancel accepts a draft and a queued task, never a running one.
        let cancelled = db.task_cancel_pending(queued_id, 3).unwrap();
        assert_eq!(cancelled["state"], "cancelled");
        assert!(cancelled["completedAt"].is_string());
        assert!(matches!(db.task_cancel_pending(queued_id, 4), Err(StorageError::AgentConflict)));
        let running = draft(&db, json!({}));
        let running_id = running["id"].as_str().unwrap();
        let (_, run, _) = db.task_dispatch_claim(running_id, &agent, 1, "stop-key", false, None).unwrap();
        bind(&db, run["id"].as_str().unwrap(), &agent, "s-stop");
        assert!(matches!(db.task_cancel_pending(running_id, 3), Err(StorageError::AgentConflict)), "a running task must be stopped");
        let stopping = db.task_request_stop(running_id, 3).unwrap();
        assert_eq!(stopping["state"], "running");
        assert_eq!(stopping["version"], 4);
        assert!(db.task_run_latest(running_id).unwrap().unwrap()["cancelRequestedAt"].is_string());
        let (finished, run) = db.task_run_finish(run["id"].as_str().unwrap(), "cancelled", Some("cancelled"), None).unwrap();
        assert_eq!(finished["state"], "cancelled");
        assert!(finished["completedAt"].is_string());
        assert!(run["endedAt"].is_string());
        assert!(matches!(db.task_review(running_id, run["id"].as_str().unwrap(), "done", "x", "owner", 5), Err(StorageError::AgentConflict)), "a cancelled task is not reviewable");
    }

    #[test]
    fn task_run_events_are_append_only() {
        let (db, _, agent) = ledger();
        let task = draft(&db, json!({}));
        let id = task["id"].as_str().unwrap();
        let (_, run, _) = db.task_dispatch_claim(id, &agent, 1, "events-key", false, None).unwrap();
        let run_id = run["id"].as_str().unwrap().to_owned();
        bind(&db, &run_id, &agent, "s-events");
        db.task_run_finish(&run_id, "awaiting_review", None, Some(&json!({"summary":"turn ended"}))).unwrap();
        let events = db.task_runs_list(id).unwrap()[0]["events"].as_array().cloned().unwrap();
        assert_eq!(events.iter().map(|event| event["type"].as_str().unwrap()).collect::<Vec<_>>(), vec!["dispatch_claimed", "session_bound", "run_finished"]);
        let first = events[0].clone();
        db.task_review(id, &run_id, "needs_changes", "Add the missing check.", "owner", 4).unwrap();
        let after = db.task_runs_list(id).unwrap()[0]["events"].as_array().cloned().unwrap();
        assert_eq!(after.len(), events.len() + 1, "a review appends; it never rewrites history");
        assert_eq!(after[0], first);
        assert_eq!(after.last().unwrap()["type"], "review_decided");
    }

    #[test]
    fn task_review_needs_evidence_and_only_done_closes_the_task() {
        let (db, _, agent) = ledger();
        let task = draft(&db, json!({}));
        let id = task["id"].as_str().unwrap();
        let (_, run, _) = db.task_dispatch_claim(id, &agent, 1, "review-key", false, None).unwrap();
        let run_id = run["id"].as_str().unwrap().to_owned();
        bind(&db, &run_id, &agent, "s-review");
        let (awaiting, _) = db.task_run_finish(&run_id, "awaiting_review", None, Some(&json!({"summary":"Provider turn ended; completion requires review.","evidence":[{"source":"turn","id":"turn-1"}]}))).unwrap();
        assert_eq!(awaiting["state"], "awaiting_review");
        assert_eq!(awaiting["completedAt"], Value::Null, "a finished turn is not completion");
        assert!(matches!(db.task_review(id, &run_id, "done", "   ", "owner", 4), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.task_review(id, &run_id, "done", "Verified.", "manager", 4), Err(StorageError::InvalidAgent)), "this slice accepts the desktop owner only");
        assert!(matches!(db.task_review(id, &run_id, "maybe", "Verified.", "owner", 4), Err(StorageError::InvalidAgent)));
        let (kept, kept_run) = db.task_review(id, &run_id, "needs_changes", "The report names no evidence.", "owner", 4).unwrap();
        assert_eq!(kept["state"], "awaiting_review");
        assert_eq!(kept["version"], 5);
        assert_eq!(kept_run["decision"]["status"], "needs_changes");
        assert_eq!(kept_run["decision"]["evidence"][0]["source"], "review");
        let (done, done_run) = db.task_review(id, &run_id, "done", "The goal is met by turn-1.", "owner", 5).unwrap();
        assert_eq!(done["state"], "done");
        assert!(done["completedAt"].is_string());
        assert_eq!(done_run["state"], "done");
        assert_eq!(done_run["decision"]["reviewer"], "owner");
        assert!(matches!(db.task_review(id, &run_id, "done", "Again.", "owner", 6), Err(StorageError::AgentConflict)));
        // A stale version from another board card conflicts.
        let not_done_task = draft(&db, json!({}));
        let nd_id = not_done_task["id"].as_str().unwrap();
        let (_, nd_run, _) = db.task_dispatch_claim(nd_id, &agent, 1, "nd-key", false, None).unwrap();
        let nd_run_id = nd_run["id"].as_str().unwrap().to_owned();
        bind(&db, &nd_run_id, &agent, "s-nd");
        db.task_run_finish(&nd_run_id, "awaiting_review", None, None).unwrap();
        assert!(matches!(db.task_review(nd_id, &nd_run_id, "not_done", "Not done: no changes.", "owner", 2), Err(StorageError::AgentConflict)));
        let (rejected, rejected_run) = db.task_review(nd_id, &nd_run_id, "not_done", "Not done: no changes.", "owner", 4).unwrap();
        assert_eq!(rejected["state"], "failed");
        assert_eq!(rejected_run["decision"]["status"], "rejected");
        assert!(rejected["completedAt"].is_string());
    }

    #[test]
    fn task_restart_recovery_marks_ambiguous_work_and_never_duplicates() {
        let (db, _, agent) = ledger();
        let claimed_task = draft(&db, json!({}));
        let claimed_id = claimed_task["id"].as_str().unwrap();
        let (_, claimed_run, _) = db.task_dispatch_claim(claimed_id, &agent, 1, "restart-claim", false, None).unwrap();
        let running_task = draft(&db, json!({}));
        let running_id = running_task["id"].as_str().unwrap();
        let (_, running_run, _) = db.task_dispatch_claim(running_id, &agent, 1, "restart-running", false, None).unwrap();
        bind(&db, running_run["id"].as_str().unwrap(), &agent, "s-restart");
        let queued_task = draft(&db, json!({}));
        let queued_id = queued_task["id"].as_str().unwrap();
        db.task_dispatch_claim(queued_id, &agent, 1, "restart-queued", true, Some("global_limit")).unwrap();
        let changed = db.task_recover_after_restart().unwrap();
        assert_eq!(changed.len(), 2);
        for id in [claimed_id, running_id] {
            assert_eq!(db.task_get(id).unwrap()["state"], "needs_you");
            let run = db.task_run_latest(id).unwrap().unwrap();
            assert_eq!(run["state"], "ambiguous");
            assert_eq!(run["errorCode"], "restart_ambiguous");
        }
        assert_eq!(db.task_get(queued_id).unwrap()["state"], "queued", "queued work resumes instead of being abandoned");
        assert_eq!(db.task_run_latest(claimed_id).unwrap().unwrap()["id"], claimed_run["id"], "no duplicate run is created");
        assert!(db.task_recover_after_restart().unwrap().is_empty(), "recovery runs once");
    }

    /// Wave 2 (idea 4.3): a planned check is stored on the task, is taken exactly
    /// once, and a busy task keeps it for a later tick instead of losing it.
    #[test]
    fn task_check_back_is_planned_taken_once_and_waits_while_busy() {
        let (db, _, agent) = ledger();
        let task = draft(&db, json!({}));
        let id = task["id"].as_str().unwrap();
        let due = (chrono::Utc::now() + Duration::hours(3)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let planned = db.task_set_next_check(id, 1, Some(&due)).unwrap();
        assert_eq!(planned["nextCheckAt"], due);
        assert_eq!(planned["version"], 2, "the card re-reads");
        // Not due yet.
        assert!(db.task_checks_due(&chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)).unwrap().iter().all(|row| row["id"] != id));
        // Make it due and take it.
        db.task_set_next_check(id, 2, Some(&(chrono::Utc::now() - Duration::minutes(1)).to_rfc3339_opts(SecondsFormat::Millis, true))).unwrap();
        let now = chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let due_rows = db.task_checks_due(&now).unwrap();
        let row = due_rows.iter().find(|row| row["id"] == id).expect("due");
        let due_at = row["nextCheckAt"].as_str().unwrap().to_owned();
        let taken = db.task_take_due_check(id, &due_at).unwrap().expect("taken once");
        assert_eq!(taken["nextCheckAt"], Value::Null);
        assert!(db.task_take_due_check(id, &due_at).unwrap().is_none(), "a second tick cannot fire it again");
        // The flag that carries the nudge survives until the run starts.
        assert!(!db.task_take_check_pending(id).unwrap());
        db.task_mark_check_pending(id).unwrap();
        assert!(db.task_take_check_pending(id).unwrap(), "the next run carries the nudge");
        assert!(!db.task_take_check_pending(id).unwrap(), "and only the next run");
        // A task waiting for a person is left for a later tick.
        let busy = draft(&db, json!({}));
        let busy_id = busy["id"].as_str().unwrap();
        db.task_set_next_check(busy_id, 1, Some(&(chrono::Utc::now() - Duration::minutes(1)).to_rfc3339_opts(SecondsFormat::Millis, true))).unwrap();
        db.task_dispatch_claim(busy_id, &agent, 2, "check-busy", true, Some("global_limit")).unwrap();
        let now = chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        assert!(db.task_checks_due(&now).unwrap().iter().all(|row| row["id"] != busy_id), "a queued task keeps its check for later");
        // Clearing works, and a stale version conflicts.
        let cleared = db.task_set_next_check(id, taken["version"].as_i64().unwrap(), None).unwrap();
        assert_eq!(cleared["nextCheckAt"], Value::Null);
        assert!(matches!(db.task_set_next_check(id, 1, Some(&due)), Err(StorageError::AgentConflict)));
        assert!(db.task_set_next_check(id, cleared["version"].as_i64().unwrap(), Some("not a time")).is_err(), "the instant is validated");
    }

    /// FIX43: a database an earlier version left has no task tables and a current schema
    /// ledger; opening it must add them (it used to fail with `no such table: tasks`).
    #[test]
    fn an_existing_database_without_the_task_tables_gains_them_on_open() {
        let path = std::env::temp_dir().join(format!("retinue-tasks-upgrade-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let c = db.conn.lock().unwrap();
            c.execute_batch("DROP TABLE task_dispatch_keys; DROP TABLE task_run_events; DROP TABLE task_runs; DROP TABLE tasks;").unwrap();
            let present: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name='tasks'", [], |r| r.get(0)).unwrap();
            assert_eq!(present, 0, "the shape an older version left");
        }
        {
            let db = Storage::open(&path).unwrap();
            assert!(db.task_list(None, None, None, None).unwrap().is_empty());
            let created = db.task_create(&json!({"title":"First task"})).unwrap();
            assert_eq!(db.task_get(created["id"].as_str().unwrap()).unwrap()["title"], "First task");
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn an_existing_database_without_the_rule_and_queue_tables_gains_them_on_open() {
        let path = std::env::temp_dir().join(format!("retinue-rules-upgrade-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let c = db.conn.lock().unwrap();
            c.execute_batch("DROP TABLE permission_rules; DROP TABLE team_queue;").unwrap();
            let present: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name IN ('permission_rules','team_queue')", [], |r| r.get(0)).unwrap();
            assert_eq!(present, 0, "the shape an older version left");
        }
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-upgrade","provider":"codex"})).unwrap();
            let agent = db.agent_create(&json!({"name":"Rules","runtimeId":"rt-upgrade"})).unwrap().0;
            let agent_id = agent["id"].as_str().unwrap();
            let rule = db.permission_rule_create(agent_id, "shell", "git status", "Run git status", None).unwrap();
            assert_eq!(db.permission_rules(Some(agent_id)).unwrap(), vec![rule.clone()], "an older database gains the table and keeps a rule");
            assert_eq!(db.permission_rule_find(agent_id, "shell", "git status", None).unwrap().unwrap()["id"], rule["id"]);
            db.create_session("upgrade-session", "rt-upgrade", "codex", ".", "Upgrade").unwrap();
            let id = db.team_queue_add("upgrade-session", "Hello", &json!({"kind":"blob_message"}), 1, false).unwrap();
            assert_eq!(db.team_queue_rows(Some("upgrade-session")).unwrap().len(), 1);
            assert!(db.team_queue_remove(&id).unwrap());
            assert!(db.team_queue_rows(Some("upgrade-session")).unwrap().is_empty());
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn old_rules_migrate_to_everywhere() {
        let path = std::env::temp_dir().join(format!("retinue-rules-scope-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            db.upsert_runtime(&json!({"id":"rt-old","provider":"codex"})).unwrap();
            let agent = db.agent_create(&json!({"name":"Old","runtimeId":"rt-old"})).unwrap().0;
            let agent_id = agent["id"].as_str().unwrap().to_owned();
            // The shape wave 12 left: no project column, the old unique index.
            let c = db.conn.lock().unwrap();
            c.execute_batch("DROP TABLE permission_rules;
                CREATE TABLE permission_rules(id TEXT PRIMARY KEY NOT NULL, agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE, kind TEXT NOT NULL, match_key TEXT NOT NULL, label TEXT NOT NULL, created_at TEXT NOT NULL);
                CREATE UNIQUE INDEX idx_permission_rules_match ON permission_rules(agent_id, kind, match_key);").unwrap();
            c.execute("INSERT INTO permission_rules(id,agent_id,kind,match_key,label,created_at) VALUES('r-old',?1,'shell','git status','Run git status','2026-10-01T00:00:00.000Z')", [&agent_id]).unwrap();
        }
        let db = Storage::open(&path).unwrap();
        let rules = db.permission_rules(None).unwrap();
        assert_eq!(rules.len(), 1);
        assert!(rules[0].as_object().unwrap().contains_key("projectId"), "the key is always present");
        assert!(rules[0]["projectId"].is_null(), "an old rule is for every project: {}", rules[0]);
        assert!(rules[0]["projectName"].is_null());
        let agent_id = rules[0]["agentId"].as_str().unwrap();
        let project = db.project_create("Elsewhere", None).unwrap().0;
        assert_eq!(db.permission_rule_find(agent_id, "shell", "git status", project["id"].as_str()).unwrap().unwrap()["id"], "r-old");
        assert_eq!(db.permission_rule_find(agent_id, "shell", "git status", None).unwrap().unwrap()["id"], "r-old");
        // The same target can now also be remembered for one project.
        db.permission_rule_create(agent_id, "shell", "git status", "Run git status", project["id"].as_str()).unwrap();
        assert_eq!(db.permission_rules(Some(agent_id)).unwrap().len(), 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rules_move_between_scopes() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id":"rt-move","provider":"codex"})).unwrap();
        let agent = db.agent_create(&json!({"name":"Mover","runtimeId":"rt-move"})).unwrap().0;
        let agent_id = agent["id"].as_str().unwrap();
        let retinue = db.project_create("Retinue", None).unwrap().0;
        let other = db.project_create("Other", None).unwrap().0;
        let (retinue_id, other_id) = (retinue["id"].as_str().unwrap(), other["id"].as_str().unwrap());
        let rule = db.permission_rule_create(agent_id, "shell", "git status", "Run git status", Some(retinue_id)).unwrap();
        assert_eq!((rule["projectId"].as_str(), rule["projectName"].as_str()), (Some(retinue_id), Some("Retinue")));
        assert!(db.permission_rule_find(agent_id, "shell", "git status", Some(other_id)).unwrap().is_none(), "a project rule does not apply in another project");
        assert!(db.permission_rule_find(agent_id, "shell", "git status", None).unwrap().is_none(), "nor with no project");
        let everywhere = db.permission_rule_set_project(rule["id"].as_str().unwrap(), None).unwrap();
        assert!(everywhere["projectId"].is_null());
        assert!(db.permission_rule_find(agent_id, "shell", "git status", Some(other_id)).unwrap().is_some());
        let back = db.permission_rule_set_project(rule["id"].as_str().unwrap(), Some(other_id)).unwrap();
        assert_eq!(back["projectName"], "Other");
        assert!(db.permission_rule_find(agent_id, "shell", "git status", Some(retinue_id)).unwrap().is_none());
        assert!(matches!(db.permission_rule_set_project(rule["id"].as_str().unwrap(), Some("missing")), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.permission_rule_set_project("missing", None), Err(StorageError::AgentNotFound)));
        // Moving onto a scope that already has the rule merges the two.
        let twin = db.permission_rule_create(agent_id, "shell", "git status", "Run git status", None).unwrap();
        let merged = db.permission_rule_set_project(rule["id"].as_str().unwrap(), None).unwrap();
        assert_eq!(merged["id"], twin["id"]);
        assert_eq!(db.permission_rules(Some(agent_id)).unwrap().len(), 1);
        // Deleting a project drops the rules that were only for it.
        db.permission_rule_create(agent_id, "shell", "ls", "Run ls", Some(other_id)).unwrap();
        db.project_delete(other_id).unwrap();
        assert_eq!(db.permission_rules(Some(agent_id)).unwrap().len(), 1);
    }

    fn image(name: &str) -> Value {
        json!({"id":Uuid::new_v4().to_string(),"file":format!("{}.png", Uuid::new_v4()),"mediaType":"image/png","name":name,"bytes":42})
    }

    #[test]
    fn a_task_keeps_its_images_and_every_editable_field() {
        let (db, _, _) = ledger();
        let first = image("one.png");
        let task = draft(&db, json!({"images":[first.clone()],"estimateMinutes":20,"maxRuntimeSecs":3600}));
        assert_eq!(task["images"][0]["name"], "one.png");
        assert_eq!(task["maxRuntimeSecs"], 3600);
        assert_eq!(task["schedule"], Value::Null);
        let updated = db.task_update(task["id"].as_str().unwrap(), 1, &json!({"title":"Renamed","images":[],"maxRuntimeSecs":900,"estimateMinutes":null})).unwrap();
        assert_eq!(updated["images"], json!([]));
        assert_eq!(updated["maxRuntimeSecs"], 900);
        assert_eq!(updated["supervisionSnapshot"]["maxRuntimeSecs"], 900);
        assert_eq!(updated["estimateMinutes"], Value::Null);
        assert!(!db.task_image_in_use(first["file"].as_str().unwrap()).unwrap());
        let kept = draft(&db, json!({"images":[first.clone()]}));
        assert!(db.task_image_in_use(first["file"].as_str().unwrap()).unwrap());
        assert_eq!(db.task_update(kept["id"].as_str().unwrap(), 1, &json!({"brief":"More"})).unwrap()["images"][0]["id"], first["id"], "an edit without images leaves them alone");
        for bad in [json!([{"id":"a","file":"../x.png","mediaType":"image/png","name":"n"}]), json!([{"id":"a","file":"a.png","mediaType":"image/svg+xml","name":"n"}]), json!("not a list")] {
            assert!(matches!(db.task_create(&json!({"title":"Bad","images":bad})), Err(StorageError::InvalidAgent)));
        }
        let too_many = Value::Array((0..9).map(|n| image(&format!("{n}.png"))).collect());
        assert!(matches!(db.task_create(&json!({"title":"Too many","images":too_many})), Err(StorageError::InvalidAgent)));
    }

    #[test]
    fn a_schedule_needs_a_bot_and_a_future_time_and_clears_with_now() {
        let (db, _, agent) = ledger();
        let at = (Utc::now() + Duration::hours(2)).to_rfc3339_opts(SecondsFormat::Secs, true);
        assert!(matches!(db.task_create(&json!({"title":"No bot","schedule":{"kind":"once","at":at}})), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.task_create(&json!({"title":"Soon","schedule":{"kind":"once","at":(Utc::now() + Duration::seconds(5)).to_rfc3339()},"scheduleAgentId":agent})), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.task_create(&json!({"title":"Ghost","schedule":{"kind":"once","at":at},"scheduleAgentId":"missing"})), Err(StorageError::AgentNotFound)));
        let once = db.task_create(&json!({"title":"Later","schedule":{"kind":"once","at":at},"scheduleAgentId":agent})).unwrap();
        assert_eq!(once["scheduleState"], "active");
        assert_eq!(once["scheduleAgentId"], json!(agent));
        assert_eq!(once["state"], "unassigned");
        assert!(once["scheduleNextAt"].as_str().is_some());
        let repeat = db.task_update(once["id"].as_str().unwrap(), 1, &json!({"schedule":{"kind":"cron","cron":"0 9 * * 1-5","timezone":"Europe/London"},"scheduleAgentId":agent})).unwrap();
        assert_eq!(repeat["schedule"]["kind"], "cron");
        let now_again = db.task_update(repeat["id"].as_str().unwrap(), 2, &json!({"schedule":null})).unwrap();
        assert_eq!(now_again["schedule"], Value::Null);
        assert_eq!(now_again["scheduleState"], Value::Null);
        assert_eq!(now_again["scheduleNextAt"], Value::Null);
    }

    #[test]
    fn due_schedules_clone_for_each_occurrence_and_record_what_happened() {
        let (db, _, agent) = ledger();
        let template = draft(&db, json!({"images":[image("shot.png")],"schedule":{"kind":"cron","cron":"0 9 * * *","timezone":"UTC"},"scheduleAgentId":agent}));
        let id = template["id"].as_str().unwrap();
        assert!(db.task_schedules_due(&task_stamp()).unwrap().is_empty());
        let far = (Utc::now() + Duration::days(2)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let due = db.task_schedules_due(&far).unwrap();
        assert_eq!(due.len(), 1);
        let clone = db.task_clone_scheduled(id).unwrap();
        assert_eq!(clone["parentTaskId"], json!(id));
        assert_eq!(clone["state"], "unassigned");
        assert_eq!(clone["unattended"], true);
        assert_eq!(clone["schedule"], Value::Null);
        assert_eq!(clone["images"], template["images"]);
        assert_eq!(clone["title"], template["title"]);
        db.task_dispatch_claim(clone["id"].as_str().unwrap(), &agent, 1, "occurrence-1", false, None).unwrap();
        assert_eq!(db.task_active_children(id).unwrap(), 1, "an occurrence that is running blocks the next one");
        let next = (Utc::now() + Duration::days(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let recorded = db.task_schedule_record(id, "started", Some(&next), "active").unwrap();
        assert_eq!(recorded["scheduleLastOutcome"], "started");
        assert_eq!(recorded["version"], 2);
        let missed = db.task_schedule_record(id, "skipped_late", None, "missed").unwrap();
        assert_eq!(missed["scheduleState"], "missed");
        assert!(db.task_schedules_due(&far).unwrap().is_empty(), "a missed schedule does not fire again");
        assert!(matches!(db.task_schedule_record(id, "x", None, "bogus"), Err(StorageError::InvalidAgent)));
    }

    /// 2026-11-01: a file database reads on two connections of its own, so the
    /// window's reads never queue behind a snapshot. An in-memory database has
    /// no second connection to give, and must keep working through the one.
    #[test]
    fn a_file_database_reads_on_its_own_connections_and_never_goes_stale() {
        let path = std::env::temp_dir().join(format!("retinue-read-connections-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            assert!(db.snapshot_reader.is_some(), "a file gets a snapshot connection");
            assert!(db.read_conn.is_some(), "a file gets a connection for the small reads");
            assert!(db.detail_conn.is_some(), "a file gets a connection for whole-conversation reads");
            db.upsert_runtime(&json!({"id": "rt-read", "provider": "codex"})).unwrap();
            db.create_session("s-read", "rt-read", "codex", ".", "Reads").unwrap();
            db.update_session_state("s-read", "idle").unwrap();
            // A read straight after a write sees that write, on both readers.
            let snapshot = db.snapshot().unwrap();
            assert!(snapshot["sessions"].as_array().unwrap().iter().any(|row| row["id"] == "s-read"), "the snapshot reader sees the new conversation");
            db.set_setting("permissions.default_mode", &json!("auto")).unwrap();
            assert_eq!(db.default_approval_mode().unwrap(), "auto", "the small-read connection sees the new setting");
            assert_eq!(db.settings().unwrap()["permissions.default_mode"], "auto");
            assert!(db.agent_list(false, None).unwrap().is_empty());
            // A whole-conversation read straight after a write sees that write too.
            assert_eq!(db.session_detail("s-read").unwrap()["id"], "s-read", "the detail reader sees the new conversation");
            assert_eq!(db.session_event_summary("s-read").unwrap()["state"], "idle", "the summary reader sees the new state");
        }
        assert!(!path.with_extension("db-wal").exists(), "closing the writer last folds the log back in");
        assert!(!path.with_extension("db-shm").exists());
        let _ = fs::remove_file(&path);
        let memory = Storage::open_in_memory().unwrap();
        assert!(memory.snapshot_reader.is_none() && memory.read_conn.is_none() && memory.detail_conn.is_none(), "an in-memory database has no second connection");
        assert!(memory.snapshot().unwrap()["sessions"].is_array(), "and still serves a snapshot");
    }

    #[test]
    fn a_file_database_is_in_write_ahead_mode_and_keeps_its_indexes() {
        let path = std::env::temp_dir().join(format!("retinue-wal-{}.db", Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let mode: String = db.conn.lock().unwrap().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            assert_eq!(mode.to_ascii_lowercase(), "wal", "every file open leaves the log in write-ahead mode");
            let read = db.read_conn.as_ref().unwrap().lock().unwrap();
            assert_eq!(read.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).unwrap().to_ascii_lowercase(), "wal");
            for index in ["idx_app_events_session_context", "idx_app_events_turn_error"] {
                assert!(read.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name=?1)", [index], |r| r.get::<_, bool>(0)).unwrap(), "{index} is created on open");
            }
        }
        let _ = fs::remove_file(&path);
    }

    /// A steered owner prompt ends the assistant row it interrupted. The
    /// post-steer text is a new row after the steer, so the transcript and a
    /// replay of the stored sequences both show pre-steer text, the owner's
    /// message, then the reply continuing below it.
    #[test]
    fn a_steered_prompt_splits_the_assistant_row_it_interrupted() {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("s-steer", "rt", "opencode", ".", "Steer").unwrap();
        db.create_turn("t-steer", "s-steer").unwrap();
        let before = db.append_message_delta("s-steer", "t-steer", "Before the steer. ").unwrap();
        let steer = db.append_message_with_data("s-steer", "t-steer", "user", "Also check the tests.", &json!({"meta":{"kind":"steer"}})).unwrap();
        let after = db.append_message_delta("s-steer", "t-steer", "After the steer.").unwrap();
        assert_ne!(before["id"], after["id"], "a steer ends the assistant row it interrupted");
        let shape: Vec<(String, String, i64)> = db.session_detail("s-steer").unwrap()["messages"].as_array().unwrap().iter()
            .map(|m| (m["role"].as_str().unwrap_or("").to_owned(), m["content"].as_str().unwrap_or("").to_owned(), m["sequence"].as_i64().unwrap_or(0)))
            .collect();
        assert_eq!(shape, vec![
            ("assistant".to_owned(), "Before the steer. ".to_owned(), before["sequence"].as_i64().unwrap()),
            ("user".to_owned(), "Also check the tests.".to_owned(), steer["sequence"].as_i64().unwrap()),
            ("assistant".to_owned(), "After the steer.".to_owned(), after["sequence"].as_i64().unwrap()),
        ], "the owner's steer sits between the two assistant blocks, and the stored sequences replay that order");
        assert!(before["sequence"].as_i64() < steer["sequence"].as_i64() && steer["sequence"].as_i64() < after["sequence"].as_i64());
    }

    /// Reliability audit, item 9: a backup must be one moment. While another
    /// thread keeps writing, the copy still opens on its own connection, passes
    /// SQLite's `PRAGMA integrity_check`, and reads as a whole database.
    #[test]
    fn a_snapshot_copy_taken_during_writes_opens_and_passes_integrity_check() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let dir = std::env::temp_dir().join(format!("retinue-snapshot-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let db = Storage::open(dir.join("retinue.db")).unwrap();
        db.upsert_runtime(&json!({"id":"rt-snap","provider":"codex","status":"online"})).unwrap();
        let seed = db.agent_create(&json!({"name":"Seed","runtimeId":"rt-snap"})).unwrap().0;
        let written = AtomicU64::new(0);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // A bounded writer, so a failing assertion can never leave a thread
                // spinning and keep the test binary alive for ever.
                for round in 1..=2_000 {
                    // One row per write, the shape a turn's write has on a busy machine.
                    if db.agent_create(&json!({"name": format!("Writer {round}"), "runtimeId": "rt-snap"})).is_ok() {
                        written.fetch_add(1, Ordering::Relaxed);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            });
            for _ in 0..8 {
                let snapshot = match db.consistent_snapshot() {
                    Ok(Some(snapshot)) => snapshot,
                    Ok(None) => panic!("a file database has a copy"),
                    Err(error) => panic!("the copy failed: {error}"),
                };
                {
                    let check = rusqlite::Connection::open_with_flags(snapshot.path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
                    let integrity: String = check.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
                    assert_eq!(integrity, "ok", "a copy taken during writes passes SQLite's own integrity check");
                    let tables: i64 = check.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('agents','sessions','settings')", [], |r| r.get(0)).unwrap();
                    assert_eq!(tables, 3, "the copy holds every table the read needs");
                }
                let agents = snapshot.db().agent_list(false, None).unwrap();
                assert!(agents.iter().any(|agent| agent["id"] == seed["id"]), "the bot from before the writes is in the copy");
                assert!(agents.iter().all(|agent| agent["name"].as_str().is_some_and(|name| !name.trim().is_empty())), "no half-written bot in the copy");
                let copy = snapshot.path().to_path_buf();
                drop(snapshot);
                assert!(!copy.exists(), "a working copy is removed when the read ends");
            }
        });
        assert!(written.load(Ordering::Relaxed) > 0, "the writer wrote while the copies were taken");
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Reliability audit, item 10: an import's copy is a verified database file
    /// under the data folder, and only the three newest are kept.
    #[test]
    fn pre_import_copies_are_verified_and_only_the_three_newest_are_kept() {
        let dir = std::env::temp_dir().join(format!("retinue-pre-import-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let db = Storage::open(dir.join("retinue.db")).unwrap();
        let copies = (0..5).map(|_| db.pre_import_backup().unwrap().expect("a file database keeps a copy")).collect::<Vec<_>>();
        for copy in &copies {
            assert_eq!(copy.parent().unwrap(), dir.join("backups"), "the copy lives under the data folder");
        }
        for copy in &copies[2..] {
            assert!(copy.exists(), "{copy:?} is one of the three newest and stays");
            let check = rusqlite::Connection::open_with_flags(copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
            assert_eq!(check.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap(), "ok");
            let manifest: Value = serde_json::from_slice(&fs::read(copy.with_extension("manifest.json")).unwrap()).unwrap();
            assert_eq!(manifest["integrity"], "ok", "each copy carries the manifest that recorded the check");
        }
        for copy in &copies[..2] {
            assert!(!copy.exists(), "{copy:?} is older than the three newest and goes");
            assert!(!copy.with_extension("manifest.json").exists(), "its manifest goes with it");
        }
        assert!(Storage::open_in_memory().unwrap().pre_import_backup().unwrap().is_none(), "an in-memory database has no file to copy");
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod stale_tool_row_tests {
    use super::*;

    fn tool_state(db: &Storage, id: &str) -> String {
        let c = db.conn.lock().unwrap();
        c.query_row("SELECT state FROM tool_calls WHERE id=?1", [id], |row| row.get(0)).unwrap()
    }

    /// 4 December 2026: Antigravity reported steps after its early end_turn, so
    /// rows with no turn stayed "running" and Stop could not clear them.
    #[test]
    fn steps_with_no_turn_close_at_open_and_on_stop() {
        let dir = std::env::temp_dir().join(format!("retinue-stale-tools-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        {
            let db = Storage::open(&path).unwrap();
            db.create_session("s1", "rt", "antigravity", ".", "One").unwrap();
            db.create_session("s2", "rt", "antigravity", ".", "Two").unwrap();
            db.upsert_tool_in_turn("s1", None, "late-1", "edit", "Editing web.rs", "running", &json!({}), None).unwrap();
            db.upsert_tool_in_turn("s2", None, "late-2", "execute", "Ran a command", "running", &json!({}), None).unwrap();
            // Stop on a conversation with no live turn closes its own rows only.
            assert_eq!(db.close_session_open_tool_calls("s2").unwrap(), vec!["late-2".to_string()]);
            assert_eq!(tool_state(&db, "late-2"), "cancelled");
            assert_eq!(tool_state(&db, "late-1"), "running");
            assert!(db.close_session_open_tool_calls("s2").unwrap().is_empty(), "nothing left to close");
        }
        // The next start closes the turn-less row that was left.
        let db = Storage::open(&path).unwrap();
        assert_eq!(tool_state(&db, "late-1"), "cancelled");
        drop(db);
        let _ = fs::remove_dir_all(dir);
    }
}
