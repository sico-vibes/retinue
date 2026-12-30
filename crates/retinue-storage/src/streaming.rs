//! Streamed message text: append-only pieces, assembled on read and folded once
//! (lane F, 30 December 2026).
//!
//! A streamed assistant or thinking reply used to be written with
//! `content = content || ?` on every 40 ms flush. SQLite rewrites the whole row
//! for that, so one 200 KiB reply wrote hundreds of megabytes to the write-ahead
//! log (lane D measured about 542 MB, 2,648 times the reply). Each flush now
//! inserts one small row in `message_pieces`; `messages.content` stays short
//! until the message completes, the turn ends, or the next start after a crash
//! folds the pieces into the row once (append in ordinal order, then delete
//! them). Every read uses [`CONTENT_BARE`] or [`CONTENT_M`] so a reader sees the
//! whole text while a reply is still streaming. Pieces are ordered by `ordinal`,
//! never by `rowid` or write time.

use super::*;

/// The full text of an unaliased `messages` row: what is folded into the row
/// plus any streamed pieces not folded yet, in order.
pub(crate) const CONTENT_BARE: &str = "(messages.content || COALESCE((SELECT group_concat(p.text,'' ORDER BY p.ordinal) FROM message_pieces p WHERE p.message_id=messages.id),''))";
/// The same for a row aliased `m`.
pub(crate) const CONTENT_M: &str = "(m.content || COALESCE((SELECT group_concat(p.text,'' ORDER BY p.ordinal) FROM message_pieces p WHERE p.message_id=m.id),''))";

/// Additive schema, like every other `ensure_*`: runs on every open and creates
/// the table once. `message_pieces` hangs off `messages(id)` with a cascade, so
/// any delete of a message (a session purge, a removed message) takes its
/// pieces with it on the writer connection (`foreign_keys=ON`).
pub(crate) fn ensure_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS message_pieces(
            message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
            ordinal INTEGER NOT NULL,
            text TEXT NOT NULL,
            PRIMARY KEY(message_id, ordinal)
        ) WITHOUT ROWID;",
    )?;
    Ok(())
}

/// Fold every message that still holds streamed pieces into its row, in one
/// transaction, and clear the pieces table. Called at open, so a crash in the
/// middle of a reply leaves the flushed text in order, once.
pub(crate) fn fold_all(c: &mut Connection) -> Result<(), StorageError> {
    let pending: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM message_pieces LIMIT 1)", [], |r| r.get(0))?;
    if !pending {
        return Ok(());
    }
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE messages SET content = content || COALESCE((SELECT group_concat(p.text,'' ORDER BY p.ordinal) FROM message_pieces p WHERE p.message_id=messages.id),'') WHERE EXISTS(SELECT 1 FROM message_pieces p WHERE p.message_id=messages.id)",
        [],
    )?;
    tx.execute("DELETE FROM message_pieces", [])?;
    tx.commit()?;
    Ok(())
}

/// Fold one session's unfolded messages into their rows and clear their pieces.
/// The row update and the piece delete share one transaction, so a crash never
/// counts a piece twice.
pub(crate) fn fold_session(c: &Connection, session_id: &str) -> Result<(), StorageError> {
    c.execute(
        "UPDATE messages SET content = content || COALESCE((SELECT group_concat(p.text,'' ORDER BY p.ordinal) FROM message_pieces p WHERE p.message_id=messages.id),'') WHERE session_id=?1 AND EXISTS(SELECT 1 FROM message_pieces p WHERE p.message_id=messages.id)",
        [session_id],
    )?;
    c.execute(
        "DELETE FROM message_pieces WHERE message_id IN (SELECT id FROM messages WHERE session_id=?1)",
        [session_id],
    )?;
    Ok(())
}

/// The ordered pieces of one message appended to its folded text.
pub(crate) fn assembled(c: &Connection, message_id: &str, base: &str) -> Result<String, StorageError> {
    let extra: String = c.query_row(
        "SELECT COALESCE(group_concat(text,'' ORDER BY ordinal),'') FROM message_pieces WHERE message_id=?1",
        [message_id],
        |r| r.get(0),
    )?;
    if extra.is_empty() {
        Ok(base.to_owned())
    } else {
        let mut out = String::with_capacity(base.len() + extra.len());
        out.push_str(base);
        out.push_str(&extra);
        Ok(out)
    }
}

/// Add one flush's text to a message as a small append-only row.
pub(crate) fn append_piece(c: &Connection, message_id: &str, text: &str) -> Result<(), StorageError> {
    c.execute(
        "INSERT INTO message_pieces(message_id, ordinal, text) VALUES (?1, (SELECT COALESCE(MAX(ordinal),0)+1 FROM message_pieces WHERE message_id=?1), ?2)",
        params![message_id, text],
    )?;
    Ok(())
}

/// Fold one message's pieces into its row (or replace its text with
/// `replacement`, as a completed message does) and clear its pieces. The
/// caller holds a transaction.
pub(crate) fn fold_row(c: &Connection, message_id: &str, replacement: Option<&str>) -> Result<(), StorageError> {
    if let Some(text) = replacement {
        c.execute("UPDATE messages SET content=?2 WHERE id=?1", params![message_id, text])?;
    } else {
        c.execute(
            "UPDATE messages SET content = content || COALESCE((SELECT group_concat(p.text,'' ORDER BY p.ordinal) FROM message_pieces p WHERE p.message_id=messages.id),'') WHERE id=?1 AND EXISTS(SELECT 1 FROM message_pieces p WHERE p.message_id=?1)",
            [message_id],
        )?;
    }
    c.execute("DELETE FROM message_pieces WHERE message_id=?1", [message_id])?;
    Ok(())
}

impl Storage {
    /// Folds the streamed pieces of one conversation into its message rows once
    /// the turn ends (or a message completes). Reads assemble pieces anyway, so
    /// this is the one full-row write per reply instead of one per flush.
    pub fn fold_message_pieces(&self, session_id: &str) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        fold_session(&tx, session_id)?;
        tx.commit()?;
        Ok(())
    }

    /// How many streamed pieces a conversation still holds unfolded. Zero after
    /// a turn ends or a restart; used by tests to prove the fold happened.
    #[doc(hidden)]
    pub fn message_piece_count(&self, session_id: &str) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT COUNT(*) FROM message_pieces p WHERE p.message_id IN (SELECT id FROM messages WHERE session_id=?1)",
            [session_id],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Storage {
        Storage::open_in_memory().unwrap()
    }

    fn session_with_turn(db: &Storage, sid: &str, turn: &str) {
        db.create_session(sid, "rt-test", "codex", ".", "Streaming").unwrap();
        db.create_turn(turn, sid).unwrap();
    }

    fn temp_path(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("retinue-streaming-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("retinue.db")
    }

    fn remove_db(path: &std::path::Path) {
        for suffix in ["", "-wal", "-shm"] {
            let mut side = path.as_os_str().to_owned();
            side.push(suffix);
            let _ = std::fs::remove_file(std::path::PathBuf::from(side));
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn contents(db: &Storage, sid: &str) -> Vec<(String, String)> {
        db.session_detail(sid).unwrap()["messages"].as_array().unwrap().iter()
            .map(|message| (message["role"].as_str().unwrap_or("").to_owned(), message["content"].as_str().unwrap_or("").to_owned()))
            .collect()
    }

    #[test]
    fn pieces_are_appended_without_rewriting_the_row_and_every_reader_assembles_them() {
        let db = db();
        session_with_turn(&db, "s-stream", "t-stream");
        db.append_message("s-stream", "t-stream", "user", "Tell me everything").unwrap();
        let first = db.append_message_delta_block("s-stream", "t-stream", "Hello", false).unwrap();
        let second = db.append_message_delta_block("s-stream", "t-stream", ", world", false).unwrap();
        assert_eq!(first["id"], second["id"]);
        assert_eq!(first["sequence"], second["sequence"]);
        assert_eq!(first["createdAt"], second["createdAt"]);
        assert_eq!(second["delta"], ", world");
        assert_eq!(second["content"], "Hello, world");
        // The message row is untouched while streaming; only small piece rows are written.
        {
            let c = db.conn.lock().unwrap();
            let base: String = c.query_row("SELECT content FROM messages WHERE id=?1", [first["id"].as_str().unwrap()], |r| r.get(0)).unwrap();
            assert_eq!(base, "", "the full text is not rewritten into the row on every flush");
            let pieces: i64 = c.query_row("SELECT COUNT(*) FROM message_pieces WHERE message_id=?1", [first["id"].as_str().unwrap()], |r| r.get(0)).unwrap();
            assert_eq!(pieces, 2);
        }
        assert_eq!(db.message_piece_count("s-stream").unwrap(), 2);
        let text = "Hello, world";
        // 1. session.get / session_detail and the snapshot (full and partial).
        assert_eq!(contents(&db, "s-stream"), vec![("user".into(), "Tell me everything".into()), ("assistant".into(), text.into())]);
        let snapshot = db.snapshot_with(Some(0)).unwrap();
        let snap_session = snapshot["sessions"].as_array().unwrap().iter().find(|row| row["id"] == "s-stream").unwrap();
        assert_eq!(snap_session["messages"][1]["content"], text);
        let page = db.session_detail_page("s-stream", None, 10, false).unwrap();
        assert_eq!(page["messages"][1]["content"], text);
        // 2. search finds the streaming text and snippets it.
        let found = db.search_messages("world").unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0]["snippet"].as_str().unwrap().contains("Hello, world"));
        // 3. handoff draft text and recap.
        let handoff = db.handoff_messages("s-stream", 10).unwrap();
        assert_eq!(handoff.last().unwrap()["content"], text);
        // 4. quote/copy source, side-reply relay, latest reply, latest turn reply.
        assert_eq!(db.message_reply_source("s-stream", first["id"].as_str().unwrap()).unwrap()["content"], text);
        assert_eq!(db.turn_reply("s-stream", "t-stream").unwrap().as_deref(), Some(text));
        assert_eq!(db.last_reply("s-stream").unwrap().as_deref(), Some(text));
        assert_eq!(db.latest_turn_reply("s-stream").unwrap().as_deref(), Some(text));
        // 5. branching copies the assembled text, not an empty or partial row.
        db.create_session("s-branch", "rt-test", "codex", ".", "Branch").unwrap();
        let (copied, _) = db.session_copy_messages("s-stream", "s-branch", None).unwrap();
        assert_eq!(copied, 2);
        assert_eq!(contents(&db, "s-branch"), vec![("user".into(), "Tell me everything".into()), ("assistant".into(), text.into())]);
        // 6. message_by_client_id keeps the assembled content.
        let tagged = db.append_message_with_data("s-stream", "t2", "user", "client text", &json!({"meta":{"clientMessageId":"c-1"}})).unwrap();
        assert_eq!(db.message_by_client_id("s-stream", "c-1").unwrap().unwrap()["content"], "client text");
        assert!(tagged["id"].is_string());
        // 7. a thinking row is assembled by the same readers.
        db.append_typed_message_delta("s-stream", "t-stream", "thinking", "Plan ").unwrap();
        db.append_typed_message_delta("s-stream", "t-stream", "thinking", "then answer.").unwrap();
        let rows = contents(&db, "s-stream");
        assert!(rows.iter().any(|(role, content)| role == "thinking" && content == "Plan then answer."), "{rows:?}");
    }

    #[test]
    fn a_new_block_starts_a_new_row_and_each_row_folds_its_own_pieces() {
        let db = db();
        session_with_turn(&db, "s-block", "t-block");
        let first = db.append_message_delta_block("s-block", "t-block", "Before the tool.", false).unwrap();
        let second = db.append_message_delta_block("s-block", "t-block", "After the tool.", true).unwrap();
        assert_ne!(first["id"], second["id"]);
        assert_eq!(first["content"], "Before the tool.");
        assert_eq!(second["content"], "After the tool.");
        db.append_message_delta_block("s-block", "t-block", " And more.", false).unwrap();
        assert_eq!(contents(&db, "s-block"), vec![
            ("assistant".into(), "Before the tool.".into()),
            ("assistant".into(), "After the tool. And more.".into()),
        ]);
        db.fold_message_pieces("s-block").unwrap();
        assert_eq!(db.message_piece_count("s-block").unwrap(), 0);
        assert_eq!(contents(&db, "s-block"), vec![
            ("assistant".into(), "Before the tool.".into()),
            ("assistant".into(), "After the tool. And more.".into()),
        ]);
        // A fold is not a one-way door: later pieces append to the folded text.
        db.append_message_delta_block("s-block", "t-block", " Later.", false).unwrap();
        assert_eq!(contents(&db, "s-block")[1].1, "After the tool. And more. Later.");
        db.fold_message_pieces("s-block").unwrap();
        assert_eq!(contents(&db, "s-block")[1].1, "After the tool. And more. Later.");
    }

    #[test]
    fn finalize_latest_assistant_uses_and_folds_the_streamed_text() {
        let db = db();
        session_with_turn(&db, "s-final", "t-final");
        let streamed = db.append_message_delta("s-final", "t-final", "Found it: ").unwrap();
        db.append_message_delta("s-final", "t-final", "the loop stops early.").unwrap();
        let done = db.finalize_latest_assistant("s-final", "t-final", "Found it: the loop stops early.").unwrap();
        assert_eq!(done["id"], streamed["id"]);
        assert_eq!(done["content"], "Found it: the loop stops early.");
        assert_eq!(db.message_piece_count("s-final").unwrap(), 0);
        // The provider's final text replaces what was streamed (one fold write).
        let first = db.append_message_delta("s-final", "t2", "Draft ").unwrap();
        db.append_message_delta("s-final", "t2", "words").unwrap();
        let finalized = db.finalize_latest_assistant("s-final", "t2", "Draft words, corrected.").unwrap();
        assert_eq!(finalized["id"], first["id"]);
        assert_eq!(finalized["content"], "Draft words, corrected.");
        assert_eq!(db.message_piece_count("s-final").unwrap(), 0);
        let row = contents(&db, "s-final").into_iter().find(|(role, _)| role == "assistant").unwrap();
        assert_eq!(row.1, "Found it: the loop stops early.");
    }

    #[test]
    fn a_crash_mid_reply_is_folded_once_in_order_on_the_next_start() {
        let path = temp_path("crash");
        let (first, second_text, third) = {
            let db = Storage::open(&path).unwrap();
            session_with_turn(&db, "s-crash", "t-crash");
            db.append_message_delta("s-crash", "t-crash", "one ").unwrap();
            db.append_message_delta("s-crash", "t-crash", "two ").unwrap();
            db.append_message_delta("s-crash", "t-crash", "three").unwrap();
            assert_eq!(db.message_piece_count("s-crash").unwrap(), 3);
            let pieces = {
                let c = db.conn.lock().unwrap();
                let rows: Vec<(i64, String)> = {
                    let mut q = c.prepare("SELECT ordinal,text FROM message_pieces ORDER BY ordinal").unwrap();
                    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap()
                };
                rows
            };
            assert_eq!(pieces.iter().map(|(_, text)| text.as_str()).collect::<String>(), "one two three");
            drop(db); // crash: no fold, pieces left in the file
            (pieces[0].1.clone(), pieces[1].1.clone(), pieces[2].1.clone())
        };
        assert_eq!(format!("{first}{second_text}{third}"), "one two three");
        // Reopen: every flushed piece is there, in order, once.
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.message_piece_count("s-crash").unwrap(), 0, "the start folded them");
        assert_eq!(contents(&db, "s-crash"), vec![("assistant".into(), "one two three".into())]);
        // A further piece after restart continues the text, never repeats it.
        db.append_message_delta("s-crash", "t-crash", " four").unwrap();
        assert_eq!(contents(&db, "s-crash")[0].1, "one two three four");
        // Reopening again after folding changes nothing.
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert_eq!(contents(&db, "s-crash")[0].1, "one two three four");
        drop(db);
        remove_db(&path);
    }

    #[test]
    fn an_old_database_without_pieces_loads_and_streams_normally() {
        let path = temp_path("old");
        {
            let db = Storage::open(&path).unwrap();
            session_with_turn(&db, "s-old", "t-old");
            db.append_message("s-old", "t-old", "assistant", "Folded before the upgrade.").unwrap();
            let c = db.conn.lock().unwrap();
            c.execute_batch("DROP TABLE message_pieces;").unwrap();
        }
        // Opening recreates the table and keeps every old row readable.
        let db = Storage::open(&path).unwrap();
        assert_eq!(contents(&db, "s-old"), vec![("assistant".into(), "Folded before the upgrade.".into())]);
        db.append_message_delta("s-old", "t-old", " Plus new.").unwrap();
        assert_eq!(contents(&db, "s-old")[0].1, "Folded before the upgrade. Plus new.");
        db.fold_message_pieces("s-old").unwrap();
        assert_eq!(contents(&db, "s-old")[0].1, "Folded before the upgrade. Plus new.");
        drop(db);
        remove_db(&path);
    }

    #[test]
    fn a_snapshot_and_a_backup_taken_mid_reply_are_complete() {
        let path = temp_path("backup");
        let db = Storage::open(&path).unwrap();
        session_with_turn(&db, "s-snap", "t-snap");
        db.append_message_delta("s-snap", "t-snap", "Complete ").unwrap();
        db.append_message_delta("s-snap", "t-snap", "even mid-reply.").unwrap();
        assert_eq!(db.message_piece_count("s-snap").unwrap(), 2);
        // A consistent snapshot (used by backup export) is a read-only copy taken
        // while the reply is still streaming.
        let snapshot = db.consistent_snapshot().unwrap().expect("a file database has a snapshot");
        let rows = contents(snapshot.db(), "s-snap");
        assert_eq!(rows, vec![("assistant".into(), "Complete even mid-reply.".into())]);
        drop(snapshot);
        // A pre-import backup copy is a real file; opening it folds the pieces.
        let backup = db.pre_import_backup().unwrap().expect("a file database has a backup");
        assert_eq!(db.message_piece_count("s-snap").unwrap(), 2, "taking the backup did not disturb the live rows");
        let copy_path = temp_path("restored");
        std::fs::copy(&backup, &copy_path).unwrap();
        let restored = Storage::open(&copy_path).unwrap();
        assert_eq!(restored.message_piece_count("s-snap").unwrap(), 0);
        assert_eq!(contents(&restored, "s-snap"), vec![("assistant".into(), "Complete even mid-reply.".into())]);
        drop(restored);
        drop(db);
        remove_db(&copy_path);
        remove_db(&path);
        let _ = std::fs::remove_file(backup);
    }

    #[test]
    fn a_deleted_session_takes_its_pieces_with_it() {
        let db = db();
        session_with_turn(&db, "s-del", "t-del");
        db.append_message_delta("s-del", "t-del", "gone soon").unwrap();
        db.update_session_state("s-del", "idle").unwrap();
        assert_eq!(db.message_piece_count("s-del").unwrap(), 1);
        db.session_delete("s-del").unwrap();
        let c = db.conn.lock().unwrap();
        let left: i64 = c.query_row("SELECT COUNT(*) FROM message_pieces", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        assert_eq!(c.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn streamed_pieces_are_searchable_without_a_full_text_index() {
        let db = db();
        session_with_turn(&db, "s-search", "t-search");
        db.append_message_delta("s-search", "t-search", "a needle ").unwrap();
        db.append_message_delta("s-search", "t-search", "in the stream").unwrap();
        // Message search is a literal LIKE scan over the assembled text: no FTS
        // index covers messages and the memory FTS table stays untouched by a flush.
        let c = db.conn.lock().unwrap();
        let message_fts: i64 = c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE lower(COALESCE(sql,'')) LIKE '%using fts%' AND (lower(name) LIKE '%message%' OR lower(COALESCE(sql,'')) LIKE '%messages%')", [], |r| r.get(0)).unwrap();
        assert_eq!(message_fts, 0);
        let memory_fts_rows: i64 = c.query_row("SELECT COUNT(*) FROM memory_fts", [], |r| r.get(0)).unwrap();
        assert_eq!(memory_fts_rows, 0, "streaming text is never indexed");
        drop(c);
        let found = db.search_messages("needle in the stream").unwrap();
        assert_eq!(found.len(), 1);
    }
}
