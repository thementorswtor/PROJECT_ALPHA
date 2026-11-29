# Credits

- **ScarlettPort launcher** (github.com/ZigZagBoi1/ScarlettPort, `launcher/`, GPL): this launcher
  is adapted from it. Kept, with changes: the design system and widgets (`src/theme.rs`), the
  window shell and page layout, the game folder search (`src/search.rs`), the shape of the file
  verification, save backups, update check and hardware report, `strip_ansi`, the `--help`
  command parsing and the path scrubbing. Its art is not used.
- **VIctory-NVIDIA** (github.com/trustno1-coder/VIctory-NVIDIA), which Project Alpha is based on:
  the runtime this launcher starts, its F1 menu and its command line.
- The earlier PowerShell launcher of this repository (now removed): the hardware detection, the
  automatic settings and their reasons, the environment of a start and the exit reasons were
  ported from it.
- Art in `assets/`: Project Alpha's own.
- Discord and GitHub marks (`assets/icons/discord.svg`, `assets/icons/github.svg`): from
  **Simple Icons** (github.com/simple-icons/simple-icons, `icons/`), CC0 1.0 (public domain
  dedication); the files are kept as published. The brands themselves belong to Discord Inc. and
  GitHub Inc.
- Controller and button art on the Controle page (`assets/pads/`): **Input Prompts by Kenney
  (kenney.nl), CC0** 1.0 (public domain dedication), version 1.5A; the files keep Kenney's names
  and shapes (see `assets/pads/LICENSE-Kenney.txt`). The console brands belong to their owners.
- The look follows Apple's "Liquid Glass" design language (approximated; no Apple assets used).
- Mouse and keyboard bindings: the format and the defaults are the repository's `bindings.ini`
  (read by `crates/victory-hle/src/modules/mnk.rs`, from ItsMK1/VIctory-MnK-patches, GPL-3.0).
- Fonts: Segoe UI Variable and Segoe UI from Windows, read at run time (none shipped).
- NVIDIA Streamline / DLSS and Microsoft's D3D12 Agility runtime are fetched only when the player
  asks, from NVIDIA's and Microsoft's own sources, under their licences.

License: GPL-3.0-or-later.
