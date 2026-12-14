# Group chats of AI employees: how Buzz and five other projects do it, at source

Lane G1 research, 14 December 2026. Read-only: nothing here was implemented, committed or built.
It builds on [`../deep-dive-2026-12-14/employee-ades.md`](../deep-dive-2026-12-14/employee-ades.md), which
already covers Paperclip, ChatDev 2.0, MetaGPT, Agent Zero, Agency Swarm and crewAI as *employee models*. This
report does not repeat that survey; it reads the **group-chat mechanics** of the projects the owner named, plus two
Slack-like agent workspaces found during the search.

> **Status:** current research, not a plan and not an owner decision.
> **Scope:** the seven questions in the brief — storage of a group and its members; routing a message with no
> mention; mentions, `@everyone`, turn-taking, ordering and loop stopping; the context each member sees and what it
> costs; separating private reasoning and tool work from the group thread; suggesting or adding a member; tying a
> group to a project or workspace so context does not leak.

## Evidence markers and how to read the citations

Same convention as `employee-ades.md`:

| Marker | Means |
|---|---|
| `[read]` | I opened the file and read it (path and line given) |
| `[grep]` | a search over a checked-out tree or this repository |
| `[api]` | the GitHub API or `gh` on 2026-12-14 (stars, licence, issue and PR lists) |
| `[docs]` | a public documentation page I fetched and read |
| `[run]` | I ran the project. **None in this report** — no project was built or executed |

To keep citations short, source paths use a repository prefix. Each clone was shallow, outside the repository, in
`C:\Users\SicoZ\AppData\Local\Retinue\scratch\458abf74-f9f9-4e50-8919-5858c3392b62\clones\` and is cited at
the commit read on 2026-12-14:

| Prefix | Repository | Licence | Commit read |
|---|---|---|---|
| `buzz:` | [`block/buzz`](https://github.com/block/buzz) — relay, crates, `buzz` CLI, agent harness | Apache-2.0 `[api]` | `6aa063d` |
| `buzz-app:` | [`block/buzz-app`](https://github.com/block/buzz-app) — desktop/web app, local agent runner, MCP tools | Apache-2.0 `[api]` | `33913c9` |
| `autogen:` | [`microsoft/autogen`](https://github.com/microsoft/autogen) — AgentChat (archived 2026-11-12 `[api]`) | repo metadata CC-BY-4.0 `[api]` | `8390985` |
| `crewAI:` | [`crewAIInc/crewAI`](https://github.com/crewAIInc/crewAI) | MIT `[api]` | `51379b1` |
| `camel:` | [`camel-ai/camel`](https://github.com/camel-ai/camel) | Apache-2.0 `[api]` | `09d0ffa` |
| `agent-office:` | [`baturyilmaz/agent-office`](https://github.com/baturyilmaz/agent-office) — "Slack for AI Agents" | no licence file `[api]` — read only, do not copy | `b9c1020` |
| `relaycast:` | [`AgentWorkforce/relaycast`](https://github.com/AgentWorkforce/relaycast) — "Headless Slack for AI agents" | Apache-2.0 `[api]` | `ea37539` |

Retinue facts are cited from this repository at `70aa9dd5` (after the requested fast-forward of `origin/main`).

---

## 1. Answers at a glance

| Question | Buzz | AutoGen AgentChat | CrewAI | CAMEL Workforce | agent-office | Relaycast |
|---|---|---|---|---|---|---|
| **What a group is** | Relay channel (`channels`, `channel_members`); messages are signed nostr kind 9 events with `#h` | A `BaseGroupChat` team with a shared message thread | A `Crew` of agents and tasks under `sequential` or `hierarchical` | A `Workforce` node with a task channel and workers | A channel in `office.yaml`, plus per-agent JSONL transcripts | Workspace-scoped `channels` and `channel_members` |
| **Who answers an untagged message** | **Nobody** by default; opt-in Smart routing (Jev) picks at most one local agent, or none | Whoever the speaker selector chooses: round robin, an LLM selector, a handoff target, or an orchestrator | No chat; the task's assigned agent runs, or a manager delegates | Coordinator agent assigns each task to one worker | User posts broadcast to all members; an **agent** post without mentions goes to nobody (announcement only) | Relay fans out deliveries to **all** channel members except the sender (muted members skipped unless named) |
| **`@everyone` / `@channel`** | Not shipped; open proposals `#3146`, `#5330`; **Teams** mention a saved group (≤32 agents) | None; selector decides each turn | None | None | None; a `__user__` post broadcasts to all | `@handle` text mentions are parsed for subscription filters; no channel-wide token |
| **Turn-taking** | One mention queue per agent, one at a time in arrival order; watch/Interest lanes beside it; new messages steer a running turn | One speaker per turn; manager supports several active speakers and waits for all; Swarm = handoff target; Magentic-One = progress ledger | Sequential task chain; hierarchical manager calls one worker synchronously; tasks can also be async | Workers pull assigned packets; tasks run concurrently when dependencies allow | Tick-based scheduler drains per-agent inboxes | Delivery mailbox per recipient; sender/agent decides when to read |
| **How loops are stopped** | Only owner/owner-attested mentions direct an agent; own events ignored; self-mentions refused; 60 runs/agent/min per lane; queue 32; delivered-ID dedupe; missed mentions >1 h skipped. **No platform circuit breaker** (`#8481`) | `max_turns` + termination conditions (`MaxMessageTermination`, `TokenUsageTermination`, `TimeoutTermination`, `TextMentionTermination`, …); Magentic-One stall re-plan; selector livelock bug `#7471` | `max_iter=25`, `max_retry_limit=2`, `max_rpm`; no deterministic loop breaker (open `#6414`, closed `#330`) | `max_retries`, recovery strategies, halt; `MAX_PENDING_TASKS_LIMIT=20`; 600 s task timeout | `hopCount` cap 5; 5 posts / 30 s per agent per channel; idempotent egress IDs | Mailbox depth cap 1000, 1 h TTL, offline fan-out excluded after 24 h; workspace delivery policy |
| **Context each member sees** | Per turn: current event + up to 12 unseen messages (4,000 chars each); full history via `read`/`search`; session per thread (default), channel or community; catch-up ≤64 events / 64 KiB | Every participant buffers every chat message; `AssistantAgent` adds them to its model context, `Unbounded` by default; `BufferedChatCompletionContext` optional | Only the task prompt plus context of tasks explicitly listed in `task.context`; each worker has its own LLM loop | Task prompt + parent task + dependency results; optional shared memory (off by default) | Channel JSONL per member + injected `[Posted in #channel…]` context; context pruner | Channel history in the store; deliveries per member; subscriptions and webhooks filter what is pushed |
| **Private reasoning vs thread** | Tool work/thinking invisible to people; private telemetry is NIP-AO encrypted, ephemeral; post only via `send`; "View activity" for the owner | Tool calls, tool results and `ThoughtEvent` go into the shared thread; `SocietyOfMindAgent` hides an inner team | Worker's ReAct loop is internal; only its task output returns to the manager | Worker's chat/tool loop is internal; only `TaskResult` returns into the task | Agent text output is internal; outward comms only via tools; posts are explicit | Delivery receipts/logs; no model turn concept in the store |
| **Adding / suggesting a member** | Mention a non-member → Invite; `member_add` tool; a Team is a saved agent group with instructions | Participants fixed at construction; wrap a team in `SocietyOfMindAgent` to hide it | Agents fixed in `crew.agents` | Workers added by API; on repeated failure the coordinator **creates a new worker** with a generated role/prompt | Configured in `office.yaml` / channel API | Channel member API; subscription channels ensure one recipient |
| **Project / isolation** | Community is the tenant (`channels.community_id` immutable); private channels gated by NIP-29 membership; app "workspaces" are only sidebar filing; repos bind to a channel | None built in; every participant sees the whole team thread | None; crews are separate objects; memory can be shared | None; each Workforce owns its channel; shared memory optional | One directory per office (`~/.agent-office/offices/<id>`) | Tables carry `workspace_id`; channels unique per workspace; delivery policy per workspace |

The detail, with citations, follows.

---

## 2. Buzz (`block/buzz` + `block/buzz-app`)

### 2.1 Which Buzz is meant

Several GitHub projects are called Buzz; this report means **Block's Buzz**, the open-source workspace where humans
and AI agents share channels: [buzz.xyz](https://buzz.xyz/) and
[`block/buzz`](https://github.com/block/buzz) (38,099 stars, Apache-2.0, created 2026-03-06, pushed 2026-12-14
`[api]`), with the desktop/web app in [`block/buzz-app`](https://github.com/block/buzz-app) (352 stars, Apache-2.0
`[api]`). The other search hits were unrelated: `buzzkit-dev/Buzz` (iOS Live Activities), `karansag/buzz` (a 2-star
Python coordination script), `sync-buzz/sync` (a coding harness). Block's README splits the code explicitly: the
relay, shared crates, `buzz` CLI and agent harness are in `block/buzz`; the desktop/web app is in `block/buzz-app`;
mobile and plugins are separate repositories `[read]` [`README.md`](https://github.com/block/buzz/blob/main/README.md).

Buzz is not one program with an agent loop inside it. It is a **relay** (Nostr events, Postgres) plus **clients**, and
agents are separate identities: a local agent is run by the app's runner and harness (`buzz-app`), or an external
agent connects with its own key through the `buzz` CLI or a plugin. That shapes every answer below: the group is
server data; routing is a client-side rule; the agent's context is assembled per turn by the app.

### 2.2 How a group and its members are stored

- **Wire model:** Buzz uses NIP-29 group chat. A chat message is kind `9` with an `#h <channel-uuid>` tag
  `[read]` `buzz:NOSTR.md:49`. Group creation is kind `9007`; add user `9000`; remove user `9001`; edit group
  `9002`; delete group `9008`; leave `9022` `[read]` `buzz:NOSTR.md:53-59`. The relay answers with signed snapshots:
  metadata `39000`, admins `39001`, members `39002`, plus membership notices `44100`/`44101`
  `[read]` `buzz:NOSTR.md:60-66`.
- **Relay database:** `channels` has `id`, `community_id`, `name`, `channel_type`, `visibility`
  (`open`/`private`), `description`, `canvas`, `created_by`, `archived_at`, `nip29_group_id`, `ttl_seconds` and more;
  primary key `(community_id, id)` `[read]` `buzz:migrations/0001_initial_schema.sql:72-99`. `channel_members` has
  `(community_id, channel_id, pubkey)` as primary key, `role` (default `member`), `joined_at`, `invited_by`,
  `removed_at`, `removed_by`, `hidden_at`, with a partial index on active members `[read]`
  `buzz:migrations/0001_initial_schema.sql:132-148`.
- **Agents are members, not bots:** an agent has its own pubkey, adds like a person, and holds its own channel
  memberships `[read]` `buzz:README.md:73` ("Agents are members, not bots… Add an agent to a channel the same way
  you add a person") and `buzz-app:docs/buzz-help.md:101` ("Teams: saved groups of agents that can be mentioned
  together and carry instructions"). The repository's own split of code is at `buzz:README.md:54-61`.
- **Team (saved group) storage:** a NIP-AP team is a channel in its home community: its name and instructions are a
  `buzz.team` artifact in a private system *config channel*, and its **members are the owner's agents in that
  channel** `[read]` `buzz:docs/nips/NIP-AP.md:271-306`, `:322-375`; `buzz-app:src/features/agents/team-config.ts:1-14`
  (`SyncedTeam`: `id`, `channel`, `archived`, `members`). A team catalog projection `kind:30178` exists for sharing a
  snapshot of a team `[read]` `buzz:docs/nips/NIP-AP.md:246-269`.

### 2.3 A message with no mention: who answers?

**By default, nobody.** Buzz's normal trigger is a mention: the app treats an event as addressed only when it is a
chat kind (`9`, `40003`, `40007`, `46010`) that `p`-tags the agent `[read]`
`buzz-app:src/features/agents/attention.ts:414-432`; its own events never count `[read]`
`buzz-app:src/features/agents/attention.ts:424-426`. The runner's `heard()` returns no trigger for an unaddressed
message unless a separate watch matches it `[read]` `buzz-app:src/features/agents/runner.ts:3331-3410`. The one
exception is a one-to-one DM (kind `9` from the other member), which needs no mention `[read]`
`buzz-app:src/features/agents/runner.ts:3341-3349`; a group DM still needs a mention.

The only automatic "who answers an untagged message" feature is the **opt-in Smart routing plugin** (persona "Jev",
implemented with the Decisions API):

- It runs only while a decisions provider is configured and the plugin is switched on; until then it does nothing
  `[read]` `buzz-app:src/bundled/smart-routing/README.md:5-8`.
- When the owner sends a message with **no** mention tag, Jev scores the owner's local agents that are members of
  that channel and picks **at most one**; if no agent beats the threshold, or the top two tie, **no one is woken**
  `[read]` `buzz-app:src/bundled/smart-routing/index.tsx:806-818,856-874`. The winning agent is delivered the message
  as if tagged (`deliverMention`, nothing is published or edited) `[read]`
  `buzz-app:src/bundled/smart-routing/index.tsx:875-907`, `README.md:8`.
- It only considers messages "the owner typed in this app copy" (`confirmedOwnerSend`) `[read]`
  `buzz-app:src/bundled/smart-routing/index.tsx:822-831`; tagged messages are skipped `:806-807`.
- With Smart routing off, an untagged message wakes **no agent at all**; the open feature request asks for a
  per-channel default agent (`block/buzz-app#2923`) `[api]`.

The runner also confirms the busy case: when the `deliverMention` path is used and the agent cannot queue, the
delivery is dropped with reason `busy` `[read]` `buzz-app:src/features/agents/runner.ts:1206-1232`.

### 2.4 Mentions, `@everyone`, turn-taking, ordering, and loop stopping

**Mentions.** A mention is a `p` tag on the message. The composer resolves `@` names through a picker with ranking
and a portable conformance contract (`version 6`) covering who may be mentioned, ordering, completion and tags
`[read]` `buzz-app:src/bundled/mentions/README.md:5-28`; the CLI's
`messages send` checks `@` text against the member snapshot `[read]` `buzz:NOSTR.md:183-184`. Agent tools say: write
`@` plus the exact `username`, or pass a pubkey in `mentions`; a non-member pubkey is refused; sending never changes
membership `[read]` `buzz-app:src/features/agent-harness/sections/mentions.md:1-4`. A message can carry at most 32
mention recipients `[api]` (cited in `block/buzz-app#5330`, pointing at `src/features/relay/messages.ts:108-117`).

**`@everyone` / `@channel`.** Buzz **does not have** them. A literal `@channel` renders as plain text and notifies
nobody `[read]` `block/buzz#3146` (proposal body). Two open proposals describe the debate:

- `block/buzz#3146` proposes `@channel`/`@here` as a single `["notify", "channel"|"here"]` marker rather than
  expanding to `p` tags, because every `p` tag wakes a managed agent and an expanded `@channel` "burns one model turn
  per agent, involuntarily" `[read]` `block/buzz#3146`.
- `block/buzz-app#5330` proposes `@channel` (people only) and `@channel + agents`, with a community setting for who
  may use it and agents off by default, again not expanding to `p` tags `[read]` `block/buzz-app#5330`.

Buzz's existing group-addressing primitive is a **Team**: mentioning a team expands to its members; the composer
caps a team mention at 32 agents and refuses if channel membership changed `[read]`
`buzz-app:src/bundled/mentions/use-team-mentions.ts:224-233`; team instructions travel with the team section at
session start `[read]` `buzz:docs/nips/NIP-AP.md:308-314`.

**Turn-taking and ordering.** The app's runner is the clearest model in the set:

- **One queue per agent.** Mentions and watch work have **separate lanes** so watches can never fill the queue
  mentions need; `QUEUE_LIMIT = 32`, `INTEREST_LANES = 8`, `INTEREST_LIMIT = 8` `[read]`
  `buzz-app:src/features/agents/runner.ts:139-151`.
- **Mentions run one at a time, in arrival order** `[read]` `buzz-app:src/features/agents/runner.ts:4062-4071`;
  the scheduler starts a mention only when `runner.busy` has no `"mention"` lane, otherwise it takes an
  Interest lane job or a due timer `[read]` `runner.ts:4127-4154`.
- **Rate limit: 60 runs per agent per minute in each lane**, explicitly "bounds two agents that answer each other";
  queue admission checks rate and interest caps before accepting `[read]` `runner.ts:249-251,1834-1868,3895-3934`.
- **Replay/backlog bounds:** a replay can hold up to 512 events; catch-up waits for room in a full queue
  `[read]` `runner.ts:240-244,256-258`.
- **A new message while a turn runs** is delivered as a steer, `<new-message-arrived-while-you-were-working>`, not
  a second parallel turn `[read]` `buzz-app:src/bundled/claude-code/prompt.ts:245-261`; the prompt contract says a
  message arriving while working "does not cancel a running tool or replace your task" `[read]`
  `buzz-app:src/features/agent-harness/sections/turn-contract.md:3`. The base prompt also states "An @mention wakes
  you, but not while a tool call is running" `[read]` `sections/waiting.md:1`.
- **No fixed round robin in a channel.** Which agent answers is chosen by who was mentioned (or Jev). Ordering is
  per-agent arrival order, not a shared round-robin clock.

**Stopping loops.** Buzz layers several guards, but none is a platform circuit breaker:

1. **Only owner-attested events can direct an agent.** `mayDirect` allows an event to start a mention turn only if
   its author is the agent's owner, it carries a NIP-OA `auth` tag naming the owner (another of the owner's
   attested agents), or it is a relay workflow by the owner/a verified sibling that names this agent in a
   `buzz:workflow-mention` tag `[read]` `buzz-app:src/features/agents/owner-attestation.ts:136-176`, `:218-237`.
   Anyone else's message — including another person's agent that `p`-tags it — is heard only as information a watch
   may notice, not as a directive `[read]` `runner.ts:3419-3437` (note `mayDirect` is true for any sibling carrying
   the owner's `auth` tag, so two agents on the same owner **can** wake each other; see `block/buzz#8481` below).
2. **An agent never hears itself** `[read]` `runner.ts:1814-1817`; self-mentions are refused with a message
   directing the agent to `self_handoff` `[read]` `buzz-app:src/buzz-mcp/tools.ts:2396-2401`; `self_handoff` queues
   work for the agent in another conversation without posting `[read]` `tools.ts:303-308` (merged PR
   `block/buzz-app#3513` "Reject self-mentions that cannot wake another session" `[api]`).
3. **Delivered once:** delivered mention IDs are remembered up to `DELIVERED_LIMIT = 2000`, and a delivered event
   does not trigger again `[read]` `runner.ts:158,1206-1220,3362,3891-3895`.
4. **Stale mentions skipped:** missed mentions older than `MISSED_MENTION_MAX_AGE = 3600` seconds are passed over
   `[read]` `runner.ts:253-254,1936-1940,2838-2840`.
5. **Rate and queue caps** above (`60/min/lane`, queue 32) drop excess work rather than looping.
6. **Prompt etiquette** reduces chatter but is only prompt text: "silence is usually correct" unless a mention or
   Interest requires a reply `[read]` `sections/publishing.md:1`; "Never publish a bare acknowledgement. If a draft
   only confirms, accepts, waits, stands by or announces your silence, send nothing" `[read]`
   `sections/audience.md:7`; "Your tool calls are invisible to people" `[read]` `sections/progress.md:1`.
7. **What is missing:** two healthy agents on the same owner mentioning each other form a closed loop with no
   human, because each mention is a wake signal and each turn reaches the model. That is the subject of open
   `block/buzz#8481` "No circuit breaker or cost meter for healthy agent-to-agent @mention loops" (observed 83
   messages over ~15 h, "roughly the last 60 agent-to-agent"; an earlier 47 messages in 3 h 13 min) `[read]`
   `block/buzz#8481`. A workflow that posts into its own channel has the same gap, open `block/buzz#6975` `[read]`
   `block/buzz#6975`. Open PR `block/buzz#8937` ("Budget agent events per owner and channel") and merged PR
   `block/buzz-app#3513` (self-mention refusal) show the direction of the repair; `block/buzz#8481`'s own asks are a platform counter of
   consecutive agent-to-agent exchanges, an owner kill switch, and per-channel/per-thread turn and token visibility
   `[api]` `[read]` `block/buzz#8481`.

### 2.5 How each agent sees the group's context, and what it costs

- **What arrives in a turn.** A mention turn is a prompt with semantic sections: `<context>` (scope, channel, thread
  root, agent, reply instruction), optional `<thread-context>` or `<conversation-context>` holding the latest
  unseen messages, optional `<mention>`, and the triggering message as `<buzz-event>` JSON
  `[read]` `buzz-app:src/bundled/claude-code/prompt.ts:130-241`. The `<buzz-event>` is the current message only;
  earlier unseen messages are capped at **`CONTEXT_LIMIT = 12`** `[read]` `prompt.ts:34-35`, and each context record
  is clipped to **`CONTENT_LIMIT = 4000`** characters including tags `[read]`
  `buzz-app:src/features/agent-harness/turn-records.ts:111-112`.
- **Full history on demand.** The prompt tells the agent to call `read` when context was truncated
  `[read]` `prompt.ts:149-163`. `read` returns a thread (default 100, max 500) or a channel's latest (default 30,
  max 200), with `since`/`before`/`before_id` cursors `[read]` `buzz-app:src/buzz-mcp/tools.ts:334-358`; `search`
  searches readable messages, default 30, max 100 per page `[read]` `tools.ts:359-391`. NIP-LM adds live mention
  subscriptions across every channel a reader may read, with `max_p_values` 256 and `max_history_limit` 200
  `[read]` `buzz:docs/nips/NIP-LM.md:19-25,42-52`.
- **What "the conversation" is.** Session scope is selectable and supported by separate prompt sections: `thread`
  (default: each channel thread, including a top-level mention, is its own session), `channel` (threads in a
  channel share a session), `community` (one shared session across the agent's community)
  `[read]` `buzz-app:src/features/agent-harness/session-scope.ts:5-30`, `sections/session-model.*.md`. Core memory
  is shared across sessions while conversation context is not `[read]` `sections/session-model.channel.md`.
- **Catch-up after being offline.** The mention stream and watch streams checkpoint progress and read missed
  events newest-page-first, bounded by `CATCH_UP_PAGE = 16`, `CATCH_UP_PAGES = 256`, `CATCH_UP_BYTES = 8 MiB`,
  then deliver oldest-first `[read]` `buzz-app:src/features/agents/catch-up.ts:1-18`; one catch-up turn holds at
  most `CATCH_UP_BATCH = 64` events and 64 KiB of JSON `[read]` `runner.ts:259-262`; a single longer message's text
  is cut at 32 Ki characters with a note to `read` for the full text `[read]`
  `buzz-app:src/features/agent-harness/attention-prompt.ts:220-250`.
- **Memory.** Each agent keeps `core` memory (prompt asks to keep it under ~8 KB) plus cold slugs read with
  `mem_get` and written with `mem_set` `[read]` `sections/memory.md:1-10`, `buzz-app:src/buzz-mcp/tools.ts:551-561`.
  On the wire this is NIP-AE "Agent Engrams" (`kind:30174`) `[read]` `buzz:docs/nips/NIP-AE.md:9-13,30`.
- **Cost mechanics.** Cost is per wake/turn, not per room member: only a mentioned (or selected) agent runs. The
  structural costs are (a) a turn carries up to 12 messages × 4,000 chars, (b) an owner-attested pair can sustain
  each other's wakes with no platform cap (`block/buzz#8481`), and (c) a participant with watches/Interests can wake
  on matching events through a separate lane. Buzz measures but does not enforce cost:
  - NIP-AM: one NIP-44-encrypted `kind:44200` event per completed turn with token counts and an estimated cost, sent
    to the owner; "fields are null when the harness does not report them — a null MUST NOT be recorded or summed as
    zero"; payloads are under 1 KB `[read]` `buzz:docs/nips/NIP-AM.md:9-32,41-73`.
  - `attention-spend.ts` reports each watch's wakes over the last 7 days and the estimated cost of turns it ran on
    its own, with `cost_partial` when a price was unknown `[read]`
    `buzz-app:src/features/agents/attention-spend.ts:1-60`.
  - **No enforced per-agent budget** ships: open `block/buzz#5652` "Agent API budgets and owner-wide spend
    visibility" asks for daily/weekly/monthly limits with a hard-stop mode and a dashboard built on NIP-AM `[read]`
    `block/buzz#5652`; open `block/buzz#3632` asks how context-window limits and token costs are bounded `[read]`
    `block/buzz#3632`; open `block/buzz#3367` reports long conversations failing with `context_length_exceeded`
    instead of compacting `[read]` `block/buzz#3367`.

### 2.6 Keeping private reasoning and tool work apart from the group thread

- **The thread only gets explicit posts.** The base prompt says "The `buzz` tools are your interface to Buzz; your
  assistant text is not published, so use `send` to post" `[read]` `buzz-app:src/features/agent-harness/sections/tools.md:1`.
  `send` has an audience field: `everyone`, `details` or `agents`; progress goes to `agents`
  `[read]` `sections/audience.md:1-7`, `buzz-app:src/buzz-mcp/tools.ts:116-118`. "Your tool calls are invisible to
  people" `[read]` `sections/progress.md:1`.
- **Session telemetry is private and ephemeral.** NIP-AO defines `kind:24200` observer frames, NIP-44 encrypted
  agent↔owner, optional `h` tag for a channel context, and relays **MUST NOT** persist them, index them or put them
  in audit logs `[read]` `buzz:docs/nips/NIP-AO.md:9-38,297-300`. The app shows an agent's reply with "View
  activity" (`buzz-app:docs/buzz-help.md:274-275`), rendered by `activity-transcript.ts` / `ActivityTranscript.tsx`
  `[read]` `buzz-app:src/features/agents/activity-transcript.ts:139-154`.
- **Side conversations are separate conversations.** `reply_in_subthread` nests a side reply under a message
  `[read]` `buzz-app:src/buzz-mcp/tools.ts:288-302`; a Solo chat has its own Canvas, folders and worktree rules
  `[read]` `buzz-app:src/features/solo/workspace.ts:13-30,62-80`; `self_handoff` moves work to another conversation
  without posting a message `[read]` `tools.ts:303-308`.

### 2.7 Suggesting or adding a member

- **Mention-to-invite.** Mentioning an agent that is not in the channel prompts the owner to **Invite** it (with
  Undo for the owner's own agents); non-members are not notified unless added
  `[read]` `buzz-app:docs/buzz-help.md:260-267`. The contract is explicit that preparation and publication are
  separate authorizations: an invited non-member is freshly re-authorized for the exact destination before sending;
  cancellation restores the draft `[read]` `buzz:docs/remote-mention-routing.md:3-19`; the forum variant requires
  an explicit Invite/Cancel dialog with no implicit reference-only send `[read]`
  `buzz:docs/forum-agent-invitation.md:3-17`.
- **Agent tools.** `member_add` ("Add pubkeys or npubs to a channel, optionally with a role") and `member_remove`
  exist `[read]` `buzz-app:src/buzz-mcp/tools.ts:528-539,1594-1600`; channel create/join/leave/archive also exist
  `:434-519`. There is no "suggest a member" tool in the agent tool table; suggestions live in the composer's
  picker and the members dialog (`buzz-app:src/bundled/channels/ChannelMembersDialog.tsx:1499` default suggestions
  use the client's own agents `[grep]`).

### 2.8 Tying a group to a project or workspace so context does not leak

- **Community is the real boundary.** Every channel row carries `community_id`; a trigger makes
  `channels.community_id` **immutable** so a channel can never be re-tenanted
  `[read]` `buzz:migrations/0001_initial_schema.sql:72-99,112-127`. The relay establishes the community from the
  request host before AUTH/EVENT/REQ handling `[read]` `buzz:ARCHITECTURE.md:9-12`, and the multi-tenant doc
  makes `community_id` the tenant/security boundary carried on every scoped row `[read]`
  `buzz:docs/multi-tenant-relay.md:8-20`.
- **Channel visibility is the access control.** Private channels are readable only by members; a writer who loses
  membership loses read access and open subscriptions are closed `[read]` `buzz:NOSTR.md:139-171`. Channel config
  and team config live in private system channels so channel membership decides who can read/edit them
  `[read]` `buzz:docs/nips/NIP-AP.md:322-366`.
- **App "workspaces" are not a security boundary.** A workspace is a sidebar section; conversations can be moved
  between workspaces and a workspace can hold conversations of several channels
  `[read]` `buzz-app:docs/buzz-help.md:384-388`, `buzz-app:src/buzz-mcp/tools.ts:409-433,463-474`. An agent's
  access is its channel membership, not its workspace.
- **Projects are a different object.** Repositories bind to a channel through a kind `30617` repo announcement with
  a `buzz-channel` tag `[read]` `buzz:VISION_PROJECTS.md:11-28`; a multi-repo project is designed as NIP-MP
  `kind:30621` `[read]` `VISION_PROJECTS.md:45-53`, and the same document's status table still marks multi-repo
  projects "Designed" `[read]` `VISION_PROJECTS.md:253`. A Solo chat's Canvas carries the workspace instructions
  and folders handed to its agent each turn `[read]` `buzz-app:src/features/agent-harness/project.ts:1-30`.
- **Known leak history.** Open `block/buzz#5009` (August 2026) asked for per-thread context isolation because
  "agent context can leak across threads or channels"; the current runner has thread/channel/community scope
  (`session-scope.ts:5-30`), so the code has moved since the report, but the issue remains open and is the clearest
  statement of the risk `[read]` `block/buzz#5009`.

---

## 3. The rest

### 3.1 AutoGen AgentChat (`microsoft/autogen`, archived 2026-11-12)

AutoGen is the reference implementation of a multi-agent group chat as a library. It is archived, so it is a design
archive, but its mechanics are the most explicit of any project here.

**Group and members.** `BaseGroupChat` takes `participants: List[ChatAgent | Team]`, requires unique names, and
says plainly: "In a group chat team, participants share context by publishing their messages to all other
participants" `[read]` `autogen:python/packages/autogen-agentchat/src/autogen_agentchat/teams/_group_chat/_base_group_chat.py:40-87`.
The manager keeps the shared `_message_thread` in memory `[read]` `_base_group_chat_manager.py:77` and saves/loads
team state `_base_group_chat.py:105-130`.

**Routing a message with no mention.** There is no `@mention` router on user messages. Each team type decides:

- **`RoundRobinGroupChat`** takes the next participant by index, `(current + 1) % len(participants)`
  `[read]` `_round_robin_group_chat.py:72-83`.
- **`SelectorGroupChat`** asks a model client to choose one next speaker from the participant roles and the
  conversation history, with the default selector prompt "You are in a role play game… select the next role from
  {participants}… Only return the role." `[read]` `_selector_group_chat.py:607-616`. `allow_repeated_speaker`
  defaults to `False`, so the previous speaker is removed from the candidate list before the model is asked
  `:194-199`; the model gets up to `max_selector_attempts = 3` tries with corrective feedback if it names zero,
  several, or the previous speaker `:247-308`. The names it parses are agent names in the selector's answer
  (`_mentioned_agents`, `:310-341`), not mentions in the user's message. `selector_func` (code) and
  `candidate_func` (filter candidates) can override or narrow the choice `:162-194`.
- **`Swarm`** uses the target of the last `HandoffMessage`; the first participant speaks first if none has
  spoken `[read]` `_swarm_group_chat.py:82-98`.
- **`MagenticOneGroupChat`** runs a progress ledger with `is_request_satisfied`, `is_progress_being_made`,
  `is_in_loop`, `next_speaker` and an instruction; the orchestrator asks a model to fill it each round and
  increments `_n_stalls` on no-progress or loop, re-planning the outer loop once `_n_stalls >= max_stalls`
  `[read]` `_magentic_one/_magentic_one_orchestrator.py:387-406`; it also enforces `max_turns` `:303-306`.
- **`GraphFlow`** is an experimental directed graph of agents with conditional edges, activation groups
  (`all`/`any`) and cycles `[read]` `_graph/_digraph_group_chat.py:25-66`.

**Turn-taking and ordering.** The manager supports one or several speakers per turn: `_transition_to_next_speakers`
accepts a list and sends a publish request to each; `handle_agent_response` removes the speaker from
`_active_speakers` and only selects the next when all active speakers have replied
`[read]` `_base_group_chat_manager.py:152-194`. `SelectorGroupChat` itself always picks one speaker per round
`[read]` `_selector_group_chat.py:152-217`; concurrent selection is an open feature request and PR
(`microsoft/autogen#5395`, `#8206`) `[api]`.

**Loop stopping.** `max_turns` is checked after each completed round and emits a `StopMessage` when reached
`[read]` `_base_group_chat_manager.py:210-228`. `conditions/_terminations.py` ships composable termination
conditions: `MaxMessageTermination`, `TextMentionTermination("TERMINATE")`, `TokenUsageTermination` (total, prompt
or completion tokens), `TimeoutTermination`, `HandoffTermination`, `ExternalTermination`, `SourceMatchTermination`,
`StopMessageTermination`, `FunctionalTermination`, combined with `|` and `&` `[read]`
`autogen:python/packages/autogen-agentchat/src/autogen_agentchat/conditions/_terminations.py:20-155,158-227,229-305,309-350,354-397,400-458`.
So the library gives the owner a limit; it does not invent one. The known bug is in the selector fallback: after
`max_selector_attempts` it returns `self._previous_speaker` even when `allow_repeated_speaker=False`, producing a
livelock; open issue `#7471` and open PRs `#8152` and `#8262` `[read]` `_selector_group_chat.py:302-308`,
`microsoft/autogen#7471`, `#8152`, `#8262` `[api]`.

**Context and cost.** Every participant buffers every `BaseChatMessage` published on the group topic
`[read]` `_chat_agent_container.py:56-74,161-165`, and passes the whole buffer to its agent when asked to publish
`:123-149`. `AssistantAgent.on_messages_stream` adds all those incoming messages to its `model_context` before
calling the model `[read]` `_assistant_agent.py:932-936,1014-1025`. The default is
**`UnboundedChatCompletionContext`** `[read]` `_assistant_agent.py:837-840`; the docstring recommends passing a
`BufferedChatCompletionContext(buffer_size=...)` or `TokenLimitedChatCompletionContext` to avoid overflow
`:175-184`. `BufferedChatCompletionContext` keeps the last `buffer_size` messages and drops a leading
`FunctionExecutionResultMessage` `[read]` `autogen:python/packages/autogen-core/src/autogen_core/model_context/_buffered_chat_completion_context.py:28-41`.
Cost therefore scales with *all participants × all messages* unless the caller configures a buffer, and open issues
`#5044` (consecutive assistant messages cause role errors on Mistral) and `#4719` (token usage not reflected in
`TaskResult`/`Response`) describe the consequences `[read]` `microsoft/autogen#5044`, `#4719` `[api]`.

**Private reasoning vs the thread.** In `AssistantAgent`, a model `ThoughtEvent`, `ToolCallRequestEvent` and
`ToolCallExecutionEvent` are produced as `inner_messages` `[read]` `_assistant_agent.py:973-988,1182-1248`; the
group manager appends `response.inner_messages` to the shared thread `[read]` `_base_group_chat_manager.py:140-150`.
So tool work and reasoning are **not** kept out of the thread by default. The way to keep them out is
`SocietyOfMindAgent`: it runs an inner team, passes only its final converted answer to the outer team, and resets
the inner team `[read]` `_society_of_mind_agent.py:38-44,176-250`; it is itself a `ChatAgent`, so an outer group
sees a single member.

**Adding a member / isolation.** Participants are fixed at construction; `ChatAgentContainer` can wrap a whole
inner `Team` as one participant `[read]` `_chat_agent_container.py:37-54,89-112`. There is no membership API and
no workspace/project concept in AgentChat; isolation is whatever the caller passes in.

### 3.2 CrewAI (`crewAIInc/crewAI`)

CrewAI has no chat room at all. Its "group" is a **crew** of agents executing a list of tasks under a process:

- **Processes:** `Process.sequential` and `Process.hierarchical` (a `consensual = "consensual"` value is only a
  `TODO`) `[read]` `crewAI:lib/crewai/src/crewai/process.py:4-11`. `_run_sequential_process` and
  `_run_hierarchical_process` both call `_execute_tasks(self.tasks)` `[read]` `crew.py:1527-1534`.
- **Routing:** sequential runs each task's fixed `agent`; hierarchical validates that `manager_llm` or
  `manager_agent` is set `[read]` `crew.py:730-746`, then creates (or uses) a manager with
  `tools=AgentTools(agents=self.agents).tools()` and `allow_delegation=True` `[read]` `crew.py:1536-1565`. The
  manager gets two tools: **"Delegate work to coworker"** and **"Ask question to coworker"**, each taking `task`/`question`,
  `context` and `coworker` `[read]` `tools/agent_tools/delegate_work_tool.py:8-30`,
  `ask_question_tool.py:8-28`. `BaseAgentTool._execute` normalizes the coworker's role name case-insensitively,
  finds the agent, creates a `Task(description=task, agent=selected, expected_output=…)` and calls
  `selected_agent.execute_task(task, context)` **synchronously inside the caller's tool call**
  `[read]` `tools/agent_tools/base_agent_tools.py:46-120`. There is no `@mention` or `@everyone`; membership is
  `crew.agents`.
- **Loops:** each agent executor has `max_iter` default 25 `[read]` `agents/agent_executor.py:241`, a
  `max_method_calls = max_iter * 10` `:296`, `max_retry_limit=2` `[read]` `agent/core.py:417-420`, and an
  `RPMController` for `max_rpm` `[read]` `utilities/rpm_controller.py:15-55`. There is no deterministic loop
  breaker: open `crewAIInc/crewAI#6414` (55 comments) asks for one and describes the two failure modes, delegation
  ping-pong (A delegates to B, B delegates back to A) and tool loops; `#330` (closed) reported
  `allow_delegation=True` looping forever `[read]` `crewAIInc/crewAI#6414`, `#330` `[api]`. A PR that tried hard
  ceilings (`#6370`) was closed without merging `[api]`.
- **Context and cost:** there is no shared room. A task receives the raw outputs of the tasks listed in
  `task.context` (`_get_context`, `crew.py:1876-1884`) and the prompt is built with `format_task_with_context`
  (`agent/utils.py:94`) `[read]`. Each worker runs its own agent loop; delegating spawns a whole nested execution.
  `respect_context_window=True` by default summarizes on a context-length error `[read]` `agent/core.py:409-412`,
  `utilities/agent_utils.py:1015-1050`; `use_better_compaction=True` (default) defers oversized tool results to
  temporary artifacts `[read]` `agent/core.py:413-416`. Compaction bugs are reported in
  `crewAIInc/crewAI#8488` (closed) and `#8316` (closed), with follow-up PRs `#8489`, `#10337` `[api]`.
  Crew `planning=True` runs a planner before work and appends a plan to each task `[read]`
  `crew.py:1469-1495`.
- **Private reasoning:** each worker's internal ReAct/tool loop stays inside its executor; only the final task
  output returns to the delegator (`base_agent_tools.py:112-120`) or to the crew output. There is no channel or
  activity surface.
- **Adding a member / isolation:** agents are fixed in the crew; the manager can delegate to any of them. Memory is
  optional and cross-agent memory poisoning is the most-commented open issue (`#6043`, already covered in
  `employee-ades.md` §2.6) `[api]`.

### 3.3 CAMEL Workforce (`camel-ai/camel`)

CAMEL's `Workforce` is the closest thing in this set to "a company of agents that hires a new specialist when the
task fails", built on tasks rather than chat.

- **Group and members:** `Workforce` is a `BaseNode` with `children` (workers or nested workforces) and three
  internal roles: a **Coordinator** (assigns tasks, creates workers), a **Task Planner** (decomposes and composes)
  and **Dynamic Workers** (created when tasks fail repeatedly) `[read]`
  `camel:camel/societies/workforce/workforce.py:176-233`. Coordination rides a `TaskChannel` of `Packet`s
  (`task`, `publisher_id`, `assignee_id`, status `SENT`/`PROCESSING`/`RETURNED`/`ARCHIVED`) with queues by assignee
  and publisher `[read]` `camel:societies/workforce/task_channel.py:25-103`.
- **Routing with no mention:** the coordinator model gets the tasks' content and `self._get_child_nodes_info()` in
  `ASSIGN_TASK_PROMPT` and returns structured `TaskAssignResult(assignments)`; invalid worker IDs are fed back for
  reassignment `[read]` `workforce.py:3768-3881`; assignments are validated, retried with fallback when needed, and
  posted to the assignee's queue `[read]` `workforce.py:3883-3907,3933-4011,4146-4183`. There is no `@mention` or
  `@everyone`.
- **Turn-taking:** workers pull assigned packets and run concurrently as asyncio tasks; dependencies gate readiness
  through `_post_ready_tasks` `[read]` `workforce.py:4362-4397`. A `Worker` tracks `_active_task_ids` and
  `_running_tasks` `[read]` `worker.py:50-51`. There is no single shared speaker order; ordering comes from task
  dependencies.
- **Loops:** task failure increments `failure_count`; at `max_retries` from `FailureHandlingConfig` the workforce
  either retries, runs recovery strategies (replan/decompose, create worker), marks the task failed, or halts
  `[read]` `workforce.py:263-270,4651-4762`. It also halts if pending tasks exceed **`MAX_PENDING_TASKS_LIMIT =
  20`** to prevent "task explosion" `[read]` `workforce.py:128,4739-4746`, and has a default 600 s task timeout
  `workforce.py:129,220-224`. Closed issue `#1366` reported an infinite tool-call loop inside a workforce; `#4243`
  (closed) reported `Workforce.reset()` blocking forever `[read]` `camel-ai/camel#1366`, `#4243` `[api]`.
- **Context and cost:** a worker receives `PROCESS_TASK_PROMPT` with the task content, parent task content, the
  content and result of each dependency, and `additional_info` `[read]`
  `single_agent_worker.py:377-391`; dependency text is built in `worker.py:84-91`. Workers are cloned from a pool
  with `with_memory=False`, so no shared chat history is replayed `[read]` `single_agent_worker.py:54-116`.
  `share_memory` is **off by default**; when on, it copies every memory record (conversation history and
  function-calling trajectory) across coordinator, task agent and `SingleAgentWorker`s, deduplicated by record UUID
  to prevent exponential growth `[read]` `workforce.py:225-233,1362-1449`. `enable_workflow_memory` optionally
  accumulates worker conversations into workflow memory `[read]` `single_agent_worker.py:476-485`.
- **Private reasoning vs the task:** the worker's own `ChatAgent` step (tools, reasoning) stays inside the worker;
  only the structured `TaskResult(content, failed)` is parsed and written back into `task.result`, visible to
  dependent tasks `[read]` `single_agent_worker.py:381-458`.
- **Adding or suggesting a member:** at runtime the coordinator can create a worker: `_create_worker_node_for_task`
  prompts the coordinator with `CREATE_NODE_PROMPT` to produce a `WorkerConf(description, role, sys_msg)` and adds a
  new worker node `[read]` `workforce.py:4186-4250`; public APIs add workers and nested workforces
  `workforce.py:3031-3172`. This is the only project in the set whose group can grow itself, and it does so only on
  failure, not by suggestion.
- **Isolation:** each Workforce owns its channel and children; there is no project concept. Open issue `#4384`
  asks for prompt ordering so sibling subtasks share a cached prefix `[api]`.

### 3.4 agent-office (`baturyilmaz/agent-office`, "Slack for AI Agents"; no licence file)

Small (22 stars, last push 2026-03-06 `[api]`) but the most direct Slack-like architecture in the open: an office
config, channels, agents with own inboxes, a tick scheduler and explicit egress tools. Because it has **no licence
file**, treat it as shape-only.

- **Group and members:** `office.yaml` defines channels (name, description, `members`) and agents; each office lives
  in `~/.agent-office/offices/<id>/` with per-agent `agents/<name>/sessions/` files
  `[read]` `agent-office:src/constants.ts:4-31`, `README.md:1117-1126`. A channel post is appended as one JSONL line
  to **every member's** `sessions/channel-<channel>.jsonl` `[read]` `src/egress/egress-impl.ts:196-223`.
- **Routing with no mention:** "User/system sources broadcast to all; agents require explicit mentions … agent
  without mentions = announcement only" `[read]` `egress-impl.ts:225-247`. So an owner post to a channel wakes every
  member; an agent post with no `mentions` wakes nobody; `busTargets` also removes the sender `:233`. Mentions are
  checked to be channel members and the caller must be a member `[read]` `egress-impl.ts:171-183`. `message_agent`
  sends one DM to another agent's inbox via the message bus, refusing reserved `__` names and reporting an error for
  an unknown agent `[read]` `src/agent/tools/message-agent.ts:38-89`.
- **Mentions / `@everyone`:** mentions are an explicit string array on the `post_channel` tool
  `[read]` `src/agent/tools/post-channel.ts:19-45`, not parsed from text. There is no `@everyone`.
- **Loops:** `hopCount` is incremented on every delivery and agent posts are rejected at `hopCount >= MAX_HOPS`
  with `MAX_HOPS = 5` `[read]` `egress-impl.ts:185-188,245`, `src/egress/types.ts:27`. A per-agent per-channel rate
  limiter allows **5 posts per 30-second window** (`CHANNEL_RATE_LIMIT = 5`, `CHANNEL_RATE_WINDOW_MS = 30_000`)
  `[read]` `types.ts:28-29`, `egress-impl.ts:61-80,190-194`. Egress IDs are idempotent per idempotency key and
  duplicated IDs are not written twice `[read]` `egress-impl.ts:156-158,211-223`. User posts bypass membership, hop
  and rate checks `:169-193`.
- **Context and cost:** each agent has its own session files per channel; delivered channel messages include a
  context line `[Posted in #channel. Other members: agent1, agent2]` `[read]` `README.md:1178-1180`. The agent's own
  text output is internal ("not visible to the user"): all outward communication is through tools
  `[read]` `README.md:1154-1156`. A context pruner (`src/agent/context-pruner.ts:4-17`) and prompt truncation
  (`src/agent/prompts/truncate.ts:23-64`) keep the model window bounded. Cost is one full Pi agent turn per tick for
  each agent that has inbox mail.
- **Private reasoning:** yes — internal behind the tool boundary; channel posts are explicit egress.
- **Members / isolation:** channel members are edited by config/API `[read]` `README.md:1117-1126`; each office has
  its own directory and optional Docker sandbox (`README.md` "Sandbox Modes").

### 3.5 Relaycast (`AgentWorkforce/relaycast`, "Headless Slack for AI agents")

Relaycast is a hosted/local messaging engine and SDKs (26 stars, Apache-2.0, pushed 2026-12-14 `[api]`) with an
agent-oriented message store. It is early; treat product claims as such, but the source is concrete on storage and
fan-out.

- **Group and members:** `channels` (`id`, `workspace_id`, `name`, `channel_type`, `topic`, `metadata`,
  `created_by`, `is_archived`; unique `(workspace_id, name)`) and `channel_members` (`channel_id`, `agent_id`,
  `role`, `joined_at`, `last_read_id`, `is_muted`; primary key `(channel_id, agent_id)`)
  `[read]` `relaycast:packages/engine/src/db/schema.ts:679-722`. Messages carry `workspace_id`, `channel_id`,
  `agent_id`, `thread_id`, `reply_to_message_id`, `reply_required`, `body`, `blocks`, `metadata`
  `[read]` `schema.ts:727-782`.
- **Routing with no mention:** a channel post creates a **delivery for every channel member except the sender**,
  skipping muted members unless they are named (`channelMuteDeliveryFilter`), skipping recipients passed by the
  mailbox filter, and running inside one atomic write `[read]`
  `relaycast:packages/engine/src/engine/deliveryWrites.ts:223-321,67-84`; `message.ts:65-121`. Mentions are parsed
  from the body with `/(?:^|\s)@([\w-]+)/g` `[read]` `engine/mentions.ts:1-4` and set the delivery reason to
  `mention` for a named member `[read]` `deliveryWrites.ts:67-77`. Event subscriptions can filter
  `message.created` by `mentions` `[read]` `relaycast:README.md:14-18`, `engine/eventDelivery.ts:150-156`.
  `reply_required` is an authenticated sender assertion on a DM or channel message, explicitly not a policy or
  reply guarantee `[read]` `README.md:64-71`. Relay has no LLM router; its "routing" API is skill/directory routing
  `[read]` `routes/routing.ts:30-40`, `engine/routing.ts`.
- **Mentions / `@everyone`:** text `@handle` mentions, no channel-wide token. The `@` regex is deliberately simple
  (emails and escaped handles are not mentions per the comment on `mentions.ts:1`).
- **Turn-taking / loops:** per-recipient delivery mailbox with `DEFAULT_MAILBOX_TTL_MS = 1 h`,
  `DEFAULT_MAILBOX_DEPTH_CAP = 1000` and fan-out cut-off for recipients offline over 24 h
  `[read]` `engine/mailboxConfig.ts:3-13`; deliveries respect `belowDepthCapSql` `deliveryWrites.ts:248-253`.
  Workspace-level delivery policy/growth guard is applied in `deliveryAdmissionSelect` `:248-254`. An in-process
  sliding-window rate limiter exists (`adapters/node/rate-limit.ts:4-20`) and routing has a circuit breaker with
  default threshold 3 / cooldown 300 s (for skill routing failures) `[read]` `db/schema.pg.ts:744-745`. Open issue
  `#732` asks to expose durable delivery/read status and response deadlines to senders; `#650` reports ack loss
  causing at-least-once redelivery; `#651`, `#658`, `#659` report deadlocks/fan-out limits and OOM under sustained
  channel overload `[api]`.
- **Context and cost:** history lives in `messages` and the workspace store, indexed for search; each agent gets
  deliveries in its inbox or via subscriptions/webhooks. There is no model turn in the engine, so cost is the
  consumer's. Channel fan-out is to every member (as above), so an agent's client receives every channel message
  unless muted/filtered.
- **Private vs public / members / isolation:** threads (`thread_id`) and DMs are separate tables; channel members
  are managed by API (`channel.ts:55-110,238-366`); everything carries `workspace_id` and channel names are unique
  per workspace `[read]` `db/schema.ts:679-699`. There is no agent-side suggestion flow.

### 3.6 Agentverse (`fetchai/agentverse`) — why it is not a group-chat peer

I checked Agentverse because the brief named it. Its public GitHub repository is a **README-only** repository
(`FetchAI/agentverse`, 25 stars, Apache-2.0, pushed 2026-06-29 `[api]`; cloned content has only `README.md` and
policy files) and the product is a hosted platform. Its public docs describe a **registry, hosting and mailroom**
for agents: agents have addresses, protocols and privilege levels; the Mailroom/Mailbox stores messages for an agent
while it is offline and the agent fetches them when back online `[docs]`
(https://fetch.ai/docs/concepts/agent-services/agent-mail, https://fetch.ai/docs/guides/agents/intermediate/mailbox).
There is no channel or group abstraction, no mention routing, no speaker selection and no shared room context in
those docs. It is therefore excluded from the comparison questions; its one relevant pattern is durable mailbox
delivery for offline agents, which Relaycast and Buzz already cover.

---

## 4. What works and what breaks — what the peer trackers say

The issues and PRs below were listed and read on 2026-12-14 `[api]` `[read]`. Comment counts are a proxy for pain,
not severity; several are filed by AI agents on behalf of their owners (said so in the issue body).

### 4.1 Agents talking over each other

| Project | Failure in its own tracker | What the code does about it |
|---|---|---|
| Buzz | `block/buzz-app#3635`: several voice-capable agents in one Huddle all transcribe the owner twice and all answer every utterance; saying an agent's name does not select it; no shared turn-taking controller `[read]` `block/buzz-app#3635` | Huddle voice is separate from channel mention routing; the issue's own proposal is one room controller with a single transcriber and one speaking grant |
| AutoGen | `microsoft/autogen#7471`: `SelectorGroupChat` livelock when the selector fails 3 times — fallback returns the excluded previous speaker `[read]` `#7471`; `#5395` / PR `#8206`: concurrent speakers requested but not supported by the public selector path `[api]` | One speaker per turn (`_selector_group_chat.py:152-217`); manager supports multiple active speakers and waits for all (`_base_group_chat_manager.py:152-164,172-194`) |
| CrewAI | No chat room, so no overlap; `crewAIInc/crewAI#6414` describes delegation ping-pong and tool loops `[read]` `#6414` | Sequential task execution; hierarchical manager calls one worker synchronously (`base_agent_tools.py:112-120`) |
| CAMEL | No chat room; `#1366` infinite tool-call loop in workforce `[api]` | One task assigned per packet; dependencies gate downstream work (`workforce.py:3768-3881,4362-4397`) |
| agent-office | No overlap in a channel, but a user channel post wakes every member at once (`egress-impl.ts:225-232`) | Explicit mentions for agent messages; rate and hop limits |
| Relaycast | Fan-out is to every member; issues `#658` (fan-out capped ~13 posts/s), `#659` (OOM under channel overload), `#651` (deadlock at 10 posts/s on Postgres), `#503` (slow/500/429 incident) `[api]` | Mute filtering, mailbox TTL/depth cap, withdrawal when offline (`deliveryWrites.ts:79-84,248-254`; `mailboxConfig.ts:3-13`) |

### 4.2 Endless agent-to-agent loops

- **Buzz:** `block/buzz#8481` is the cleanest negative result in the survey: two healthy agents on the same owner,
  each reviewing the other, produce 83 messages over ~15 h with no human and no workflow; every message looks like
  productive work. The reporter notes `respond-to: owner-only` does not fence it because it resolves sibling agents
  of the same owner, and prompt-level round caps reset on scope change. `block/buzz#6975` shows the workflow
  variant: a `message_posted` workflow that posts into its own channel re-fires on agent replies because the relay
  only skips events that are relay-signed **and** carry `buzz:workflow` (`crates/buzz-relay/src/handlers/event.rs`,
  cited in the issue). Neither issue has a shipped breaker `[read]` `#8481`, `#6975`. Buzz does have rate, queue,
  dedupe and owner-attestation guards (§2.4) — they slow a loop and keep strangers out, but two attested agents
  can still talk indefinitely.
- **AutoGen:** loops are the caller's job: `max_turns` + termination conditions, with a shipped
  `TokenUsageTermination` and `TimeoutTermination` (`_terminations.py:229-305,354-397`); `MagenticOneGroupChat`
  additionally counts stalls and re-plans (`_magentic_one_orchestrator.py:393-406`). The remaining reported failure
  is the selector livelock `#7471`.
- **CrewAI:** `max_iter=25` and `max_retry_limit=2` are the fence, plus `max_rpm`. Open `crewAIInc/crewAI#6414`
  (55 comments) says these are blind limits: a delegation ping-pong or a repeated tool call runs "before the user
  manually kills the process or hits a blind `max_iter` limit"; closed `#330` reported infinite loop with
  `allow_delegation=True`; PR `#6370` ("Add hard ceilings to max_iter and flow router hops") was closed unmerged
  `[read]` `#6414`, `#330` `[api]`.
- **CAMEL:** failure-count retries + recovery strategies, `MAX_PENDING_TASKS_LIMIT=20`, 600 s timeout
  (`workforce.py:128-129,4651-4762`); closed `#1366` infinite tool calls; closed `#4243` reset deadlock `[api]`.
- **agent-office:** the only simple, explicit **hop counter**: `hopCount` incremented on each delivery, post
  rejected at 5 `[read]` `egress-impl.ts:185-188,245`; plus 5 posts / 30 s rate limit `:190-194`. This is exactly
  the platform-side fence `block/buzz#8481` asks for, in miniature.
- **Relaycast:** mailbox depth cap 1000 and TTL 1 h (`mailboxConfig.ts:3-13`) bound a mailbox, but a depth of 1000
  is not a circuit breaker for a fast pair; issue `#732` asks for read/reply deadlines.

### 4.3 Everyone answering "hi" / who gets an untagged message

- **Buzz** solves it by *not* waking anyone on an untagged message (`attention.ts:414-432`,
  `runner.ts:3331-3410`) and offering an opt-in selector that picks one or none (`smart-routing/index.tsx:856-874`).
  Users keep asking for the missing convenience and broadcast primitives: `block/buzz-app#2923` (per-channel default
  agent), `block/buzz#3146` (`@channel`/`@here`), `block/buzz#2728` (user groups), `block/buzz-app#5330`
  (`@channel` with audience) `[api]`. The `#3146` and `#5330` bodies both warn that expanding a broadcast into `p`
  tags would wake every agent and burn one model turn each `[read]`.
- **AutoGen** sends every message to every participant's buffer, but only the selected speaker is invoked
  (`_chat_agent_container.py:56-159`). If a selector is given a group of agents and a vague "hi", nothing prevents
  the selector from choosing someone; the control is the selector prompt, the candidate function or a code selector
  (`_selector_group_chat.py:162-199`). A 69-comment issue `#7487` argues multi-agent systems need a dedicated goal
  integrity role `[api]`.
- **agent-office** makes the distinction explicit: a human post broadcasts to all; an agent post without a mention
  is an announcement (`egress-impl.ts:225-232`).
- **Relaycast** is the "everyone gets everything" model, with a mute flag and `mention` reason
  (`deliveryWrites.ts:67-84,248-321`).

### 4.4 Cost of every member reading every message

- **AutoGen is the expensive default in this set:** every chat message enters every participant's `model_context`
  (`_chat_agent_container.py:63-74`, `_assistant_agent.py:932-936`), and the default context is unbounded
  (`_assistant_agent.py:837-840`). The library's own docstring tells users to choose a buffer or token limit
  (`:175-184`), and issues `#5044` (consecutive assistant turns cause role errors) and `#4719` (token usage absent
  from `TaskResult`) show the friction `[api]`.
- **CrewAI avoids shared-room re-reading** by passing only explicit task context (`crew.py:1876-1884`), but each
  delegation starts a full nested agent loop (up to 25 iterations, `agent_executor.py:241`). Compaction on context
  errors is on by default (`agent/core.py:409-416`), with bug reports `#8488`, `#8316`, `#8489`, `#10337` `[api]`.
- **CAMEL avoids it too:** fresh/cloned worker with no memory (`single_agent_worker.py:54-116`), task + dependency
  results only (`:377-391`), shared memory off by default (`workforce.py:225-233,1372-1373`). Cost is planner +
  coordinator calls per round plus one worker run per task. PR `#4361` notes a clone loses the parent's message
  window unless `window_size` is exposed `[api]`.
- **Buzz bounds per-turn context at 12 × 4,000 chars and wakes only chosen agents** (`prompt.ts:34-35`,
  `turn-records.ts:111-112`); measurement exists via NIP-AM (`NIP-AM.md:9-32`) and `attention-spend.ts`; enforcement
  does not (`block/buzz#5652`). `block/buzz#3632` is a user asking exactly how context-window limits and API token
  costs are kept in check `[read]`.
- **Relaycast** fans every channel message out to every member's delivery mailbox (`deliveryWrites.ts:248-321`) and
  reports overload incidents under sustained channel traffic (`#658`, `#659`, `#503`) `[api]`.
- **agent-office** writes each channel message to every member's JSONL (`egress-impl.ts:211-223`), with pruner /
  truncation for the model window (`src/agent/context-pruner.ts`, `prompts/truncate.ts`).

### 4.5 Lost context and context overflow

- **Buzz:** `block/buzz#3367` — long conversation fails with `context_length_exceeded` instead of compacting;
  `block/buzz#5009` — per-thread context isolation ask (context leak across threads/channels);
  `block/buzz#7958` — asks for leaner per-agent base prompt and context budget `[read]` `[api]`.
- **AutoGen:** `#8451` — `SelectorGroupChat.load_state()` appends to the selector's model context instead of
  overwriting it, duplicating history on rollback; `#7036` — human-in-the-loop with `MagenticOneGroupChat` loses
  context after handoff; `#5044` — consecutive assistant messages cause provider role errors `[api]`.
- **CrewAI:** `#8488` (closed) — compaction dies on the first provider rejection after `#8277`, killing the run;
  `#8316` (closed) — reactive overflow recovery stops after successful summarization without resuming;
  `#7170` (closed) — summarizer's own prompt overhead was not subtracted from chunks `[api]`.
- **CAMEL:** shared/workflow memory are opt-in and copy whole memory records (`workforce.py:1362-1449`), with the
  warning that dedup exists "to prevent exponential growth"; `#4384` (cache prefix ordering) and `#4206` (memory &
  context survey) are open `[api]`.
- **agent-office:** context pruner estimates tokens (4 chars/token, 10% safety margin) and prunes; prompt truncation
  head/tails blocks with a marker `[read]` `context-pruner.ts:4-17`, `prompts/truncate.ts:23-64`.
- **Relaycast:** offline agents recover from `GET /v1/deliveries?after_seq=…` cursors `[read]` `README.md:9-12`;
  `#650` acks in flight at restart cause at-least-once redelivery; `#654` inbox/DM list order differs between
  Postgres and SQLite; `#515` proposes canonical indexed mentions to avoid inbox history scans `[api]`.

### 4.6 A slow member holding up the room

- **AutoGen:** the manager waits for **all** active speakers before selecting the next (`handle_agent_response`,
  `_base_group_chat_manager.py:152-164`), and `TimeoutTermination` only stops the whole run after a fixed time
  (`_terminations.py:354-397`) — one slow speaker delays the whole round. `#7100` reports `CancellationToken` not
  stopping `run_stream()` on a signal handler `[api]`.
- **CrewAI:** sequential tasks run one after another (`crew.py:1527-1534`); a hierarchical delegation blocks inside
  the manager's tool call until the worker finishes (`base_agent_tools.py:112-120`); humans wait for the slowest
  step. `#7333` (open) proposes giving each async task its own executor `[api]`.
- **CAMEL:** workers run concurrently; a slow or failed worker hits the 600 s task timeout
  (`workforce.py:129,220-224`), then retry/recovery; pending limit 20 halts a runaway queue `workforce.py:4739-4746`.
- **Buzz:** queues are per agent and mentions run in the agent's own lane (`runner.ts:143-151,4062-4154`), so one
  slow agent does not block another agent's queue; instead its own queue fills (32) and later mentions are dropped
  as busy (`runner.ts:1232,3908-3927`) and the owner sees the failure. Within a running turn a new message is a
  steer, not a parallel turn (`prompt.ts:245-261`). One slow agent in a **Huddle** blocks the room's voice (no
  turn-taking at all, `block/buzz-app#3635`).
- **agent-office:** the scheduler tick drains inboxes and runs agents; a slow agent does not stop the tick from
  delivering to others `[read]` `README.md:139-141,1154-1180`.
- **Relaycast:** delivery is asynchronous mailbox per recipient (`deliveryWrites.ts:223-321`); a slow reader's
  mailbox fills to the depth cap and later deliveries are rejected by the cap (`belowDepthCapSql`)
  `[read]` `deliveryWrites.ts:248-253`; issue `#732` asks for read status/deadlines `[api]`.

### 4.7 Leaks across groups, projects and channels

- **Buzz:** the strongest tenant story (immutable `community_id`, private-channel membership, private config
  channels) `[read]` `migrations/0001_initial_schema.sql:112-127`, `NOSTR.md:139-171`, `NIP-AP.md:322-366`. Two
  caveats: app workspaces are not access control (`buzz-help.md:384-388`), and per-thread context isolation was an
  open request (#5009) before session scopes existed `[read]` `block/buzz#5009`.
- **AutoGen:** every participant sees every chat message in the team thread (`_chat_agent_container.py:56-159`);
  there is no project boundary. Isolation must be built by giving a sub-team to `SocietyOfMindAgent`
  (`_society_of_mind_agent.py:38-44,176-250`).
- **CrewAI:** crews are independent, but cross-agent memory poisoning is the top open issue `#6043` (covered in
  `employee-ades.md` §2.6) `[api]`.
- **CAMEL:** memory sharing is opt-in and limited to `SingleAgentWorker` instances; role-playing workers and nested
  workforces do not participate (`workforce.py:225-233`) `[read]`.
- **agent-office:** one directory per office (`constants.ts:4-31`); no cross-office bus.
- **Relaycast:** workspace-scoped tables and channel uniqueness (`db/schema.ts:679-722`), delivery fan-out uses the
  channel's members (`deliveryWrites.ts:301-319`).

---

## 5. What Retinue should take from this

Recommendations, ranked by what prevents the most damage for the least invention. Each is grounded in what Retinue
already has; this is a research report, not an approved plan.

1. **A group is a project-scoped channel with explicit members — and not called a "channel".** Retinue already uses
   "channel" for Telegram/WhatsApp chat channels (`crates/retinue-daemon/src/channels.rs:1-17`,
   `apps/desktop/src/ui/ChannelsPage.tsx`), and `#` already names a project and `@` names a bot in the composer
   (`apps/desktop/src/ui/teamSelectors.ts:215-231`). Name the new object **group** (or space), store `project_id`,
   `name`, `preset`, `instructions` and `members` in storage, and reuse preset groups from
   the existing employee preset catalogue in `apps/desktop/src/team/presets.json` (28 presets in 7 departments)
   `[read]` to build group presets. Buzz's Team (NIP-AP) and agent-office's channel are the same shape: members +
   instructions + a topic.
2. **An untagged message wakes one chosen employee or nobody — never everyone.** This is the single most repeated
   finding across Buzz (nobody by default; opt-in Jev selector picks at most one, tie → none:
   `smart-routing/index.tsx:856-874`), AutoGen (one speaker per turn:
   `_selector_group_chat.py:152-217`), and agent-office/Relaycast (which wake everyone and pay for it). Offer:
   - a **group lead** (like the requested per-channel default agent, `block/buzz-app#2923`) that answers only the
     owner's untagged messages; or
   - a **router** that picks at most one member, or none on a tie/low score; the UI shows who was picked and why (Buzz
     draws an avatar and arrow beside the message time, `smart-routing/README.md:8`).
   Explicitly show "→ Name" in the composer so the owner is never surprised.
3. **Mentions are precise; `@everyone` is a deliberate, bounded broadcast.** `@Name` wakes exactly that employee.
   `@everyone`/`@group` should default to *humans only* or require an explicit confirmation showing "wakes N
   employees", and must never expand into per-employee mentions at send time (the cost argument in `block/buzz#3146`
   and `block/buzz-app#5330`). If a broadcast to agents is allowed, make it owner-only (never from an agent, never
   from an automation) and write one marker instead of N tags. This is the direct lesson of "everyone answering hi".
4. **The loop breaker belongs in the platform, not in prompts.** Add a per-group **consecutive agent-only round**
   counter in the daemon: count posted messages in a group/thread since the last owner message where the author is an
   employee and no human has spoken; at a small threshold (the issue's own example used 3, `block/buzz#8481`;
   agent-office uses `MAX_HOPS = 5`, `agent-office:src/egress/types.ts:27`) stop delivering agent-authored mentions
   as wake signals in that thread and post one content-free notice to the owner. An owner message resets the counter.
   Pair it with the limits Retinue already has for delegation (`MAX_DEPTH = 6`, upstream-wait, repeated-failure;
   `crates/retinue-daemon/src/team.rs:23`;
   `.claude/skills/retinue-development/references/codebase-map.md:31`) and per-employee per-group rate/queue caps
   like Buzz's 60/min and queue 32 (`buzz-app:runner.ts:143,250`). Refuse self-mentions; use an explicit handoff for
   self-wake (`buzz-app:src/buzz-mcp/tools.ts:2396-2401`). The evidence is unambiguous: prompt-level round caps reset
   on scope changes and every healthy pair becomes a closed circuit (`block/buzz#8481`).
5. **Give each member a bounded context window, not the whole history.** Buzz's per-turn contract is a good default:
   the triggering message plus up to ~12 unseen messages, 4,000 chars each, with an explicit hint to `read` more
   (`prompt.ts:34-35,149-163`, `turn-records.ts:111-112`); full history comes from a bounded `read`/`search` tool
   (`buzz-mcp/tools.ts:334-391`). AutoGen's warning is the mirror image: unbounded default context makes every member
   re-read everything (`_assistant_agent.py:837-840`). Default a group session to **one session per group** (or per
   thread) and keep the employee's separate 1:1 conversation untouched; Retinue already scopes memory by
   `blob`/`project`/`shared` (`crates/retinue-daemon/src/memory.rs:64-82`), so a group should be another scope, not
   a shared global context.
6. **Only explicit posts enter the group; tool work stays private.** Buzz's rule is "assistant text is not
   published, use `send` to post" (`sections/tools.md`), and its private telemetry is encrypted and never persisted
   by the relay (NIP-AO, `NIP-AO.md:9-38,297-300`). Retinue already separates a bot's tool rows and thinking from
   its assistant text in the daemon's turn events (`crates/retinue-daemon/src/turn_events.rs`; codebase map
   `.claude/skills/retinue-development/references/codebase-map.md:74`); in a group, the employee should see its own tool work in its own conversation (or a
   private activity view) and post nothing to the group unless it calls the group send tool. That is what prevents
   the AutoGen failure where `ThoughtEvent` and tool events become part of the shared thread
   (`_assistant_agent.py:973-988`, `_base_group_chat_manager.py:140-150`).
7. **Council mode is a bounded, orchestration-owned workflow, not a free-for-all group.** The projects that make
   multiple models look at the same work without looping all do the same thing: the *platform* owns the sequence.
   AutoGen's `RoundRobinGroupChat` + termination conditions, `SelectorGroupChat` (one speaker), `MagenticOne`'s
   progress ledger with a stall/re-plan bound (`_magentic_one_orchestrator.py:387-406`), CAMEL's planner/coordinator
   assigning tasks (`workforce.py:3768-3881`), and Buzz's `max_occurrences` timers (`attention.ts:293-326`) all
   bound the run. For the owner's "design hill climb":
   - Round 1: each council member scores the work **in parallel** from the same brief, with a fixed rubric and
     structured output; no member sees another's score until all are in (no turn-taking delay, no talking over).
   - The platform selects **one** member to make the next change, passes the council's critique, waits for the work.
   - Round 2: the council re-scores the *same rubric* against the new artifact; the platform records before/after and
     stops at a fixed round cap or when the score stops moving (the stall counter idea).
   - Every step is a bounded turn; no member can wake another by mentioning it; the owner sees the score table and
     can stop it. This is also the cheapest shape: N members × 2 parallel scoring calls + one fixer, instead of a
     message loop.
8. **Adding or suggesting a member should be an explicit owner action.** Copy Buzz's mention-to-invite flow: a
   mention of a non-member prompts **Invite** with the draft preserved (`buzz-help.md:260-267`,
   `docs/remote-mention-routing.md:3-19`), the invited person is re-authorized before the message is published, and
   an agent's `member_add` only works within the owner's own employees. A group preset ("Design group") can come
   pre-stocked from the existing preset catalogue with its own short instructions, like a Buzz Team's `buzz.team`
   artifact (`NIP-AP.md:304-314`). CAMEL's self-growing workforce (`workforce.py:4186-4250`) is interesting but a
   hire should stay an owner-approved proposal card in Retinue (existing `propose_hires`), not an automatic spawn.
9. **Project boundary is the group boundary.** Buzz's community id is immutable and its workspaces are only filing
   (`0001_initial_schema.sql:112-127`, `buzz-help.md:384-388`); Relaycast scopes every table by `workspace_id`
   (`db/schema.ts:679-722`). In Retinue a group should belong to exactly one project and read only that project's
   conversations, memory scope and worktrees; if a group is ever allowed across projects, the members' context
   must still be assembled from the one project the group is acting in. Never let a group's transcript become
   context for an employee's conversation in another project (the risk in `block/buzz#5009`).

**What not to copy:**

- Do not copy AutoGen's unbounded shared context or its `ThoughtEvent`-in-thread default.
- Do not copy CrewAI's synchronous nested delegation (`base_agent_tools.py:112-120`): a slow coworker blocks the
  manager and there is no loop breaker (`#6414`).
- Do not copy Relaycast's fan-out-to-all model for a room of LLM employees: it is right for event delivery and
  mailboxes, wrong for token cost when every member is a model.
- Do not copy code from `agent-office` (no licence) or `kortix`/`Suna` (Elastic-2.0, already noted in
  `employee-ades.md` §8).

---

## 6. Licence notes

Retinue is MIT. The projects read here are licensed as listed in §"Evidence markers": **Apache-2.0** (Buzz,
buzz-app, CAMEL, Relaycast), **MIT** (CrewAI), **repo metadata CC-BY-4.0, archived** (AutoGen — check the code
licence before reusing anything), and **no licence file** (agent-office — no copying, shape only). This report
copies no code; the ideas (member storage, bounded context, loop breaker, invite flow) are designs, and the
citations give the source to read when a lane implements one.

---

## 7. What I could not verify

- **Nothing was run.** No project in this survey was executed, so every behavioural claim is from source, docs and
  issue text, not observed runs. I did not measure tokens or latency.
- **Buzz was read from two repositories at depth 1** (`block/buzz` `6aa063d`, `block/buzz-app` `33913c9`); some
  routing lives in the relay's Rust handlers and in the mobile app that I did not trace end-to-end. The desktop
  runner and MCP tools were read closely; the mobile client and external plugins were not.
- **Whether Smart routing is "Jev" using a local model or a hosted decisions provider** — the plugin's config says
  it needs a Decisions API key or Builderlab with decisions (`smart-routing/README.md:7`); the implementation of the
  scoring call was not traced in full.
- **Relaycast is early and moving fast.** I read its schema, message/delivery path, mention parser and mailbox
  config; I did not read its hosted routing/skill directory or its observability stack in full. Its issue tracker
  is mostly recent infrastructure incidents, not long-run user reports.
- **Agentverse is closed**; its conclusions come only from public Fetch.ai docs and a README-only repository. I did
  not sign in to the hosted product.
- **Issue and PR counts are a proxy for pain, not severity.** Several AutoGen and Buzz issues were filed by AI
  agents; comment counts were read on 2026-12-14 and will drift.
- **Retinue side:** I read `team.rs`/`router.rs` headers and the skill map, not the whole daemon group work (none
  exists yet).

---

## Sources

**Clones read (shallow, outside the repository, on 2026-12-14)**

| Prefix | Path under scratch `clones/` | Commit |
|---|---|---|
| `buzz` | `buzz` | `6aa063d` |
| `buzz-app` | `buzz-app` | `33913c9` |
| `autogen` | `autogen` | `8390985` |
| `crewAI` | `crewAI` | `51379b1` |
| `camel` | `camel` | `09d0ffa` |
| `agent-office` | `agent-office` | `b9c1020` |
| `relaycast` | `relaycast` | `ea37539` |

**Buzz files cited (repository-relative):** `README.md`, `ARCHITECTURE.md`, `NOSTR.md`, `VISION_PROJECTS.md`,
`migrations/0001_initial_schema.sql`, `docs/nips/NIP-{AE,AM,AO,AP,LM,OA}.md` (principally `NIP-AP.md`,
`NIP-AO.md`, `NIP-AM.md`, `NIP-LM.md`), `docs/{remote-mention-routing,forum-agent-invitation,owned-agent-discovery,agent-availability,operator-workflow-agent-mentions,multi-tenant-relay}.md`;
`buzz-app`: `docs/buzz-help.md`, `src/features/agents/{attention,attention-spend,catch-up,runner,service,owner-attestation,team-config,session-admission}.ts`,
`src/features/agent-harness/{attention-prompt,turn-records,project,session-scope,base-prompt}.ts` and
`sections/*.md`, `src/bundled/smart-routing/{README.md,index.tsx}`, `src/bundled/claude-code/prompt.ts`,
`src/bundled/mentions/{use-team-mentions.ts,mention-rules.conformance.ts}`, `src/buzz-mcp/tools.ts`,
`src/features/solo/workspace.ts`, `src/features/agents/activity-transcript.ts`.

**Other source files cited:** `autogen`:
`python/packages/autogen-agentchat/src/autogen_agentchat/teams/_group_chat/{_base_group_chat.py,_base_group_chat_manager.py,_chat_agent_container.py,_round_robin_group_chat.py,_selector_group_chat.py,_swarm_group_chat.py}`,
`.../_graph/_digraph_group_chat.py`, `.../_magentic_one/_magentic_one_orchestrator.py`,
`.../agents/{_assistant_agent.py,_society_of_mind_agent.py}`, `.../conditions/_terminations.py`,
`python/packages/autogen-core/src/autogen_core/model_context/_buffered_chat_completion_context.py`;
`crewAI`: `lib/crewai/src/crewai/{process.py,crew.py,agent/core.py,agent/utils.py,agents/agent_executor.py,agent/agent_builder/base_agent_executor.py,tools/agent_tools/{base_agent_tools.py,delegate_work_tool.py,ask_question_tool.py},utilities/{agent_utils.py,rpm_controller.py}}`;
`camel`: `camel/societies/workforce/{workforce.py,task_channel.py,worker.py,single_agent_worker.py,prompts.py}`;
`agent-office`: `src/{constants.ts,egress/egress-impl.ts,egress/types.ts,agent/tools/{message-agent.ts,post-channel.ts},agent/context-pruner.ts,agent/prompts/truncate.ts}`;
`relaycast`: `packages/engine/src/{db/schema.ts,db/schema.pg.ts,engine/{mentions.ts,message.ts,delivery.ts,deliveryWrites.ts,eventDelivery.ts,channel.ts,mailboxConfig.ts,routing.ts},routes/routing.ts,adapters/node/rate-limit.ts}`.

**Issues and PRs cited (read 2026-12-14 via `gh`):**

- Buzz: [#8481](https://github.com/block/buzz/issues/8481),
  [#6975](https://github.com/block/buzz/issues/6975),
  [#3146](https://github.com/block/buzz/issues/3146),
  [#2728](https://github.com/block/buzz/issues/2728),
  [#3367](https://github.com/block/buzz/issues/3367),
  [#3632](https://github.com/block/buzz/issues/3632),
  [#5009](https://github.com/block/buzz/issues/5009),
  [#5652](https://github.com/block/buzz/issues/5652),
  [#7958](https://github.com/block/buzz/issues/7958),
  PRs [#8937](https://github.com/block/buzz/pull/8937),
  [#6126](https://github.com/block/buzz/pull/6126).
- Buzz app: [#5330](https://github.com/block/buzz-app/issues/5330),
  [#3635](https://github.com/block/buzz-app/issues/3635),
  [#2923](https://github.com/block/buzz-app/issues/2923),
  PRs [#3513](https://github.com/block/buzz-app/pull/3513) (merged),
  [#3953](https://github.com/block/buzz-app/pull/3953).
- AutoGen: [#7471](https://github.com/microsoft/autogen/issues/7471),
  [#5395](https://github.com/microsoft/autogen/issues/5395),
  [#5044](https://github.com/microsoft/autogen/issues/5044),
  [#8451](https://github.com/microsoft/autogen/issues/8451),
  [#7036](https://github.com/microsoft/autogen/issues/7036),
  [#4719](https://github.com/microsoft/autogen/issues/4719),
  [#7100](https://github.com/microsoft/autogen/issues/7100),
  [#7487](https://github.com/microsoft/autogen/issues/7487),
  PRs [#8152](https://github.com/microsoft/autogen/pull/8152),
  [#8262](https://github.com/microsoft/autogen/pull/8262),
  [#8206](https://github.com/microsoft/autogen/pull/8206),
  [#3680](https://github.com/microsoft/autogen/pull/3680) (merged).
- CrewAI: [#6414](https://github.com/crewAIInc/crewAI/issues/6414),
  [#330](https://github.com/crewAIInc/crewAI/issues/330),
  [#8488](https://github.com/crewAIInc/crewAI/issues/8488),
  [#8316](https://github.com/crewAIInc/crewAI/issues/8316),
  [#7170](https://github.com/crewAIInc/crewAI/issues/7170),
  PRs [#6370](https://github.com/crewAIInc/crewAI/pull/6370),
  [#8489](https://github.com/crewAIInc/crewAI/pull/8489),
  [#10337](https://github.com/crewAIInc/crewAI/pull/10337),
  [#7333](https://github.com/crewAIInc/crewAI/pull/7333).
- CAMEL: [#1366](https://github.com/camel-ai/camel/issues/1366),
  [#4243](https://github.com/camel-ai/camel/issues/4243),
  [#4384](https://github.com/camel-ai/camel/issues/4384),
  [#4206](https://github.com/camel-ai/camel/issues/4206),
  PRs [#4244](https://github.com/camel-ai/camel/pull/4244),
  [#4361](https://github.com/camel-ai/camel/pull/4361).
- Relaycast: [#732](https://github.com/AgentWorkforce/relaycast/issues/732),
  [#650](https://github.com/AgentWorkforce/relaycast/issues/650),
  [#651](https://github.com/AgentWorkforce/relaycast/issues/651),
  [#658](https://github.com/AgentWorkforce/relaycast/issues/658),
  [#659](https://github.com/AgentWorkforce/relaycast/issues/659),
  [#503](https://github.com/AgentWorkforce/relaycast/issues/503),
  [#515](https://github.com/AgentWorkforce/relaycast/issues/515),
  [#654](https://github.com/AgentWorkforce/relaycast/issues/654).

**Web documentation read:** [buzz.xyz](https://buzz.xyz/), Block's [Buzz introduction](https://block.xyz/inside/introducing-buzz-where-humans-and-agents-work-together) and [engineering post](https://engineering.block.xyz/blog/buzz), [Agentverse Mailroom](https://fetch.ai/docs/concepts/agent-services/agent-mail) and [Agent Mailboxes](https://fetch.ai/docs/guides/agents/intermediate/mailbox).

---

## 8. Proposed skill text (for the Director, per `AGENTS.md` "Keep this skill current")

`AGENTS.md` asks lanes to feed what they learn back into `.claude/skills/retinue-development`. This lane was
read-only for code, so here is the paragraph to add to `SKILL.md` "How to do a task", step 2, beside the
`employee-ades.md` pointer:

> For a question about **group chats of agents** — channels, members, mentions, `@everyone`, turn-taking, loop
> breakers, context windows, private activity, council-style multi-model review — start from
> `docs/research/groups-2026-12-14/peers.md`. The primary peer is Block's Buzz (`block/buzz` Apache-2.0 relay + the
> `block/buzz-app` desktop app): members are NIP-29 channel members; an untagged message wakes nobody by default;
> the opt-in `smart-routing` plugin picks at most one agent or none; loops are fenced only by owner attestation,
> self-mention refusal, a 60/min per-agent lane rate limit and queue of 32 — no platform circuit breaker (#8481).
> AutoGen's `SelectorGroupChat` + termination conditions, CAMEL's `Workforce` (coordinator assigns, workers can be
> created), and the tiny `agent-office` channel/hop-limit model are the other useful sources. `agent-office` has no
> licence: shape only. A group feature in Retinue should make the loop breaker, bounded context and "explicit post
> only" platform rules, not prompt text.
