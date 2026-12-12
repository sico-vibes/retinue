# Group: Conversation

Seven components for asking, answering and replying. This is the highest-traffic surface in the app and, disappointingly, the group with the most fabricated-field traps: the components assume a retrieval-shaped agent (numbered sources, per-answer ratings, versions), and Retinue runs coding agents that stream text and run tools.

Read with [README.md](README.md). Ratings: **ready**, **partial**, **mock-only**.

| Component | Rating | One line |
| --- | --- | --- |
| Live answer | **partial, wrong shape** | Text streams fine; `sources` and `thoughtFor` have no source, and the chat is not a Q&A list. |
| Composer | **ready data, high risk** | Every control maps to a real setting; replacing 43 KB of composer CSS is the risk. |
| Answer action bar | **partial** | Copy and thumbs are real; `versions` and read-aloud are not. |
| Response versions | **partial** | No version store; regenerating appends a turn rather than a version. |
| Model picker | **partial** | Models, effort, tiers and price are real; `speed`/`quality` 1 to 5 would be invented. |
| Attachment tray | **ready** | `ComposerAttachment` with loading/error/ready already exists. |
| Feedback sheet | **partial** | Thumbs persist; reasons and a comment have no field. |

## 1. Live answer — PARTIAL, wrong shape

**Props.** `turns: AnswerTurn[]` where each turn is `{key?, question?, state: 'waiting'|'thinking'|'answering'|'done', text?, thoughts?: string[], thoughtFor?: number, sources?: AnswerSource[]}`; plus `followUps?`, `onFollowUp?`, `onRetry?`, `onRate?`, `onCopy?`, `onSourceClick?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `turns[]` | messages grouped by turn | `apps/desktop/src/types.ts:302-318` (`ChatMessage` with `turnId`, `role`, `content`), `types.ts:333` (`SessionTurn`) |
| `state` | session state + streamed deltas | `docs/ipc-contract.md:582` (session states), `:586` (`message.delta`, coalesced) |
| `text` | message content | `types.ts:305` |
| `thoughts[]` | thinking messages of that turn | `apps/desktop/src/ui/thinking.ts:19-29` (`thoughtsByTurn`) |
| `followUps` | daemon suggestion, one per turn | `apps/desktop/src/ui/sessionSuggestions.ts:7-18` (`session.suggestion.get`), `docs/ipc-contract.md:1098` |
| `onRetry` | re-send the prompt | `session.prompt`, `docs/ipc-contract.md:105` |
| `onRate` | persisted reaction | `message.reaction.toggle`, `crates/retinue-daemon/src/router.rs:429-443` |

**Gap.** `sources: AnswerSource[]` (numbered `[1]`, `[2]` in the text) has no producer. `thoughtFor` has no per-thought timing; the turn has `createdAt`/`completedAt` only. `onCopy` is fine (clipboard), `onSourceClick` has nothing to open.

**Fabrication trap.** The component renders `[1]` in text and resolves it against `sources`. A coding-agent reply has no such mapping. Do not renumber "files the agent read" as citations: a citation claims the sentence came from that passage, and we cannot prove it.

**Where.** It would replace the whole message thread. That is the largest change in this set and the least certain, because the shape (question bubble, answer, numbered sources, follow-ups) is a research-assistant shape, not a coding one.

**Value / effort / risk.** High value if it worked; L effort; H risk. Recommendation: do not adopt as a whole. Take `state` and `thoughts` and put them into Thinking (see [agent-status.md](agent-status.md)), and take `followUps` into the composer footer, because that part is already built.

## 2. Composer — READY DATA, HIGH RISK

**Props (the ones that matter).** `value`/`defaultValue`/`onValueChange`, `onSubmit({text, attachments})`, `busy`, `onStop`, `thread`, `attachments`/`onAttachmentsChange`, `addOptions`/`onAdd`, `contexts`/`context`/`onContextChange`, `modes`/`mode`/`onModeChange`, `tools`, `onDictate`/`dictating`/`dictationSeconds`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `value`, drafts | per-conversation draft store | `apps/desktop/src/ui/draftStore.ts:1-21` |
| `onSubmit` | prompt or durable queue | `docs/ipc-contract.md:105` (`session.prompt`), `:106` (`session.queue.add`) |
| `busy` | session state `working` | `docs/ipc-contract.md:582` |
| `onStop` | cancel | `docs/ipc-contract.md:137` (`session.cancel`) |
| `attachments` | images and files, with status | `apps/desktop/src/ui/ComposerControls.tsx:238-242` (`AttachmentTray`), `types.ts:320-324` |
| `contexts` | projects | `types.ts:236-252`, `session.new` takes `projectId` (`docs/ipc-contract.md:94`) |
| `modes` | approval mode + plan mode | `apps/desktop/src/ui/ComposerControls.tsx:41-57` (`APPROVAL_MODE_COPY`, `sessionApprovalMode`), `types.ts:344` (`planMode`), `:336-345` (`SessionModelLock`) |
| `tools` (context ring) | context used/size | `types.ts:395-399`, rendered today by `ContextWindowIndicator.tsx` |
| `onDictate`, `dictating` | the dictation island | `apps/desktop/src/ui/dictation.ts:4` (`DictationPhase`), `DictationButton.tsx`, `DictationIsland.tsx` |

**Gap.** None in data. `addOptions` defaults to "file, Figma frame, screenshot", which we would replace with image, file and generate-image (`ComposerControls.tsx:194-216`).

**Where.** It would replace the composer shell (`apps/desktop/src/ui/composer.css`, 43 KB) which also carries the slash menu, `#` conversation references, prompt queue, model controls and the send/stop state.

**Value / effort / risk.** High value, L effort, H risk. The component is a drop-in look for a composer we have already solved, with behaviours it does not know about (queue, references, `@` file chips, hold-until-accepted). Recommendation: adopt it **last** in this group, and only as a visual shell around existing handlers, or take one piece (`modes` menu) and leave the rest.

## 3. Answer action bar — PARTIAL

**Props.** `question?`, `versions: AnswerVersion[]`, `version?`, `streaming?`, `onRegenerate?`, `onCopy?`, `onRate?`, `reasons?`, `onReason?`, `status?`, `reading?`/`secondsPerWord`, `bare?`.

**Real source.** Copy: clipboard. Rate: `message.reaction.toggle` (`router.rs:429-443`), which persists the reaction on the message and returns the full set (`{reactions, selected}`). `streaming`: the turn's in-flight delta (`docs/ipc-contract.md:586`). `status`: the quiet line the app already writes ("Waiting for Claude…") from `sessionActivity.ts:1-17`. `question` bubble: the preceding user message.

**Gap.** `versions` — there is no version store. `onRegenerate` — there is no regenerate RPC; the only retry is the automatic one after an overload (`docs/ipc-contract.md:117`, `turn.retry.cancel`). Read-aloud (`reading`, `secondsPerWord`) is text-to-speech; Retinue ships speech-to-text (dictation) only.

**Fabrication trap.** `onRate` with `reasons` ("Wrong numbers", "Too long") would send a structured rating somewhere. There is nowhere: a reaction is an emoji on a message. Keep thumbs; do not build the reason sheet yet.

**Where.** Replaces `MessageActions.tsx` (`apps/desktop/src/ui/MessageActions.tsx:5-12` already lists 👍/👎/❤️/😂/🎉/😮), seen on hover under a reply.

**Value / effort / risk.** Medium value, M effort, L risk. A nice consolidation of hover actions, if we drop `versions` and reading.

## 4. Response versions — PARTIAL

**Props.** `prompt?`, `versions: string[]`, `version?`, `streaming?`, `status?`, `onRegenerate?`, `onCopy?`, `bare?`.

**Real source.** Nothing for `versions`. Consecutive assistant replies to the same prompt are separate turns (each `session.prompt` creates a turn, `docs/ipc-contract.md:105`), so the window could group "answers to this question" by the preceding user message id and present them as versions. That is a UI-only derivation, not a daemon field. `streaming` and `status` are real as above; `onRegenerate` = send the same text again.

**Gap.** No `onVersionChange` persistence: switching version must not pretend the chosen one is canonical, because the daemon has no such notion. `onCopy` fine.

**Where.** The message thread, under one answer.

**Value / effort / risk.** Medium value, M effort, M risk. Only worth it if the owner wants side-by-side alternatives; Retinue already has a real comparison surface, `FanoutCompare.tsx` (fan-out of one prompt to several bots, `session.fanoutId` at `types.ts:386`), which is a stronger feature than flipping versions.

## 5. Model picker — PARTIAL (and the clearest fabrication trap in the set)

**Props.** `models: ModelOption[]` where `ModelOption` requires `speed: number`, `quality: number`, `cost: number` (each 1 to 5); plus `efforts: ThinkingEffort[]`, `value`/`onValueChange`, `suggestion`, `note`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `models[]` | runtime catalog | `apps/desktop/src/executionContract.ts:43-73` (`CatalogModel`, `ModelCatalog`) |
| `efforts` | supported thinking levels | `executionContract.ts:47` (`supportedThinking`), `apps/desktop/src/ui/effortLabels.ts` |
| `cost` (as money) | published per-MTok price, `null` when unknown | `executionContract.ts:58-59` |
| `note` | the picker's own confirmation line | `apps/desktop/src/ui/SessionExecutionControls.tsx:226` (`modelLabel`) |
| change | `session.model.update` / `agent.update` | `SessionExecutionControls.tsx:164-179` |

**Gap.** `speed` and `quality` are 1-to-5 human judgements that no catalog carries. `ModelOption.cost` is also a 1-to-5 relative rating, not a price, so even "cost" is a judgement rather than the published number.

**Fabrication trap — read this twice.** A 1-to-5 quality meter is a claim about model capability. We have no measurement, and the owner forbids presenting an estimate as fact (`AGENTS.md:201`, `docs/reference/invariants.md:37`). Two honest options: (a) drop the meters and show name, provider, context window, price and health (`CatalogModel.health`, `executionContract.ts:60-61`); (b) keep the meter and label it "our opinion", with the owner's approval, once. Option (a) is right for a first pass.

**Where.** Joins `SessionExecutionControls.tsx` (model, thinking, service tier, fast-mode switch), which already warns before a model change loses context (`SessionExecutionControls.tsx:36-79`).

**Value / effort / risk.** Medium value, M effort, **H risk**. The risk is not technical; it is a product rule.

## 6. Attachment tray — READY

**Props.** `files: Attachment[]` (with `status: 'loading'|'error'|'ready'`), `onFiles`, `onRemove`, `title`, `action`, `accept`, `summary`, `dragging`.

**Real source.** `ComposerAttachment` already carries `status` and `error` (`ComposerControls.tsx:238-242`), fed by the daemon's attachment check (`crates/retinue-daemon/src/attachments.rs`, and `session.queue.add` re-validates images at send time, `docs/ipc-contract.md:203`). Remove is local state; `accept` maps to the image/file split the app already makes.

**Gap.** None. `summary` must count only what the provider can actually read (images for some providers, files for others), which the app already gates per runtime (`AttachMenu`, `ComposerControls.tsx:202`).

**Where.** Replaces the chip row in `ComposerControls.tsx`.

**Value / effort / risk.** Medium value, S effort, L risk. The safest component in the group, and a reasonable first visual test of the vendored kit in the composer.

## 7. Feedback sheet — PARTIAL

**Props.** `children` (the answer), `rating`, `onRatingChange`, `open`, `selected` (reasons), `comment`, `onSubmit`, `thanks`, `note`.

**Real source.** `rating` — thumbs up/down persist through `message.reaction.toggle` (`router.rs:429-443`); the window reads them back from `ChatMessage.reactions` (`types.ts:316-317`, "Local user's curated reactions"). `children` is the answer node.

**Gap.** `selected` (reasons) and `comment` have no field on a message, and no RPC to store them. `onSubmit` would need a new method, for example `message.feedback.set {sessionId, messageId, rating, reasons, comment}`; that is a small, honest addition (one JSON blob per message, content-free analytics not required).

**Fabrication trap.** `thanks` defaults to "the agent will remember this". A thumbs-down that changes nothing is a lie unless the bot sees it. If we build this before the storage exists, the thank-you line must not promise learning.

**Where.** Under a reply, beside `MessageActions`.

**Value / effort / risk.** Low value today (the agent cannot see reactions), S effort, L risk. Defer until there is a use for the signal, or until the "the CEO learns from your feedback" loop exists.
