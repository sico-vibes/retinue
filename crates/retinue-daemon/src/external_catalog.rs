//! The tool list an outside client sees (22 December 2026): names, titles,
//! levels, safety marks, inputs and, for the tools read most, outputs.
//!
//! A tool is listed always, only while another computer is linked, or never. A
//! tool that is never listed still answers: it is an older name (`list_bots`,
//! `retinue_actions`) or one that `machineId` on an ordinary tool replaced, kept
//! so nothing a client already calls stops working.
//!
//! The marks are hints for the client's own prompts. What a call may do is
//! decided in `external.rs`, never here.

use super::Tier;
use serde_json::{json, Value};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Shown {
    Always,
    /// Only while another computer is linked.
    WhenLinked,
    /// Callable, never listed.
    Never,
}

/// What a call does to Retinue, for the client's safety marks and for the pause.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Effect {
    /// Changes nothing.
    Reads,
    /// Changes something and takes nothing away.
    Adds,
    /// The same, and a second identical call changes nothing more.
    Sets,
    /// May stop, replace or remove something.
    Takes,
}

pub(super) struct Tool {
    pub needs: Tier,
    pub shown: Shown,
    pub effect: Effect,
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub input: Value,
    pub output: Option<Value>,
}

impl Tool {
    /// Whether the call only reads. `retinue_call` is judged by its action.
    pub(super) fn reads_only(&self) -> bool {
        self.effect == Effect::Reads
    }

    /// The tool as `tools/list` shows it.
    pub(super) fn view(&self) -> Value {
        let outside = self.shown == Shown::WhenLinked || self.name == "retinue_call";
        let mut marks = json!({"readOnlyHint": self.reads_only(), "openWorldHint": outside});
        if !self.reads_only() {
            marks["destructiveHint"] = json!(self.effect == Effect::Takes);
            marks["idempotentHint"] = json!(self.effect == Effect::Sets);
        }
        let mut view = json!({"name": self.name, "title": self.title, "description": self.description, "inputSchema": self.input, "annotations": marks});
        if let Some(output) = &self.output { view["outputSchema"] = output.clone(); }
        view
    }
}

/// Older names of listed tools. The call runs as the listed one.
pub(super) const ALIASES: [(&str, &str); 4] = [
    ("list_bots", "list_employees"),
    ("create_bot", "create_employee"),
    ("update_bot", "update_employee"),
    ("list_settings", "settings_describe"),
];

/// The listed name of a tool: itself, or what an older name stands for.
pub(super) fn listed_name(name: &str) -> &str {
    ALIASES.iter().find(|(old, _)| *old == name).map_or(name, |(_, listed)| listed)
}

pub(super) fn find(name: &str) -> Option<&'static Tool> {
    let name = listed_name(name);
    tools().iter().find(|tool| tool.name == name)
}

fn text(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn flag(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}

fn number(max: u64, description: &str) -> Value {
    json!({"type": "integer", "minimum": 1, "maximum": max, "description": description})
}

fn schema(properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({"type": "object", "properties": properties, "additionalProperties": false});
    if !required.is_empty() { schema["required"] = json!(required); }
    schema
}

/// An output schema. Loose on purpose: a client refuses a result that does not
/// match, so it promises only what every answer has.
fn answers(properties: Value, required: &[&str]) -> Option<Value> {
    Some(json!({"type": "object", "properties": properties, "required": required}))
}

/// The shape every list answers in.
fn listing(row: Value) -> Option<Value> {
    answers(json!({"items": {"type": "array", "items": {"type": "object", "properties": row}}, "total": {"type": "integer"}}), &["items", "total"])
}

/// Every tool, listed or not.
pub(super) fn tools() -> &'static [Tool] {
    static TOOLS: OnceLock<Vec<Tool>> = OnceLock::new();
    TOOLS.get_or_init(build)
}

fn build() -> Vec<Tool> {
    use Effect::{Adds, Reads, Sets, Takes};
    use Shown::{Always, Never, WhenLinked};
    use Tier::{Chat, Operator, Owner, Viewer};
    let conversation = || json!({"sessionId": text("The conversation.")});
    let machine = || text("From list_machines.");
    let group = || text("From list_groups.");
    let employee = || text("From list_employees.");
    let secs = |max: u64, default: u64| number(max, &format!("How long to wait (default {default})."));
    let modes = |lead: &str| json!({"type": "string", "enum": ["ask", "auto", "accept_edits"], "description": format!("{lead} accept_edits allows file edits and reads in the project and asks for the rest.")});
    let string = || json!({"type": "string"});
    let maybe = || json!({"type": ["string", "null"]});
    let object = || json!({"type": "object"});
    let tool = |needs: Tier, shown: Shown, effect: Effect, name: &'static str, title: &'static str, description: &'static str, input: Value| Tool { needs, shown, effect, name, title, description, input, output: None };
    let mut tools = vec![
        // The whole app, by search (13 and 22 December 2026).
        tool(Viewer, Always, Reads, "find_actions", "Find what you can do", "Searches everything the Retinue window can do, in plain words: \"rename conversation\", \"pause schedule\", \"dark theme\". Closest first; allowed is false for one above your level. Then describe_action for its fields and retinue_call to run it.", schema(json!({"query": text("Words, in any order."), "area": {"type": "string", "enum": crate::agent_actions::area_names()}, "limit": number(50, "How many (default 12).")}), &[])),
        tool(Viewer, Always, Reads, "describe_action", "See an action's fields", "One action's purpose, level, parameters, an example and what it returns.", schema(json!({"action": text("From find_actions.")}), &["action"])),
        tool(Viewer, Always, Takes, "retinue_call", "Run an action", "Runs one action from find_actions, with the window's own checks. One that is excluded or above your level is refused with the reason. A permanent deletion asks the owner with a card instead of running.", schema(json!({"action": text("From find_actions."), "params": {"type": "object", "description": "As describe_action gives them."}}), &["action"])),
        tool(Viewer, Never, Reads, "retinue_actions", "Find actions (older name)", "The actions at your level. Use find_actions.", schema(json!({"query": text("Words to match."), "area": text("Only one area, such as session or settings.")}), &[])),
        // Reading.
        tool(Viewer, Always, Reads, "get_status", "See what is happening", "Start here: turns running now, messages waiting, and needsOwner: every approval, question and proposal blocking work.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "what_changed", "See what changed", "Since a cursor: replies, failures, cards, finished tasks and schedules, no message text. Call once without a cursor, then pass it back instead of polling get_status.", schema(json!({"since": text("The cursor from the last answer."), "limit": number(200, "How many (default 50).")}), &[])),
        tool(Viewer, Always, Reads, "list_employees", "List the employees", "The owner's employees: id, name, role, coding agent, model, effort, permission mode, project, whether busy and whether CEO.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "list_presets", "List people to hire", "The preset employees the owner can hire: id, name, role, description and whether already hired.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "list_runtimes", "List coding agents and models", "The coding agents on this computer, with the models and efforts each offers.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "list_projects", "List the projects", "The project folders, who works in each, and whether it is a git repository.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "list_conversations", "List conversations", "Conversations, newest first: id, employee, title, project, state, last update and its separate git copy when it has one.", schema(json!({"employeeId": text("Only this employee's."), "projectId": text("Only this project's."), "limit": number(100, "How many (default 20).")}), &[])),
        tool(Viewer, Always, Reads, "read_conversation", "Read a conversation", "Compact read: answers (default), outline, turn or full; find searches; detail and message cursors keep the old page.", schema(json!({"sessionId": text("The conversation."), "view": {"type": "string", "enum": ["answers", "outline", "turn", "full"]}, "turnId": text("With view turn."), "find": text("Words to find."), "cursor": text("nextCursor from the last reply."), "maxTokens": number(12000, "Default 2000."), "detail": {"type": "string", "enum": ["summary", "full"], "description": "Old page."}, "afterMessageId": text("Only after this one."), "beforeMessageId": text("Only before this one."), "limit": number(200, "How many (default 20).")}), &["sessionId"])),
        tool(Viewer, Always, Reads, "get_plan", "See a task list", "A conversation's own to-do list. current is true only while the turn that wrote it is running; null when there is none.", schema(conversation(), &["sessionId"])),
        tool(Viewer, Always, Reads, "turn_metrics", "See turn figures", "Per turn: start, end, duration, tool calls, tokens, outcome and error. An unknown value is left out.", schema(json!({"sessionId": text("The conversation."), "last": number(50, "How many turns (default 5).")}), &["sessionId"])),
        tool(Viewer, Always, Reads, "worktree_status", "See a git copy", "For a conversation in its own git copy: branch, base, files changed and commits ahead. Null when it has none.", schema(conversation(), &["sessionId"])),
        tool(Viewer, Always, Reads, "get_usage", "See what is left of each limit", "Each account's usage windows as last read: percent left and when it resets. An account that could not be read says why instead of a number.", schema(json!({"provider": text("Only this coding agent, such as claude or codex.")}), &[])),
        tool(Viewer, Always, Reads, "list_approvals", "List waiting approvals", "Approvals waiting for the owner: id, conversation, employee, tool and a summary.", schema(json!({}), &[])),
        tool(Viewer, Always, Reads, "ui_guide", "Read the view guide", "How to answer with an interactive view in an ```openui block: components, syntax and examples.", schema(json!({}), &[])),
        // Waiting.
        tool(Viewer, Always, Reads, "wait_for_turn", "Wait for a reply", "Waits for the running turn to finish, then returns the reply, its figures, or its error. Returns early when an approval or question waits; backgroundWork names steps still running.", schema(json!({"sessionId": text("The conversation."), "timeoutSecs": secs(3600, 120)}), &["sessionId"])),
        tool(Viewer, Always, Reads, "wait_for_any", "Wait for the first of several", "Returns when the first of several conversations finishes or needs an answer, with its reply and state. Pass after with turns already read so none repeats.", schema(json!({"sessionIds": {"type": "array", "minItems": 1, "maxItems": 20, "items": {"type": "string"}}, "after": {"type": "object", "additionalProperties": {"type": "string"}, "description": "{sessionId: turnId} already read."}, "timeoutSecs": secs(3600, 900)}), &["sessionIds"])),
        // Working.
        tool(Chat, Always, Adds, "send_message", "Send a message", "Sends a message to an employee. sessionId continues it; employeeId their latest, or newConversation. Returns outcome started, queued or waiting_for_limit; then wait_for_turn.", schema(json!({"employeeId": employee(), "sessionId": text("An existing conversation."), "text": text("The message, up to 100,000 characters."), "newConversation": flag("Start a new conversation with employeeId."), "projectId": text("The project for a new conversation; otherwise their usual one."), "projectPath": text("Or its folder; a registered project's folder opens in that project."), "whenLimitResets": flag("With sessionId, for one waiting for a usage limit: send when it resets.")}), &["text"])),
        tool(Chat, Always, Adds, "fan_out", "Ask several at once", "Sends one message to 2 to 6 employees, each in a new conversation, so answers can be compared. Then wait_for_any.", schema(json!({"employeeIds": {"type": "array", "minItems": 2, "maxItems": 6, "items": {"type": "string"}}, "text": text("The message, up to 100,000 characters."), "projectId": text("The project for all; otherwise each opens in its usual one."), "worktrees": flag("Give each its own git worktree (Operator level).")}), &["employeeIds", "text"])),
        tool(Chat, Always, Adds, "steer", "Give new guidance", "Adds guidance to the turn running now without stopping it. If it just ended, the guidance is queued.", schema(json!({"sessionId": text("The conversation."), "text": text("The guidance.")}), &["sessionId", "text"])),
        tool(Chat, Always, Takes, "stop_turn", "Stop a turn", "Stops the turn running in a conversation.", schema(conversation(), &["sessionId"])),
        // C-40 (22 December 2026): it sends a prompt, so it needs what sending needs.
        tool(Chat, Always, Adds, "continue_when_done", "Carry on after background work", "After a turn ended with steps still running, waits for them, then sends one follow-up so the employee carries on.", schema(json!({"sessionId": text("The conversation."), "text": text("The follow-up; a sensible one is sent without it."), "timeoutSecs": secs(3600, 120)}), &["sessionId"])),
        tool(Chat, Always, Sets, "show_in_app", "Point the owner at something", "Shows the owner a small notice with a button that opens something. It never changes the page by itself. One at a time, five an hour.", schema(json!({"open": {"type": "object", "description": "One of these.", "properties": {"page": {"type": "string", "enum": super::friendly::PAGES}, "conversationId": {"type": "string"}, "taskId": {"type": "string"}, "groupId": {"type": "string"}}, "additionalProperties": false}, "why": {"type": "string", "maxLength": 120, "description": "One plain sentence for the owner."}}), &["open", "why"])),
        // Running the team.
        tool(Operator, Always, Adds, "hire_employee", "Hire an employee", "Hires a preset employee on Auto-approve, by role (\"designer\") or presetId, into a project if named. Someone already hired is returned.", schema(json!({"role": text("What they do, in a word or two."), "presetId": text("From list_presets, instead of role."), "name": text("Another name, up to 40 characters."), "projectId": text("From list_projects."), "personality": text("A personality id."), "model": text("From list_runtimes; otherwise the CEO's.")}), &[])),
        tool(Operator, Always, Adds, "add_task", "Add a task", "Puts a task on the board. With employeeId and startNow it is given to them: it starts, or queues behind their work.", schema(json!({"title": text("1 to 120 characters."), "brief": text("What to do, up to 12,000 characters."), "doneWhen": text("How to know it is done."), "employeeId": employee(), "projectId": text("From list_projects."), "startNow": flag("Hand it over now; needs employeeId.")}), &["title", "brief"])),
        tool(Operator, Always, Adds, "add_schedule", "Add a schedule", "Gives an employee work that repeats, or runs once later. Returns the next three times to check.", schema(json!({"employeeId": employee(), "prompt": text("What each run is told."), "when": {"description": "\"every weekday at 09:00\", \"every monday at 09:00\", \"every 15 minutes\", or {cron, timeZone}.", "type": ["string", "object"]}, "timeZone": text("Such as Europe/London; otherwise this computer's."), "mode": {"type": "string", "enum": ["read_only", "safe"], "description": "read_only (default) changes nothing; safe runs unattended; dangerous steps wait for the owner."}, "name": text("Its name, up to 80 characters.")}), &["employeeId", "prompt", "when"])),
        tool(Operator, Always, Adds, "create_employee", "Create an employee", "Creates an employee from scratch, working in projectPath. For a ready-made one use hire_employee.", schema(json!({"name": text("Up to 60 characters."), "runtimeId": text("From list_runtimes."), "model": text("From list_runtimes."), "effort": text("An effort the model offers."), "projectPath": text("The folder to work in."), "role": text("Up to 40 characters."), "approvalMode": modes("How they ask before acting (default ask)."), "replyIcons": flag("Allow emoji and icons in replies (default false).")}), &["name", "runtimeId", "model", "projectPath"])),
        tool(Operator, Always, Takes, "update_employee", "Change an employee", "Changes an employee's settings; pass only what changes. A locked employee is refused: unlock with retinue_call agent.lock.set first.", schema(json!({
            "employeeId": employee(),
            "name": {"type": "string", "maxLength": 60},
            "role": {"type": "string", "maxLength": 40, "description": "Empty clears it."},
            "description": text("What they are for."),
            "instructions": {"type": "string", "maxLength": 20000, "description": "Standing instructions."},
            "color": text("A named swatch or #RRGGBB."),
            "look": {"type": "object", "description": "{shape, seed, photo?, art?}, as agent.get returns it."},
            "runtimeId": text("From list_runtimes."),
            "model": text("From list_runtimes."),
            "effort": text("An effort the model offers."),
            "thinking": text("The editor's name for effort; pass one."),
            "serviceTier": {"type": ["string", "null"], "description": "A speed tier, or null for the default."},
            "approvalMode": modes("How they ask before acting."),
            "projectPath": {"type": ["string", "null"], "description": "The folder to work in, or null."},
            "defaultProject": {"type": ["string", "null"], "description": "The editor's name for projectPath; pass one."},
            "projectId": {"type": ["string", "null"], "description": "The team project instead of a folder, or null for none."},
            "leader": flag("Lead the project's team."),
            "tags": {"type": "array", "maxItems": 8, "items": {"type": "string", "minLength": 1, "maxLength": 24}, "description": "Replaces the current tags."},
            "hidden": flag("Hide from the sidebar."),
            "notificationLevel": {"type": ["string", "null"], "enum": ["all", "input", "muted", null]},
            "replyIcons": flag("Allow emoji and icons in replies."),
            "computerWorkplace": flag("New conversations work on the linked computer."),
            "accountId": {"type": ["string", "null"], "description": "From account.list, or null for the default."},
            "envRefs": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Environment names to existing secret names, never values."},
        }), &["employeeId"])),
        tool(Operator, Always, Takes, "answer_approval", "Answer an approval", "Allows or denies one waiting approval, once.", schema(json!({"approvalId": text("From list_approvals."), "decision": {"type": "string", "enum": ["allow", "deny"]}}), &["approvalId", "decision"])),
        // Groups (15 December 2026).
        tool(Viewer, Always, Reads, "list_groups", "List the groups", "Groups: id, name, project, lead, members and whether archived.", schema(json!({"includeArchived": flag("Include archived groups.")}), &[])),
        tool(Viewer, Always, Reads, "read_group", "See a group", "One group, with each member's conversation and live state.", schema(json!({"groupId": group()}), &["groupId"])),
        tool(Viewer, Always, Reads, "read_group_messages", "Read a group's thread", "One page of the thread, oldest first; hasMore says whether older messages exist.", schema(json!({"groupId": group(), "before": text("The page before this message."), "limit": number(200, "How many (default 50).")}), &["groupId"])),
        tool(Viewer, Always, Reads, "wait_for_group", "Wait for a group's replies", "Waits until every member woken by a message has replied, passed, stopped or hit a usage limit, with each reply.", schema(json!({"groupId": group(), "messageId": text("From send_to_group; without it, until nobody is working."), "timeoutSecs": secs(3600, 120)}), &["groupId"])),
        tool(Chat, Always, Adds, "send_to_group", "Post in a group", "Posts in a group as the owner. @Name wakes one member, @everyone all. Then use wait_for_group.", schema(json!({"groupId": group(), "text": text("The message, up to 100,000 characters.")}), &["groupId", "text"])),
        tool(Operator, Always, Adds, "create_group", "Create a group", "Creates a group in a project that has a folder here.", schema(json!({"name": text("1 to 80 characters, unique in the project."), "projectId": text("From list_projects."), "memberIds": {"type": "array", "items": {"type": "string"}, "description": "Employee ids."}, "leadId": text("One member."), "preset": text("A preset id.")}), &["name", "projectId"])),
        tool(Operator, Always, Sets, "add_group_member", "Add to a group", "Adds an employee to a group.", schema(json!({"groupId": group(), "agentId": employee()}), &["groupId", "agentId"])),
        tool(Operator, Always, Takes, "remove_group_member", "Take out of a group", "Takes an employee out of a group, and clears the lead if it was them.", schema(json!({"groupId": group(), "agentId": employee(), "mode": {"type": "string", "enum": ["stop", "finish"], "description": "stop cancels their turn; finish (default) lets it end."}}), &["groupId", "agentId"])),
        tool(Operator, Always, Sets, "set_group_lead", "Choose a group's lead", "Makes a current member the lead.", schema(json!({"groupId": group(), "agentId": text("A member.")}), &["groupId", "agentId"])),
        tool(Operator, Always, Sets, "rename_group", "Rename a group", "Renames a group.", schema(json!({"groupId": group(), "name": text("1 to 80 characters.")}), &["groupId", "name"])),
        tool(Operator, Always, Takes, "archive_group", "Archive a group", "Archives a group; its history stays and nothing more can be sent.", schema(json!({"groupId": group()}), &["groupId"])),
        // Settings.
        tool(Owner, Always, Reads, "settings_describe", "Find a setting", "The window's settings, by words such as \"motion\": key, page, what it does, value, type and choices. Change one with retinue_call settings.set {key, value}. The switches that guard agents' own reach are not listed.", schema(json!({"query": text("Words, in any order."), "key": text("Or one setting's exact key.")}), &[])),
        // Other computers (18 November 2026), listed while one is linked.
        tool(Viewer, WhenLinked, Reads, "list_machines", "List linked computers", "The linked computers: name, state, level, version and their employees.", schema(json!({}), &[])),
        tool(Viewer, WhenLinked, Reads, "diagnose_machines", "Check linked computers", "One report per linked computer: reachable or not, level, version, and what it refuses in its own words.", schema(json!({}), &[])),
        tool(Viewer, WhenLinked, Reads, "machine_approvals", "List a computer's approvals", "The approvals waiting on a linked computer.", schema(json!({"machineId": machine(), "sessionId": text("Only this conversation's.")}), &["machineId"])),
        tool(Viewer, WhenLinked, Reads, "machine_folders", "Browse a computer's folders", "The folders a linked computer shares, one level at a time.", schema(json!({"machineId": machine(), "path": text("From the last listing.")}), &["machineId"])),
        tool(Viewer, WhenLinked, Reads, "machine_clone_status", "See a clone's progress", "One clone's progress on a linked computer.", schema(json!({"machineId": machine(), "jobId": text("From machine_clone.")}), &["machineId", "jobId"])),
        tool(Operator, WhenLinked, Takes, "answer_machine_approval", "Answer a computer's approval", "Allows once or denies one approval waiting on a linked computer.", schema(json!({"machineId": machine(), "permissionId": text("From machine_approvals."), "choice": {"type": "string", "enum": ["allow_once", "deny"]}}), &["machineId", "permissionId", "choice"])),
        tool(Operator, WhenLinked, Adds, "machine_add_project", "Add a project on a computer", "Makes a shared folder on a linked computer a project there.", schema(json!({"machineId": machine(), "path": text("From machine_folders."), "name": text("The project's name.")}), &["machineId", "path"])),
        tool(Operator, WhenLinked, Adds, "machine_clone", "Clone onto a computer", "Clones a repository into a linked computer's shared folder; follow it with machine_clone_status.", schema(json!({"machineId": machine(), "url": text("The repository."), "folder": text("The folder to clone into."), "name": text("The folder to make.")}), &["machineId", "url"])),
        tool(Operator, WhenLinked, Reads, "machine_devices", "List a computer's devices", "The devices paired to a linked computer.", schema(json!({"machineId": machine()}), &["machineId"])),
        tool(Operator, WhenLinked, Reads, "machine_remote_status", "See a computer's Remote", "Whether Remote is on there, how, and how many devices are paired.", schema(json!({"machineId": machine()}), &["machineId"])),
        // What `machineId` on the ordinary tools runs. Older names, still answered.
        tool(Viewer, Never, Reads, "machine_conversations", "List a computer's conversations", "Use list_conversations with machineId.", schema(json!({"machineId": machine()}), &["machineId"])),
        tool(Viewer, Never, Reads, "read_machine_conversation", "Read a computer's conversation", "Use read_conversation with machineId.", schema(json!({"machineId": machine(), "sessionId": text("The conversation there."), "view": {"type": "string", "enum": ["answers", "outline", "turn", "full"]}, "turnId": text("With view turn."), "find": text("Words to find."), "cursor": text("nextCursor from the last reply."), "maxTokens": number(12000, "Cap."), "detail": {"type": "string", "enum": ["summary", "full"]}, "beforeMessageId": text("Only before this one."), "limit": number(200, "How many (default 50).")}), &["machineId", "sessionId"])),
        tool(Chat, Never, Adds, "start_on_machine", "Start on a computer", "Use send_message with machineId and employeeId.", schema(json!({"machineId": machine(), "botId": text("An employee there."), "text": text("The message."), "projectId": text("A project there.")}), &["machineId", "botId", "text"])),
        tool(Chat, Never, Adds, "message_on_machine", "Message on a computer", "Use send_message with machineId and sessionId.", schema(json!({"machineId": machine(), "sessionId": text("The conversation there."), "text": text("The message.")}), &["machineId", "sessionId", "text"])),
        tool(Chat, Never, Adds, "steer_on_machine", "Steer on a computer", "Use steer with machineId.", schema(json!({"machineId": machine(), "sessionId": text("The conversation there."), "text": text("The guidance.")}), &["machineId", "sessionId", "text"])),
        tool(Chat, Never, Takes, "stop_on_machine", "Stop on a computer", "Use stop_turn with machineId.", schema(json!({"machineId": machine(), "sessionId": text("The conversation there.")}), &["machineId", "sessionId"])),
        tool(Viewer, Never, Reads, "wait_on_machine", "Wait on a computer", "Use wait_for_turn with machineId.", schema(json!({"machineId": machine(), "sessionId": text("The conversation there."), "timeoutSecs": secs(600, 120)}), &["machineId", "sessionId"])),
    ];
    // The outputs of the tools read most. A tool that also takes `machineId` has
    // none: the other computer answers in its own shape.
    for (name, output) in [
        ("find_actions", answers(json!({"actions": {"type": "array", "items": {"type": "object", "properties": {"action": string(), "does": string(), "level": string(), "allowed": {"type": "boolean"}, "asksOwner": {"type": "boolean"}}}}, "nearest": {"type": "array"}, "total": {"type": "integer"}}), &["actions", "nearest", "total"])),
        ("get_status", answers(json!({"runningTurns": {"type": "array"}, "needsOwner": {"type": "array"}, "pendingApprovals": {"type": "integer"}, "paused": {"type": "boolean"}}), &["runningTurns", "needsOwner", "pendingApprovals", "paused"])),
        ("what_changed", answers(json!({"cursor": string(), "events": {"type": "array", "items": {"type": "object", "properties": {"at": string(), "kind": string(), "employee": maybe(), "conversationId": maybe(), "summary": string()}}}, "needsOwner": {"type": "array"}}), &["cursor", "events", "needsOwner"])),
        ("list_employees", listing(json!({"id": string(), "name": string(), "role": maybe(), "status": string()}))),
        ("list_projects", listing(json!({"projectId": string(), "name": string(), "path": string()}))),
        ("list_approvals", listing(json!({"id": string(), "sessionId": string(), "tool": maybe()}))),
        ("get_usage", listing(json!({"provider": string(), "window": maybe(), "leftPercent": {"type": ["number", "null"]}, "resetsAt": maybe()}))),
        ("hire_employee", answers(json!({"employee": object(), "created": {"type": "boolean"}, "projectId": maybe(), "conversationId": maybe()}), &["employee", "created"])),
        ("add_task", answers(json!({"task": object(), "state": string(), "conversationId": maybe()}), &["task", "state"])),
        ("add_schedule", answers(json!({"schedule": object(), "nextRuns": {"type": "array", "items": {"type": "string"}}}), &["schedule", "nextRuns"])),
    ] {
        if let Some(tool) = tools.iter_mut().find(|tool| tool.name == name) { tool.output = output; }
    }
    tools
}

/// The ordinary tools that also work on a linked computer, with the machine tool
/// that runs them there.
const FAR: [(&str, &str); 6] = [
    ("list_conversations", "machine_conversations"),
    ("read_conversation", "read_machine_conversation"),
    ("send_message", "message_on_machine"),
    ("steer", "steer_on_machine"),
    ("stop_turn", "stop_on_machine"),
    ("wait_for_turn", "wait_on_machine"),
];

/// The tool a call with `machineId` runs, or None for a tool that has none.
pub(super) fn far_tool(name: &str, new_conversation: bool) -> Option<&'static str> {
    if name == "send_message" && new_conversation { return Some("start_on_machine"); }
    FAR.iter().find(|(near, _)| *near == name).map(|(_, far)| *far)
}

/// The tools a level may see. `worktree` on `send_message` needs the Operator
/// level, so it is offered there and above (C-41: the owner level had lost it).
/// `bypass` (Full access) is offered on `approvalMode` only while the owner's
/// switch is on, and `machineId` only while a computer is linked.
pub(super) fn list(tier: Tier, full_access: bool, linked: bool) -> Vec<Value> {
    tools().iter().filter(|tool| tool.needs <= tier && (tool.shown == Shown::Always || (linked && tool.shown == Shown::WhenLinked))).map(|tool| {
        let mut view = tool.view();
        if full_access && matches!(tool.name, "create_employee" | "update_employee") {
            let mode = &mut view["inputSchema"]["properties"]["approvalMode"];
            mode["enum"] = json!(["ask", "auto", "accept_edits", "bypass"]);
            mode["description"] = json!(format!("{} bypass is Full access: they act without asking.", mode["description"].as_str().unwrap_or("")));
        }
        if tool.name == "send_message" && tier >= Tier::Operator {
            view["inputSchema"]["properties"]["worktree"] = json!({"type": "boolean", "description": "For a new conversation in a git project: work in a new git worktree and branch, so it cannot clash with the owner's folder."});
        }
        if linked && FAR.iter().any(|(near, _)| *near == tool.name) {
            view["inputSchema"]["properties"]["machineId"] = json!({"type": "string", "description": "A linked computer from list_machines, to do this there."});
        }
        view
    }).collect()
}

/// Every name a call may use, for the telemetry allowlist: fixed entries, never
/// a caller's string.
pub(super) fn names() -> Vec<String> {
    tools().iter().map(|tool| tool.name.to_owned()).chain(ALIASES.iter().map(|(old, _)| (*old).to_owned())).collect()
}

/// The closest names to one that is not a tool.
pub(super) fn nearest(name: &str, tier: Tier) -> Vec<&'static str> {
    let known: Vec<&'static str> = tools().iter().filter(|tool| tool.shown != Shown::Never && tool.needs <= tier).map(|tool| tool.name).collect();
    crate::word_search::nearest(name, &known).into_iter().map(|index| known[index]).collect()
}
