# UI libraries: licence, runtime, and what fits Retinue

Lane G8, 11 December 2026. Nine libraries the owner named, plus the two already vendored under
`apps/desktop/src/ui/kits/`. Read this before copying a component.

**The rule this file exists to protect:** never vendor a Pro or paid component. Every kit Retinue copies gets its own
folder with a `LICENSE.md` naming the source, the date and every change — the convention `ui/kits/designme/LICENSE.md`
and `ui/kits/uilibrary/LICENSE.md` already set.

Markers as in [projects.md](projects.md). Licence values are **[api]** (the GitHub API on 11 December 2026), **[read]**
(the licence file or the site's own text), or **[docs]** (the site's pricing page).

## The table

| Library | Licence | Free vs Pro | Runtime it needs | Public repository may include it? | Stars |
|---|---|---|---|---|---|
| **reactbits.dev** | **MIT + Commons Clause** [read: `DavidHDev/react-bits` `LICENSE.md` line 1] | Free components; **Pro** at `pro.reactbits.dev` (paid) | React; most components need `motion` (framer-motion) or GSAP; styles ship as plain CSS, Tailwind or CSS-modules variants | **Yes**, free ones, with the notice and the Commons Clause kept: “use … as part of an application, website, or product … do not sell the Software itself” [read] | 54.0k |
| **diceui.com** | **MIT** [api: `sadmann7/diceui`] | All free; no Pro tier found | React + **Radix UI** primitives + Tailwind; shadcn CLI | **Yes** | 2.1k |
| **kokonutui.com** | **MIT** [api: `kokonut-labs/kokonutui`] | Free; 100+ components | React + Tailwind + `motion`; some use Lucide | **Yes** | 2.5k |
| **coss.com/ui** | **MIT** [api: `cosscom/ui`] | Free; it is Cal.com's own design system | React + **Base UI** (not Radix — it ships a “Migrating from Radix” page) + Tailwind | **Yes** | 11.3k |
| **base-ui.com** | **MIT** [api: `mui/base-ui`] | Free | React only; **unstyled**, no Tailwind, no motion | **Yes** | 11.6k |
| **tailark.com** | Free tier and **Pro $249 one-time** [docs: pricing page, 11 Dec 2026] | Free pages/blocks/snippets; Pro adds “hundreds of premium blocks” | Next.js + Tailwind + shadcn | Free blocks only, and they are *copied blocks*, not a package — check each block's page; **never a Pro block** | — (no public repo) |
| **motion-primitives.com** | **MIT** [api: `ibelick/motion-primitives`] | Free | React + `motion` + Tailwind | **Yes** | 7.2k |
| **skiper-ui.com** | Free tier and **Pro $129 one-time** [docs: pricing page, 11 Dec 2026] | “106+ premium components”; a free subset via shadcn CLI | Next.js + shadcn + **`motion`** | Free subset only if its page says so; **no Pro** | — (no public repo) |
| **craftwork.design** | **Commercial Licence** with every purchase/freebie/Pro; **Extended Licence** for products you sell or teams over 20 [read: `craftwork.design/license`] | Freebies + paid packs + Pro Access | none (Figma files, illustrations, 3D, coded templates) | **No** — “You can't sell, share, or give away the asset files themselves”; an open repository is redistribution | — |
| **uilibrary.dev** *(already vendored)* | **MIT** free components; **Pro** blocks [read: `ui/kits/uilibrary/LICENSE.md`] | Free kit vendored; Pro forbids a public repository and a design system others build with | React + its own CSS (`kit.css` adapts its tokens) | Free only | — |
| **designme.dev** *(already vendored)* | **MIT** [read: `ui/kits/designme/LICENSE.md`] | Free registry components (banner, status pill, thinking states, step loader, decision prompt) | React + Tailwind-derived classes, compiled into `designme.css` | **Yes** | — |
| **chatcn.dev** | **chatcn licence** (not open source): commercial use and shipping inside an end product allowed, even with public source; no redistribution as a kit, no public registry, no competing product, keep the notice [read: `chatcn.dev/docs/license`, 8 Dec 2026] | 224 free components; **Pro $99 one-time** (528 more, private registry) [docs] | React 19 + **Tailwind v4** + Base UI or Radix + `--chatcn-*` tokens; Motion, Shiki, KaTeX, Mermaid on first use | Free items only, inside Retinue; copied files carry **no licence header**, so add the notice ourselves. Full study: [chatcn-2026-12/report.md](../chatcn-2026-12/report.md) | — (no public repo) |

Two entries have no repository because there is nothing to clone: Tailark and Skiper UI publish copy-paste blocks, and
Craftwork publishes files. “No public repository” is not the same as “not allowed in one” — for those three, the answer
is decided by their licence text, not by whether a repo exists.

## How each fits Retinue, component by component

Retinue is hand-written CSS over tokens (`--corner`, `--surface-*`, `--text-*`), not Tailwind. Every component below
therefore needs its Tailwind classes translated into a stylesheet that reads Retinue's tokens; the effort column is
about that translation, not about the code.

### reactbits.dev (4 already vendored: GradientASCII, Lanyard, MetallicPaint, LatticeLoader)

| Component | Screen it fits | Effort |
|---|---|---|
| **LatticeLoader** (already used) | the thinking state in a conversation header | done |
| **CountUp** | Usage page numbers — but only for values Retinue actually has | low |
| **AnimatedList** | the task board when a card moves column | medium (motion) |
| **Dock** | bottom action bar in the companion — careful, Retinue forbids pills/circles for controls | medium |

Commons Clause consequence: Retinue may ship these inside the app forever, including a paid app; it may not sell the
components themselves or a competing component library built from them. A theme market that *sells themes* containing
these components would need a legal read first — flag it before the market ships.

### diceui.com

| Component | Screen it fits | Why |
|---|---|---|
| **Data Table** | Tasks board's table view; Virtualised? it is a real table with sorting | replaces hand-rolled tables |
| **Stepper** | Bot wizard (existing `BotWizard.tsx` flow) | already the shape of the wizard |
| **Tags Input** | approval rules, skill filters, connector scopes | `ApprovalRulesPage`, `SkillsPage` |
| **Combobox** | model picker in the composer (`ComposerModel` equivalent) | searchable |
| **Timeline** | Activity page | matches the existing activity list |

### kokonutui.com

| Component | Screen it fits | Why |
|---|---|---|
| **AI prompt input** | composer variants | but Retinue's composer is bespoke; read for ideas, do not replace |
| **Text shimmer / loader** | “Working” line | overlaps the thinking loaders Retinue already has |
| **Action search** | command palette (`QuickSwitcher`) | |
| **Skeleton** | conversation loading | Retinue has `skeleton.css` already |
| **Card variants** | usage/analytics cards | |

### coss.com/ui

| Component | Screen it fits | Why |
|---|---|---|
| **Alert Dialog** | merge card, delete-bot confirm | accessible, Base UI |
| **Sidebar** patterns | Professional mode | |
| **Command** | quick switcher | |
| **Toast** | save/undo notices | |
| **Composer** (new) | the chat composer | worth reading for Base UI idioms |

### base-ui.com

Not a visual library: unstyled primitives. The value is replacing hand-rolled menus, selects, tooltips, popovers and
switches — `ui/Tip.tsx`, `ui/SelectMenu.tsx`-style components — with ones that already handle focus, keyboard and
screen readers. Retinue's own styles then apply, which is the cheapest way to get accessibility right without changing
the look. **This is the highest-value row in the table.**

### tailark.com

Marketing only. `apps/site` (the website) could use a free hero/features/pricing block; the app itself needs none. Pro
blocks are out of bounds for a public repository.

### motion-primitives.com

| Component | Screen it fits | Why |
|---|---|---|
| **Text Shimmer** | the live “Working for 0:42” line | matches T3's shimmer rule (only where there is no number) |
| **Animated Tabs** | Settings sections | |
| **Animated Number** | quota percentages | |
| **Blur Fade** | list entrance | use sparingly |

### skiper-ui.com

The library is built for expressive marketing sites (marquees, tickers, hover galleries). Under Retinue's design law
(flat surfaces, no glow, no decorative gradients) almost none of it fits. Two worth reading: a **ticker** for a status
strip, and an **animated counter**. The Pro set is paid and out of bounds.

### craftwork.design

Assets, not code: illustrations, 3D renders, Figma UI kits. Two possible uses, both outside the app: the website's empty
and error illustrations, and the theme market's preview images. **Never vendor an asset file**: the licence forbids
sharing them, and an open repository is sharing. Buying the Extended Licence is the only route for “an asset inside a
product the buyer gets”.

## What to do first (recommendation)

1. **Base UI for the primitives Retinue hand-rolled** (menus, selects, tooltips, switches). MIT, no styles, keeps the
   look, fixes accessibility. One kit folder, one licence note.
2. **Motion Primitives' Text Shimmer** for the live status line, because T3's rule (shimmer only where there is no
   number) needs a shimmer that is not a spinner.
3. **Dice UI's Data Table and Stepper** if the tasks board and bot wizard are due a rework anyway; they are the two
   places where a hand-rolled component costs the most.
4. **Read coss.com/ui's Base UI idioms** before writing a new dialog or combobox, instead of copying it.
5. **Nothing from Craftwork into the repository**, and nothing Pro from Tailark, Skiper, React Bits or UI Library.

## Still open

- Whether any Retinue surface is intended to be sold to others (a template, a theme market) — that alone decides
  whether the Commons Clause on React Bits matters.
- The exact licence of each Tailark/Skiper *free* block; their pricing pages describe tiers, but a block's page carries
  the term, and I did not read 400 of them.
