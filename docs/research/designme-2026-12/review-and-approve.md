# Group: Review and approve

Five components for the moments a person checks, steers or signs off. Two of them are the best fit in the whole set; the other three need either a new RPC or a new piece of artwork.

Read with [README.md](README.md). Ratings: **ready**, **partial**, **mock-only**.

| Component | Rating | Replaces / joins |
| --- | --- | --- |
| Plan review | **partial** (no step editing) | `TurnPlan.tsx` + the plan-mode card |
| Permission gate | **ready** | `ApprovalCard.tsx` (main and companion) |
| Decision prompt | **ready** | question cards from `ask_user` |
| Action cards | **partial** (`picture` needs artwork) | `NeedsYou` rows, task board |
| Inline text diff | **partial** (file level, not hunk) | `ChangesView.tsx` |

## The approval family, in one paragraph

Every "review and approve" surface in Retinue is a `PermissionRequest` (`apps/desktop/src/types.ts:406-422`):

```
{ id, sessionId, runtimeId, title, description, tool, command, choices,
  kind: 'question' | 'proposal' | ..., questions, proposal,
  rememberable, rememberLabel }
```

It is answered by `permission.reply {permissionId, choice, remember?, rememberScope?}` (`docs/ipc-contract.md:139`), where `choice` is an **opaque provider option id** that must come back from that same card. It can expire (`router.rs:47` emits `permission.resolved` with `choice:"expired"`), and it can be auto-resolved by policy, which is recorded as `permission.auto_resolved {permissionId, sessionId, mode, decision, category, summary}` (`docs/ipc-contract.md:551`). The bell that lists them today is `NeedsYou.tsx:22-41`; the card that answers them is `ApprovalCard.tsx`.

That single record is why Permission gate and Decision prompt are "ready": both are renderings of it.

## 1. Plan review — PARTIAL

**Props.** `title`, `steps?: PlanReviewStep[]` `{id, text, skipped?, edited?, state?: 'run'|'retry'|'done', detail?}`, `onStepsChange?`, `phase?: 'review'|'running'|'done'`, `onApprove?`, `onRequestChanges?`, `onStop?`, `onSeeChanges?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `steps[]` | the plan | `apps/desktop/src/types.ts:326-333`; `pending \| in_progress \| completed` → `'' \| 'run' \| 'done'` (`TurnPlan.tsx:21-22` already normalises the provider variants) |
| `detail` | the step's own line | plan items carry `text` only today; the tool row a step maps to can supply a short detail (`doingNow.ts:15-29`) |
| `phase` | turn state | `working` → `running`; completed → `done` (`docs/ipc-contract.md:582`) |
| `onApprove` | the plan-mode permission card | plan mode is a per-conversation pin (`types.ts:344`); exiting it arrives as an ordinary permission request whose choices include approve |
| `onStop` | cancel | `docs/ipc-contract.md:137` (`session.cancel`) |
| `onSeeChanges` | the review screen | `ChangesView.tsx:1-21`, `session.git.diff` scopes (`docs/ipc-contract.md:452`) |

**Gap.** `onStepsChange` / `edited` / `skipped` have no RPC: the daemon never accepts an edited plan (`crates/retinue-daemon/src/plan.rs:9-16` is explicit that the list is always the bot's own). So the "review" phase cannot edit steps; it could only skip or reorder locally, which would be a lie the next turn overwrites.

**Fabrication trap.** `onRequestChanges` has no provider path. Sending a message saying "change the plan" is honest; showing a button that rewrites the steps is not.

**Where.** The turn's plan card (`TurnPlan.tsx`) plus, in plan mode, the approval moment.

**Value / effort / risk.** Medium-high value, M effort, M risk. Ship the `running` and `done` phases (which are pure rendering of the plan) and leave the review phase read-only with an "Ask for a change" action that sends a prompt.

## 2. Permission gate — READY

**Props.** `title`, `subtitle?`, `icon?`, `scopes: PermissionScope[]` `{key, label, detail?, risk?, riskDetail?}`, `value?`, `durations?`, `durationDetails?`, `duration?`, `status?: 'asking'|'allowed'|'declined'`, `onAllow(keys, duration)`, `onDecline`, `onRevoke?`, `onUndo?`, `allowedTitle?`, `allowedDetail?`, `working?`, `followUp?`, `declineLabel?`, `declinedTitle?`, `declinedDetail?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `title` | `permission.title` | `types.ts:410` |
| `subtitle` | `permission.description` | `types.ts:411` |
| `scopes[]` | the allow-side `choices` | `types.ts:414`; labels via `permissionChoiceLabel` (`apps/desktop/src/ui/permissionChoices.ts`), `detail` = `command` or `tool` |
| `risk` | the daemon's risk word | `docs/ipc-contract.md:533` (`"risk":"unknown"` on the permission DTO) |
| `durations` | This task / This project / Always | `permission.reply` takes `remember` and `rememberScope: 'project' \| 'bot'` (`ipc-contract.md:139`); the card today offers exactly these (`ApprovalCard.tsx:39-44`) |
| `status` | the resolution | `permission.resolved` (`ipc-contract.md:584`), `expired` handled at `router.rs:47` |
| `onAllow`, `onDecline` | `permission.reply` | `ipc-contract.md:139` |
| `working` | the turn continues after allow | the next tool row / `message.delta` of the same turn |
| `allowedDetail` | what it did next | the same "what the agent is doing" mapper (`doingNow.ts:32-39`) |
| `followUp` | a second ask in one turn | a second `permission.requested` for the same `turnId` |
| `onUndo` / `onRevoke` | revoke an allow | `permission.rules.delete` (`router.rs:898-904`), rule list at `:875` |

**Gap.** Only `durationDetails` ("Until midnight") is missing, because there is no time-boxed grant: durations are task, project and always. `onRevoke` after the fact is a rule deletion, which is the honest equivalent.

**Fabrication trap.** None, if the choices are passed through verbatim. The one thing to preserve: `remember` is only offered when the daemon says `rememberable` **and** the chosen option is an allow (`ApprovalCard.tsx:40`), and `rememberScope` is refused for anything else (`ipc-contract.md:139`).

**One structural catch.** The gate needs one button for allow and one for decline, but `choice` is opaque and `isNegativePermissionChoice` deliberately returns false always (`apps/desktop/src/ui/permissionChoices.ts:1-5`) while `permissionChoiceLabel` maps known ids to words (`:7-21`). The only allow/deny split today is a word heuristic over the choice ids (`ApprovalCard.tsx:16-22`). Keep that heuristic, or extend the permission DTO with an explicit `allow: boolean` per choice; do not guess harder.

**Where.** Replaces `ApprovalCard.tsx` in the conversation and its `variant="companion"` in the floating companion, and the consent cards on the owner's computer and in the vault (same record, different copy).

**Value / effort / risk.** Highest value, M effort, M risk. Three behaviours must survive: the expiry countdown (`ApprovalCard.tsx:8-14`), Enter/Escape (`:78-87`), and the fact that a resolution is only shown as done once the **provider acknowledges** it (`ipc-contract.md:139`: "the provider adapter must receive and acknowledge it before Retinue marks it resolved"). Do not optimistically flip to "Allowed"; show `working` until the daemon says so.

## 3. Decision prompt — READY

**Props.** `questions: DecisionQuestion[]` `{question, label, options: DecisionOption[]}`, `answers?`, `onAnswersChange?`, `onComplete?`, `skippedLabel?`, `startLabel?`, `started?`, `startedLabel?`.

**Real source.** `permission.questions` is a `UserQuestion[]` (`types.ts:416`) with `{id, header, question, options: [{label, description?}], multiSelect?, allowOther?}` (`types.ts:293-300`). Several questions arrive on one card (`crates/retinue-daemon/src/questions.rs:84-120` defines the schema, `:227-252` normalises them). The answer path is documented at `questions.rs:1-9`: the tool persists a question card, returns at once, and the owner's answer travels back as the agent's next prompt through the durable queue (`session.queue.add`, `ipc-contract.md:106`). `startLabel`/`started` are the "the agent got going" line, real from the next turn.

**Gap.** `DecisionOption` has no `description` in the component's type; our questions carry one. Either the option label absorbs it or we extend the component (we own the source).

**Where.** The question card, which today renders as a generic approval card with choice buttons; the CEO's `ask_user` and the Manager's proposals use it.

**Value / effort / risk.** High value (the CEO asks all day), S effort, L risk. Ship in the same PR as Permission gate: same record, same reply, one review.

## 4. Action cards — PARTIAL

**Props.** `cards?: ActionCard[]` `{id, title, detail, action, onAction?, picture: ActionCardPicture}`.

**Real source.** `title` and `detail` are a task's title and its "why" (`BoardTask` at `types.ts:796-838`, `TaskState` at `:790`); `action` is the task's next move (`task.review` decisions at `docs/ipc-contract.md:300`, or "open the conversation"). A proposal card supplies the same (`ProposalCard`, `types.ts:434-438`). The set of "what is waiting" already exists as `needsYouItems` (`NeedsYou.tsx:22-41`) and as tasks in `needs_you`/`awaiting_review`.

**Gap.** `picture` is **required**: a small illustration of what the card opens. Retinue has task images (`BoardTaskImage`, `types.ts:792`) and project icons (`ProjectIcon.tsx`), not a per-card picture. Three honest options: the task's first staged image, the project icon, or one of designme's own abstract drawings with no claim to be a preview.

**Fabrication trap.** A "small picture of what it opens" that is neither the task's image nor the project's icon is decoration pretending to be a preview.

**Where.** The bell panel (as a card grid instead of rows), or the Tasks board header.

**Value / effort / risk.** Medium value, M effort, M risk (the picture decision). After the gate.

## 5. Inline text diff — PARTIAL

**Props.** `title`, `parts: TextPart[]` where `TextPart = string | {key, from, to, note?}`, `decisions?: Record<key, 'accepted'|'rejected'>`, `onDecisionsChange`, `doneLabel?`, `labels?`.

**Real source.** Retinue has real diffs, but a different granularity: `session.repository` lists changed files with `change`, and `session.git.diff` returns each file's unified diff for one of four scopes (`docs/ipc-contract.md:452`), rendered by `DiffBody.tsx` inside `ChangesView.tsx:1-21`. Accept/reject exists per **file**: `session.git.stage`, `session.git.revert`, `session.git.revertUndo` (`crates/retinue-daemon/src/router.rs:641-646`).

**Gap.** Two:
1. `parts` is "copy in order, with the edits between plain strings". A unified diff is not that; converting it means parsing hunks into from/to pairs, which `diffParser.ts` already partly does for display.
2. `decisions` are per edit key, and there is no per-hunk apply RPC. Stage/revert works on a whole file. So accepting one edit of five in one file cannot be honoured.

**Fabrication trap.** A per-edit Accept that stages the whole file is wrong in the most expensive way: it commits changes the owner rejected. If we build this, either accept at file level (honest, coarse) or add a per-hunk apply to the daemon (a real change: `git apply` a subset patch, refuse if the file moved).

**Where.** The review screen, replacing the two-column diff view for prose-like changes (docs, copy). Code changes stay with `DiffBody`, which shows line numbers and full context.

**Value / effort / risk.** Medium value (prose editing is rare in a coding app), M-L effort, M risk. Last in this group.
