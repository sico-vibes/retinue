# Bundled icon packs

| Pack | Package and pinned version | Licence |
| --- | --- | --- |
| Lucide | [lucide-react 0.468.0](https://www.npmjs.com/package/lucide-react/v/0.468.0) | ISC, with portions from Feather under MIT |
| Kubai colour and Kubai line | [kubai-icons-react 0.23.1](https://icons.kubai.design/docs/react/) and its `kubai-icons` 0.23.1 runtime | MIT |
| Phosphor | [@phosphor-icons/react 2.1.10](https://github.com/phosphor-icons/react) | MIT |
| Tabler | [@tabler/icons-react 3.56.0](https://github.com/tabler/tabler-icons) and its `@tabler/icons` 3.56.0 dependency | MIT |

The upstream notices are in [LICENSE.md](../../apps/desktop/src/ui/icons/LICENSE.md). The desktop app bundles the icons locally. Run `node apps/desktop/src/ui/icons/generate.mjs` after adding a Lucide import or upgrading an icon package, and review the regenerated maps. Lucide supplies the glyph when a pack has no mapped equivalent.
