# Groups and group-membership edge cases (15 December 2026)

**Base:** `origin/main` at `0471b7f2` (Groups backend #82 and Groups window #83; the lane started from #82's tip and was fast-forwarded to #83's merge commit, whose tree is identical to the #83 branch tip it tested against). No production code was changed by this lane; every entry below names the code that decides the behaviour and the test that pins it.

**How to read this.** "Expected" quotes the current daemon or storage code, with `path:line`. "Covered before" names a test that existed in #82/#83; "—" means no test covered it before this lane. "Added" names the test added here; a test marked `#[ignore = "bug: …"]` (Rust) or `it.fails(…)` (Vitest) records a bug found by this lane and is expected to fail until the code is fixed. The exact reproduction for each bug is in section 15.

All added Rust daemon tests are in `crates/retinue-daemon/src/groups_tests.rs`; storage tests are in `crates/retinue-storage/src/groups.rs`; TS tests are in `apps/desktop/src/ui/groups/groupTypes.test.ts`.

## 1. Creating a group

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 1.1 | Name is trimmed; 1–80 characters; NUL refused | `valid_group_name`: `let name = raw.trim(); if name.is_empty() \|\| name.chars().count() > MAX_GROUP_NAME_CHARS \|\| name.contains('\0')` → `invalid_argument` (`groups.rs:76-83`; storage `valid_name` `groups.rs:71-73`) | `group_rpcs_create_list_get_rename_lead_members_and_archive` (trim and empty) | `group_create_validates_bounds_presets_members_and_leads` (80 accepted, 81/blank/NUL/non-string refused); storage `group_create_validates_names_presets_members_and_duplicate_projects` |
| 1.2 | Preset blank → none; must be `[a-z0-9-]`, at most 40 bytes; non-string refused | `optional_preset`: `None \| Some(Value::Null) => Ok(None)`; `Some(Value::String(raw))` trimmed, empty → `Ok(None)`, `preset.len() > 40 \|\| !preset.bytes().all(...)` → `invalid_argument` (`groups.rs:85-100`) | Only a valid `"design"` preset (`group_rpcs_…`) | `group_create_validates_bounds_presets_members_and_leads`; storage `group_create_validates_names_presets_members_and_duplicate_projects` |
| 1.3 | Project must exist and have an existing folder on this computer | Missing project → `not_found` (`groups.rs:576`); `project["path"]...filter(\|path\| path.is_dir()).is_none()` → `invalid_argument` "That project has no folder on this computer." (`groups.rs:577-579`) | `group_rpcs_…` (missing project and folderless project) | storage `group_create_validates_names_presets_members_and_duplicate_projects` (missing project) |
| 1.4 | `memberIds` must be a list; at most 50 raw entries; each non-empty, ≤128 bytes; duplicates removed in order | `member_ids`: `if items.len() > MAX_MEMBERS` → "A group can have at most 50 members."; each id `!id.is_empty() && id.len() <= 128`; `if !ids.iter().any(\|known\| known == id) { ids.push(...) }` (`groups.rs:102-115`). Storage itself rejects duplicate ids (`groups.rs:172-176`) | — | `group_create_validates_bounds_presets_members_and_leads` (dedupe, 51 refused, non-array refused); storage `group_create_validates_names_presets_members_and_duplicate_projects` (duplicate ids refused) |
| 1.5 | Every member must exist and not be archived | `st.db.agent_get(id).map_err(...not_found)`; `if agent["archived"] == true` → `conflict` "{name} is archived." (`groups.rs:581-586`) | — | `group_create_validates_bounds_presets_members_and_leads` |
| 1.6 | `leadId` null/empty is no lead; a string must be one of the (deduplicated) members; other types refused | `None \| Some(Value::Null) => None`; `Some(Value::String(raw)) if raw.is_empty() => None`; a non-member → `invalid_argument` "The lead must be a member of the group."; `Some(_)` → `invalid_argument` (`groups.rs:587-597`) | Non-member lead (`group_rpcs_…`) | `group_create_validates_bounds_presets_members_and_leads` (empty → null, wrong type, coupling to dedupe) |
| 1.7 | Zero members with no lead and one member are allowed | Loop over `ids` does nothing; storage inserts group with no members (`groups.rs:580-600`, `crates/retinue-storage/src/groups.rs:197-202`) | — | `group_create_validates_bounds_presets_members_and_leads` |
| 1.8 | Group names are unique per project, case-insensitively; another project may reuse a name; an archived group still reserves its name | `name_key = name.to_lowercase()`; `SELECT EXISTS(... WHERE project_id=?1 AND name_key=?2)` → `AgentConflict` → daemon `conflict` "A group named {name} already exists in this project." (`crates/retinue-storage/src/groups.rs:185-190,195`; `groups.rs:600-605`) | `group_rpcs_…` (same project lowercase duplicate); storage `groups_migrate_…` (other project reuse) | `group_create_validates_bounds_presets_members_and_leads`; storage `group_create_validates_names_presets_members_and_duplicate_projects` (archived name still blocked) |
| 1.9 | Creation posts one system line and content-free events | `emit_changed(st, &id, "created")`, then `Created {name}…` via `add_system_message`; `group.message` carries only `groupId,messageId,authorKind,agentId,createdAt` (`groups.rs:117-134,607-614`) | `group_rpcs_…` | — |

## 2. Adding and removing members (the "invites")

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 2.1 | Adding an existing member is idempotent: no event, no system line | `INSERT OR IGNORE` → `added = … > 0`; only `if added` emits `memberAdded` and "{name} joined the group." (`groups.rs:282-297`; `groups.rs:662-666`) | Length unchanged in `group_rpcs_…` | `membership_lead_and_archive_edges_are_enforced` (also asserts no new system line) |
| 2.2 | Adding an unknown employee is `not_found`; adding an archived employee is `conflict`; adding to an archived group is `conflict` | `agent_get` → `not_found` "That employee no longer exists."; `agent["archived"] == true` → `conflict` "{name} is archived."; `ensure_open` → `conflict` "This group is archived." (`groups.rs:203-208,653-668`) | — | `membership_lead_and_archive_edges_are_enforced` |
| 2.3 | Adding a 51st member is refused by the same 50-member cap as creation | `MAX_MEMBERS = 50` (`groups.rs:37`); `member_ids` enforces it at create, but `members_add` has no count check (`groups.rs:653-668`) **and storage `group_member_add` has none** (`crates/retinue-storage/src/groups.rs:282-297`) | — | **Bug 15.1**: `adding_a_51st_member_is_refused` (`#[ignore]`); matrix expectation is `invalid_argument` "A group can have at most 50 members." |
| 2.4 | Removing a non-member changes nothing: no event, no system line | `group_member_remove` returns `removed = DELETE ... > 0`; only `if removed` cancels turns, emits `memberRemoved` and posts "{name} was removed from the group." (`groups.rs:301-318`; `groups.rs:688-699`) | `removing_a_member_stops_or_lets_finish_and_clears_a_lead` (roster unchanged) | `membership_lead_and_archive_edges_are_enforced` (also asserts no new system line) |
| 2.5 | Removing the lead clears `leadAgentId` | `SET lead_agent_id=CASE WHEN lead_agent_id=?2 THEN NULL ELSE lead_agent_id END` (`crates/retinue-storage/src/groups.rs:310-313`) | `group_rpcs_…`, `removing_a_member_stops_or_lets_finish_and_clears_a_lead`, storage `groups_migrate_…` | — |
| 2.6 | Removing an archived member works; archived members stay on the roster until removed | `member_rows` reads `CASE WHEN a.archived=1 THEN 1 ELSE 0 END`; `group_member_remove` deletes by `(group_id, agent_id)` regardless of agent state (`crates/retinue-storage/src/groups.rs:100-124,301-318`) | — | `membership_lead_and_archive_edges_are_enforced` |
| 2.7 | Removing a member whose wave turn is queued (both `stop` and `finish`) cancels the queued turn; they never start | `cancel_queued_group_turns(st, session_id)` removes every `group_turn` from memory and `team_queue`; the wave's stale `WaveItem` is popped by `drain` when `has_group_turn` is false (`groups.rs:470-480,690-695`; `team.rs:198-210,271-274`) | — | `removing_queued_members_cancels_their_turns_and_re_adding_reuses_the_conversation` |
| 2.8 | Re-adding a removed member reuses their existing group conversation; `last_seen` starts at 0 because the roster row is new | `group_member_session` selects the open session by `agent_id`, `link.kind='group'`, `link.groupId`; `INSERT ... last_seen_seq=0` on re-add (`crates/retinue-storage/src/groups.rs:290,418-431`; `groups.rs:385-392`) | — | `removing_queued_members_cancels_their_turns_and_re_adding_reuses_the_conversation` |
| 2.9 | Invalid `mode` is refused; absent defaults to `"finish"` | `None \| Some(Value::Null) => "finish"`; only `"stop"` or `"finish"` accepted, otherwise `invalid_argument` (`groups.rs:673-677`) | `group_rpcs_…` (`"later"`) | — |
| 2.10 | Archive refuses add/remove/setLead/rename; archive itself is idempotent; thread stays readable | `ensure_open` on each management RPC; `archive` returns the already archived group without a second event (`groups.rs:744-752`) | `group_rpcs_…` (send/rename refusal after archive) | `membership_lead_and_archive_edges_are_enforced` |

## 3. Lead changes

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 3.1 | Setting the same lead again is a no-op (no event, no system line) | `let unchanged = group["leadAgentId"].as_str() == Some(agent_id); ... if !unchanged { emit …; add_system_message("{name} is now the lead.") }` (`groups.rs:715-720`) | — | `membership_lead_and_archive_edges_are_enforced` |
| 3.2 | Lead must be a current member; an archived member is refused | `members_of(&group).into_iter().find(...)` else `invalid_argument`; `if member.archived` → `conflict` "{name} is archived." (`groups.rs:708-714`) | Non-member only (`group_rpcs_…`) | `membership_lead_and_archive_edges_are_enforced` |
| 3.3 | Archiving the lead clears the lead and emits `group.changed {action:"leadCleared"}` | `UPDATE "groups" SET lead_agent_id=NULL …; push_team_event(... "group.changed", {"groupId":…,"action":"leadCleared"})` (`crates/retinue-storage/src/lib.rs:4438-4448`) | Storage `archiving_or_purging_a_member_clears_its_group_lead_and_membership` (null lead and event) | `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply` (daemon `agent.delete` event and `group.get` shape) |
| 3.4 | An unaddressed send with no lead is refused, before storing anything | `None => Err(conflict "This group has no lead. Choose a lead, or @mention someone.")` (`groups.rs:833-839`) | `a_group_without_a_lead_refuses_an_unaddressed_send_but_mentions_work` | `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply` |
| 3.5 | An archived member mentioned by name is skipped with a notice and never woken | `archived_mentions` collects `member.name`; Route::None when every named member is archived; notice "{name} is archived and can't reply." (`groups.rs:805-818,856-858`) | — | `everyone_with_mixed_mentions_archived_and_unavailable_members`; `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply` |
| 3.6 | Purging an employee clears the lead, removes memberships and clears the author id on thread rows; **it emits no `group.changed` event** | `DELETE FROM group_members …; UPDATE "groups" SET lead_agent_id=NULL …; UPDATE group_messages SET agent_id=NULL …` (`crates/retinue-storage/src/lib.rs:4498-4503`); unlike archive (above), no `push_team_event` follows — observation, not a test-pinned expectation | Storage `archiving_or_purging_a_member_clears_its_group_lead_and_membership` (state only) | — (reported as open observation 15.8) |

## 4. Mentions

Daemon parser: `parse_mentions` (`crates/retinue-daemon/src/groups.rs:264-343`). Window mirror: `audienceFor` (`apps/desktop/src/ui/groups/groupTypes.ts:60-78`).

| # | Case / exact input | Expected behaviour (daemon code) | Covered before | Added |
|---|---|---|---|---|
| 4.1 | Case: `@gReY`, `@ADA LOVELACE` | Compare char by char through `to_lowercase()`; names sorted by `b.1.len().cmp(&a.1.len())` (longest first) (`groups.rs:266-271,290-305`) | `mention_parser_…`; `named_mention_wakes_…`; TS `wakes only named members…` | `mention_parser_edges_…`; TS `matches case-insensitively…` |
| 4.2 | Punctuation: `@Ann, @Anna!`, `(@Ada) and @Wu.`, `@Grey.`, `@Ada-`, `@Grey_` | After a name: `rest.get(name_chars.len()).is_some_and(\|c\| c.is_alphanumeric() \|\| *c == '_')` → boundary refuses word characters and `_` but allows `.`, `-`, `,`, `:`, `)` (`groups.rs:297-299`). The unknown-token scan stops on those characters (`groups.rs:310-313`) | Parser tests `@Ada and @Grey: hi` only | `mention_parser_edges_…`; TS `matches case-insensitively at punctuation boundaries…` |
| 4.3 | Prefixes and names with spaces: members `Ann`, `Anna`; `@Annabelle`; members `Ada`, `Ada Lovelace`; `@Ada Lovelace!` | Longest name first; `@Annabelle` blocks both Ann and Anna (next char alphanumeric), then the token scan records `unknown: ["Annabelle"]` (`groups.rs:266-271,290-315`). A name with a space matches literally, char for char (`rest.iter().zip(name_chars)` `groups.rs:294`) | `mention_parser_…` (Ada Lovelace as a member); TS `wakes only named members…` for a shorter member and longer outsider | `mention_parser_edges_…`; TS `takes the longest member name first…` |
| 4.4 | **Longer hired outsider vs shorter member: `@Ada Bee look`** (member `Ada`; hired non-member `Ada Bee`) | Design and the window test say the longest name wins → outsider `Ada Bee`, not member `Ada` (`groupTypes.test.ts:21`). The daemon builds `named` **only from members** (`groups.rs:266-270`), so it matches `Ada` at the space and wakes member Ada; its fallback token scan also stops at the space (`groups.rs:310-313`), so it cannot match a multi-word hired name | TS existing test `wakes only named members…` expects outsider `ada-b` | **Bug 15.2**: `#[ignore]` `a_longer_non_member_name_beats_a_shorter_member_prefix`; the existing TS test and the daemon disagree on `"@Ada Bee look"` |
| 4.5 | Emails and word-glued `@`: `me@ada.dev`, `user.name@ada.dev`, `me+@Ada`, `me%@Ada`, `me-@Ada`, `é@Grey`, `user+@Ada.com` | An `@` is skipped when the previous char is alphanumeric or `. _ % + -`: `if i > 0 && (chars[i - 1].is_alphanumeric() \|\| matches!(chars[i - 1], '.' \| '_' \| '%' \| '+' \| '-'))` (`groups.rs:279-282`) | `mention_parser_…` (`someone@Ada.com`); TS `never reads an email address as a mention` (`me@ada.dev`) | `mention_parser_edges_…` (daemon ignores `+ % -` and unicode letter); **Bug 15.3**: TS `it.fails` punctuation test |
| 4.6 | `@everyone` mixed with names: `@everyone @Ada`, `@everyone @Missing` | `@everyone` sets `parsed.everyone`; names continue to be parsed; route `Everyone` targets every non-archived member once; `mentions_value` lists `everyone` then each named agent; notices still list unknown/stranger/archived names (`groups.rs:283-288,345-355,799-818,843-864`) | Parser `mention_parser_…`; `unknown_and_outsider…` (`@everyone hi` only) | `everyone_with_mixed_mentions_archived_and_unavailable_members` (Ada woken once, mentions array, `Missing` notice); TS `reads @everyone with names…` (window drops the unknown/outsider notices — observation 15.7) |
| 4.7 | `@everyone` word edges: `@everyoneé`, `@everyone_`, `@everyone.`, `é@everyone` | `@everyone` matches only when the next char is absent or not `is_alphanumeric()` and not `_` (`groups.rs:284`); `é` is alphanumeric in Rust, `_` is blocked. `é@everyone` is skipped by the previous-char rule (`groups.rs:279`). `@everyone.` matches | Parser `mention_parser_…` (`@everyoneish` only) | `mention_parser_edges_…` (daemon); **Bug 15.4**: TS `it.fails` unicode-boundary test |
| 4.8 | Unicode names: `@zoë`; `@Zoëé`; `@José`; `é@Zoë`; unicode stranger `@José` | Member names compare through Unicode `to_lowercase()`; the char after a name is checked with `is_alphanumeric()` (so `é` blocks matching `Zoë` in `@Zoëé`), then the token scan accepts alphanumeric characters and records `unknown: ["Zoëé"]` (`groups.rs:294-299,310-322`). A stranger's name is found in `all_agents` case-insensitively (`groups.rs:319-332`) | — | `mention_parser_edges_…` (daemon exact cases); **Bug 15.4 / 15.5**: TS `it.fails` unicode tests (JS `\w`/`\b` are ASCII-only) |
| 4.9 | Unknown tokens: `@123`, `@-x`, `@_everyone`, `@Nobody @nobody` | Token scan allows `is_alphanumeric() \|\| '_' \|\| '-'` (`groups.rs:310-313`); unknown names deduplicate through `token.to_lowercase()` keeping the first spelling (`groups.rs:334-338`). Any unknown/stranger makes the route `None` (no lead fallback) (`groups.rs:819-820`) | `unknown_and_outsider…` (`@Nobody`) | `mention_parser_edges_…` (daemon duplicate dedupe); **Bug 15.6**: TS `it.fails` unknown-token tests |
| 4.10 | Archived member mention `@Old` | Daemon finds the archived roster member, records `archived_mentions`, wakes nobody and posts "Old is archived and can't reply." (`groups.rs:798-818,856-858`) | — | `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply` (daemon); the window has no `archived` field and calls it an outsider or unknown (`audienceFor` lines 61,71-72) — observation 15.7 |
| 4.11 | Window replacement bug: `@Ada @AdaX` (member `Ada`) | Daemon: `@Ada` matches Ada; at `@AdaX` the member check fails on the alphanumeric `X`, token scan records `unknown: ["AdaX"]` → notice "No employee is named AdaX." (`groups.rs:297-315`) | — | **Bug 15.9**: TS `it.fails` replacement test; `rest.replace(new RegExp("@Ada","ig"), " ")` has no boundary (`groupTypes.ts:70`) and erases the `@Ada` inside `@AdaX` |
| 4.12 | Window ordering: `@Ann, @Anna!` | Both wake the same set `{Ann, Anna}`; daemon `agents` is text order `["ann","anna"]`, window `ids` is `["anna","ann"]` (window iterates names sorted by length, `groupTypes.ts:63-73`) | — | TS `takes the longest member name first…` compares the set; ordering difference is recorded in observation 15.7 |

## 5. `@everyone` waves, Stop, and restart

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 5.1 | More than 4 members: 4 start, the rest queue in roster order | `if everyone && started_count >= GROUP_WAVE_LIMIT { queue_wave_turn(...) }`; `GROUP_WAVE_LIMIT = 4`; `drain` enforces `active_group_turns(st, group_id).await >= GROUP_WAVE_LIMIT` and starts the front in order (`groups.rs:26,420-428,462-526,923-925`) | `everyone_wakes_every_member_once_at_most_four_at_a_time_and_queues_the_rest_in_order` | — |
| 5.2 | Archived member in an `@everyone` wave: excluded from targets, notice posted | `for member in members.iter().filter(\|member\| member.archived) { archived_mentions.push(member.name.clone()) }`; `Route::Everyone` targets only `!member.archived`; notice "{name} is archived and can't reply." (`groups.rs:799-803,856-858,866-867`) | — | `everyone_with_mixed_mentions_archived_and_unavailable_members` |
| 5.3 | Unavailable member in an `@everyone` wave: reported `unavailable`, does not consume a wave slot, others continue | Locked: `if crate::bot_is_locked(&agent) { unavailable = Some(format!("{name} is locked, so it cannot start new work.")) }`; also `unavailable_runtime`; `continue` without incrementing `started_count` (`groups.rs:888-901,923-937`) | — | `everyone_with_mixed_mentions_archived_and_unavailable_members` |
| 5.4 | Stop one active member during a wave: its turn is cancelled, posts no reply, and the next queued member starts in order | `session.cancel` → `cancel_session_turn` → `team::after_turn(..., "turn.cancelled", ...)`; `groups::after_turn` returns immediately unless `outcome == "turn.completed"` (`groups.rs:533-535`); `team::after_turn` calls `groups::drain` after every turn end (`team.rs:1982-1983`), which starts the next waiting member | — | `stopping_one_member_during_a_wave_starts_the_next_in_order` |
| 5.5 | Two `@everyone` sends while four turns are already working must still keep at most four group turns active | The wave cap is documented as "at most four turns working" (`groups.rs:25-26,462-488`). `send` counts only `started_count` inside its own call (`groups.rs:874,923-931`); it never consults `active_group_turns`, so a second send starts four more idle members while the first four still work | — | **Bug 15.10**: `#[ignore]` `a_second_send_while_a_wave_runs_never_starts_more_than_four_group_turns` (8 members, `concurrency.botsAtOnce=16`; second send returns 4 `"started"`) |
| 5.6 | Daemon restart while turns are queued: the durable queue and wave order are restored at boot | `groups::restore` reads `group_turn_queue_rows()` (`WHERE json_extract(meta_json,'$.kind')='group_turn' ORDER BY rowid`) into `waves` (`groups.rs:445-457`; `crates/retinue-storage/src/groups.rs:465-473`); `main.rs` calls `restore_persisted_queue` then `groups::restore` at boot (`main.rs:1122-1125`) and `groups::drain` after ready (`main.rs:1174-1178`). `recover_restart_state` turns the old active session states to `offline` (`crates/retinue-storage/src/lib.rs:7344-7360`) | — | `queued_wave_turns_restore_in_order_after_a_restart`; storage `group_turn_queue_rows_keep_order_and_skip_other_kinds` |

## 6. Archiving a project or an employee while a group turn runs

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 6.1 | Archive an employee while their group turn runs | `agent.delete` calls `agent_archive`: `UPDATE agents SET archived=1…`, clears leading groups and emits `group.changed` `leadCleared` (`crates/retinue-storage/src/lib.rs:4431-4448`; `router.rs:377-387`). It does not cancel the running turn; when it completes `groups::after_turn` posts its reply (`groups.rs:532-555`) | Storage `archiving_or_purging_a_member_clears_its_group_lead_and_membership`; daemon not covered | `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply` |
| 6.2 | Archive an employee who has a **queued** wave turn | A member's queued turn should be cancelled or skipped like a removed member's (`cancel_queued_group_turns`, `groups.rs:690-695`; `drain` front check `has_group_turn`, `groups.rs:473-481`). `agent_archive` does not touch `team_queue` and `drain` does not check the agent's archived flag, so the queued turn still starts | — | **Bug 15.11**: `#[ignore]` `archiving_a_member_with_a_queued_wave_turn_skips_them` |
| 6.3 | Delete the project while a group turn runs | `project_delete` archives the project's groups and emits `group.changed` `projectArchived`; thread and sessions stay (`crates/retinue-storage/src/lib.rs:3596-3609`). The running turn is not cancelled; its reply still lands in the archived thread, and later sends are refused by `ensure_open` | Storage `deleting_a_project_archives_its_groups_and_keeps_the_thread`; daemon not covered | `archiving_a_project_while_a_group_turn_runs_archives_the_group_and_keeps_the_reply` |
| 6.4 | Delete the project while `@everyone` turns are queued | Once the group is archived, no queued member turn should start. `drain` starts queued turns from `team_queue` without checking `group["archived"]` (`groups.rs:462-526`), so finishing an active turn starts the next queued member | — | **Bug 15.12**: `#[ignore]` `archiving_a_project_with_a_queued_wave_starts_no_more_turns` |

## 7. Removing a member mid-turn

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 7.1 | `mode: "stop"` while the member's turn is active | Membership removed; `if mode == "stop" && session_busy(st, session_id)` → `cancel_session_turn`; cancelled outcome posts no reply. The removed member stays out of the roster (`groups.rs:688-699`) | `removing_a_member_stops_or_lets_finish_and_clears_a_lead` | — |
| 7.2 | `mode: "finish"` (or omitted) while the member's turn is active | Membership removed; the turn keeps running and its final reply still lands in the thread with `agentId`, `memberSessionId`, `turnId`; `after_turn` does not check membership (`groups.rs:532-555`) | `removing_a_member_stops_or_lets_finish_and_clears_a_lead` | — |
| 7.3 | Removing a member with a queued wave turn in either mode | `cancel_queued_group_turns` runs for both modes (before the `mode == "stop"` check); queued turns never start | — | `removing_queued_members_cancels_their_turns_and_re_adding_reuses_the_conversation` |
| 7.4 | Removing a non-member or removing twice | Second/orphan removal returns `removed = false`, emits nothing and posts no line (`groups.rs:688-699`) | `removing_a_member_stops_or_lets_finish_and_clears_a_lead` (roster) | `membership_lead_and_archive_edges_are_enforced` (no line) |

## 8. Rename collisions per project

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 8.1 | Rename to another group's name in the same project, any case, including an archived group | `WHERE project_id=?1 AND name_key=?2 AND id<>?3` → `AgentConflict` → `conflict` "A group named {name} already exists in this project." (`crates/retinue-storage/src/groups.rs:233-238`; `groups.rs:730-735`) | Storage lowercase duplicate create; daemon duplicate create only | `rename_collisions_are_scoped_per_project_and_idempotent`; storage `group_rename_collisions_are_per_project_and_case_insensitive` |
| 8.2 | Rename to the same name (same case) is a no-op; case-only rename is allowed and posts a line | Duplicate check excludes `id<>?3`; `if old_name != name { emit …; Renamed from {old} to {name}. }` (`groups.rs:729-740`) | — | `rename_collisions_are_scoped_per_project_and_idempotent`; storage `group_rename_collisions_…` |
| 8.3 | Another project may reuse the name | Duplicate query filters by `project_id` (`crates/retinue-storage/src/groups.rs:233-238`) | Storage create cross-project (`groups_migrate_…`) | `rename_collisions_…`; storage `group_rename_collisions_…` |
| 8.4 | Rename bounds and archived group refusal | `valid_group_name` 1–80 chars, no NUL (`groups.rs:76-83`); archived group → `ensure_open` conflict (`groups.rs:728`) | Archived rename refusal (`group_rpcs_…`) | `rename_collisions_…` (81 chars); storage `group_rename_collisions_…` (empty/NUL/81; missing id) |

## 9. Paging `group.messages` with `before`

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 9.1 | First page: newest `limit` messages, returned oldest-first, `hasMore` true when older exist | `ORDER BY m.seq DESC LIMIT limit+1`; `has_more = rows.len() > limit; rows.truncate(limit); rows.reverse()` (`crates/retinue-storage/src/groups.rs:369-384`); daemon default 50, max 200 (`groups.rs:640-643`) | `group_rpcs_…`; storage `groups_migrate_…` | `message_paging_edges_validate_before_and_limit`; storage `group_message_bounds_and_paging_edges` |
| 9.2 | `before` is a message id in the same group; a cursor from another group or unknown id is `invalid_argument` | `SELECT seq FROM group_messages WHERE id=?1 AND group_id=?2` else `MessageCursorNotFound` → daemon "That message is not in this group." (`crates/retinue-storage/src/groups.rs:361-366`; `groups.rs:63,644-648`) | Unknown id (`group_rpcs_…`, storage `groups_migrate_…`); another group's id not covered | `message_paging_edges_validate_before_and_limit`; storage `group_message_bounds_and_paging_edges` |
| 9.3 | `before` as a non-string (the window's own `loadOlder` sends `before: first.seq`) | Daemon: `Some(_) => return Err(invalid("before must be a message id or null."))` (`groups.rs:638`) — so the daemon correctly refuses a number. **The window sends `before: first.seq` (number)** (`useGroups.ts:75`) and the preview fixture expects a number (`fixtureGroups.ts:75`); on a real daemon "Show earlier messages" fails with `invalid_argument` | — | `message_paging_edges_validate_before_and_limit` (asserts the daemon refusal); **Bug 15.13** in the window/preview |
| 9.4 | `before` empty or longer than 128 ASCII characters | `Some(Value::String(id)) if !id.is_empty() && id.len() <= 128 => Some(id)`, `Some(Value::String(_)) => None` (`groups.rs:636-637`): an empty or overlong string is treated as no cursor and returns the newest page. Not obviously intended; recorded as observation 15.8 | — | `message_paging_edges_validate_before_and_limit` (pins the empty-string behaviour with a comment); storage `group_message_bounds_and_paging_edges` |
| 9.5 | `limit`: 0, negative or non-number refused; above 200 clamped to 200; storage accepts 1..=1000 | Daemon `value.as_u64().filter(\|limit\| *limit >= 1).ok_or_else(...).min(200)` (`groups.rs:640-643`); storage `if limit == 0 \|\| limit > 1_000` (`crates/retinue-storage/src/groups.rs:357`) | — | `message_paging_edges_validate_before_and_limit` (0, -1, "ten", 500→200); storage `group_message_bounds_and_paging_edges` (0, 1001) |
| 9.6 | Thread remains readable after the group is archived | `messages` has no `ensure_open`; storage paging checks only existence (`groups.rs:632-651`; `crates/retinue-storage/src/groups.rs:359-360`) | Storage `groups_migrate_…` | `membership_lead_and_archive_edges_are_enforced` (daemon) |

## 10. Very long messages and the 12-message × 4,000-character context window

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 10.1 | Owner message length: trimmed; ≤100,000 characters accepted; 100,001, whitespace-only and NUL refused | `let text = raw.trim(); if text.is_empty() ...; if text.chars().count() > MAX_TEXT_CHARS` → "The message is longer than 100000 characters."; `if text.contains('\0')` → invalid (`groups.rs:32,770-781`) | — | `long_messages_clip_replies_and_the_context_window`; storage `group_message_bounds_and_paging_edges` (storage bound is 200,000) |
| 10.2 | Stored thread message bound is 200,000 characters in storage | `text.trim().is_empty() \|\| text.chars().count() > MAX_GROUP_MESSAGE_CHARS \|\| text.contains('\0')` → `InvalidAgent` (`crates/retinue-storage/src/groups.rs:65,334-336`) | — | storage `group_message_bounds_and_paging_edges` |
| 10.3 | Member reply is copied into the thread at most 64,000 characters; the full reply stays in the member conversation | `let text: String = reply.chars().take(MAX_REPLY_CHARS).collect();` (`groups.rs:35,551`); the reply row is written with `turnId` (`groups.rs:553`) | — | `long_messages_clip_replies_and_the_context_window` (70,000-char reply → 64,000 in thread, 70,000 in `turn_reply`) |
| 10.4 | `(pass)` (including surrounding whitespace) posts nothing | `let trimmed = reply.trim(); if trimmed.is_empty() \|\| trimmed == "(pass)" { return; }` (`groups.rs:544-547`) | `pass_reply_posts_nothing_and_member_conversations_are_reused` (exact `(pass)`) | `long_messages_clip_replies_and_the_context_window` (`"  (pass)  "`) |
| 10.5 | Context window: only unseen messages after `last_seen_seq` up to the trigger, newest 12, each clipped to 4,000 chars | `group_messages_since(group_id, last_seen, trigger_seq, GROUP_WINDOW_MESSAGES)`; `if !window.iter().any(id == trigger_id) { window.push(owner_message); if window.len() > 12 { window.remove(0); } }`; `compose_group_prompt` takes `.chars().take(GROUP_WINDOW_MESSAGE_CHARS)` on every message, trigger included (`groups.rs:28-30,367-383,913-921`; `crates/retinue-storage/src/groups.rs:389-398`) | `a_member_sees_only_the_trigger_and_unseen_messages_capped_at_twelve_and_four_thousand_chars` (15 earlier messages, long earlier message, cross-group isolation, next-turn unseen) | `long_messages_clip_replies_and_the_context_window` (trigger itself long: first 4,000 chars kept, 4,001st not) |
| 10.6 | `last_seen` advances when a member starts or is queued, never moves back | `group_member_mark_seen(trigger_seq)` on `Started` and `Queued` (`groups.rs:940-946`); storage `SET last_seen_seq=MAX(last_seen_seq,?3)` (`crates/retinue-storage/src/groups.rs:453-461`) | Storage `groups_migrate_…` (never moves back); daemon second-turn check in `a_member_sees…` | — |
| 10.7 | Thread message storage rejects bad author kind, non-array mentions, empty/whitespace text | `!matches!(author_kind, "owner" \| "agent" \| "system")`, `!mentions.is_array()`, `text.trim().is_empty()` → `InvalidAgent` (`crates/retinue-storage/src/groups.rs:332-336`) | — | storage `group_message_bounds_and_paging_edges` |
| 10.8 | Duplicate turn completion posts one reply | `if st.db.group_reply_exists(group_id, session_id, turn_id).unwrap_or(false) { return; }`; storage checks `(group_id, member_session_id, turn_id)` (`groups.rs:548-550`; `crates/retinue-storage/src/groups.rs:408-415`) | Storage `groups_migrate_…` (`group_reply_exists`); daemon not covered | storage `group_message_bounds_and_paging_edges` |

## 11. Loop breaker

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 11.1 | A member's reply mentioning `@Ada @Mira` wakes nobody | `after_turn` only calls `group_message_add` and `emit_message`; it never calls `send` or starts a prompt (`groups.rs:528-555`) | `named_mention_wakes_only_the_named_member_and_a_reply_never_wakes_another` | `loop_breaker_ignores_everyone_replies_and_blocks_member_side_channels` (reply with `@everyone @Grey`) |
| 11.2 | A member's `(pass)` reply posts nothing | `trimmed == "(pass)"` returns before adding a message (`groups.rs:544-547`) | `pass_reply_posts_nothing_and_member_conversations_are_reused` | `long_messages_clip_replies_and_the_context_window` (whitespace variant) |
| 11.3 | A group member cannot `message_blob` another employee privately | `if session...link.kind == "group" { Err("Group members cannot message other employees privately. Answer in the group; your final reply is posted there.") }` (`team.rs:1045-1047`) | — | `loop_breaker_ignores_everyone_replies_and_blocks_member_side_channels` |
| 11.4 | A group member cannot start sub-bots | `if kind == "group" { return Err("Group members work in the group and cannot start sub-bots…") }` (`subbots.rs:161-163`) | — | `loop_breaker_ignores_everyone_replies_and_blocks_member_side_channels` |

## 12. Remote tier rows

Rows in `apps/desktop/src/remote/tiers.json:1474-1543`; events `group.changed`, `group.message` are `"allow"` (`tiers.json:2475-2476`).

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 12.1 | `group.list`, `group.get`, `group.messages` are read/viewer; `group.send` is chat/chat | `"class": "read", "minTier": "viewer"` for the three reads; `"class": "chat", "minTier": "chat"` for send (`tiers.json:1474-1501`); Rust policy enforces `min_tier` in `authorize` (`remote/policy.rs:422-429`) | `a_remote_device_may_send_plainly_but_everyone_is_refused` (three rows only); `remoteTiers.parity.test.ts` (row existence) | `remote_tiers_and_group_events_are_pinned_and_content_free` (all 10 rows, `authorize` decisions, viewer denied send, chat allowed send) |
| 12.2 | `group.create`, `group.members.add`, `group.members.remove`, `group.setLead`, `group.rename`, `group.archive` are never remote | `"class": "never", "minTier": null` (`tiers.json:1502-1543`); `MethodClass::Never` denied with `ForbiddenRemote` (`remote/policy.rs:387-392`) | `a_remote_device_…` only checks `group.create`; parity test checks rows exist | `remote_tiers_and_group_events_are_pinned_and_content_free` |
| 12.3 | `@everyone` from a paired device is refused before storing; plain mentions/send allowed | `if parsed.everyone && current_dispatch_origin() == DispatchOrigin::Remote` → `forbidden_remote` "Mentioning @everyone can only be done from the desktop app." (`groups.rs:788-794`) | `a_remote_device_may_send_plainly_but_everyone_is_refused` | — |
| 12.4 | Group events cross to devices and stay content-free | `group.changed` carries `{groupId, action}`; `group.message` carries `{groupId, messageId, authorKind, agentId, createdAt}` (`groups.rs:117-134`); both events `"allow"` in `tiers.json` and `redact_event_for(..., "phone")` returns them | `remoteTiers.parity.test.ts` (`classifies every emitted event type`, `sends only the reviewed event types`); `group_rpcs_…` checks `group.message` has no `text` | `remote_tiers_and_group_events_are_pinned_and_content_free` (redaction returns no `text`) |

## 13. Full access never applying

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 13.1 | A bypass bot's group session is pinned at Auto at creation | `if p["link"]["kind"] == "group" { model_lock.insert("approvalMode", "auto"); exec_options.approval_mode = ApprovalMode::Auto; }` (`sessions.rs:267-273`) | `a_group_turn_runs_at_auto_even_when_the_bot_is_bypass_and_offers_stay_cards` | `full_access_never_applies_to_a_group_session_from_any_source` |
| 13.2 | Every turn re-clamps to Auto even when the session lock, bot, project or global default says bypass | `if session["link"]["kind"] == "group" { options.approval_mode = ApprovalMode::Auto; }` (`exec_rules.rs:118-123`); `approval_mode_for_session` reads that resolver (`exec_rules.rs:136-138`) | Bot bypass and forced session lock bypass in `a_group_turn_runs_at_auto…` | `full_access_never_applies_…` (global default bypass + project override bypass + bot bypass) |
| 13.3 | Full access proposals from a group member always stay cards | `session["link"]["kind"] != "group"` first condition in `full_access_applies` (`proposals.rs:343-350`); any `kind` is false for a group session | `a_group_turn_runs_at_auto…` (hire and merge cards waiting) | `full_access_never_applies_…` (asserts all proposal kinds false) |
| 13.4 | A group member's own conversation is read-only for typed prompts | `is_read_only_side` treats `link.kind == "group"` as read-only (`exec_rules.rs:70`); `prompting.rs:418` refuses `read_only` | `named_mention_wakes_…` (`session.prompt` refused) | — |
| 13.5 | A group member cannot start sub-bots or message employees privately | See rows 11.3–11.4 | — | `loop_breaker_ignores_everyone_replies_and_blocks_member_side_channels` |

## 14. Concurrent sends

| # | Case | Expected behaviour (code) | Covered before | Added |
|---|---|---|---|---|
| 14.1 | Two concurrent `group.send` calls for different members: both owner messages stored with distinct `seq`; each member runs once | `group_message_add` runs under SQLite's serialized connection and returns its row; `start_group_prompt` admits one turn per session under the per-session gate (`groups.rs:844-845,927`; `prompting.rs:454`) | — | `concurrent_sends_store_both_messages_and_run_each_member_once` |
| 14.2 | Two concurrent `group.send` calls mentioning the same member: one starts, the other queues as a `group_turn` and starts after the first; no lost message and no duplicate dispatch | `start_group_prompt` returns `Retry` when `session_busy`; caller calls `queue_wave_turn`; `drain` starts it after the first turn ends (`team.rs:288-300`; `groups.rs:923-947`) | — | `concurrent_sends_store_both_messages_and_run_each_member_once` |
| 14.3 | Two `@everyone` sends overlapping (or a second send while the first wave runs) never exceed four active group turns | `send` counts only its own `started_count` (`groups.rs:874,923-931`); `GROUP_WAVE_LIMIT` is not consulted in `send`, so two sends can start up to 8 when the global limit allows | — | **Bug 15.10**: `#[ignore]` `a_second_send_while_a_wave_runs_never_starts_more_than_four_group_turns` |

## 15. Bugs and observations found

### Bugs (tests marked ignored / expected-fail)

1. **15.1 — `group.members.add` does not enforce the 50-member cap.** `MAX_MEMBERS = 50` is checked only in `member_ids` for `group.create` (`crates/retinue-daemon/src/groups.rs:37,104-106`); `members_add` (`groups.rs:653-668`) and storage `group_member_add` (`crates/retinue-storage/src/groups.rs:282-297`) have no count check.
   - Repro: create 50 employees, create a group with all 50, then `dispatch("group.members.add", {groupId, agentId: extra})` → succeeds (51 members). Expected `invalid_argument` "A group can have at most 50 members."
   - Test: `groups_tests::adding_a_51st_member_is_refused` `#[ignore = "bug: group.members.add does not enforce the 50-member cap that group.create enforces"]`.

2. **15.2 — `@Ada Bee look` disagrees between the window and the daemon.** Member `Ada`; hired non-member `Ada Bee`. Window `audienceFor` (`groupTypes.ts:63-73`) sorts all hired names and returns outsider `ada-b`, matching the existing test `groupTypes.test.ts:21` and the "longest name first" rule. Daemon `parse_mentions` builds `named` from members only (`groups.rs:266-270`), matches `@Ada` at the space, and wakes member Ada; its unknown-token fallback stops at spaces (`groups.rs:310-313`), so a multi-word outsider name cannot match either.
   - Repro: `parse_mentions("@Ada Bee look", [Ada member], [Ada, Ada Bee hired])` → `agents: ["ada"], strangers: []`. Expected `agents: [], strangers: [("ada-b","Ada Bee")]`.
   - Test: `groups_tests::a_longer_non_member_name_beats_a_shorter_member_prefix` `#[ignore = "bug: @Ada Bee wakes member Ada when Ada Bee is a hired non-member; only member names are sorted longest-first"]`.

3. **15.3 — Window reads `+`, `%`, `-` before `@` as a mention; daemon ignores them.** Daemon skips `@` after `chars[i - 1].is_alphanumeric() || matches!(..., '.' | '_' | '%' | '+' | '-')` (`groups.rs:279-282`); window regex allows any char except `[\w@.]` (`groupTypes.ts:68`), so `+`, `%`, `-` pass.
   - Repro: `audienceFor("me+@Ada", group, hired)` → `{kind:"mention", ids:["ada"]}`; daemon → no mention, lead Mira. Same for `me%@Ada`, `me-@Ada`, and `user+@Ada.com`.
   - Test: TS `it.fails` "bug: punctuation the daemon ignores before @ (+ % -) is read as a mention".

4. **15.4 — Unicode letters do not bound `@everyone`/names in the window the way the daemon does.** Rust `is_alphanumeric()` is Unicode-aware (`groups.rs:279,284,297,311`); JS `\w`/`\b` are ASCII (`groupTypes.ts:62,68,74`).
   - Repro: `audienceFor("@everyoneé", group, hired)` → `{kind:"everyone", ids:[...active]}`; daemon → `everyone:false, unknown:["everyoneé"]` (Route::None, notice "No employee is named Everyoneé.").
   - Repro: `é@everyone` → window everyone; daemon lead Mira.
   - Repro: with member `Zoë`: `@Zoëé` → window `{kind:"mention", ids:["zoe"]}`; daemon `agents:[], unknown:["Zoëé"]`. `é@Zoë` → window ids `zoe`; daemon lead Mira.
   - Test: TS `it.fails` "bug: unicode letters do not bound @everyone or member names the way the daemon parser does".

5. **15.5 — Window truncates an unknown unicode mention to ASCII.** `@José` where no employee is named `José`: window unknown regex `[A-Za-z][\w-]*` (`groupTypes.ts:74`) captures `"Jos"`; daemon token scan accepts Unicode alphanumerics (`groups.rs:310-313`) and records `unknown: ["José"]`. (When `José` is a hired non-member, the window's hired-name pattern does match the full escaped name, so the disagreement is in the unknown-token scanner only.)
   - Repro: `audienceFor("@José hi", members [Mira], hired [Mira])` → `{kind:"mention", unknown:["Jos"]}`; daemon → `unknown:["José"]`, Route::None.
   - Test: TS `it.fails` "bug: an unknown unicode mention is truncated to ASCII by audienceFor".

6. **15.6 — Window misses unknown tokens the daemon notices (`@123`, `@-x`, `@_everyone`) and does not deduplicate unknown names case-insensitively.** Daemon token scan accepts `is_alphanumeric() || '_' || '-'` (`groups.rs:310-313`) and dedupes through `token.to_lowercase()` (`groups.rs:334-338`); window unknown regex starts with `[A-Za-z]` and pushes every match (`groupTypes.ts:74`).
   - Repro: `audienceFor("@123", group, hired)` → `{kind:"lead", ids:["mira"]}`; daemon → `unknown:["123"]`, Route::None. Same `@-x`, `@_everyone`.
   - Repro: `@Nobody @nobody` → window `unknown:["Nobody","nobody"]`; daemon `unknown:["Nobody"]`.
   - Tests: TS `it.fails` "bug: numeric, hyphen and underscore-start unknown mentions are missed by audienceFor"; TS `it.fails` "bug: duplicate unknown mentions are not deduplicated case-insensitively".

7. **15.7 — Notification/ordering mismatches in the window (not test-pinned).** `@everyone @Fifi` (Fifi hired outsider): daemon wakes everyone and still posts "Fifi is not in this group."; `audienceFor` returns `{kind:"everyone"}` immediately (`groupTypes.ts:62`) with no outsider/unknown warning. `@Old` (archived member): daemon posts "Old is archived and can't reply."; window has no archived field and reports the id as an outsider (if in `hired`) or unknown (GroupView passes only active agents). `@Ann, @Anna!`: both wake `{Ann, Anna}`, but daemon `agents` order is text order `["ann","anna"]` while window `ids` order is `["anna","ann"]` because names are iterated length-sorted (`groupTypes.ts:63-73`).

8. **15.8 — Lower-severity observations.** (a) `group.messages` treats an empty or overlong `before` string as no cursor (`groups.rs:636-637`) instead of `invalid_argument`; an empty cursor returns the newest page. Tested as current behaviour in `message_paging_edges_validate_before_and_limit`. (b) `agent.purge` clears group lead/membership/author id in storage (`crates/retinue-storage/src/lib.rs:4498-4503`) but emits no `group.changed` event (unlike `agent_archive`, which emits `leadCleared`); an open group page will not refresh until another event or reload. Not pinned by a test.

9. **15.9 — Window's replacement has no word boundary.** `rest.replace(new RegExp('@'+escape(person.name),'ig'), ' ')` (`groupTypes.ts:70`) removes a member's `@Name` inside a longer token whenever the member matched elsewhere in the message.
   - Repro: `@Ada @AdaX` (member `Ada`) → window `{ids:["ada"], unknown:[]}`; daemon `{agents:["ada"], unknown:["AdaX"]}` (posting "No employee is named AdaX.").
   - Test: TS `it.fails` "bug: replacing a matched name also eats a longer unknown token beside it".

10. **15.10 — A second `@everyone` send while four group turns are working starts four more (wave cap exceeded).** `send` checks only its local `started_count >= GROUP_WAVE_LIMIT` (`groups.rs:874,923-925`) and never `active_group_turns` (`groups.rs:431-442`).
    - Repro: 8 employees in a group, `concurrency.botsAtOnce = 16`, adapter holds turns. Send `@everyone first` → 4 started, 4 queued. Immediately send `@everyone second` → its `woken` has 4 `"queued"` (busy members) and 4 `"started"` (the previously queued members); 8 turns are now working. Expected 4 working at most (all second-send entries queued).
    - Test: `groups_tests::a_second_send_while_a_wave_runs_never_starts_more_than_four_group_turns` `#[ignore = "bug: a second @everyone send while four turns are already working starts four more, exceeding the wave cap of 4"]`.

11. **15.11 — Archiving an employee with a queued wave turn leaves that turn queued and it still starts.** `agent_archive` (`crates/retinue-storage/src/lib.rs:4427-4450`) and `agent.delete` (`router.rs:377-387`) never call `cancel_queued_group_turns`, and `drain` does not check the agent's archived state (`groups.rs:462-526`).
    - Repro: 6 members, hold turns, send `@everyone` (4 started, Fifi and Rio queued). `agent.delete` Fifi. Finish Ada's active turn, then `groups::drain` → the fifth prompt is Fifi's (archived) session. Expected Rio's session (the next active member) and no prompt for Fifi.
    - Test: `groups_tests::archiving_a_member_with_a_queued_wave_turn_skips_them` `#[ignore = "bug: archiving an employee leaves their queued @everyone turn in the wave, which still starts"]`.

12. **15.12 — Deleting the project archives the group, but queued wave turns still start.** `project_delete` sets `archived=1` (`crates/retinue-storage/src/lib.rs:3596-3609`); `drain` never checks `group["archived"]` (`groups.rs:462-526`).
    - Repro: 6 members, hold turns, send `@everyone` (4 started, 2 queued). `project.delete` the project. Finish Ada's active turn, then `groups::drain` → 5th prompt starts (Fifi). Expected still 4 prompts (no more turns in an archived group).
    - Test: `groups_tests::archiving_a_project_with_a_queued_wave_starts_no_more_turns` `#[ignore = "bug: deleting the project archives the group but queued @everyone turns still start"]`.

13. **15.13 — Window `loadOlder` sends a numeric `seq` where the daemon requires a message id string.** `useGroups.ts:75` sends `{ groupId, before: first.seq, limit: 100 }`; daemon `messages` matches `Some(Value::String(...))` only and returns `invalid_argument` "before must be a message id or null." for any other type (`groups.rs:634-639`). The preview fixture instead implements numeric `seq` paging (`fixtureGroups.ts:75`), so the bug is hidden in the browser preview. The daemon side is pinned by `message_paging_edges_validate_before_and_limit`; the window fix is not made here (test lane).

### Tests added (names)

**Rust daemon (`crates/retinue-daemon/src/groups_tests.rs`)** — 21 test functions (5 marked `#[ignore]`):
- `a_longer_non_member_name_beats_a_shorter_member_prefix` (`#[ignore]`, bug 15.2)
- `mention_parser_edges_punctuation_prefixes_spaces_unicode_and_duplicates`
- `group_create_validates_bounds_presets_members_and_leads`
- `membership_lead_and_archive_edges_are_enforced`
- `adding_a_51st_member_is_refused` (`#[ignore]`, bug 15.1)
- `everyone_with_mixed_mentions_archived_and_unavailable_members`
- `stopping_one_member_during_a_wave_starts_the_next_in_order`
- `removing_queued_members_cancels_their_turns_and_re_adding_reuses_the_conversation`
- `archiving_a_member_while_their_group_turn_runs_clears_the_lead_and_keeps_the_reply`
- `archiving_a_project_while_a_group_turn_runs_archives_the_group_and_keeps_the_reply`
- `archiving_a_member_with_a_queued_wave_turn_skips_them` (`#[ignore]`, bug 15.11)
- `archiving_a_project_with_a_queued_wave_starts_no_more_turns` (`#[ignore]`, bug 15.12)
- `rename_collisions_are_scoped_per_project_and_idempotent`
- `message_paging_edges_validate_before_and_limit`
- `long_messages_clip_replies_and_the_context_window`
- `loop_breaker_ignores_everyone_replies_and_blocks_member_side_channels`
- `remote_tiers_and_group_events_are_pinned_and_content_free`
- `full_access_never_applies_to_a_group_session_from_any_source`
- `concurrent_sends_store_both_messages_and_run_each_member_once`
- `a_second_send_while_a_wave_runs_never_starts_more_than_four_group_turns` (`#[ignore]`, bug 15.10)
- `queued_wave_turns_restore_in_order_after_a_restart`

**Rust storage (`crates/retinue-storage/src/groups.rs`)** — 5 tests:
- `group_create_validates_names_presets_members_and_duplicate_projects`
- `group_rename_collisions_are_per_project_and_case_insensitive`
- `group_membership_and_lead_edges`
- `group_message_bounds_and_paging_edges`
- `group_turn_queue_rows_keep_order_and_skip_other_kinds`

**TypeScript (`apps/desktop/src/ui/groups/groupTypes.test.ts`)** — 4 new passing tests and 6 `it.fails` bug tests in `describe('audienceFor edge cases agree with the daemon mention parser')`:
- `matches case-insensitively at punctuation boundaries and ignores underscores inside tokens`
- `takes the longest member name first and never matches a prefix of another token`
- `matches unicode member names case-insensitively and reads ordinary emails as text`
- `reads @everyone with names as everyone once, and underscores after it as an unknown token`
- `it.fails` "bug: punctuation the daemon ignores before @ (+ % -) is read as a mention" (15.3)
- `it.fails` "bug: unicode letters do not bound @everyone or member names the way the daemon parser does" (15.4)
- `it.fails` "bug: an unknown unicode mention is truncated to ASCII by audienceFor" (15.5)
- `it.fails` "bug: numeric, hyphen and underscore-start unknown mentions are missed by audienceFor" (15.6)
- `it.fails` "bug: duplicate unknown mentions are not deduplicated case-insensitively" (15.6)
- `it.fails` "bug: replacing a matched name also eats a longer unknown token beside it" (15.9)
