# Workspaces and invited people: how others do it, and how Retinue could do it safely

Lane G2 deep dive, 14 December 2026. Read-only research: nothing here is implemented, approved, committed or pushed.

> **What this is:** a survey of how agent workspaces and Slack-like tools handle invites, members, roles, guests, presence and version-control sharing, followed by a proposed shape for Retinue's "workspaces with invited people": where the agents run, what an invitee must never reach, tiers in the `tiers.json` shape, which existing Retinue pieces can be reused, and every `AGENTS.md` amendment the owner would have to approve.
> **Status:** current research. Not a plan, not an owner decision.
> **Last updated:** 2026-12-14

## Method and evidence markers

Each claim carries one marker:

| Marker | Means |
|---|---|
| `[read]` | I opened the file and read it (path and line where it matters) |
| `[grep]` | a search over a checked-out tree or this repository |
| `[docs]` | a documentation page or public web page I fetched or read through search |
| `[api]` | GitHub API metadata read on 2026-12-14 |

Sources are shallow clones made for this lane, outside the repository, in
`C:\Users\SicoZ\AppData\Local\Retinue\scratch\ca0e2972-816c-4bec-9ca4-97736b055325\clones\`. Commits read:

| Project | Repo | Commit read | Licence |
|---|---|---|---|
| Paperclip | `paperclipai/paperclip` (`master`) | `4ce71b873a55101cc0894818c9ce6a5577f5f27c` | MIT |
| Buzz (relay, CLI, crates) | `block/buzz` (`main`) | `6aa063dc59d78daa2a8e098ab2502be7c6c78387` | Apache-2.0 |
| Buzz desktop app | `block/buzz-app` (`main`) | `c8bdd6bff8933f4cbd210617710bd35aaf725cb8` | Apache-2.0 |
| T3 Code | `pingdotgg/t3code` (`main`) | `e98af32504402209f4abb83cbaaf2f447322a0a1` | MIT |

Retinue is read from this worktree at `70aa9dd5` (after `git fetch origin && git merge --ff-only origin/main`, which fast-forwarded `cfd8500f..70aa9dd5`). Every Retinue statement is cited `path:line` in this repository.

I did not run Paperclip, Buzz or T3 Code. Statements about their behaviour are statements about their source and docs, not observed runs. Section 11 lists what stays unverified.

---

## 1. Summary: the shape that fits, and the decisions it forces

1. **Paperclip is the model for membership and invites, not for per-person agent scoping.** A company has memberships for humans and agents (`owner`, `admin`, `operator`, `viewer`; agents may also be `member`), one-time invite links stored as a SHA-256 with a 72-hour life, a pending join request the owner approves, a shared `principal_permission_grants` table, and rank rules (you cannot remove a peer or superior) `[read]` `packages/shared/src/constants.ts:1187-1254`, `server/src/routes/access.ts:135,3179-3236,4601-4739`, `server/src/services/company-member-roles.ts:11-79`. A human with `operator` or above gets `tasks:assign` and `users:invite`, so they can assign work to **any** agent in the company; there is no per-member agent allowlist. Its nearest control is optional **agent-to-agent** interaction permissions (`canAssignTasksToAgents`, `canMentionAgents`, … `[read]` `packages/shared/src/agent-interaction-permissions.ts:3-15`, `doc/agent-interaction-permissions.md:25-29`), which explicitly do not apply to human actions.
2. **Buzz (Block, Apache-2.0) is the closest product to the owner's idea: a workspace of humans and agents with invites, roles, presence and an app-side workspace picker.** A Buzz **community** is the tenant boundary (its own relay URL, people, channels, agents); one identity can belong to several and switch through a community picker `[read]` `buzz-app/src/features/communities/CommunityPicker.tsx` (file listing and `docs/buzz-help.md:81-82,251-253`). Community roles are only `owner`/`admin`/`member` `[read]` `crates/buzz-db/src/store/relay_members.rs:21-32`; channel roles add `guest` (read-only external participant), `bot`, and `writer` (write-only integration that cannot read) `[read]` `crates/buzz-core/src/channel.rs:521-640`. Invites are v2 opaque codes: 32 random bytes, SHA-256 stored, TTL 60 s to 30 days (default 30 days), `max_uses` up to 10 000, minted by owner/admin, revocable, claimed atomically with `SELECT … FOR UPDATE`, and rate-limited `[read]` `crates/buzz-core/src/invite.rs:11-22`, `crates/buzz-db/src/store/relay_invite.rs:179-303`, `crates/buzz-relay/src/api/invites.rs:1-68`. Presence is ephemeral: `online`/`away`/`offline` on kind 20001, an owner's presence for its agents on 20003, a relay-signed snapshot on 40902 `[read]` `crates/buzz-core/src/presence.rs:5-31`, `crates/buzz-core/src/kind.rs:566-574,622-623`. Buzz's app "workspace" is a sidebar grouping of solo chats with folders and agent instructions, separate from the community `[read]` `buzz-app/docs/buzz-help.md:79-90,158`, `buzz-app/src/features/solo/workspace.ts:13-31`.
3. **T3 Code supports eight source-control providers, and does not implement Jujutsu.** The registry lists GitHub, Cursor Origin, GitLab, GitCafe, TanStack Source, Forgejo, Bitbucket and Azure DevOps `[read]` `packages/source-control-definitions/src/registry.ts:19-29`; drivers at `apps/server/src/sourceControl/builtInDrivers.ts:49-58`. Jujutsu is detected as an installed CLI (`jj --version`) with `implemented: false` `[read]` `apps/server/src/sourceControl/SourceControlDiscovery.ts:49-66`, and appears elsewhere only in a command-output regex for `jj git push` `[read]` `apps/server/src/orchestration-v2/PullRequestSyncReactor.ts:80`. Only Git has a VCS driver (`apps/server/src/vcs/GitVcsDriver.ts`). GitHub and Azure DevOps authenticate through their CLIs (`gh auth status --json hosts`, `az account show`), GitLab through `glab auth status`, and Bitbucket through API tokens saved in settings or the environment (no CLI) `[read]` `packages/source-control-github/src/server/GitHubSourceControlProvider.ts:203-213`, `packages/source-control-gitlab/src/server/GitLabSourceControlProvider.ts:145-185`, `packages/source-control-azure-devops/src/server/AzureDevOpsSourceControlProvider.ts:45-58`, `packages/source-control-bitbucket/src/server/BitbucketApi.ts:52-58`. Detection is from the git remote hostname through each provider's `recognizeRemote` `[read]` `packages/source-control-core/src/server/discovery.ts:90-92,260-357`, `registry.ts:38-47`.
4. **The forge check can be done with the owner's own forge CLI and no stored token.** GitHub: `GET /repos/{owner}/{repo}/collaborators/{username}` (204 if collaborator, 404 if not) and `GET …/collaborators/{username}/permission` (returns `permission` and `role_name`) `[docs]` GitHub REST docs. GitLab: `GET /projects/:id/members/all/:user_id` and `GET /projects/:id/members/all` return `access_level` (Guest 10, Reporter 20, Developer 30, Maintainer 40, Owner 50) `[docs]` GitLab Projects members API. Bitbucket: `GET /repositories/{workspace}/{repo_slug}/permissions-config/users` (scopes `repository:admin` or `read:repository:bitbucket`) `[docs]` Bitbucket Cloud REST API. Running these through `gh api` / `glab api` keeps the token inside the CLI's own sign-in, which is exactly the rule Retinue's existing pull-request code already follows: "`git` and `gh` use their own stored sign-in (this code never reads, passes or prints a credential)" `[read]` `crates/retinue-daemon/src/pull_request.rs:8-11`.
5. **Recommended shape (Section 8): a new, lowest principal, not a wider remote device.** Add a `member` device kind paired through the existing Remote gateway (HTTPS, pinned certificate or Tailscale, cookie, owner approval) with a tier **below `viewer`** and its own method table in `tiers.json` using the same row shape. A member sees only: people in the host workspace (presence and custom status), their own conversations with assigned employees, and the shared project's name. Assigned employees run on the **owner's** machine, in the employee's own task copy, in a **member-scoped conversation** separate from the owner's; member-initiated turns can never run in Full access, approvals go only to the owner's desktop, and the only way work leaves the host is a `retinue/<slug>` branch and a pull request. The invitee's own Claude reaches the two assigned employees through a new `member` MCP client class with three scoped tools and nothing else.
6. **What must be said plainly:** a member's message to an assigned employee is a prompt to a coding agent on the owner's computer, bounded by approvals (the core fact of `docs/remote/THREAT_MODEL.md:16-21`). And an employee that has filesystem or terminal tools can read whatever the owner's OS account can read, so a member who can talk to it can, through a prompt or an injected instruction, try to make it read the owner's files. The controls below (fresh member conversation, no owner memory, no bypass, owner-only approvals, owner-visible transcript, revoke at any time) reduce this; they do not turn the owner's employee into a sandbox. A "restricted delegate" option (a separate bot record for guests, minimal tools) is the stronger boundary and is Decision D4.
7. **The owner must approve eight amendments** before any of this is built (Section 10), the largest being "workspace members are not the owner" and "a member-started turn is never Full access".

**Decisions the owner must make (D1–D9)** are collected in Section 12.

---

## 2. Paperclip: invites, members, roles, permissions, reaching agents

Paperclip is the Node + React "company of agents" control plane (MIT; stars, licence and push date in `docs/research/deep-dive-2026-12-14/employee-ades.md:87-96`). Everything below is from this lane's clone at `4ce71b87`.

### 2.1 Two deployment modes and two human roles on top

- Deployment modes: `local_trusted` (no login, implicit local actor with instance-admin authority, loopback-only) and `cloud_hosted` (login required, Better Auth email/password) `[read]` `doc/plans/2026-02-21-humans-and-permissions.md:40-75`.
- Two layers of authority: `instance_admin` (deployment-wide, manages which companies each user can access) and company membership `[read]` `doc/plans/2026-02-21-humans-and-permissions.md:184-196`.
- Human company roles: `owner`, `admin`, `operator`, `viewer` (the legacy `member` is normalised to `operator`) `[read]` `packages/shared/src/constants.ts:1190-1212`, `server/src/services/company-member-roles.ts:11-19`. Agent membership may use `member` as well: `["owner","admin","operator","viewer","member"]` at `constants.ts:1190-1196`.
- Membership statuses: `pending`, `active`, `suspended`, `archived` `[read]` `constants.ts:1187-1188`.

### 2.2 What each human role grants

`grantsForHumanRole` (`server/src/services/company-member-roles.ts:21-79`):

| Role | Grants (permission keys) |
|---|---|
| `owner` | `agents:create`, `agents:configure`, `skills:create`, `environments:manage`, `users:invite`, `users:manage_permissions`, `tasks:assign`, `joins:approve`, `tools:manage_connections`, `tools:manage_runtime`, `tools:use`, `tools:admin`, `commentary:view` (`:28-43`) |
| `admin` | Same as owner except `users:manage_permissions` (`:44-58`) |
| `operator` | The operational set: `agents:create`, `agents:configure`, `skills:create`, `environments:manage`, `users:invite`, `tasks:assign`, the tool grants, audit reads, `commentary:view` (`:59-75`) |
| `viewer` | Only `commentary:view` (`:76-77`) |

The full permission-key list is `constants.ts:1229-1254` (23 keys, including `users:invite`, `users:manage_permissions`, `joins:approve`, `tasks:assign`, `tasks:assign_scope`).

### 2.3 Invites

- Schema: `invites` has `invite_type` (`company_join` | `bootstrap_ceo`), `token_hash`, `allowed_join_types` (`human` | `agent` | `both`), `defaults_payload` (JSON; carries the human role and an agent onboarding message), `expires_at`, `invited_by_user_id`, `revoked_at`, `accepted_at`, and a unique index on `token_hash` `[read]` `packages/db/src/schema/invites.ts:4-22`, `packages/shared/src/constants.ts:1217-1227`.
- Life: `active → revoked | expired | accepted`; accepting a human invite reuses or creates a join request, which is `pending_approval → approved | rejected` `[read]` `doc/spec/invite-flow.md:14-72`.
- Creation: `POST /companies/:companyId/invites` requires `users:invite` (`server/src/routes/access.ts:3439-3444`); the helper defaults a human invite to `operator` (`:3191-3194`), and **refuses to delegate powers the inviter lacks**: if the chosen role's grants include `joins:approve` or `users:manage_permissions`, the creator must hold that permission too (`:3195-3203`). The 256-bit-ish token is returned once; only its hash is stored (`:3220-3226`); expiry is 72 hours (`:135,147-149`).
- Lookup: `GET /invites/:token` hashes the token, returns 404 for unknown, revoked, expired or already-accepted invites (`:3550-3566`).
- Acceptance: `POST /invites/:token/accept` re-checks revocation/expiry, rejects a join type the invite does not allow (`:3761-3774,3836-3841`), and a human acceptance requires an authenticated user (`:3843-3847`). Approved humans get an active membership and the role's grants; approved agents get an agent record and a one-time API-key claim `[read]` `doc/plans/2026-02-21-humans-and-permissions.md:233-240`.
- Management: list invites requires `users:invite` (`access.ts:4296-4302`); list join requests, approve and reject require `joins:approve` (`access.ts:4304-4316,4318-4337`); `POST /invites/:inviteId/revoke` exists at `:4255`.

**Lesson for Retinue:** an invite link is a bearer secret shown once, stored hashed, short-lived and revocable; accepting creates a *request* that grants nothing until the owner approves; an invite cannot grant more than its creator holds.

### 2.4 Members, roles and removal guardrails

- `GET /companies/:companyId/members` requires `users:manage_permissions` (`access.ts:4601-4612`); `PATCH …/members/:memberId` and `PATCH …/members/:memberId/role-and-grants` change status, role and grants (`:4621-4699`); `POST …/members/:memberId/archive` archives a member with optional task reassignment (`:4701-4739`). Every change writes an `activity_log` row (`company_member.updated`, `company_member.access_updated`, `company_member.archived`).
- Rank rule: `viewer 1 < operator 2 < admin 3 < owner 4` (`access.ts:1282-1287`); nobody can remove themselves; instance admins and owners/admins are protected from archive; you can only manage users below your role (`:1303-1339`).
- Roles carry grants; grants can be changed per member `[read]` `doc/plans/2026-02-21-humans-and-permissions.md:196-202`.

### 2.5 How a member reaches agents

- Reach is through **work items and chat, not through a per-person connection to a bot.** A member with `tasks:assign` (`operator` and above) creates or assigns issues to agents in the company; agents run a heartbeat loop that reads their assigned issues (`GET /api/companies/{companyId}/issues?assigneeAgentId=…`) `[read]` `docs/guides/agent-developer/heartbeat-protocol.md:6-45`. Members can comment on issues and mention agents; `agent-chat-messages.ts` is an agent-side chat-message endpoint `[read]` `server/src/routes/agent-chat-messages.ts:1-20`; the experimental Agent Chat surface is noted in `employee-ades.md:106,112`.
- Agent runs are additionally bounded by the human they act for: a run acts on behalf of its responsible user, and an agent "acts for a person only in that person's own chat or task, or when their message woke the run" `[read]` `server/src/routes/agent-person-authz.ts:54-96`. Responsible-user authority narrows what the agent may do; it never widens the person's own grants (`doc/agent-permission-defaults.md:42-46`).
- Optional **agent-to-agent** interaction permissions limit who may assign to, mention, comment on, edit or configure another agent; they apply to agents only, and "authenticated human actions retain their ordinary authorization without these agent-only restrictions" `[read]` `packages/shared/src/agent-interaction-permissions.ts:3-15`, `doc/agent-interaction-permissions.md:25-29`.
- **What Paperclip does not have:** a per-member allowlist of agents ("Ahmad may talk only to Ada and Grey"). Its human permissions are company-wide; the only scoped assignment grant (`tasks:assign_scope`) is about an agent's reporting subtree and defaults to `{ subtreeRootAgentId: agentId }` `[read]` `server/src/lib/agent-permissions.ts:22-29`, and project access (`agent-project-access`) is an agent boundary, not a human one (`doc/agent-permission-defaults.md:96-110`).

**Lesson for Retinue:** Paperclip gets invites, hashed one-time tokens, owner approval and role ranks right. It does not solve "this person may reach only these two employees": that is new design, and Retinue's existing bot/conversation model makes it natural (a member-scoped conversation per assignment).

---

## 3. Buzz: communities, invites, channel roles, presence, agents, workspaces

Buzz is Block's Apache-2.0 "workspace where humans and AI agents share the same rooms" (Nostr relay + Rust crates + desktop app; `block/buzz` and `block/buzz-app`). It is the closest existing product to the owner's idea.

### 3.1 Tenancy: community, workspace, identity

- A **community** is the workspace a user reaches by URL; in the single-relay setup the URL selects one community; a hosted operator can serve many communities behind many domains; all state under a URL is community-local `[grep]` `block/buzz` README (from the GitHub page read through search, 2026-12-14).
- The relay-level membership table is keyed `(community_id, pubkey)`, so admission to community A never admits to community B `[read]` `crates/buzz-db/src/store/relay_members.rs:1-7`.
- Every person and agent has a Nostr keypair; the public key (`npub`) is the identity; an agent's ownership is attested by a NIP-OA tag on its profile and an owner-authored kind 30177 record `[read]` `buzz-app/docs/buzz-help.md` (core concepts), `buzz/docs/owned-agent-discovery.md:1-24`.
- One identity can belong to several communities and switch between them in the community picker `[read]` `buzz-app/docs/buzz-help.md:81-82,251-253`; the picker lives at `buzz-app/src/features/communities/CommunityPicker.tsx`.
- In the app, a **Workspace** is a separate, smaller concept: it groups solo chats and can set project folders and default agents for chats started in it; workspaces can be dragged and reordered `[read]` `buzz-app/docs/buzz-help.md:79-90,158`, `buzz-app/src/features/solo/workspace.ts:13-47` (folders, optional worktree location and base branch, canvas, cap 20 folders).

### 3.2 Community roles and channel roles

- Community (relay) roles: `owner`, `admin`, `member`; `is_admin` matches `owner | admin` `[read]` `crates/buzz-db/src/store/relay_members.rs:21-32,76-79`.
- Channel roles: `owner` (full control), `admin` (members and settings), `member` (standard), `guest` (read-only external participant), `bot` (automation, not in the hierarchy), `writer` (write-only participant for integrations: can post, reply, react, edit/delete its own events, leave; **cannot read** channel events, member list, metadata, search, canvas, git or huddles) `[read]` `crates/buzz-core/src/channel.rs:521-540`.
- Capabilities: every role except `writer` can read; every role except `guest` can post; a role can do channel writes (topic, add people, git push, canvas, workflows, huddles) unless it is `guest` or `writer` `[read]` `channel.rs:560-584`. Role changes: owner any; admin except owner; any writer-capable member can promote a guest to member/bot; granting or changing `writer` is owner/admin only `[read]` `channel.rs:586-612`.
- Channel visibility: `open` (searchable, anyone can join without an invite) or `private` (hidden, requires an invite) `[read]` `channel.rs:159-168`. `join_role` decides what a self-joiner becomes (`member` or `guest`; never `writer`) `[read]` `channel.rs:196-264`; `admin_adds` restricts adding people and role changes to owners/admins `[read]` `channel.rs:275-425`.
- The decision function is pure and carries explicit denial reasons: `decide_member_put` at `channel.rs:338-425` (non-member cannot write a private channel; non-elevated cannot grant `writer`, admin-only adds, self-join above join role, elevated-role grant, ownership change).

### 3.3 Community invites (how Buzz invites people)

- v2 invite codes: prefix `v2.` plus unpadded base64url of 32 random bytes (256 bits); canonical form enforced; the database stores only `SHA-256(code)` `[read]` `crates/buzz-core/src/invite.rs:11-58`.
- TTL and uses: minimum 60 s, default and maximum 30 days, `max_uses` 1 to 10 000 or unlimited `[read]` `invite.rs:11-22`, `crates/buzz-db/src/store/relay_invite.rs:179-195`.
- Who may mint: `POST /api/invites` requires the `owner` or `admin` role; on relays that require membership, a never-expiring invite needs `confirm_never_expires` `[read]` `crates/buzz-relay/src/api/invites.rs:1-17,65-68`. Minting re-checks the issuer's role inside the transaction with the role row held `FOR SHARE`, and refuses a restricted principal (`relay_invite.rs:227-278`).
- Claim: `POST /api/invites/claim` is deliberately exempt from the relay-membership gate (the caller is not a member yet); NIP-98 proves control of the joining key, and the code proves an admin authorised the join `[read]` `api/invites.rs:14-17`. Redemption is one PostgreSQL transaction: `SELECT … FOR UPDATE` on the invite row, membership insert, join-policy evidence insert, `use_count++` `[read]` `relay_invite.rs:12-18`; lookups bind `(community_id, token_hash)` to stop cross-tenant seams (`:8-10`). Claims are rate limited to 10 per pubkey per minute with a bounded cache (`api/invites.rs:55-63`).
- Revocation and listing: `GET /api/invites` never returns a code or hash; `POST /api/invites/revoke` is idempotent, owners/admins may revoke any invite, another member only one they created; existing members stay `[read]` `api/invites.rs:9-13`, `crates/buzz-db/src/store/relay_invite/manage.rs:1-89`. Demoted/restricted/banned issuers have their invites revoked in bulk (`relay_invite.rs:95-97`). Invite status is explicit: `active`, `revoked`, `expired`, `exhausted` (`manage.rs:51-88`).
- Channel invitations are a separate layer: adding someone to a private channel is a NIP-29 kind 9000 add decided by `decide_member_put`; community membership does not add anyone to private channels `[read]` `buzz-app/docs/buzz-help.md` (invite help).

### 3.4 Presence and status

- Wire: kind 20001 is the ephemeral presence update (`online`/`away`/`offline`), kind 20003 is an owner's presence for its agents (each `p` tag names an agent the signer owns; never the signer's own presence), kind 40902 is a bulk relay-signed presence snapshot `[read]` `crates/buzz-core/src/kind.rs:566-574,622-623`; `PresenceStatus` has `Online`, `Away`, `Offline` `[read]` `crates/buzz-core/src/presence.rs:5-31`.
- Client: `createPresence` listens for kind 20001, treats the content as a status string (or JSON `{status}`), expires evidence after 75 s, selects at most 256 subjects, and reads only while the app is visible and connected `[read]` `buzz-app/src/features/presence/presence.ts:6-140`.
- Remote/hosted agents do not publish presence; a reader checks the owner's kind 30177 record plus the agent's latest kind 10100 runtime record, and shows "unknown" rather than inventing offline `[read]` `buzz-app/src/features/presence/hosted.ts:5-58`, `block/buzz docs/owned-agent-discovery.md:42-56`.

### 3.5 How agents are reached and governed

- Agents belong to a community; local agents run on their owner's computer, remote/hosted agents run elsewhere and "can't open its files" `[read]` `buzz-app/docs/buzz-help.md` (What Buzz is), `block/buzz docs/remote-agents.md:12-43`.
- An agent is mentioned like a person in a channel, or messaged directly; if an agent is not in a channel, Buzz asks whether to invite it `[read]` `buzz-app` README (Talk to it). Mention routing is authorised by signed owner policy (NIP-OA) and channel membership: "Membership comes from the latest relay-signed kind 39002 snapshot … Ownership does not fabricate membership: a nonmember may be discovered with empty channel_ids" `[read]` `block/buzz docs/owned-agent-discovery.md:15-23`.
- Git governance: the relay can host repositories; "channel role = repo role" and `buzz-protect` tags constrain pushes for everyone including the owner; default-branch changes are authorised by a channel-admin check `[read]` `crates/buzz-core/src/git_perms.rs:1-16`, `docs/git-governance.md:8-14,32-53`. This is a *hosted* forge alternative; Retinue does not need it, because its shared project stays on the external forge.

**Lesson for Retinue:** Buzz shows that a workspace can be an invite-gated tenant with a few clear roles, ephemeral presence, and a switcher between communities. It also shows the cost: Buzz runs a relay, a database per community, a moderation/admin surface and its own git hosting. Retinue should not copy the relay; it should reuse its own gateway and keep the forge as the repo authority.

---

## 4. T3 Code: version control providers, detection and authentication

From `pingdotgg/t3code` at `e98af325`.

### 4.1 Supported providers

`builtInSourceControlDefinitions` registers eight providers, in this order: GitHub, Cursor Origin, GitLab, GitCafe, TanStack Source, Forgejo, Bitbucket, Azure DevOps `[read]` `packages/source-control-definitions/src/registry.ts:19-29`. Each has its own package under `packages/source-control-<kind>` with `shared/definition.ts` and `server/driver.ts`. Drivers are loaded lazily and mapped by kind `[read]` `apps/server/src/sourceControl/builtInDrivers.ts:49-58`; `tanstack-source` is behind a feature flag (`:60-63`). Issue tracker packages exist separately for Jira and Linear (`packages/issue-tracker-jira`, `packages/issue-tracker-linear`).

| Provider | Kind | PR label | Hostname rule (`recognizeRemote` / `is*Host`) | Credential path |
|---|---|---|---|---|
| GitHub | `github` | PR | `github.com`, `*.ghe.com`, or a hostname containing a `github` label (`definition.ts:35-38,153-160`) | `gh` CLI; env `GH_TOKEN`/`GITHUB_TOKEN`; token saved in Settings; or the "T3 Code for GitHub" App sign-in (`definition.ts:51-56,67-75`; `GitHubSourceControlProvider.ts:203-213,219-221,224-300`; source order `settings` → `app` → `env` → `gh` in `GitHubCredentials.ts:37`) |
| GitLab | `gitlab` | MR | `gitlab.com`, a hostname with a `gitlab` label, or `altssh.gitlab.com` (`definition.ts:115-124`) | `glab` CLI: `glab auth status`, retry `--all`, then `--hostname <host>` with env tokens stripped for non-default hosts (`GitLabSourceControlProvider.ts:145-185`; env vars `GITLAB_TOKEN`, `GITLAB_ACCESS_TOKEN`, `OAUTH_TOKEN` in `GitLabCli.ts:501-507`) |
| Bitbucket | `bitbucket` | PR | `bitbucket.org`, `*.bitbucket.org`, or a hostname with a `bitbucket` label (`definition.ts:52-59,172-177`) | API tokens only (no CLI): access token, or Atlassian email + API token, in Settings or env `T3CODE_BITBUCKET_*` (`definition.ts:61-115`; `BitbucketApi.ts:52-58`; discovery type `"api"` at `BitbucketSourceControlProvider.ts:216-225`) |
| Azure DevOps | `azure-devops` | PR | `dev.azure.com`, `*.dev.azure.com`, `*.visualstudio.com` (`definition.ts:27-33,170-173`) | `az` CLI with the `azure-devops` extension: `az account show --query user.name -o tsv` (`AzureDevOpsSourceControlProvider.ts:45-58`) |
| Forgejo | `forgejo` | PR | `codeberg.org`, a hostname with `forgejo` or `gitea` (`definition.ts:32-39`) | Forgejo/tea CLI (`driver.ts`) |
| GitCafe | `gitcafe` | PR | `git.cafe`, `staging.git.cafe` (`definition.ts:22-36`) | token setting, `CAFE_TOKEN`, or `cafe` login (`definition.ts:49-60`) |
| Cursor Origin | `cursor-origin` | PR | `origin.cursor.com` remote / `cursor.com/codebase` pages (`definition.ts:11-38`) | Origin CLI (`OriginCli.ts`) |
| TanStack Source | `tanstack-source` | PR | `source.tanstack.com` (`definition.ts:19-33`) | settings credentials; behind feature flag |

### 4.2 Detection

1. **VCS binaries** are probed once at discovery: `git --version` (`implemented: true`) and `jj --version` (`implemented: false`) `[read]` `apps/server/src/sourceControl/SourceControlDiscovery.ts:49-66`. Discovery refreshes PATH from the login shell (cached 10 s) so a CLI installed since launch resolves `[read]` `:81-87`.
2. **Source-control providers** are discovered in the registry's order; each CLI spec is only spawned when its executable is found on PATH; version and auth probes run concurrently; an API provider (Bitbucket) has a 3-second probe timeout and reports unavailable if it stalls `[read]` `packages/source-control-core/src/server/discovery.ts:90-92,260-357`.
3. **A repository's provider** is recognised from the git remote host through each definition's `recognizeRemote`, in the order listed in `recognizeRemotesIn` `[read]` `registry.ts:38-47`, `discovery.ts:633-638,729-811`. An unknown host can be refined by asking the CLI about the remote (for GitLab, `glab auth status --hostname <host>`; `GitLabSourceControlProvider.ts:170-180,182`). Results are cached: provider detection 2 048 entries / 5 s, unknown-remote verdicts 512 entries / 1 h `[read]` `apps/server/src/sourceControl/SourceControlProviderRegistry.ts:32-35`.
4. **Jujutsu** is reported by discovery as missing or available, never as a working driver. `VcsDriverKind` includes `"jj"` `[read]` `packages/contracts/src/vcs.ts:4`, but `apps/server/src/vcs/` contains only `GitVcsDriver.ts`; the one other mention is the output regex that notices `jj git push` in a running command `[read]` `apps/server/src/orchestration-v2/PullRequestSyncReactor.ts:80`.

### 4.3 Authentication

- GitHub: first a saved Settings token, then the App sign-in, then `GH_TOKEN`/`GITHUB_TOKEN`, then `gh`'s own login; discovery calls `gh auth status --json hosts` and parses hosts/accounts, then asks `GET /user` when an env or saved token exists so the login can be shown `[read]` `GitHubSourceControlProvider.ts:203-300`; `parseGitHubAuthStatus` reads `state`, `active`, `host`, `login`, `tokenSource` and only names an env variable when the source matches `(GH|GITHUB)_(ENTERPRISE_)?TOKEN` `[read]` `gitHubAuthStatus.ts:5-71`; account choice and disabled hosts are in `effectiveGitHubAccount` `[read]` `gitHubAuthStatus.ts:82-97`. Sign-in through the forge's app goes through `SourceControlSignIn` (`start`/`wait`/`cancel`/`access` per driver; unsupported providers fall back to "use a token or the host's CLI") `[read]` `apps/server/src/sourceControl/SourceControlSignIn.ts:16-80`.
- GitLab: `glab auth status` with host parsing from `Logged in to <host> as <account>`; an environment token is only used for the default host and checked last `[read]` `GitLabSourceControlProvider.ts:151-180`, `gitLabAuthStatus.ts:1-48`, `GitLabCli.ts:501-507`.
- Bitbucket: API with `Authorization: Bearer <access_token>` or email + API token (HTTP Basic); no CLI `[read]` `BitbucketApi.ts:52-58`, `definition.ts:95-117`.
- Azure DevOps: `az account show` probe; `az repos pr …` for pull requests `[read]` `AzureDevOpsSourceControlProvider.ts:45-58`, `definition.ts:150`.

**Lesson for Retinue:** T3 Code's shape (definition per forge + `recognizeRemote` + CLI or API discovery + a single sign-in path per provider) is the pattern to copy for Retinue's forge-check module. Two cautions for Retinue: (1) T3 stores Bitbucket API tokens in its own settings, while Retinue's rules say a credential is not stored by Retinue unless the owner approves a new rule, so GitHub/GitLab via their CLI is the clean first phase; (2) T3's Jujutsu support is detection only, so Retinue cannot assume a Jujutsu working copy works with its git-only worktree code.

---

## 5. Slack-like tools: invites, guests, presence and switching

Public documentation for closed products, 2026-12-14.

### 5.1 Slack roles

- Roles: Workspace Primary Owner (one, can delete/transfer), Workspace Owners, Workspace Admins, **Full members**, **Multi-Channel Guests** (paid plans; added to two or more specified channels), **Single-Channel Guests** (one channel), Channel Managers, and Invited members (invited but not yet accepted; they can be added to channels, mentioned and DMed) `[docs]` https://slack.com/help/articles/360018112273-Types-of-roles-in-Slack.
- Permissions by role are tabulated: guests can send messages and upload files but cannot join public channels, create channels, install apps, or send invites; only owners/admins change roles; members can send invites to new members and guests `[docs]` https://slack.com/help/articles/201314026-Permissions-by-role-in-Slack.
- Guests come in two strengths: **Single-Channel Guest** (one channel; free; capped at 5 per paid active member) and **Multi-Channel Guest** (unlimited channels; billed as a regular member); guests can only see members and apps in the channels and DMs they can access, cannot install apps, cannot rename/archive/delete channels, cannot manage channel access (only owners/admins do) `[docs]` https://slack.com/help/articles/202518103-Understand-guest-roles-in-Slack. Guests can also be given an automatic deactivation date with a reminder five days before `[docs]` ibid.
- **Slack Connect** is the closer analogy to "invite people who also run Retinue": the external person keeps their own workspace and organisation, and only the shared channel (up to 250 organisations per channel; never `#general`) crosses the boundary; invitations can be limited to "Can post" or "Can post & invite", and admins may need to approve `[docs]` https://slack.com/help/articles/115004151203-Slack-Connect-guide--Work-with-external-organizations, https://slack.com/help/articles/360035092414-Use-Slack-Connect-to-work-with-other-companies-in-channels.
- Workspace switching: a signed-in user can belong to several workspaces and switch between them from the workspace name in the top corner `[docs]` https://slack.com/help/articles/1500002200741-Switch-between-workspaces.

### 5.2 Presence and custom status

- Slack separates **availability** (available / away / Do Not Disturb) from **status** (a custom text + emoji with an optional "remove status after" time; suggested statuses such as "In a meeting", "Out of office" with an end date) `[docs]` https://slack.com/help/articles/201864558-Set-your-Slack-status-and-availability, https://slack.com/help/articles/20584016893843-Set-your-out-of-office-status.
- Presence is exposed to the workspace: away vs active can be set manually or detected from activity, Do Not Disturb silences notifications and shows as a status `[docs]` Slack help and developer docs https://docs.slack.dev/apis/web-api/user-presence-and-status.

### 5.3 What Slack-like tools teach Retinue

| Concern | Slack | Paperclip | Buzz | Suggested for Retinue |
|---|---|---|---|---|
| External person keeps their own workspace | Slack Connect (own workspace, shared channel) | No (a member joins the company) | Community per relay; one identity in many communities | Yes: the invitee keeps their own Retinue workspace and adds the host's workspace |
| Limited external role | Single-channel / multi-channel guest | `viewer` (read commentary only) | Channel `guest` (read-only), `writer` (write-only) | A `member` principal below `viewer`, never an owner role |
| Invite | Email invite, admin approval possible | Hashed one-time link (72 h), join request approved | Hashed 256-bit v2 code, TTL 60 s–30 d, `max_uses`, revocable, 10 claims/min | Hashed one-time invite code with short TTL, owner approval, revocable |
| Presence | Available / Away / DND | none found | online / away / offline, ephemeral | online / away / offline; ephemeral; never activity |
| Custom status | text + emoji + clear time | none found | not found for people (agent runtimes report status) | plain text + optional clear time; capped; rendered as text |
| Switching | Workspace picker, top corner | Company selection | Community picker | Workspace switcher, top corner |

---

## 6. Forge checks: confirming "this person is a collaborator on this repository"

The owner's rule: a project can be shared only if it is linked to a remote (GitHub, GitLab, Bitbucket, or a Jujutsu repo with a git remote), and Retinue checks that the invited person has been added to the repository by the forge. The invitee may only open pull requests and never change the owner's copy or machine directly.

### 6.1 What "collaborator" means per forge

| Forge | Call | Result | Who can make the call | Notes |
|---|---|---|---|---|
| GitHub | `GET /repos/{owner}/{repo}/collaborators/{username}` | `204` = collaborator; `404` = not | authenticated user with push access; `repo` + `read:org` for classic tokens; Metadata read for fine-grained | For org repos the list includes outside collaborators, direct org members, team members, default org permissions and org owners `[docs]` https://docs.github.com/en/rest/collaborators/collaborators |
| GitHub | `GET /repos/{owner}/{repo}/collaborators/{username}/permission` | `200` with `permission` (`admin`, `write`, `read`, `none`; `maintain` maps to `write`, `triage` to `read`) and `role_name` | same as above | Highest role from repo, teams, org, enterprise `[docs]` ibid |
| GitLab | `GET /projects/:id/members/all/:user_id` (or `GET /users?username=…` then that route) | member object with `access_level` 10 Guest, 20 Reporter, 30 Developer, 40 Maintainer, 50 Owner | token visible to the project | `/members/all` includes inherited, invited and ancestor-group members; `/members` is direct only `[docs]` https://docs.gitlab.com/api/project_members/ |
| Bitbucket Cloud | `GET /repositories/{workspace}/{repo_slug}/permissions-config/users` | paginated explicit user permissions (`admin`, `write`, `read`) | token with `repository:admin` or `read:repository:bitbucket` | explicit permissions only; workspace/group grants need the workspace permission routes `[docs]` https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/ |
| Jujutsu | none of its own | — | — | A Jujutsu repo shared through a git remote is identified by that remote (`jj git remote list` / the colocated `.git` `origin`); the forge check is the same call as the forge above |

Notes on the calls:
- GitHub's collaborator check needs the owner's token to have **push access** to the repo. If the owner only has read (rare for the owner's own repo) or `gh` is not signed in, the check must fail closed and say "could not verify", not "verified".
- GitLab's "Developer" (30) is the usual role for "can push branches and open merge requests but not push to protected branches"; "Reporter" (20) and "Guest" (10) can open merge requests in some configurations but cannot push a branch to the repository. Retinue should accept a configurable minimum (default: any member who can open a merge request; never Owner/Maintainer required).
- Bitbucket's permission list is explicit members only; a user can also have access through a workspace or a group, so absence from the list is not proof of no access. Treat the check as "verified collaborator" only when the user appears with `read` or higher.

### 6.2 Who holds the token, and how Retinue avoids holding it

Three options, in order of preference:

1. **Delegate to the forge's own CLI (recommended for GitHub and GitLab, Azure DevOps, Forgejo).** Run `gh api --hostname <host> repos/<owner>/<repo>/collaborators/<user>` or `gh api repos/<owner>/<repo>/collaborators/<user>/permission`, and `glab api projects/<url-encoded-path>/members/all/<user_id>`. Retinue never reads, copies or logs the token: the CLI reads its own stored sign-in, exactly as `crates/retinue-daemon/src/pull_request.rs:8-11` already says for pull requests and as T3 Code does for discovery. Use a fixed host allowlist, no shell (as `scaffold::run` does), a short timeout, and parse JSON only. `gh` is already a known optional dependency of Retinue (`scaffold::gh_status` in `pull_request.rs:72`; `issue_report.rs:97,110-116`); `glab` would be a new optional CLI to probe the same way.
2. **Owner-entered scoped token kept in Credential Manager (only where no CLI exists, i.e. Bitbucket).** This is the T3 Code approach (token in the tool's settings), adapted to Retinue's rules: the token lives in Windows Credential Manager under `Retinue/forge/<host>`, never in the DB, a log, an event, a backup or a diagnostics bundle; it is sent only to the forge's fixed API host over HTTPS; it has the narrowest scope (`read:repository:bitbucket` if the endpoint accepts it, else `repository:admin`); it is revocable in Settings. **This is a new stored secret and needs the owner's decision (D6).**
3. **Check that the invitee's pull requests arrive (fallback only).** List PRs/MRs on the repo and match the author's forge account to the invite. This is *not* a collaborator check: anyone can fork a public repo and open a pull request. It proves only that the named account has interacted with the repo, and it arrives after the fact. Use it as an audit line ("PR #12 from @aahmad"), never as the gate.

**Never:** scrape the forge's web pages, read `~/.config/gh/hosts.yml` or `glab`'s config file directly, pass the token on a command line, or send it anywhere else. The CLI owns its credential; Retinue owns the question.

### 6.3 Forks versus branches on the same repository

- **Branch on the owner's repository:** needs write (push) access. GitHub: `permission` is `write`/`maintain`/`admin`; branch protection on the base branch is what stops a direct push to `main`, not the forge role. GitLab: Developer (30) or higher can push non-protected branches; protected branches are configured in the project. Bitbucket: `write` or `admin`, with branch restrictions configured in the repo.
- **Fork:** any account that can view the repository can fork it (public repo) or, if it is a member, fork within the workspace; the PR comes from `<fork-owner>:<branch>` to the upstream. On GitHub, forks of private repositories need read access, and "Allow edits by maintainers" lets the upstream owner push to the fork's branch; it does not change the author.
- **What this means for Retinue:** the owner's rule says the invitee must be *added to the repository*. So the gate is the collaborator check (any role that lets them see the repo and open a PR/MR), not "has push access to main". Whether the invitee's work reaches the owner from a branch in the owner's repo (pushed by the owner's employee) or from the invitee's fork (pushed by the invitee's own machine under the invitee's own account) is a **forge-side decision** and both are "a pull request only". Retinue should:
  - record the forge identity (`@handle` / user id) the owner verified at invite time;
  - check it again on reconnect and at least daily, and drop the shared project's access when the forge no longer lists the person (fail closed if the check cannot run);
  - require that the shared project's remote is a recognised forge remote with an `origin`; a repo with no remote, a local-only repo, or an unrecognised host is not shareable;
  - for a Jujutsu repo, require its git remote (colocated git or `jj git remote`) and run the same forge check; note that Retinue's task-copy code creates git worktrees (`worktree.rs:213-235`) and has no Jujutsu adapter, so Jujutsu can be *shared* (the forge check works) even though Retinue's own employees cannot yet run in a Jujutsu working copy.

### 6.4 Whose PR is it when the owner's employee does the work

The employee runs on the owner's computer with the owner's git and forge sign-in (`pull_request.rs:8-11`). A PR the employee opens is therefore authored by the **owner's** forge account. Two consequences:
- For auditability, the PR body (built from commit subjects only today, `pull_request.rs:160-172`) should add one line naming the member whose request started the turn, and `session.pr.draft`/`create` should stay owner-only (they are `never` in `tiers.json:2224,2231`). The member cannot call them; the owner (or an owner-approved "request PR" card) runs them.
- If the owner wants the invitee's own forge identity on the PR, that happens when the invitee works on **their own** machine: their own clone/fork, their own agent, their own account. Retinue's job there is only to have verified them as a collaborator and to keep the owner's machine out of the loop.

---

## 7. How Retinue could do it safely

Nothing here is approved. This is the recommended design.

### 7.1 Principals and the workspace model

- **Workspace (host):** the owner's Retinue daemon is the workspace host. A workspace has a name, the owner, invited **members** (people), the owner's AI employees, projects, and rooms (conversations): the owner's own conversations, member↔employee conversations, and person-to-person threads (owner↔member, member↔member if the owner allows).
- **Workspace (guest view):** each invited person keeps their own Retinue installation and their own local workspace. Joining someone else's workspace adds a second entry to their **workspace switcher** (top corner, like Slack's). Nothing about the host's workspace is merged into their own bots or projects.
- **Member:** a new principal type on the host, distinct from the owner and from bots. It has: a display name, an identity (the invite's forged-account handle/number and the paired installation's key), an invite state, an assignment list (which employees, which shared project(s)), and a status (presence + custom status).
- **Invite:** the owner creates an invite for a specific forge account and chooses: the shared project (must pass the forge check), the employees assigned, and the allowed actions (talk to employees; person-to-person chat with the owner). Retinue produces a one-time invite code (or link) valid 15 minutes / single use, stored hashed, shown once. The invitee opens "Join a workspace" in their Retinue and enters the host connection details and code. The host gateway receives a join request; the **owner approves** a card that shows: invitee name, forge account, the forge check result ("@aahmad is a collaborator on owner/repo with read access, verified via gh at 14:02"), assigned employees, shared project. On approval the member device is created, cookies are set on the invitee's daemon (stored like a machine link's device token in a user-only file), and a content-free line is written to the host's activity list.
- **Revocation:** the owner removes a member, or turns off one assignment, at any time; the member's cookies and sockets die at once (the same revocation check `remote` already does for devices), and any running member-initiated turn can be stopped. Changing assignments updates the scope immediately but does not delete existing conversations unless the owner chooses.

This reuses the pairing code's shape: 8 characters from a 32-symbol alphabet, 5-minute offer, 5 attempts, owner approval (`crates/retinue-daemon/src/remote/pairing.rs:29-38,179-226,348`). For a workspace invite the owner is already creating the offer, so the code can be longer-lived (15 min) but must still be single-use, hashed at rest, rate-limited, and require owner approval of the join request.

### 7.2 Where the agents run

**An assigned employee is the owner's bot on the owner's machine.** Its turns always run there: the owner's CLI, the owner's model accounts and quotas, the owner's project checkout and `retinue/<slug>` task copy. Nothing about a member ever starts a process on the member's machine on the owner's behalf, and the owner's daemon never accepts a path or command from the member.

**Member-scoped conversations.** The member does not read the owner's conversations with that employee. Each (member, employee, shared project) gets its **own conversation** on the host, marked `memberId`. When the member sends a message:
- The host creates or reuses that member-scoped conversation and starts a normal employee turn in it, with one extra system line: the employee is talking to external collaborator `<name>` in a shared workspace; it works only in the shared project's task copy; its reply and any pull request are visible to the owner; it must not disclose the owner's private information, other projects, memory, credentials or settings.
- The turn is stamped `startedBy: {kind: "member", memberId}` so the owner's window shows "Started by Ahmad", and transcripts are readable by the owner (supervision of the owner's own employees). Member↔employee conversations are stored on the host like any conversation; the owner can archive/delete them; retention is the owner's normal retention.
- **No Full access, ever.** Whatever the employee's default mode, a turn started by a member runs with approval mode capped at `ask` (never `bypass`) and cannot be given Full access by any member action; the daemon refuses `approvalMode: "bypass"` or any equivalent parameter from a member, and the card stays on the owner's desktop/companion. The member cannot answer approval cards (`permission.reply` and `proposal.decide` have no member row).
- **No owner memory, no owner skills the member should not see.** In a member-scoped conversation the employee is not given the owner's personal memory records; project-scoped memory for the shared project may be used if the owner allows it. Skills and tools remain the owner's configuration and are not editable by the member (the member has no `agent.update`, `skills.*`, `memory.*`, `settings.set`, `runtime.*` rows). If a skill's text embeds private information, it should not be used in member turns — the owner controls which employees are assigned.
- **Usage is the owner's.** Every turn spends the owner's quota. Show member-initiated usage separately on the owner's quota/usage page (even before a full cost ledger exists), and cap member turns: per-member concurrent turn limit (for example 1 per member per employee), a per-member rate limit, the existing quiet hours, and a global "pause member turns" switch on the owner's side.
- **The honest residual risk:** the employee is a coding agent with the owner's tools. A crafted member message could try to make it read `C:\Users\owner\...`, the vault or secrets, or other projects, even with the preamble. The fresh conversation, no owner memory, no bypass and owner-only approvals reduce this, and the owner reads the transcript, but the strongest boundary is a **restricted delegate**: a separate bot record cloned from the employee for member work, with only the shared project's task-copy tools and no access to other projects. Recommend offering both; the owner picks per assignment (D4).

### 7.3 What an invitee must never reach

| Never | How it is enforced |
|---|---|
| The owner's files outside the shared project's task copies (other folders, other projects, home folder, other drives) | No `project.browse`, `project.files.search`, `project.content.search`, `file.*`, `terminal.*`, `exec.*`, or `outside.*` row in the member table; the member snapshot names only the shared project's display name, never a path; tool rows are reduced to the generic word (as phones/browsers get, `policy.rs:532,776-822`, `web.rs:934`); the employee's turn stays in the conversation's `retinue/<slug>` task copy; a restricted delegate narrows the tools further |
| The owner's own conversations, other employees and their conversations | Handler scope: a member call is stamped with `memberId` by the gateway; `session.get`/`prompt`/`steer`/`cancel` accept only a session whose `member_id` is this member and whose bot is assigned; `session.list` returns only those; `app.snapshot` is a member projection (assigned employees, shared project, people, member's conversations) |
| The vault and its values | `vault.*` is `never` already (`tiers.json:474` for `vault.reveal`); the member table has no `vault.*` row; the member snapshot omits vault metadata; values never cross to any remote client by rule (`docs/remote/THREAT_MODEL.md:499`) |
| Secrets, credentials, environment values, capability token | `secret.*`, `provider.*`, `account.*`, `runtime.*`, `connector.*`, `external.*` have no member row; `policy.rs` redaction strips sensitive keys and env values (`policy.rs:689`); the member never receives the daemon capability; the member's own cookie only opens member rows |
| Settings (appearance, projects, permissions, Remote, webhooks, telemetry, etc.) | `settings.get`/`settings.set` and every `*.set`/toggle family have no member row; the member snapshot has no settings object; the member cannot write `.retinue.json` trust (`project.sharedSettings.*` is `never`) |
| Other projects on the owner's machine | The member sees only the shared project's name; no project id other than the shared one is accepted anywhere; `project.list` returns only it |
| `owner_*` and `computer_*` (the owner's Windows computer, the linked cloud computer) | Every `owner_computer.*` and `computer.*` row is `never` (`tiers.json:656,621`); no member row exists; the `experimental.ownerComputer` switch is desktop-only and excluded from settings for members |
| Full access (`bypass`) | A member-initiated turn is capped at `ask`; the gateway rejects a `bypass`/`approvalMode` parameter from a member; no member row for `agent.update`, `permission.reply`, `proposal.decide*`; the 30 November Full-access disposition applies only to the owner's own CEO conversation, never to a member |
| Pushing to the base branch, merging, or moving a conversation | No `session.pr.*` (`never` at `tiers.json:2224,2231`), `proposal.decide` (approve), `handoff.*` (machine-only, `web.rs:825`) rows for a member; the owner's PR flow pushes only the conversation's own `retinue/<slug>` branch, never forced, never the base (`pull_request.rs:8-11,321-345`; `worktree.rs:235,372`); the forge's branch protection is the second line; the merge card and "Merged automatically" stay the owner's |
| Pairing, devices, machine management, Remote controls, console, web sessions | `remote.*`, `machine.*`, `web.*`, `console.*`, `push.*` have no member row; a member device cannot approve a device or manage anything |
| Terminal, browser, the linked computer, automations, memory writes, skills, connector OAuth | no member rows; the member snapshot omits them |
| Another member's threads or assignments | handler scope checks on `memberId` for threads and assignments |

### 7.4 Tiers as rows like `tiers.json`

`apps/desktop/src/remote/tiers.json` is the single policy file: 340 method rows and 99 event rows today, embedded in Rust with `include_str!` (`crates/retinue-daemon/src/remote/policy.rs:23-25`) and imported by TypeScript (`apps/desktop/src/remote/remoteTiers.ts`); a parity test fails the build when a daemon method has no row. Rows have the shape `{ "method", "class", "minTier", "why", "params" }`; classes are `read`, `chat`, `approve`, `handoff`, `manage`, `workspace`, `linked`, `never` (`policy.rs:65-83`); tiers are `viewer`, `chat`, `operator` (`policy.rs:33-37`); `authorize` checks class `never`, quiet hours, approvals-from-remote, `minTier`, then `params` rules (`policy.rs:380-439`). The gateway adds checks the table cannot express because it alone knows the caller's kind: `handoff.*` requires `machine` (`remote/web.rs:823-828`), `manage` refuses non-machine and protects own row (`:829-839`), `linked` requires a phone/tablet/browser (`:840-853`), `deviceCall` is stamped for `project.*` (`:906-916`), and the result is redacted by device kind (`:934`).

**Proposed policy change (the smallest that is safe):**

1. Add `member` as the lowest `Tier` (`member < viewer < chat < operator`). A member device is created only by accepting a workspace invite; it can never be raised to another tier.
2. Keep the existing `methods` table untouched for owner devices. Add a second table in the same file, `memberMethods`, with rows of the same shape and `minTier: "member"`. **A member call is looked up only in `memberMethods`**; a method absent from it is denied `forbidden_remote`, even if it is `read`/`viewer` in the owner table. That makes "never for a member" the default rather than a list of exceptions.
3. Add a gateway kind check for class `member` (mirroring `linked_kinds`/`handoff`): only a device of kind `member` may call a `member`-class method, and a member device may call only `memberMethods` rows.
4. The gateway stamps `memberId` (from the authenticated device row, never from the body) into every member call, as it stamps `remoteTier` and `deviceCall` today (`web.rs:883-916`), and writes one content-free activity line per member call (`web.rs:925-932,952-960`).
5. The handler checks scope for every member call: `session.*` against `sessions.member_id` and the assignment table; `workspace.*` against the member's own id and workspace; nothing else. Tests prove a member calling their own employee's conversation succeeds and another conversation, another member's thread, another bot, or the owner's conversation gets the same 404/refusal.

**Member method table (draft rows):**

```json
{ "method": "app.snapshot", "class": "read", "minTier": "member",
  "why": "Builds the member workspace view. The member projection carries only assigned employees (name, role, avatar), the shared project's display name, the workspace's people with presence and custom status, and the member's own conversations and threads. No settings, vault, paths, other bots, other projects or owner conversations.",
  "params": null },
{ "method": "events.replay", "class": "read", "minTier": "member",
  "why": "Replays the member's events after a cursor; filtered by the member event allowlist and reduced for the member profile.",
  "params": null },
{ "method": "session.list", "class": "read", "minTier": "member",
  "why": "Lists only the member's own conversations with assigned employees.",
  "params": null },
{ "method": "session.get", "class": "read", "minTier": "member",
  "why": "Reads one of the member's own conversations. Tool rows are the generic word with no command, output or path, as a phone or browser gets.",
  "params": "memberScoped" },
{ "method": "session.prompt", "class": "chat", "minTier": "member",
  "why": "Prompts an assigned employee in the member's own conversation. Never starts a conversation with an unassigned bot or in the owner's conversation. A turn started this way is capped at ask and can never run in Full access.",
  "params": "memberScoped" },
{ "method": "session.steer", "class": "chat", "minTier": "member",
  "why": "Guides a running turn in the member's own conversation.",
  "params": "memberScoped" },
{ "method": "session.cancel", "class": "chat", "minTier": "member",
  "why": "Stops a running turn in the member's own conversation.",
  "params": "memberScoped" },
{ "method": "message.reaction.toggle", "class": "chat", "minTier": "member",
  "why": "Adds or removes a reaction in the member's own conversation or thread.",
  "params": "memberScoped" },
{ "method": "workspace.assigned.list", "class": "read", "minTier": "member",
  "why": "Lists the employees assigned to this member: name, role and avatar only. Never model, account, tools, settings, memory or other conversations.",
  "params": null },
{ "method": "workspace.people.list", "class": "read", "minTier": "member",
  "why": "Lists the people in the host workspace (the owner and other members the owner allows) with coarse presence and custom status. Never the owner's paired devices, machine names or accounts.",
  "params": null },
{ "method": "workspace.thread.list", "class": "read", "minTier": "member",
  "why": "Lists the person-to-person threads this member is in.",
  "params": null },
{ "method": "workspace.thread.get", "class": "read", "minTier": "member",
  "why": "Reads one thread this member is in.",
  "params": "memberThread" },
{ "method": "workspace.thread.send", "class": "chat", "minTier": "member",
  "why": "Sends a person-to-person message in a thread this member is in. Text only; no attachments or paths.",
  "params": "memberThread" },
{ "method": "workspace.presence.publish", "class": "chat", "minTier": "member",
  "why": "Publishes the member's own online/away state over the live socket. Held in memory only and never stored; the host answers with the other people's states.",
  "params": null },
{ "method": "workspace.status.set", "class": "chat", "minTier": "member",
  "why": "Sets the member's own custom status text and optional clear time. Capped at a short length, stripped of control characters, rendered as text by every client.",
  "params": "memberStatus" }
```

**Everything else is denied by omission.** In particular, the member table has no row for: `settings.*`, `vault.*`, `secret.*`, `provider.*`, `account.*`, `runtime.*`, `connector.*`, `browser.*`, `computer.*`, `owner_computer.*`, `terminal.*`, `exec.*`, `file.*`, `project.*` (even `project.list`; the shared project comes in the snapshot), `outside.*`, `memory.*`, `skills.*`, `automation.*`, `channel.*`, `external.*`, `remote.*`, `machine.*`, `web.*`, `console.*`, `backup.*`, `diagnostics.*`, `telemetry.*`, `quota.*`, `push.*`, `proposal.*`, `permission.*`, `manager.*`, `preset.*`, `stash.*`, `handoff.*`, `session.pr.*`, `session.delete*`, `session.archive`, `agent.*` (create/update/purge; create-conversation is not offered to members), `task.*`, `fanout.*`, `delegation.*`, `subbot.*`, `model.*`, `hook.*`, `import.*`, `media.*`, `search.*`, `worktree.*`, `reach.*`.

**Existing rows that gain a member-aware note (owner table):**

| Row | Change | Why |
|---|---|---|
| `app.snapshot` (tiers.json:5) | `for_kind("member")` returns the member projection, not `redact_snapshot` | Selection is as important as redaction: a redacted full snapshot still carries every bot, project and setting |
| `session.list`, `session.get` (tiers.json:33,40) | Handler filters/refuses when the caller is a member | The same method serves two audiences; the handler knows the session's `member_id` |
| `session.prompt`, `session.steer`, `session.cancel` (tiers.json:691,698,747) | Handler refuses a member prompt outside a member-scoped session; forces non-bypass for member-started turns; stamps `startedBy` | Full access and approval modes are per conversation today; a member turn needs its own cap |
| `permission.reply` (tiers.json:838), `proposal.decide*` (tiers.json:852) | No change to owner rows; the member table omits them | Approvals stay with the owner |
| New desktop-only methods | `workspace.invite.create`, `.list`, `.revoke`, `workspace.member.list`, `.set`, `.remove`, `workspace.assignment.set`, `workspace.collaborator.check`, `workspace.mcpToken.issue`, `.revoke`, `workspace.presence.set` (owner's own status) — all class `never` in the owner table | Every daemon method needs a row in both tables; these are owner-at-desktop actions |

**Events for a member (`memberEvents` or the same `events` map keyed by kind):** allow only `session.changed` (the member's sessions), `turn.completed`, `message.delta`, `message.completed`, `workspace.presence.changed`, `workspace.status.changed`, `workspace.thread.changed`, `workspace.assignment.changed`, `workspace.member.removed`; every other event type is `drop` for a member (today there are 99 event keys; only the listed ones may reach a member, and only for the member's own ids). The event payload for a member is reduced with the member profile: no title from the owner's other conversations, no tool detail, no path. Presence is never a stored event; it rides the live socket only.

**Redaction profile `member`:** extend `RedactOptions::for_kind` (`policy.rs:176-198`) with a `member` profile: like a phone/browser (tool rows are the generic word "Tool", no thinking, no env, no capability/tokens, no vault), plus the member projection and event allowlist. The existing `RedactOptions` is chosen by device kind; a member device is a new kind, so this is a small, testable addition.

### 7.5 The invitee's own Claude via Retinue's MCP

Today the external MCP (`crates/retinue-daemon/src/external.rs`) is one daemon-run token with a per-client level from `viewer` to `owner` (`external.rs:1-19,170-210`), backed by the 39 tools plus `retinue_actions`/`retinue_call` over `agent_actions.json` (the 13 December amendment), and the client runs `retinue-mcp.exe mcp-server --endpoint <file>`. For a member's own Claude:

- Add a **member MCP client** class. On the host, the owner (or the invite flow) issues a member MCP token for one member: 256-bit random, stored hashed, shown once to that member through their workspace link, revocable at any time with the member.
- The token opens an **MCP-over-HTTP endpoint on the host's gateway listener** (same TLS, pin, rate limit), with exactly three tools: `list_assigned_employees` (names/roles only), `message_employee(employee, message)` (creates/uses the member-scoped conversation and starts a turn, same caps as `session.prompt`), `wait_for_reply(conversation, timeout)` / `get_conversation` (member's own conversation only). It has **no** `retinue_actions`, **no** `retinue_call`, no `list_bots`, no file/project/settings/approval tools, and no owner level.
- The MCP tool handlers call the same daemon functions as `session.prompt`/`session.get` with `MemberId` passed in the call context, so the scoping lives in one place.
- The invitee pastes an MCP server entry into their own Claude config (Retinue does not edit another person's config; the existing rule for writing MCP entries is the owner's own desktop, `docs/remote/THREAT_MODEL.md:266`).

### 7.6 Presence and custom status

- The member's Retinue holds the workspace live socket (same `/api/events`-style socket the Remote app uses, authenticated by the member cookie). The host treats an open socket as **online**, no input for 15 minutes or the app hidden as **away**, socket closed as **offline**. Only coarse state is published; no app names, window titles, tool titles, commands or files ever. Presence lives in memory on the host, expires if not renewed (like Buzz's 75 s TTL), and is never in the database, a backup or an event log.
- Custom status: short plain text (for example 64 characters) with an optional clear time (a timestamp the client enforces and the host drops when passed). Rendered as text only; stripped of control characters; never interpreted as Markdown or an instruction. A member can clear it any time.
- Both directions: the member sees the owner's and other members' presence and custom status; the owner sees members'. The owner can hide their own presence from members (appear offline) — a simple switch.
- Offline members' last known state is not shown as online; if the host cannot be reached, the member's workspace entry shows "offline" for the host, not the people's stale presence.

### 7.7 Shared projects and the invite flow, step by step

1. Owner opens Workspace → People → Invite. Enters the invitee's name and forge account (`@handle`), picks the shared project. Retinue refuses a project with no `origin`, an unrecognised remote, or an unreadable `.git`. It runs the forge check (Section 6) through the owner's `gh`/`glab` (or Bitbucket credential if approved); on failure the invite cannot be sent, with the reason ("gh is not signed in", "not a collaborator", "could not verify").
2. Owner picks assigned employees (for example Ada and Grey) and whether they are shared as themselves or as a restricted delegate. Retinue shows one confirmation: "Ahmad will be able to message Ada and Grey in new conversations, read the replies, and request pull requests on owner/repo. He cannot see your files, vault, settings, other projects or other bots. His prompts will ask you for approval as usual unless you set these bots to Ask first." The owner confirms. (A member cannot talk to an employee who is in Full access; Retinue warns and requires the owner to switch that employee's mode or pick a delegate.)
3. Retinue creates the invite (hashed, single use, 15 min) and shows the code/link. The owner sends it however they like (no email is sent by Retinue).
4. The invitee opens their Retinue → "Join a workspace" → enters the host address (the same kind of address a machine link uses: Native HTTPS with pinned certificate, or a Tailscale address; the certificate fingerprint is compared on both screens before the code is sent) and the code.
5. The host shows a join-request card: name, forge account and check result, assignment list, project. The owner approves. The host creates the member, the member device row, the assignments; the invitee's daemon stores the host's address, pinned fingerprint and member cookie/token in a user-only file (like the machine device token under `<data>/machines/`, `docs/remote/THREAT_MODEL.md:252`).
6. The invitee's workspace switcher now has a second workspace. In it: People (owner, maybe other members), Assigned employees (Ada, Grey), Shared project (name only). The member can open a conversation with Ada, or a person-to-person thread with the owner.
7. On every reconnect and daily, the host re-runs the forge check for each shared project. If the person is removed from the forge, that project's sharing is disabled and the owner is told; if the check cannot run, it stays disabled until it can (fail closed).

### 7.8 What is reused, and what is new

| Piece | Reuse or new | How |
|---|---|---|
| Remote gateway (`crates/retinue-daemon/src/remote/mod.rs`, `web.rs`, `native.rs`, `tailscale.rs`) | **Reuse** | Same listener, TLS or Tailscale, `/api/rpc` + `/api/events`, cookie auth, `policy::authorize`, redaction, activity ledger. New: member kind resolution, member table, member scope stamping |
| Device pairing and approval (`remote/pairing.rs`; `remote.pair.confirm`) | **Reuse the mechanism** | One-time code, attempts limit, owner approval card, one-use token, hashed cookie. New: workspace invite table and join-request card with forge check and assignments; kind `member` (must be added explicitly: `kind_of` currently maps anything unknown to `browser`, `pairing.rs:455-458`) |
| Machine links (`machines.rs`, `machine_client.rs`, `machine_stream.rs`) | **Reuse the client pattern** | The invitee's daemon connects as a client: pinned certificate or Tailscale, device token in a user-only file, live event socket with cursor, lower-of-tiers checks. New: the link is to someone else's workspace, scoped to a member, never `operator` |
| Retinue Web (`web/mod.rs`, `web/server.rs`, `web_sessions`) | **Reuse the low-level patterns, not the privilege model** | Retinue Web is the owner's own window with the owner's reach and is loopback-only (`web/mod.rs:1-25`); do not expose it to a member. Reuse its lessons: no capability in the page, one place for session refusals (`session_refusal`), `HttpOnly` cookie, CSP, `Host`/`Origin` checks, and its rejected-methods list for vault and owner-computer. The member UI is rendered by the member's own app against the gateway, like the existing Remote app (`apps/desktop/src/remote/RemoteApp.tsx`) |
| External MCP (`external.rs`, `external_clients.rs`, `agent_actions.json`) | **Reuse the token/level plumbing** | Per-client token, hashed, level, activity line, `retinue-mcp` bridge pattern. New: `member` client class with three scoped tools over the gateway; no `retinue_call`, no `retinue_actions`, no owner level |
| Task copies and PR flow (`worktree.rs`, `pull_request.rs`, `handoff.rs`) | **Reuse** | Every employee turn runs in its `retinue/<slug>` worktree (`worktree.rs:213-235`); PR pushes only that branch, never forced, never base, through `gh`'s own sign-in (`pull_request.rs:8-11,321-345`); `session.pr.*` stays desktop-only (`tiers.json:2224,2231`); add the member attribution line in the PR body |
| Policy file and parity test (`tiers.json`, `policy.rs`, `remoteTiers.ts`, `policyGoldens.test.ts`, `remoteTiers.parity.test.ts`) | **Reuse** | One shared file, Rust and TypeScript readings pinned by goldens; add `member` tier, `memberMethods`, `memberEvents`, a member delivery profile; parity test covers both tables |
| Activity ledger and redaction (`remote/mod.rs` `audit`, `policy.rs` `redact_*`) | **Reuse** | Every member call gets one content-free line ("<member> sent session.prompt in the workspace."); no message text |
| Quota and usage (`quota.rs`, `quota_poll.rs`) | **Reuse**, extend display | Member turns spend the owner's accounts; show member usage separately and cap concurrency/rate |
| Headless Linux host (`docs/operations/linux-host.md`, `THREAT_MODEL.md` §16) | **Optional later** | A host workspace that stays online could run on the owner's VPS; that is still the owner's machine, not a hosted Retinue service |
| **New** | member principal and storage (`workspace_invites`, `workspace_members`, `workspace_assignments`, `sessions.member_id`, member threads), member UI (sidebar People section, workspace switcher, invite dialog, member "Join a workspace"), forge provider module (remote detection, per-forge check, cache, re-verify), member snapshot projection, member event allowlist, member MCP endpoint and token, member turn caps, member usage display, tests and preview fixtures | |

### 7.9 Hosted version later

If Retinue later hosts workspaces, the same principal model carries over unchanged, but a hosted relay would carry message text, presence and status through a machine the owner does not own — a new egress and a new operator trust boundary requiring its own threat-model section and owner decision. Nothing in this research approves it. The nearest dependency-free step would be the existing headless Linux daemon on the owner's own VPS; that is still the owner's computer.

---

## 8. Options compared

| Option | What it is | Cost | Main risk | Verdict |
|---|---|---|---|---|
| **A. Member links to the host gateway (recommended)** | Owner's daemon is the workspace host; invitee's Retinue adds it via a one-time invite and the existing Remote gateway, as a new `member` device kind below `viewer`; assigned employees run on the owner's machine in member-scoped conversations; PR only | M–L: policy table, member scope in handlers, snapshot/event projection, invite/assignment UI, forge-check module, workspace switcher, MCP member class. Reuses most of the gateway, pairing, policy and PR code | An employee with broad tools can be talked into reading owner data; host must be reachable and awake; member consumes owner's quota | Recommended phase 1 |
| **B. Forge-only sharing (no live link)** | The shared project is just a repo the invitee is a collaborator on; the invitee works on their own clone with their own agents; the owner's employees stay private; sharing is PRs only | S: forge check + collaborator settings guidance; no new principal | Safe, but none of the workspace idea: no presence, no messaging assigned employees, no sidebar people | Good first slice only if the owner wants a safe minimal step |
| **C. Hosted Relay now** | A Retinue-hosted service relays workspaces, presence and messages between installations | L: new service, accounts, egress, moderation, data retention | New central plaintext store and operator; new threat model; contradicts "owner's machine" defaults | Defer; needs its own decision |
| **Assignment variant 1: same employee, member-scoped conversation** | Ada and Grey themselves talk to Ahmad, in a separate conversation, with a member-safe preamble, no owner memory, no bypass, owner-only approvals | S–M on top of A | Employee's tools still reach the owner's machine; preamble is a soft boundary | Default for trusted collaborators |
| **Assignment variant 2: restricted delegate** | A separate bot cloned from Ada ("Ada for guests") with only the shared project's task-copy tools, no owner memory, fresh instructions | M: preset copy, tool policy per bot, two bots to maintain/update | More setup and model usage; the owner's real Ada is not the one talking | Stronger boundary; recommend for anyone not fully trusted, and offer per assignment |

**Recommendation:** Option A with assignment variant 1 as the default and variant 2 offered in the invite dialog, and Option B as the safe fallback if the owner wants to ship something small first. Delay Option C.

---

## 9. Threat model additions (for `docs/remote/THREAT_MODEL.md`)

A new section 33, in the style of sections 24–32, with rows WM1–WM15.

| # | Abuse | Mitigation | Residual risk |
|---|---|---|---|
| WM1 | A member's message is a prompt to a coding agent on the owner's computer, so it can ask for files, commands and changes | Member-initiated turns are capped at `ask` and never Full access; approval cards go only to the owner's desktop/companion; the employee works in its `retinue/<slug>` task copy; the owner reads the transcript and can stop the turn or revoke the member | Within whatever the owner's approval mode allows, a prompt can still act on the host. The owner must not assign an employee whose approval mode is Full access |
| WM2 | An employee reveals the owner's private context (memory, other projects, instructions, secrets it can read) to a member | Fresh member-scoped conversation; no owner personal memory; member-safe preamble; assignment names one shared project; member-visible tool rows are the generic word with no detail; optional restricted delegate bot with minimal tools | A coding agent with filesystem/terminal tools can read whatever the owner's OS account can read. This is the biggest risk and only a sandbox/separate account or delegate removes it |
| WM3 | A member reads the owner's conversation with the same employee, or another employee's conversation | Handler scope: gateway stamps `memberId`; `session.*` accepts only sessions with that `member_id`; `session.list` and `app.snapshot` return only the member's | A bug in one handler; pinned by tests per method |
| WM4 | A member reaches files outside the task copy, other projects, or host paths | No project/file/terminal/exec rows in the member table; snapshot names the shared project only; tool rows and paths reduced; member-scoped sessions pinned to the shared project | The employee itself could still print a path in prose; the member-safe preamble and owner supervision are the guard |
| WM5 | A member reaches the vault, secrets, credentials or the capability | No `vault.*`, `secret.*`, `provider.*`, `account.*` rows; the member never receives the capability; the member snapshot omits vault metadata; redaction strips sensitive keys | None expected beyond the employee's own tools (WM2) |
| WM6 | A member changes settings, or their own or another bot's model, tools or skills | `settings.*`, `agent.update`, `skills.*`, `memory.*`, `runtime.*` have no member row; only the owner's desktop can edit an assignment | None expected |
| WM7 | A member turns on Full access or starts `owner_*`/`computer_*` | No member row for `owner_computer.*`, `computer.*`, `permission.reply`, `proposal.decide*`; member turns never bypass; the gateway refuses an `approvalMode`/`bypass` parameter from a member; the owner-computer switch is desktop-only | None expected |
| WM8 | A member pushes to the base branch, merges, or moves a conversation | No `session.pr.*`, `handoff.*`, `proposal.decide*` rows; the owner's PR flow pushes only `retinue/<slug>`, never forced, never base; forge branch protection on the base branch; merge card stays the owner's; `handoff.*` is refused to any non-machine kind (`web.rs:825`) | The owner's own forge account opens the PR (author = owner) unless the invitee works from their own machine; attributed in the PR body |
| WM9 | An invite code is guessed, stolen or replayed | 256-bit single-use code, hashed at rest, 15-minute TTL, rate limited, owner approval of the join request, pinned TLS certificate (Native) or Tailscale, no code in logs, event or activity list | A person who obtains the code and is approved by an inattentive owner gets member access; the approval card names the forge account and the check result |
| WM10 | A forge check is spoofed, stale, or gives a false positive/negative | Run through the forge's own CLI with the owner's sign-in; fixed host allowlist; parse JSON only; `204`/`access_level`/explicit permission semantics; fail closed on error; re-check on reconnect and daily; remove sharing when the person is removed | GitHub's endpoint includes org-wide/team grants; Bitbucket omits workspace/group grants; an owner's `gh` without push access cannot check GitHub at all |
| WM11 | The forge credential leaks | GitHub/GitLab: CLI owns the sign-in; Retinue never reads, copies, passes or logs the token; fixed host; no shell. Bitbucket (if approved): token in Credential Manager, one host, revocable, never returned/logged/backed up | The CLI itself may print diagnostics; the last line is redacted and capped as other outputs are |
| WM12 | Member presence or custom status leaks activity, or status text injects something | Presence is coarse (online/away/offline), in memory, expires, never stored; no app/command/window data; status capped, stripped, rendered as text; owner can appear offline | Presence still reveals that a person is at their computer; documented |
| WM13 | The member's own Claude via the host MCP does more than reach two employees | Member MCP token hashed, shown once, revocable with the member; only three scoped tools; no `retinue_call`/`retinue_actions`; no owner level; same gateway TLS/pin and rate limits; every call logged content-free | The token is a bearer secret on the member's computer; revoking the member kills it |
| WM14 | A member spams turns or burns the owner's quota | Per-member concurrency cap (1 turn per member per employee), per-member rate limit, quiet hours apply, a "pause member turns" switch, usage shown separately, revoke at any time | The owner's accounts pay for every member turn, by design |
| WM15 | A member acts as the owner or is raised in tier | Member is its own device kind and table; gateway refuses any non-member row and stamps the member id; a member cannot pair devices, approve requests, manage anything; its tier can never be raised; revoking the member ends cookies, sockets and MCP tokens at once | A stolen member cookie gives member reach only, until revocation |

---

## 10. Amendments the owner would have to approve

Each would be an `AGENTS.md` dated amendment (and a threat-model section, as previous amendments did). Listed from largest to smallest:

1. **Workspace members are not the owner (new principal).** Someone outside the owner's household can be invited into a workspace on the owner's daemon and paired as a `member` device kind, with reach below `viewer`. This amends the Remote amendment's model ("a paired device is the owner's own") and the machine-link exception ("paired machines are the owner's own", `docs/remote/THREAT_MODEL.md:272`) for this path only, and adds a new entry path (workspace invite + owner-approved join request) alongside device pairing.
2. **A member method table and the `member` tier.** Every daemon method needs a row in `memberMethods` too; a member call is looked up only there and is denied by default; the gateway enforces the kind; the parity test covers both tables. This amends the 17 October tiers rule (viewer/chat/operator only) and the 13 December agent-actions amendment (the owner level and `retinue_call` are not reachable by a member).
3. **Assigned employees and member-scoped conversations.** A member may prompt only employees the owner assigned, in conversations separate from the owner's. A member-started turn is always at `ask`, never Full access; approval cards go only to the owner's desktop/companion; the member cannot change a bot's model, settings or tools; the owner can read member↔employee conversations, change assignments or revoke at any time. This amends the Full access rules and "approvals from remote are off by default" (a member is never an approver) for this path only.
4. **Shared projects through version control only, with a forge collaborator check.** A project is shareable only with a recognised forge `origin` (GitHub, GitLab, Bitbucket; a Jujutsu repo through its git remote). Retinue verifies the member through the forge's own CLI under the owner's existing sign-in (never reading or storing that token); if Bitbucket is supported in phase 1, an owner-entered, narrowly scoped token kept in Windows Credential Manager (Decision D6). A member never browses files, gets a path, clones through the host, pushes to the base branch, or merges; work leaves the host only as a `retinue/<slug>` branch and a pull request; `session.pr.*` stays desktop-only. This amends the "no copied provider authentication" rule for the forge check (delegated CLI is not copying; a stored Bitbucket token would be new) and the 17 November "projects on another machine" rules (which confine a device to a base folder; a member has no folder browse at all).
5. **A member MCP client class for the invitee's own Claude.** The host's Retinue MCP may issue a member-scoped token with three tools (`list_assigned_employees`, `message_employee`, `wait_for_reply`/`get_conversation`), hashed, shown once, revocable, over the gateway; no `retinue_actions`/`retinue_call`, no other tools, no owner level; Retinue does not edit the member's own Claude config. This amends the Wave 14 external MCP rule and the 13 December agent-actions rule for this client class only.
6. **Presence and custom status are content-free and ephemeral.** Online/away/offline only, held in memory, expiring, never stored; custom status is capped plain text with an optional clear time, rendered as text; the owner can appear offline; no activity, app or command data ever. (Fits existing content-free rules; recorded as an amendment because it is new egress of a person's presence between machines.)
7. **Invites, storage and retention.** Workspace invites are single-use, hashed, short-lived and revocable; accepting creates a pending join request that grants nothing until the owner approves; the host stores member records, assignments, member-scoped conversations and threads; the owner can revoke and delete; member content is the owner's to supervise on the owner's machine. (Fits the 17 October "content stays private" rules; adds the new tables and one activity line per member action.)
8. **The hosted version is not approved.** Any Retinue-hosted workspace service is a new egress and a new operator trust boundary, requiring its own owner decision and threat-model section before work starts. (The headless Linux host on the owner's own VPS remains the owner's machine and is covered by existing rules.)

Section 4's Bitbucket token, if chosen, is the only new stored secret and should be named explicitly in amendment 4.

---

## 11. Open questions and what I could not verify

- **Nothing was run.** I did not start Paperclip, Buzz or T3 Code; claims about them are from source and docs. I did not build or test any Retinue change (read-only lane).
- **Paperclip's Agent Chat UI** was not inspected; I read its server routes and docs, not the rendered screen.
- **Buzz custom status for people** was not found in the code I searched (`buzz-app` has presence and profile files but I did not find a per-person custom status field like Slack's). Treat "Buzz has no custom status" as "not found", not absent.
- **Bitbucket workspace/group permissions** are not covered by `/permissions-config/users`; an invitee with access through a workspace or group might not appear there. A false negative is possible.
- **GitLab self-managed** host detection and token handling (hostname patterns, `glab auth status --hostname`) may differ by version; T3's code handles `altssh.gitlab.com` and self-hosted hosts, but Retinue would start with `gitlab.com` plus configurable hosts.
- **Jujutsu** support in Retinue is only a forge check through the git remote; Retinue's worktree code is git-only (`worktree.rs`), so running an employee inside a `.jj` working copy is out of scope and unverified.
- **Employee leakage risk (WM2)** cannot be fully quantified without testing a real member prompt against a real employee with file tools. That test should be done in a sandbox before any beta.
- **The Windows/OS sandbox question:** Retinue has no per-turn OS sandbox today; the plan assumes approvals and the task copy. If the owner wants a hard boundary, that is a bigger piece of work than this document.

---

## 12. Decisions the owner must make

| # | Decision | Options | Recommendation |
|---|---|---|---|
| D1 | Does the workspace live on the owner's daemon (Option A) or is sharing forge-only first (Option B)? | A / B / defer | A, with B as the first slice if a small safe release is preferred |
| D2 | Confirm the member is a new lowest principal (kind `member`, tier below `viewer`), not an owner device tier | yes / other | yes |
| D3 | Is a member's reach capped at assigned employees in separate member-scoped conversations (never the owner's conversations)? | yes / other | yes |
| D4 | When an employee is assigned to a member, is it the employee itself (member-safe preamble, no owner memory) or a restricted delegate bot? | same employee / delegate / owner chooses per assignment | Owner chooses per assignment; default delegate for untrusted people, real employee for trusted ones |
| D5 | Confirm member turns can never run in Full access and approvals always go to the owner's desktop/companion | yes / other | yes |
| D6 | Forge check credentials: GitHub/GitLab via their CLI only; Bitbucket via an owner-entered scoped token in Credential Manager, or defer Bitbucket? | CLI only for now / allow Bitbucket token / defer Bitbucket | CLI only in phase 1; Bitbucket only if the owner approves a stored secret |
| D7 | Should the member's own Claude get a scoped MCP token (three tools) from the host? | yes / later | yes, with the token revocable with the member |
| D8 | Presence scope: coarse online/away/offline and custom status as plain text, with the owner able to appear offline | yes / other | yes |
| D9 | Approve the eight amendments in Section 10 (each recorded in `AGENTS.md` and `docs/remote/THREAT_MODEL.md`) before implementation | all / subset | all, as one amendment block for this path only |

---

## 13. Sources

**Repositories read (shallow clone, outside the repository)**

| Project | Path | Commit read |
|---|---|---|
| Paperclip | `clones\paperclip` | `4ce71b873a55101cc0894818c9ce6a5577f5f27c` (2026-12-14) |
| Buzz | `clones\buzz` | `6aa063dc59d78daa2a8e098ab2502be7c6c78387` (2026-12-14) |
| Buzz app | `clones\buzz-app` | `c8bdd6bff8933f4cbd210617710bd35aaf725cb8` (2026-12-14) |
| T3 Code | `clones\t3code` | `e98af32504402209f4abb83cbaaf2f447322a0a1` (2026-12-14) |

**Paperclip files cited:** `doc/plans/2026-02-21-humans-and-permissions.md`, `doc/spec/invite-flow.md`, `doc/agent-permission-defaults.md`, `doc/agent-interaction-permissions.md`, `docs/guides/agent-developer/heartbeat-protocol.md`, `packages/shared/src/constants.ts`, `packages/shared/src/agent-interaction-permissions.ts`, `packages/db/src/schema/invites.ts`, `server/src/routes/access.ts`, `server/src/routes/authz.ts`, `server/src/routes/agent-person-authz.ts`, `server/src/routes/agent-chat-messages.ts`, `server/src/services/company-member-roles.ts`, `server/src/lib/agent-permissions.ts`.
**Buzz files cited:** (buzz) `crates/buzz-core/src/{invite.rs,channel.rs,presence.rs,kind.rs,git_perms.rs}`, `crates/buzz-db/src/store/{relay_members.rs,relay_invite.rs,relay_invite/manage.rs}`, `crates/buzz-relay/src/api/invites.rs`, `docs/{owned-agent-discovery.md,remote-agents.md,git-governance.md}`, `README.md`; (buzz-app) `docs/buzz-help.md`, `src/features/presence/{presence.ts,hosted.ts}`, `src/features/solo/workspace.ts`, `src/features/communities/CommunityPicker.tsx`.
**T3 Code files cited:** `packages/source-control-definitions/src/registry.ts`, `packages/source-control-core/src/server/discovery.ts`, `packages/source-control-{github,gitlab,bitbucket,azure-devops,forgejo,gitcafe,cursor-origin,tanstack-source}/src/shared/definition.ts`, `packages/source-control-{github,gitlab,bitbucket,azure-devops}/src/server/*`, `packages/contracts/src/vcs.ts`, `apps/server/src/sourceControl/{SourceControlDiscovery.ts,SourceControlSignIn.ts,builtInDrivers.ts,SourceControlProviderRegistry.ts}`, `apps/server/src/orchestration-v2/PullRequestSyncReactor.ts`.
**Retinue files cited:** `AGENTS.md`, `docs/remote/THREAT_MODEL.md`, `docs/research/deep-dive-2026-12-14/employee-ades.md`, `apps/desktop/src/remote/tiers.json`, `apps/desktop/src/remote/remoteTiers.ts`, `crates/retinue-daemon/src/remote/{policy.rs,mod.rs,web.rs,pairing.rs,native.rs,tailscale.rs}`, `crates/retinue-daemon/src/{machines.rs,machine_client.rs,machine_stream.rs,handoff.rs,worktree.rs,pull_request.rs,external.rs,external_clients.rs,agent_actions.json,issue_report.rs,scaffold.rs}`, `crates/retinue-daemon/src/web/{mod.rs,server.rs}`, `crates/retinue-storage/src/web_sessions.rs`, `docs/operations/linux-host.md`.
**Web docs read through search/fetch (2026-12-14):**
- Slack: https://slack.com/help/articles/360018112273-Types-of-roles-in-Slack · https://slack.com/help/articles/201314026-Permissions-by-role-in-Slack · https://slack.com/help/articles/202518103-Understand-guest-roles-in-Slack · https://slack.com/help/articles/115004151203-Slack-Connect-guide--Work-with-external-organizations · https://slack.com/help/articles/360035092414-Use-Slack-Connect-to-work-with-other-companies-in-channels · https://slack.com/help/articles/1500002200741-Switch-between-workspaces · https://slack.com/help/articles/201864558-Set-your-Slack-status-and-availability · https://slack.com/help/articles/20584016893843-Set-your-out-of-office-status · https://docs.slack.dev/apis/web-api/user-presence-and-status
- GitHub: https://docs.github.com/en/rest/collaborators/collaborators
- GitLab: https://docs.gitlab.com/api/project_members/
- Bitbucket: https://developer.atlassian.com/cloud/bitbucket/rest/api-group-repositories/
- Buzz: https://github.com/block/buzz · https://github.com/block/buzz-app · https://block.xyz/inside/introducing-buzz-where-humans-and-agents-work-together

---

## 14. Proposed skill text (read-only lane; for the Director to apply)

Under "How to do a task", step 2, after the employee-ADEs paragraph in `.claude/skills/retinue-development/SKILL.md`:

> For a question about *workspaces, inviting people, external members or per-person agent access* — Slack-like invites, guest roles, presence, forge collaborator checks, member tiers — start from `docs/research/groups-2026-12-14/workspaces.md`. Paperclip (`paperclipai/paperclip`) has the membership/invite model; Buzz (`block/buzz` + `block/buzz-app`, Apache-2.0) is the closest product with communities, v2 invite links, channel roles and ephemeral presence; T3 Code (`pingdotgg/t3code`) has the forge-provider detection/auth pattern but no working Jujutsu driver. A member is a new lowest principal below `viewer` with its own table in `apps/desktop/src/remote/tiers.json`, never an owner device tier.
