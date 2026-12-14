# Employee-shaped agent workplaces: who else builds an AI company, and what to take

Lane C deep dive, 14 December 2026. Read-only research: nothing here is implemented, committed or pushed.

> **What this is:** a survey of open-source projects that model agents as *employees* — a named role, a manager,
> delegation, shared memory, approvals and cost limits — set against Retinue's own model, with a ranked list of
> ideas worth adopting.
> **Status:** current research. Not a plan, not an owner decision.
> **Last updated:** 2026-12-14

## Method and evidence markers

Each claim carries one marker, matching the convention in [`../prior-art/README.md`](../prior-art/README.md):

| Marker | Means |
|---|---|
| `[read]` | I opened the file and read it (path and line where it matters) |
| `[grep]` | a search over a checked-out tree or this repository |
| `[api]` | the GitHub API on 2026-12-14 (stars, licence, last push, issue search) |
| `[docs]` | a documentation page I fetched and read |
| `[listing]` | a directory listing only |

Clones are shallow and live outside the repository, in
`C:\Users\SicoZ\AppData\Local\Retinue\scratch\a74bbacf-6472-4148-99ed-7250e98204b8\clones\`
(`paperclip`, `ChatDev`, `agent-zero`, `agency-swarm`). Nothing is vendored here. The rest was read through raw
file reads and the GitHub API. Everything I assert about Retinue is from this repository, with a path.

Two things I did *not* do, so the report is honest about its edges: I did not run any of these projects, and I did not
read every file in them. Statements about behaviour are statements about their code and docs, not about observed
runs. Section 9 lists what stays unverified.

## 1. Summary: the eight findings that matter

1. **There is exactly one other project with Retinue's shape, and it is Paperclip.** "If OpenClaw is an _employee_,
   Paperclip is the _company_" `[read]` — a Node server + React UI that hires named agents, puts them on an org chart,
   assigns tickets, tracks spend against budgets and requires approval for hires and strategy. 121,739 stars, MIT,
   pushed the morning of this research, created 2026-03-02 `[api]`. Everything else in the category is either a
   framework library, a workflow editor, or a single-agent tool wearing an "AI employee" label. Paperclip is the one
   to read closely, and it is ahead of Retinue on exactly three things: reporting lines, money, and employee training.
2. **The "AI company" metaphor that made the category famous has been abandoned by the projects that invented it.**
   ChatDev 1.0 was a virtual software company with a CEO, CTO and programmer; ChatDev 2.0 (January 2026) deleted the
   company and shipped a zero-code workflow editor over a DAG of agents `[read]`. MetaGPT still calls itself the
   "first AI software company" but last pushed 2026-01-21 and now points its README at MGX, a closed product `[api]`
   `[read]`. AutoGen is archived (2026-11-12), Flowise archived (2026-08-13), Roo Code — "a whole dev team of AI agents
   in your editor" — archived 2026-05-15 `[api]`. The metaphor demos well and ships badly; what survives is a task
   manager bolted to real CLI workers.
3. **What survives is Retinue's own bet.** Paperclip's roster is Claude Code, Codex, Cursor, Gemini CLI, OpenCode, Pi,
   Hermes, Grok Build and Kimi `[read]` — the same five-agent world Retinue runs, wrapped in tickets instead of
   conversations. The industry converged on "harness the owner's own CLIs", not "replace them with a framework".
4. **Paperclip's ambition has a price, and its issue tracker is the evidence.** 4,265 open issues `[api]`, and the
   most-discussed ones are orchestration state-machine failures: a skipped handoff wake that is "terminal … stalls
   silently with no run" (#13532), "recovery no-replay holds silently deadlock issues (invisible, undebuggable,
   watchdog duplicates every 30s)" (#14600), "pause never completes for a claude_local agent" (#17718), and 24 runs
   stuck in `waiting_for_receipt` blocking a budget resume (#15649) `[api]`. Their heartbeat engine is
   `server/src/services/heartbeat/queue.ts` at **286,975 bytes**, with `recovery.ts` at 155,506 and
   `run-completion.ts` at 110,568 `[listing]`. Retinue's turn-plus-watchdog model is far smaller and its failures are
   correspondingly plainer. Adopt their *concepts*; do not adopt a supervisor state machine with fifteen outcomes.
5. **Retinue has no reporting line at all, and that is the single biggest structural gap.** `reportsTo`,
   `reports_to` and `chainOfCommand` appear zero times across `crates/` `[grep]`. Paperclip enforces one manager per
   agent, an acyclic tree rooted at the CEO, and a `chainOfCommand` used for escalation and "cannot cancel cross-team
   tasks — reassign to your manager" `[read]` `docs/guides/board-operator/org-structure.md`. In Retinue every employee
   is a spoke off the CEO and off the owner. Agent Zero has the same hierarchical idea in miniature
   (`tools/call_subordinate.py`, superior/subordinate contexts) `[read]`.
6. **Money is where Paperclip is most ahead, and where Retinue deliberately stood still.** Retinue retired budgets
   (`AGENTS.md`: "`budget.*` returns `unsupported`"), and its skill repeats it as a golden rule. Paperclip records a
   cost event per run with a billing type, shows `$0` honestly for subscription usage, keeps a per-run reservation so
   parallel runs cannot all squeeze under one limit, hard-stops a scope with an incident and a "raise budget and
   resume" card, and refuses unpriced work by default (`unpricedUsagePolicy: block`) `[read]`
   `docs/guides/board-operator/costs-and-budgets.md`. That last rule is Retinue's own principle — unknown is never
   free — applied to money.
7. **Retinue is ahead on the parts that make multi-agent work survivable**, and that is not a consolation prize.
   CrewAI's most-supported open issue is "[FEATURE] Memory write guards for multi-agent crews — prevent cross-agent
   memory poisoning" (32 comments) `[api]`. Retinue already scopes memory (`blob` / `project` / `shared`), keeps
   shared writes behind an off-by-default switch, caps writes per turn, keeps project and shared notes unreviewed
   until approved, and screens an injection phrase before it stores anything `[read]`
   `crates/retinue-daemon/src/memory.rs:64,76,82,259,400`. CrewAI's users are asking for what Retinue shipped.
8. **Nobody in the open-source desktop space does the per-pair side conversation with its own worktree and a merge
   proposal.** Agency Swarm is closest — a directed `communication_flows` graph with a per-thread `SendMessage` and a
   "do not send more than one message to the same recipient at the same time" guard `[read]`
   `src/agency_swarm/tools/send_message.py:38-55` — but it is a library with no worktrees, no board and no window.
   That part of Retinue is genuinely novel and the report's job is to protect it while borrowing around it.

## 2. Profiles

Stars, licence and last push are from the GitHub API on **2026-12-14** `[api]` unless marked otherwise.

### 2.1 Paperclip — `paperclipai/paperclip`

- **Links:** https://github.com/paperclipai/paperclip · https://paperclip.ing · docs at https://docs.paperclip.ing
- **Licence:** MIT `[api]` · **Stars:** 121,739 · **Created:** 2026-03-02 · **Last push:** 2026-12-14 ·
  **Language:** TypeScript, Node server + React UI, pnpm workspace, Postgres (`embedded-postgres` in the workspace
  manifest) `[read]` · **Size:** 607,402 KB, 18,672 files in the tree `[api]`
- **What it is:** "open-source orchestration for teams of AI agents. If OpenClaw is an _employee_, Paperclip is the
  _company_." Not a desktop app: a self-hosted web control plane you run locally or deploy.
- **Four pillars it organises itself around** `[read]` README: Agentic Task Manager, Org Chart for Agents, Agent
  Employee Training, Agentic OS.

**How it models the things we care about**

| Concern | Paperclip |
|---|---|
| Role | `role` (`ceo`, `cto`, `pm`, `engineer`, `researcher`…) plus `capabilities` text and an adapter config `[read]` `managing-agents.md:21-33` |
| Hire | `hire_agent` approval carrying name, role, capabilities, adapter config and budget; state machine `pending → approved/rejected/revision_requested → resubmitted → pending` `[read]` `approvals.md` |
| Reporting line | `reportsTo`, single parent, acyclic, root is the CEO; `GET /api/companies/{id}/org` `[read]` `org-structure.md`. Implemented as a recursive CTE `[read]` `server/src/lib/agent-reporting-chain.ts:6-21` |
| Delegation | CEO wakes on heartbeat, proposes a strategy, the owner approves, then it breaks goals into tasks and assigns them to reports; managers may delegate further down `[read]` `delegation.md` |
| Handoff / return | A **ticket**, not a conversation. Agents comment on the issue, flip status (`todo`, `in_progress`, `blocked`, `in_review`, `done`), and the waiting task is woken by the platform rather than polled `[read]` `heartbeat-protocol.md:71,75-91`. Chat exists as an experimental surface and a chat connector, not as the unit of delegation `[read]` README |
| Claiming work | `POST /api/issues/{id}/checkout` with a run id and `expectedStatuses`; "If another agent owns it: 409 — stop and pick a different task. **Never retry a 409**" `[read]` `heartbeat-protocol.md:46-56` |
| Shared memory | Company skills (versioned, with a policy evaluator), issue documents, work products, and an activity log `[read]` `doc/company-skill-policy.md`, README pillar 3 |
| Approvals | Hire, strategy, and review stages on task completion; connection actions can be Allowed / Ask first / Off `[read]` README |
| Cost | Cost event per run (provider, biller, billing type, model, tokens, cents, `reported/estimated/unpriced`); budgets at company/agent/project; `warnPercent` 80, hard stop, `reservationCents`, `unpricedUsagePolicy` `[read]` `costs-and-budgets.md:42-215` |
| Manager checks work | The CEO "monitors progress, unblocks, and escalates" each heartbeat; review stages gate completion `[read]` `delegation.md` |
| Owner sees and steers | Web dashboard, activity log, approvals queue, Costs page (by agent/project/provider/biller), org chart, status cards, and an experimental Agent Chat `[read]` README + `status-cards.md` |

**Two details worth stealing outright**

- **Run liveness.** Each run records an outcome (`completed`, `advanced`, `plan_only`, `empty_response`, `blocked`,
  `failed`, `needs_followup`) separately from the issue status; only `plan_only` and `empty_response` may trigger a
  bounded automatic re-wake, and when continuations are exhausted the platform leaves an audit comment for a human or
  manager `[read]` `heartbeat-protocol.md:117-128`. That is the mechanism that stops "the agent said it was done and
  nothing happened".
- **Change-gated summarising.** Status cards re-run a stored SQL query set and fingerprint the result *before*
  spending a token; only a changed fingerprint starts a summarisation, with a daily token cap and a "tell me the next
  decision" prompt `[read]` `status-cards.md:10-34`.

**What its users complain about** `[api]`, open issues sorted by comments:

| # | Title (trimmed) | The shape of the complaint |
|---|---|---|
| 13532 | Skipped handoff wake (`execution_reconciliation_required`) is terminal: a reviewer handoff stalls silently | a wake that is silently dropped, no run, no error |
| 14600 | Recovery no-replay holds silently deadlock issues (invisible, undebuggable, watchdog duplicates every 30s) | deadlock you cannot see |
| 17718 | Pause never completes for a claude_local agent with a system-cancelled legacy run | a lifecycle transition with no exit |
| 15649 | Accounting: 24 runs stuck in `waiting_for_receipt` block budget resume | money bookkeeping blocks work |
| 15461 | Provider-quota recovery never fires for ACPX limit failures — agents strand indefinitely | no wake path after a quota failure |
| 187 | Feature request: local LLMs via Ollama (36 comments, open since forever) | model access |

The pattern is consistent: a distributed state machine over a database, with recovery paths that fail closed into
invisibility. It is the most useful negative result in this whole report.

### 2.2 ChatDev 2.0 (DevAll) — `OpenBMB/ChatDev`

- **Links:** https://github.com/OpenBMB/ChatDev · v1 at the `chatdev1.0` branch
- **Licence:** Apache-2.0 `[api]` · **Stars:** 34,962 · **Last push:** 2026-11-06 · **Language:** Python backend
  (`server/`, `entity/`, `workflow/`), TypeScript `frontend/`
- **What it is:** ChatDev 1.0 was *the* virtual software company: a CEO, CTO, programmer and tester holding "seminars"
  in a chat chain. ChatDev 2.0, released 2026-01-07, is a **zero-code multi-agent platform** where you draw a graph
  of agents in a browser and run it `[read]` README.
- **Role model:** a node in a YAML graph: `id`, `type: agent`, a `role` prompt, `provider`, `tooling`, `memories`,
  `context_window` `[read]` `yaml_instance/blender_3d_builder_simple.yaml`. There is no org chart, no manager agent and
  no runtime delegation decision: **the topology is what the human drew**.
- **Runtime:** `workflow/dag_executor.py`, `cycle_executor.py`, `parallel_executor.py`, `dynamic_edge_executor.py`,
  `resource_manager.py`, `result_archiver.py` `[listing]`. Graph entities include `graph.py`, `node.py`, `agent.py`,
  `human.py`, `memory.py`, `subgraph.py`, `loop_counter.py`, `loop_timer.py`, `edge_condition.py`, `skills.py`,
  `thinking.py` `[listing]`.
- **Owner sees:** a visual editor and run logs in `frontend/`; 42 example workflows ship in `yaml_instance/` `[grep]`.
- **Notable:** `human.py` is a first-class node type — an explicit "stop and ask the person" step inside a workflow
  `[listing]`. Majority voting across nodes (`is_majority_voting`) `[read]` sample YAML.
- **Why it matters to Retinue:** it is the cleanest demonstration that a fixed graph is a *different product* from a
  conversational team. Retinue's value is that the CEO decides who does what at runtime; ChatDev's is that the human
  decides once. Borrow the idea of an explicit human step (Retinue's `ask_user` already covers the chat case), not the
  editor.

### 2.3 MetaGPT — `geekan/MetaGPT`

- **Links:** https://github.com/geekan/MetaGPT · product https://mgx.dev
- **Licence:** MIT `[api]` · **Stars:** 71,697 · **Last push:** 2026-01-21 — eleven months stale on the day of this
  research `[api]` · **Language:** Python
- **What it is:** the SOP-as-org-chart framework: assign a role to a GPT, give the roles a shared message pool, and
  run a software-company standard operating procedure.
- **What is worth reading in it:**
  - **Hiring is a method on the team.** `Team.hire(roles)` and `investment: float = 10.0`; `invest()` sets
    `cost_manager.max_budget` and "raises `NoMoneyException` when exceed max_budget"; `_check_balance()` is called
    around work `[read]` `metagpt/team.py:41,83,92-98`. A cost ceiling was a first-class team primitive in 2023.
  - **A role subscribes to message kinds, not to people.** Each role holds `watch: set[str]` of action types and
    reads only messages whose cause is in that set (`memory.get_by_actions(self.watch)`), with `publish_message` for
    fan-out and `put_message` for a directed write `[read]` `metagpt/roles/role.py:9-18,108,118,156`. That is a
    pub/sub team, and it is a different mental model from "the CEO typed you a brief".
- **Status risk:** the README's news is MGX product-hunt wins, not framework work; the repository's energy moved
  behind a closed product. Treat it as a design archive, not an active peer.

### 2.4 Agent Zero — `frdel/agent-zero`

- **Links:** https://github.com/frdel/agent-zero · Author: Agent Zero, s.r.o
- **Licence:** the `LICENSE` file is **MIT** ("Copyright (c) 2025 Agent Zero, s.r.o") while the API reports
  `NOASSERTION` `[read]` `[api]` — GitHub simply fails to recognise the header. Read the file, not the badge.
- **Stars:** 20,117 · **Last push:** 2026-12-13 · **Language:** Python + web UI (`webui/`)
- **What it is:** one agent with a web UI, a plugin system, skills and an explicit **subordinate** mechanism.
- **How its hierarchy works** `[read]` `tools/call_subordinate.py`:
  - An agent profile is a *folder* — `agents/<name>/agent.yaml` (`title`, `description`, `context`), `AGENTS.md`,
    and `prompts/*.md`; shipped profiles: `default`, `developer`, `hacker`, `researcher`, `tiny-local`, `agent0`
    `[listing]` `[read]`.
  - A superior creates a child *context*, keeps a slot keyed by `subordinate_slot` (default `"default"`) so it can
    address the same subordinate again, and validates the requested profile against the available list, raising a
    `RepairableException` that names every valid profile and label `[read]` `:21-46`.
  - Depth is a number: the child's `agent0.number` must equal `parent.number + 1`, and a child context is only
    recognised if it records its parent's context id and agent number `[read]` `:60-68`.
  - The call is **synchronous**: the superior waits and gets the subordinate's answer inside the same turn.
- **Why it matters to Retinue:** the profile-as-folder is exactly what Retinue's bots are, minus the durability.
  Agent Zero's subordinates die with the context; Retinue's employees keep their own conversation, memory and worktree.
  The repairable error that lists the valid profiles is a small, good UX pattern (our `message_blob` refuses an
  unknown target too — worth checking the wording lists the alternatives).

### 2.5 Agency Swarm — `VRSEN/agency-swarm`

- **Links:** https://github.com/VRSEN/agency-swarm
- **Licence:** MIT `[api]` · **Stars:** 4,655 · **Last push:** 2026-12-14 · **Language:** Python (OpenAI Agents SDK)
- **What it is:** a small, sharp library for an "agency" of agents — the closest thing in Python to Retinue's
  conversational topology, with no product around it.
- **The model** `[read]` `src/agency_swarm/agency/core.py:100-178`:
  - `communication_flows` is a **directed graph**: a list of entries naming who may send to whom, parsed by
    `parse_agent_flows`; a default entry point agent can be set.
  - `shared_instructions` is prepended to every agent's system prompt — one string for the whole agency.
  - A `ThreadManager` owns conversation threads, with load/save callbacks so the owner can persist them.
  - `agency/visualization.py` exists, i.e. the graph is drawable `[listing]`.
- **How a handoff works** `[read]` `src/agency_swarm/tools/send_message.py:38-119`: a `SendMessage` tool is generated
  per sender, with a `recipient_agent` **enum** of legal recipients, a `message` field whose description says "include
  all the relevant information from the conversation needed to complete the task", and an optional
  `additional_instructions`. The docstring tells the sender three things that matter: the recipient will not do
  anything after replying, the sender must relay the answer to the user, and "Do not send more than 1 message to the
  same recipient agent at the same time" — enforced by `_pending_per_thread` `[read]` `:51-55`.
- **Comparison that will feel familiar:** the recipient enum is our `blob` argument, the "include everything" is our
  self-contained brief, and the one-in-flight rule is our upstream-wait loop guard. Retinue's delegation guards
  (`docs/research/ade-ux-and-delegation-2026-11.md` §3.2) are a superset of theirs, including a depth cap,
  repeated-failure refusal and a global pause.

### 2.6 crewAI — `crewAIInc/crewAI`

- **Links:** https://github.com/crewAIInc/crewAI · https://docs.crewai.com
- **Licence:** MIT `[api]` · **Stars:** 61,860 · **Last push:** 2026-12-14 · **Issues+PRs open:** 1,453 `[api]`
  (this is the busiest project in the set)
- **What it is:** the framework most teams reach for first: agents with a `role`, `goal` and `backstory`, in a "crew",
  under a process.
- **The part relevant to Retinue** `[docs]` https://docs.crewai.com/en/concepts/processes: two processes,
  `sequential` and `hierarchical`. Hierarchical "emulates a corporate hierarchy … requires `manager_llm` or
  `manager_agent` … Tasks are not pre-assigned; the manager allocates tasks to agents based on their capabilities,
  reviews outputs, and assesses task completion." That is the same claim Retinue's CEO makes, at library scale.
- **Its users' loudest complaint** `[api]` #6043, "[FEATURE] Memory write guards for multi-agent crews — prevent
  cross-agent memory poisoning", is the most-commented open issue and a *feature request for safety*, not a bug.
  In a multi-agent product, shared memory is an attack surface, and the users know it.
- **Why it matters:** crewAI is the market's mental model of "a crew of roles". It has no product, no approvals, no
  cost enforcement beyond token callbacks and no window. When people say "Retinue is like CrewAI but a desktop app",
  this is the gap they are describing; the interesting thing is that crewAI's own users keep asking for the things
  Retinue already has.

### 2.7 Kortix CompanyOS (formerly Suna) — `kortix-ai/suna`

- **Links:** https://github.com/kortix-ai/suna · https://kortix.com
- **Licence:** **Elastic License 2.0** `[read]` `LICENSE` ("You may not provide the software to third parties as a
  hosted or managed service…"; "You may not move, change, disable…") · **Stars:** 20,910 · **Last push:**
  2026-12-14 · **Language:** TypeScript, web app (`apps/web`)
- **What it is:** a rebrand. Suna was "the open-source generalist AI worker"; it is now "the open-source CompanyOS:
  the operating system for the AI-native company" `[read]` README.
- **Its model, in its own words** `[read]`: "keep their skills, memory and connectors in one git repo you own";
  "Schedules, webhooks, your tools' events and your team's messages start them. **My Kortix routes the work**, and
  swarms of agents run it in parallel, each on its own cloud computer with state that persists"; "land every change
  through a review your team approves"; "Share agents and context across your whole team."
- **Why it matters:** it is the strongest statement of the *cloud* version of Retinue's idea — multi-user, agents with
  their own cloud computer, a router instead of a CEO, and a git repository as the durable store of skills and memory.
  Two ideas worth studying: the agent's "own computer with state that persists", and **skills/memory/connectors as
  files in a repository the owner owns** (diffable, reviewable, portable).
- **Licence consequence:** Elastic-2.0 is source-available, not OSI-open. No code from it can go into an MIT
  repository like ours. Read it for shape only.

### 2.8 Adjacent, worth knowing, not worth copying

| Project | Licence | Stars | Why it is in the table |
|---|---|---|---|
| **BMAD-METHOD** `bmad-code-org/BMAD-METHOD` | MIT `[read]` | 56,659 `[api]` | The most-used "named agents with roles" in the coding-agent world, and it is *just markdown personas* (Analyst, PM, Architect, SM, Dev, QA) plus instructions. Proof that a roster needs no runtime to be adopted. |
| **ruflo / claude-flow** `ruvnet/claude-flow` | MIT `[api]` | 84,290 | Rebranded; README (37 KB) pitches a "meta-harness for Claude Code and Codex" with swarms, "evidence review" and "business dashboards". Second-highest star count in the category and the least auditable claim set — I did not verify quality `[read]`. |
| **OpenHands** `All-Hands-AI/OpenHands` | MIT | 95,517 | Single agent with a delegation tool; the prior-art folder already covers its reconnect work. Not an org chart. |
| **Coze Studio** `coze-dev/coze-studio` | Apache-2.0 | 21,850 | Visual multi-agent builder with sub-agents and jump conditions; last push 2026-07-29, cooling. |
| **AutoGen** `microsoft/autogen` | archived | 62,002 | AutoGen Studio was the "team GUI" of 2024. Archived 2026-11-12 and superseded; the lesson is that a studio around a research framework does not survive. |
| **Roo Code** `RooCodeInc/Roo-Code` | Apache-2.0 | 24,218 | "A whole dev team of AI agents in your editor" — the orchestrator/mode model. Archived 2026-05-15 `[api]`. |

## 3. The comparison, on the dimensions that decide whether a team works

Retinue's side is from this repository: `crates/retinue-daemon/src/router.rs:11` (the CEO charter), `proposals.rs`
(card kinds), `team.rs` (the bot-facing tools), `tasks.rs`, `memory.rs`, `delegations.rs`, and the UI pages named.

| Dimension | Retinue | Paperclip | ChatDev 2.0 | Agent Zero | Agency Swarm | crewAI | MetaGPT |
|---|---|---|---|---|---|---|---|
| Unit | A named employee, hired into projects | An agent on an org chart, in a company | A node in a graph | A profile + a live context | An agent in an agency | An agent in a crew | A role in a team |
| Role | Preset or custom bot: name, role, agent, model, tags `[grep]` `TeamPage.tsx` | `role` + `capabilities` + adapter | `role` prompt in YAML | `agent.yaml` + prompts | system prompt | `role`/`goal`/`backstory` | role class with `watch` |
| Hire | `propose_hires` / `propose_bot` card, owner approves; 2–6 people per team, reuse before hiring `[read]` `router.rs:11` | `hire_agent` approval with config and budget | none (you add a node) | superior spawns a subordinate from a profile | code | code | `Team.hire(roles)` |
| Reporting line | **none** `[grep]` | `reportsTo` tree + `chainOfCommand` | none | superior/subordinate context tree | graph edges | manager agent (hierarchical) | SOP order |
| Delegation decision | the CEO, at runtime, in prose | the CEO on a heartbeat, inside an approved strategy | the human, at design time | the superior, at runtime | model chooses a legal recipient | manager agent, or the sequence | fixed procedure |
| Return path | `[Reply from NAME]` into the CEO's conversation, plus `Done when:` `[read]` `delegations.rs` | a comment + status change on the ticket | graph edge output | synchronous return | synchronous return, sender relays | task output | message pool |
| Shared memory | memory scopes `blob`/`project`/`shared`, shared gated + unreviewed until approved, per-turn cap, injection screen `[read]` `memory.rs` | company skills (versioned) + issue docs + work products | `memories` per node | knowledge + skills folders | `shared_instructions` | short/long/entity memory (poisoning complaints) | message pool + role memory |
| Approvals | 9 proposal kinds: project, bot, task, merge, hire, update, permission, playbook, profile `[grep]` `proposals.rs`; groups + approve-all | hire, strategy, review stages, connection actions | human nodes | none | none | none | none |
| Cost limit | **retired** (`budget.*` → `unsupported`) | company/agent/project budgets, reserve, hard stop, incident | none | none | none | token callbacks | `investment` + `NoMoneyException` |
| Manager checks work | CEO told to compare with `Done when:` and start "Checked:" or "Not done yet:" `[read]` `team.rs` instructions | review stages + CEO heartbeat monitoring | human reviews | superior reads the answer | sender reads the answer | manager reviews outputs | reviewer roles in the SOP |
| Owner sees | CEO conversation, Messaged chip, board with lanes, NeedsYou bell, task tree `[read]` UI names | dashboard, activity log, approvals queue, costs by agent, org chart, status cards | visual editor + logs | chat + context tree | none | none | CLI logs |

## 4. What they do better than Retinue

1. **A reporting line, and escalation as a first-class path.** Paperclip: one manager, acyclic, `chainOfCommand` for
   "who do I escalate to", and a rule that you may not cancel someone else's task — you hand it back to your manager
   `[read]`. Retinue: every bot escalates to the owner, via NeedsYou, which makes the owner the only manager in a
   company that is supposed to have a CEO.
2. **Money as a per-scope fact, honestly labelled.** Paperclip's billing-type table, `$0` subscription rows, reserve
   per run, hard stop with an incident and a resume action `[read]`. Retinue has quota bars and no cost at all per
   conversation or bot.
3. **Employee training as a surface.** Paperclip ships Skill Studio with shared org-wide skills, saved test inputs,
   evals, skill version history and restore, "performance reviews for agents" `[read]` README pillar 3 and
   `doc/company-skill-policy.md`. Retinue has skills and a skill library (`save_skill`, `patch_skill`, `load_skill`,
   `ui/SkillsPage.tsx`) but no version history, no test run and no evidence a skill works.
4. **Portable teams.** Paperclip exports and imports a whole organisation — agents, skills, projects, routines,
   attachments — with secret scrubbing, and offers a ready-made team catalogue `[read]` README. Retinue can reuse a
   hire *preset* (`list_presets`) but cannot hand a team to another install or to a second project as a unit.
5. **A bounded retry when a run produced nothing.** Run liveness + continuation with an audit trail when exhausted
   `[read]`. Retinue's turn can end with "I will do X" and nothing follows except a human noticing.
6. **Refusals that explain themselves.** Paperclip's policy decision is a stable object — `allowed`, `action`,
   `reason` (`platform_invariant`, `no_policy_default`, `explicit_rule`, `policy_default`, `legacy_compatibility`),
   `policyRevision`, `matchedRuleId`, `remediation`, plus a finite set of machine codes `[read]`
   `doc/company-skill-policy.md:58-82`. Retinue's refusals are sentences. Good sentences, but not something a bot can
   act on or a support person can group.
7. **Cheap summarisation with a change gate.** SQL fingerprint first, model second, daily caps `[read]`
   `status-cards.md`. Anything Retinue wants to summarise repeatedly (what the team did, what needs the owner) should
   cost nothing when nothing changed.
8. **A single documented agent contract.** One page (the heartbeat procedure) that every agent follows, with the
   refusal rules spelled out ("never retry a 409") `[read]`. Retinue's equivalent is spread across the CEO charter,
   the generic delegation paragraph and the skill — good, but no bot reads one page that says "this is your job every
   time you wake".

## 5. What Retinue does better

1. **It is a desktop app over CLIs the owner already pays for**, with per-conversation worktrees and a merge proposal,
   not a server with a database of tickets. Paperclip is a Node server plus a Postgres database (embedded or external)
   plus a browser `[read]` `pnpm-workspace.yaml`, `docs/deploy/database.md`; Retinue needs the app the owner already
   installed.
2. **Conversations, not tickets.** A delegated task keeps a real conversation with its own transcript, memory and
   worktree; Paperclip's subordinate work lives as comments on an issue `[read]` `heartbeat-protocol.md`.
3. **Delegation guards that no other project in this survey has all of:** dedupe by turn and text, self-send refusal,
   upstream-wait refusal, depth cap, global pause, repeated-failure refusal, busy/slot queuing, and a durable ledger
   with `doneGoal` and `briefPreview` (`docs/research/ade-ux-and-delegation-2026-11.md` §3.2; `delegations.rs`).
4. **Memory that is scoped and defended** (see finding 7): the thing crewAI's users are asking for.
5. **Approvals that group and batch** — 2–6 hires in one card set, "Approve all N", one notice per group
   `[grep]` `proposals.rs` (`groupId`, `decideAll`). Paperclip documents an approval queue with per-card
   approve/reject/request-revision `[read]` `approvals.md`; I found no batch action in the docs I read, so treat that
   as "not found", not "absent".
6. **The owner's attention as a product surface**: NeedsYou across every bot, the Messaged chip with per-bot status
   words, the companion. Paperclip's equivalent is a dashboard you must go and read.
7. **Honest unknowns.** Retinue's rule "unknown means unknown, never success or free" predates Paperclip's
   `unpricedUsagePolicy: block`; we already refuse to fabricate and only need to apply the same rigour to money.

## 6. The top 10 ideas to adopt, ranked

Ranked by (visible benefit to the owner) ÷ (size of the change), and only ideas that survived reading the source.
"Owner decision" names where an `AGENTS.md` rule would have to change first; where it says none, the work fits the
current rules.

### 1. A reporting line on every employee, advisory first
- **Evidence:** Paperclip `reportsTo` + `chainOfCommand`, single parent, acyclic, used for escalation and for
  "cannot cancel cross-team tasks — reassign to your manager" `[read]` `docs/guides/board-operator/org-structure.md`;
  implemented as a recursive CTE `[read]` `server/src/lib/agent-reporting-chain.ts:6-21`. Agent Zero's
  superior/subordinate contexts with numbered depth `[read]` `tools/call_subordinate.py:60-68`.
- **Why:** it is the difference between a team and a fan club. It gives a bot somewhere to escalate that is not the
  owner, lets a manager review its own reports, and makes "who does this belong to" answerable.
- **Retinue area:** bot record (`crates/retinue-storage`), `router.rs:11` charter, `team.rs` runtime instructions,
  `ui/TeamPage.tsx`, `ui/TeamSidebar.tsx`.
- **Shape to build:** one optional `reportsTo` on the bot, defaulting to the CEO; show the line on the team page;
  tell each bot who its manager is and that it may escalate to that manager once before going to the owner. Do not
  enforce message permissions in step one.
- **Effort:** M · **Backend + frontend** · **Owner decision:** no for advisory; **yes** if a line ever restricts who may
  message whom, because it narrows the existing "employees talk to each other" rule.

### 2. A turn that produced nothing gets one bounded continuation
- **Evidence:** Paperclip run liveness (`plan_only`, `empty_response`) with `continuationAttempt`, bounded wakes, and
  an audit comment when exhausted `[read]` `heartbeat-protocol.md:117-128`.
- **Why:** the worst failure in a team of bots is silence that looks like success. Retinue's CEO is told to report
  "Checked:" or "Not done yet:" (`team.rs` instructions) but nothing catches a teammate that ended with a plan.
- **Retinue area:** `crates/retinue-daemon/src/sessions.rs` (turn end), `tasks.rs` (run outcome), `delegations.rs`
  (relay), `ui/DelegationGroup.tsx` (status word).
- **Shape to build:** classify a turn's end; if it produced no tool call and no file change (or explicitly said it was
  only planning), re-wake the same conversation once or twice with a short "continue, do not re-plan" instruction;
  after that, relay "ended without work" as the reply so the owner sees it.
- **Effort:** S to M · **Backend** · **Owner decision:** none — it strengthens "never claim success you did not verify".

### 3. Refusals as objects: action, reason, rule, remediation
- **Evidence:** Paperclip's decision shape and its finite error-code set for skill operations `[read]`
  `doc/company-skill-policy.md:58-82`; skills deny with `403` and `skill_policy_denied` carrying the non-sensitive
  decision fields only.
- **Why:** every refusal Retinue produces today is a sentence for a human. A bot that can read `reason` and
  `remediation` can correct itself; a support person can group by `matchedRuleId`; the owner learns which rule
  blocked what.
- **Retinue area:** `crates/retinue-daemon/src/exec_rules.rs`, `shared_settings.rs`, `proposals.rs`, the dispatch
  error type in `router.rs`, `docs/reference/approval-modes.md`.
- **Shape to build:** a small `Denied { action, reason, remediation }` variant carried in the error body next to the
  existing `message`; start with exec rules and proposals. Do not build a policy engine.
- **Effort:** S · **Backend** · **Owner decision:** none.

### 4. A change-gated "what changed while you were away" board
- **Evidence:** status cards cost nothing until a SQL fingerprint changes; interval 5/15/30/60 min, reactive debounce,
  daily token caps, incremental updates that receive only the changed rows `[read]` `status-cards.md:10-34`.
- **Why:** Retinue already has `WorkingBotsPanel` and `NeedsYou`, but nothing that survives a night. The owner's real
  question is "what did the company do, and what needs me", and answering it with a model on every open is waste.
- **Retinue area:** a new daemon job beside `automations.rs` / `attention.rs`, `ui/WorkingBotsPanel.tsx`,
  `ui/NeedsYou.tsx`, storage for the summary + fingerprint.
- **Shape to build:** store a small query set per summary (open tasks, delegations, approvals, merges); hash the
  result; summarise on change only; cap tokens per day; put it at the top of the CEO conversation.
- **Effort:** M · **Backend + frontend** · **Owner decision:** none (it reads existing data; the summariser would be a
  bot turn, so it is covered by the automation caps).

### 5. A cost ledger per bot and per conversation, with honest zeros
- **Evidence:** Paperclip's cost event fields and billing-type table (subscription usage records `$0` and never moves
  a budget) `[read]` `costs-and-budgets.md:16-56`; `reservationCents` so parallel runs cannot all squeeze under one
  limit; `unpricedUsagePolicy: block` by default `[read]` `:183-211`; MetaGPT's `investment`/`NoMoneyException`
  `[read]` `metagpt/team.py:92-98`.
- **Why:** the owner runs five subscriptions and cannot see which employee spends them. Retinue shows quota windows but
  no attribution. The honest-zero rule is the part that matters: it prevents the dashboard from implying that
  subscription work is free.
- **Retinue area:** `crates/retinue-daemon/src/quota.rs`, `quota_poll.rs`, a new cost table in
  `crates/retinue-storage`, `ui/QuotaBar.tsx`, `ui/AnalyticsView.tsx`.
- **Shape to build:** phase 1, record and show (per run: agent, model, tokens, billing type, priced/estimated/
  unpriced). Phase 2, soft monthly limits per bot that warn and ask. No hard stop until phase 1 is trusted.
- **Effort:** L · **Backend**, then a small frontend · **Owner decision:** **yes** — budgets were retired on
  12 October 2026 (see `AGENTS.md` and the skill's golden rule 2). Phase 1 is a usage ledger, not a budget, and can be
  argued as not needing the decision; reintroducing enforcement does.

### 6. Skills with versions, a saved test input, and a "test this skill" run
- **Evidence:** Paperclip's Skill Studio — shared skills, saved test inputs, evals, version history and restore,
  "performance reviews for agents" `[read]` README pillar 3; skill mutations carry an immutable audit record and a
  revision `[read]` `doc/company-skill-policy.md:26-39`.
- **Why:** Retinue's skills are text that bots trust. A skill that silently broke after an edit is invisible until a
  bot misbehaves; a version list plus one saved input turns that into a check.
- **Retinue area:** `crates/retinue-daemon/src/skills.rs`, `skill_library.rs`, `ui/SkillsPage.tsx`,
  `ui/BotSkillsGroup.tsx`.
- **Shape to build:** keep every write as a version (content hash + author + time), show a diff and a restore, and
  store one optional "when this skill is loaded, this prompt is the test" string the owner can run against a bot.
- **Effort:** M · **Backend + frontend** · **Owner decision:** none.

### 7. A team exported as a folder you own
- **Evidence:** Paperclip's company portability — export/import agents, skills, projects, routines "with secret
  scrubbing and collision handling" `[read]` README; Kortix's "skills, memory and connectors in one git repo you own"
  `[read]` README.
- **Why:** it makes a good team repeatable and reviewable, and it is the honest way to move a team between machines
  without a database copy. Our `list_presets` gets you a stock team; this gets you *your* team.
- **Retinue area:** `crates/retinue-daemon/src/backup.rs` (the pattern), `presets.rs`, `team.rs`, `ui/TeamPage.tsx`.
- **Shape to build:** export a folder: `team.json` (bots, roles, agents, models, reportsTo, tags), `skills/`,
  `playbook.md`, `presets/`; no secrets, no paths, no conversation content; refuse to import a file that names a
  locked bot or a credential.
- **Effort:** M to L · **Backend** · **Owner decision:** none, provided secrets and paths are scrubbed (this is
  `backup.rs` territory already).

### 8. One page per bot that answers "what can start this employee, and what did it start"
- **Evidence:** MetaGPT's role `watch` set / cause-filtered message pool `[read]` `metagpt/roles/role.py:108,118`;
  Paperclip's heartbeat wake triggers (assignment, follow-up message, comment mention, schedule) `[read]`
  `managing-agents.md:72` and `heartbeat-protocol.md:20-44`.
- **Why:** Retinue can already start a bot from a delegation, an automation, a check-back, a follow-up, a webhook and a
  teammate's reply — but those live on different pages. The owner cannot answer "why did this bot wake up" in one
  place, and neither can the bot.
- **Retinue area:** `crates/retinue-daemon/src/automations.rs`, `follow_up.rs`, `tasks.rs` (check-back),
  `external_webhook.rs`; `ui/BlobPage.tsx`, `ui/SchedulesView.tsx`, `ui/ActivityDetails.tsx`.
- **Shape to build:** a "Starts" section on the bot page listing every trigger with its last run, and a single
  "recent wakes" list on the same page.
- **Effort:** M · **Backend + frontend** · **Owner decision:** none.

### 9. The hire card carries what the decision depends on
- **Evidence:** Paperclip's `hire_agent` approval payload: "the proposed agent's name, role, capabilities, adapter
  config, and budget" `[read]` `approvals.md:12-14`.
- **Why:** today a Retinue hire card shows a preset and a one-line reason. The owner's real questions are "which
  account and model will this run on, what will it cost, and what is its first task". All three are known at proposal
  time.
- **Retinue area:** `crates/retinue-daemon/src/proposals.rs` (hire payload), `ui/ProposalCard.tsx`,
  `ui/ProposalNoticeChip.tsx`.
- **Shape to build:** add `model`, `account` (the CLI account folder, not a token), an optional monthly ceiling, and
  the first task's title to the hire card. No new approval path.
- **Effort:** S · **Frontend + payload** · **Owner decision:** none (the ceiling is display only until idea 5 lands).

### 10. Task custody rules: only the assigner may cancel, and nobody reassigns downward without saying so
- **Evidence:** Paperclip "Agents can receive tasks from outside their reporting line, but cannot cancel them (must
  reassign to their manager)" `[read]` `org-structure.md:34-38`; the heartbeat rule "Never cancel cross-team tasks —
  reassign to your manager" `[read]` `heartbeat-protocol.md:114`.
- **Why:** with several bots and a board, the failure that wastes the most owner time is two bots negotiating over
  one task, or one quietly dropping another's work. A custody rule turns that into an explicit hand-back.
- **Retinue area:** `crates/retinue-daemon/src/tasks.rs` (`task.update`, `task.unassign`, `task.cancel`),
  `team.rs` instructions, `ui/DelegateBoard.tsx`, `ui/TaskTree.tsx`.
- **Shape to build:** record `assignedBy`; refuse a cancel by anyone but the assigner, the CEO, or the owner; make a
  reassignment post one line in the task thread saying who moved it and why.
- **Effort:** S to M · **Backend**, one line of instructions · **Owner decision:** no, provided the owner can always
  cancel.

## 7. Considered and rejected

| Idea | Source | Why not |
|---|---|---|
| A visual DAG editor for teams | ChatDev 2.0 `frontend/`, `workflow/dag_executor.py` `[listing]` | Retinue's product is that the CEO decides at runtime. A drawn topology is a different product with a different buyer; it also makes every change a graph edit. |
| Waiting inside the caller's turn for a subordinate's answer | Agent Zero `call_subordinate.py` `[read]` | Retinue's async reply keeps the owner's window usable and the CEO turn short; a blocking call would hold a bot's only turn slot. |
| Heartbeat polling as the primary execution model | Paperclip `services/heartbeat/` `[listing]` | 287 KB of queue plus 155 KB of recovery, and its issue tracker is the argument against it. Retinue's turn + watchdog is the smaller machine. |
| Per-agent Ed25519 identity handed to the runtime | Paperclip `doc/AGENT-IDENTITY.md` `[read]` | Real, and correct for a hosted multi-tenant product. Retinue's bots are local processes on the owner's machine; the threat it addresses is not ours yet. |
| A tenant-wide skill policy evaluator with priorities and revisions | Paperclip `doc/company-skill-policy.md` `[read]` | Excellent design, wrong scale. Take the *decision object* (idea 3), not the evaluator. |
| Multi-organisation switching in one deployment | Paperclip README `[read]` | Retinue's projects already separate work; a second tenant layer would touch every table for a benefit the desktop owner does not have. |
| Borrowing code from Kortix CompanyOS | `kortix-ai/suna` `[read]` LICENSE | Elastic-2.0. See section 8. |

## 8. Licence concerns

Retinue is **MIT** (`LICENSE`, "Copyright (c) 2026 Bassem Hesham"), so the practical rule is: MIT and Apache-2.0 code
can be adapted with attribution; Elastic-2.0 and other source-available licences cannot be brought in at all.

| Project | Licence | Can we adapt code? | What to do |
|---|---|---|---|
| Paperclip | MIT `[api]` | Yes | Keep the copyright notice in the adapted file; note it in the commit message. |
| ChatDev 2.0 | Apache-2.0 `[api]` | Yes | Apache needs its `NOTICE` and a statement of changes. Nothing here is code I would take. |
| MetaGPT | MIT `[api]` | Yes | Same as MIT. We would be taking an idea, not code. |
| crewAI | MIT `[api]` | Yes | Same. |
| Agency Swarm | MIT `[api]` | Yes | `send_message.py` is a good reference for wording; a copy would need the notice. |
| Agent Zero | MIT in `LICENSE` despite the `NOASSERTION` badge `[read]` `[api]` | Yes | Read the file. Attribution required. |
| BMAD-METHOD | MIT `[read]` | Yes | Persona markdown is the lowest-risk thing in this survey to learn from. |
| ruflo / claude-flow | MIT `[api]` | Yes, but | Untested claims; do not let its marketing set expectations in a doc. |
| **Kortix CompanyOS (Suna)** | **Elastic-2.0** `[read]` | **No** | It is source-available, not open source: no hosted service, no bypassing licence functionality. Shape only, no code, no copied text. |
| AutoGen | archived; repo metadata reads CC-BY-4.0 `[api]` | Check before reuse | The metadata is likely the docs licence, not the code. Do not assume MIT. |

One more caution: the ideas in section 6 are ideas. Copying a *design* (an org chart, a budget scope, a resume
button) is not a licence event. Copying *files* is. If a lane implements idea 1 or 5 by adapting Paperclip's TypeScript,
the MIT notice must travel with it; if it writes its own Rust, it cites this document and moves on.

## 9. What I could not verify

- **Nothing was run.** No project in this survey was executed, so every behavioural claim is from code and docs.
- **Paperclip's UI I never saw.** I read its docs and server code; the org chart, status cards and cost pages are
  described from documentation, not observed. Screenshots exist in `docs/pr-screenshots/` `[listing]` but I did not
  review them for design comparison.
- **crewAI's current source layout defeated my file reads** — the monorepo moved from `lib/crewai/src/crewai` to a
  multi-package layout and my raw paths 404'd. Its process model is cited from its documentation `[docs]`, not code.
- **Issue-comment counts are a proxy for pain, not a measure of severity.** Paperclip's top issues are 15 to 36
  comments; its lowest-star neighbours have none because nobody uses them.
- **Star counts in this category are unreliable.** 121k stars in nine months for Paperclip, 84k for a README-heavy
  harness, and a heavy marketing presence from both. I treated stars as a ranking signal only, and ranked the ideas on
  the code.
- **No Hacker News or Reddit thread in this category reached scale.** The HN Algolia search for "agent org chart",
  "AI employees" and "manage agents team" returned stories in the 1 to 13 point range, the top hit being a 2025 essay,
  not a product `[api]` https://hn.algolia.com/api/v1/search. The audience for this shape is on Discord and X, which I
  did not crawl. That absence is itself a signal: there is no viral "AI company desktop app" to benchmark against, so
  Paperclip is the only real peer.

## 10. Skill text (applied, per `AGENTS.md` "Keep this skill current")

`AGENTS.md` requires every task to feed back into `.claude/skills/retinue-development`. I applied this paragraph to
`SKILL.md`, "How to do a task", step 2, after the list of agent environments — a docs-only edit, no code:

> For a question about *how a team of agents is organised* — roles, hires, delegation, reporting lines, shared memory,
> approvals, budgets — start from `docs/research/deep-dive-2026-12-14/employee-ades.md`. Its peer is Paperclip
> (`paperclipai/paperclip`, MIT), the only open-source project with Retinue's shape; ChatDev 2.0, MetaGPT, Agent Zero,
> Agency Swarm and crewAI are frameworks or workflow editors and answer narrower questions. Anything from
> Kortix/Suna is Elastic-2.0: read it, do not copy it.

## Sources

**Repositories read (shallow clone, outside the repository)**

| Project | Path | Commit read |
|---|---|---|
| Paperclip | `clones/paperclip` | `master`, 2026-12-14 |
| ChatDev | `clones/ChatDev` | `main`, 2026-12-14 |
| Agent Zero | `clones/agent-zero` | `main`, 2026-12-13 |
| Agency Swarm | `clones/agency-swarm` | `main`, 2026-12-14 |

Files cited from Paperclip: `README.md`, `docs/guides/board-operator/{delegation,org-structure,approvals,managing-agents,costs-and-budgets,status-cards}.md`,
`docs/guides/agent-developer/heartbeat-protocol.md`, `doc/{AGENT-IDENTITY.md,company-skill-policy.md}`,
`server/src/lib/agent-reporting-chain.ts`, and a size listing of `server/src/services/heartbeat/` and
`server/src/modules/wake-queue/`.

Files cited from this repository: `AGENTS.md`, `.claude/skills/retinue-development/SKILL.md`,
`docs/design/product.md`, `docs/research/prior-art/{README,features-retinue-lacks}.md`,
`docs/research/ade-ux-and-delegation-2026-11.md`, `crates/retinue-daemon/src/{router,proposals,team,tasks,memory,delegations}.rs`,
`apps/desktop/src/ui/{TeamPage,TeamSidebar,DelegateBoard,DelegationGroup,NeedsYou,WorkingBotsPanel,ProposalCard,TaskTree,SkillsPage}.tsx`.

**API reads (2026-12-14)**: `api.github.com/repos/…` for the 20 candidates in the sweep;
`api.github.com/search/repositories` for six keyword queries; `api.github.com/search/issues` for
`repo:paperclipai/paperclip is:issue is:open` (sorted by comments) and `repo:crewAIInc/crewAI is:issue is:open`
(sorted by reactions); `hn.algolia.com/api/v1/search` for three queries.
