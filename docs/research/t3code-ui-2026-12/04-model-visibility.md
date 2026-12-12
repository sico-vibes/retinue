# 4. Model visibility per provider

T3 Code: `apps/web/src/modelSelection.ts`, `apps/web/src/components/settings/ProviderInstanceCard.tsx`, `ProviderModelsSection.tsx`, `packages/contracts/src/settings.ts`, `packages/shared/src/serverSettings.ts`, `apps/mobile/src/lib/modelOptions.ts`. Retinue: `apps/desktop/src/ui/SessionExecutionControls.tsx`, `modelPreferences.ts`, `AccountsPage.tsx`, `ProvidersPage.tsx`.

---

## The short answer

**Yes — T3 lets you hide models per provider, and also favourite them and set their order.** The preference is saved with the provider instance and shared across connected devices (`ProviderInstanceCard.tsx:1576-1601`). Hidden models disappear from the model picker (`modelSelection.ts:123-135`), except a custom model and the model a conversation already uses.

---

## What T3 does

### The data

Per provider instance:

```ts
providerModelPreferences: {
  [instanceId]: { hiddenModels: string[], modelOrder: string[], favoriteModels?: string[] }
}
```

- The contract is at `packages/contracts/src/settings.ts:395` (`hiddenModels`, default `[]`).
- The reducer that toggles one model is at `packages/shared/src/serverSettings.ts:484-495`: remove the model from the list when shown, push it when hidden, and reset to `{ hiddenModels: [], modelOrder: [] }` when the instance is reset.
- A project can also hide models through `projectSettings.ts:182`, so visibility can be narrower than the instance.

### The filtering, precisely

`modelSelection.ts`:

- `readInstanceModelPreferences` returns `{ hiddenModels: [], modelOrder: [] }` when nothing is stored (`:115-121`).
- `applyInstanceModelPreferences` removes a model unless `option.isCustom` is true, then sorts by `modelOrder` (`:123-135`). **Custom models are never hidden.**
- A conversation whose selected model is not in the catalog is shown as an "unavailable" option **unless that model is hidden** (`:77-94`), so a hidden model does not silently reappear as a broken row.
- The mobile app mirrors the same rules (`apps/mobile/src/lib/modelOptions.ts:495-521`): `hiddenModels` is a set, custom models pass through, and the picker can include hidden ones only when asked (`includeHidden`).

### The settings UI

`ProviderInstanceCard.tsx` gives each provider a **Models** section (`:1576-1601`):

- A sentence says the preferences are saved on the selected environment and shared across connected devices (`:1578-1583`).
- `ProviderModelsSection` receives the full model list, custom models, hidden list, favourites and order (`:1584-1599`).
- The list is ordered **favourites, then visible models, then hidden models** (`ProviderModelsSection.tsx:82-87`). Each model has a hide switch (`Switch`, `:19`) and a favourite toggle; a bulk control hides or shows all built-in models (`nextHiddenModelsForBulkToggle`, `:90-103`).
- Custom models are edited in the same section and are exempt from hiding (`:82`).

### Where the model list comes from

In this tree the list is produced by each provider, not by a central file:

- Claude: a manifest plus the SDK catalogue (the earlier T3 study names `model-manifest.json` and `ClaudeModelCatalog.ts`; the manifest is not present at the path named in today's sparse checkout, so I did not re-verify its exact location).
- Codex: `model/list` from the app-server, merged with a manifest.
- OpenCode: the local server's catalogue.
- Antigravity: ACP session `configOptions`.
- ACP agents: options learned per model and cached per agent version (`packages/provider-acp-registry/src/server/learnedModelOptions.ts:56-70`), trusted only for the version they were read from.

**On "the model list is loaded from GitHub" (Theo's post):** I did **not** find a GitHub-hosted model catalog in the code paths I read. The catalogs are per provider (protocol + bundled manifest), and the learned-options cache is on disk. The post may describe a different build or a release-time manifest; **[unchecked]**. Do not plan Retinue's design around a remote list that I could not confirm.

---

## What Retinue does

### One catalog per runtime, no visibility filter

- The daemon reports a model catalog per runtime; the UI parses it with `parseModelCatalog` (`executionContract`). `SessionExecutionControls.tsx:5` imports it; `:132-133` reads `selectedModel.supportedThinking`.
- `ModelMenu` (`:275`) lists the whole catalog. There is no hidden list, no favourites and no order.
- `modelPreferences.ts` only **sorts** models newest-first and picks a default: `compareNewest` (`:16-29`), `preferredConcreteModel` (Claude Sonnet, Codex Luna, OpenCode Big Pickle, `:36-42`), `concreteModelForSelection` (`:44-46`). It does not filter.
- `AccountsPage.tsx` has a "Custom models" section (settings index entry at `settingsIndex.ts:87`), and `ProvidersPage.tsx` lists main and optional agents with install/update (`:66-83`). Neither has a per-model switch.

### What Retinue already has that helps

- A validated catalog per conversation, with an explicit "model list unavailable" state and a retry (`SessionExecutionControls.tsx:277`).
- A model pill that tells the truth while a turn runs and says when the model can change (`:52-56`).
- A settings index and search that already know about "Custom models" (`settingsIndex.ts:86-87`), so a new "Models" group is findable for free.

---

## Recommended design for Retinue

### The shape

Per provider, store three lists on the daemon (settings, not window storage):

```ts
providers: {
  [provider]: {
    hiddenModels: string[]   // slugs
    modelOrder?: string[]    // optional; favourites can come later
  }
}
```

Start with **hiddenModels only**. It is the owner's ask ("models enabled or disabled per provider"), it is the smallest change, and it does not force a design for ordering until the owner asks.

### Where it lives in Settings

**Settings › Coding agents › Providers**, one expandable **Models** row per installed provider:

- A summary line: "12 models · 3 hidden".
- Inside: one row per model in catalog order. Each row has the model's display name, a short id in monospace, and a switch labelled "Show in the model menu" (on = visible). Hidden rows sink to the bottom of the section, not the picker.
- A "Show all" / "Hide all" bulk action, with the same wording as the switch.
- A custom model row says "Custom models are always shown" and has no switch (T3's rule, `ProviderModelsSection.tsx:82`).
- Keep the existing per-provider **Update…** and **Install…** actions in the same page (`ProvidersPage.tsx:69-73`).

### How the picker behaves

- `ModelMenu` filters hidden models **except** the conversation's current model. If the owner hides the model a conversation is using, keep it in the list with a small "Hidden" note, so the conversation does not look broken.
- A "Show all models" toggle at the foot of the menu reveals hidden ones for that open (not a setting). Selecting one does not unhide it; a second action, "Show this model again", does.
- If hiding every model would leave the picker empty, refuse the last one with a sentence: "Keep at least one model shown, or the menu has nothing to offer." T3's bulk toggle can hide all built-ins, but it has custom models and an "unavailable" fallback; Retinue should not rely on that.

### How the phone sees it

The phone PWA does not switch models today (its chat is plain text and approvals, `remote/RemoteApp.tsx`). If model switching is added, read the same `hiddenModels` list through the host; do not keep a second preference. T3 does exactly this (`apps/mobile/src/lib/modelOptions.ts:495-521`).

### Effort and risk

- **Admin/daemon:** one settings key, validated on read (drop unknown slugs rather than fail), no migration needed if the default is `[]`. Small.
- **UI:** one section in `ProvidersPage.tsx` or a new `ProviderModels.tsx`, a filter in `SessionExecutionControls.tsx`, and a test that a hidden model is absent from the menu but the current one remains.
- **Risk:** a model removed from the catalog but still hidden is harmless; a hidden model that a bot's saved default points to must still resolve. Keep the default-selection path (`modelPreferences.ts:44-46`) independent of visibility, and show the bot's default even if hidden, with the same "Hidden" note.

### Why this is rank 1 in the overall list

It is the smallest change that answers a direct request, it touches one settings page and one menu, and it makes the model menu usable as the catalog grows (the five-agent amendment adds Antigravity and Grok models to the same picker).

---

## What not to copy

- T3's separate **favourites** list in the first version. Favourites and order are useful once the catalog is large, but they multiply the state and the UI. Ship hiding first; add favourites only if the owner asks.
- Its per-project model hiding (`projectSettings.ts:182`). Retinue's model choice is per conversation and per bot; a project layer would need a settings-scope model Retinue does not have.
- Its exact switch styling and bulk-toggle copy. Use Retinue's `.toggle` and sentence-case labels ("Show in the model menu").
