# Credits

Mimamsa is free software under the GNU General Public License, version 3 or
later. See [LICENSE](LICENSE).

It contains work by others:

- **[Mapache](https://github.com/oxcar/mapache)**, GPL-3.0-or-later. The UI kit
  in `crates/ui` is adapted from its `crates/app/src/ui` at commit 8ebe7fa.
  Changed in December 2026: moved to egui 0.38, map and translation parts
  removed, readable names added to every control, and colours, icons and some
  layouts changed.
- **[Inter](https://rsms.me/inter/)** and
  **[JetBrains Mono](https://www.jetbrains.com/lp/mono/)**, SIL Open Font
  License 1.1. Texts: `crates/ui/assets/fonts/Inter-LICENSE.txt` and
  `JetBrainsMono-OFL.txt`.
- **[Lucide](https://lucide.dev)** icons, ISC License. The icon font's
  characters were moved to another range by `scripts/icon-font`. Text:
  `crates/ui/assets/fonts/Lucide-LICENSE.txt`.

The libraries it is built with are listed in `Cargo.lock`, each under its own
licence.

SmartPLS, SPSS and Stata are trademarks of their owners. Mimamsa isn't made or
endorsed by them.
