# Credits

- **ScarlettPort launcher** (github.com/ZigZagBoi1/ScarlettPort, `launcher/`, GPL): this launcher
  is adapted from it. Kept, with changes: the design system and widgets (`src/theme.rs`), the
  window shell and page layout, the game folder search (`src/search.rs`), the shape of the file
  verification, save backups, update check and hardware report, `strip_ansi`, the `--help`
  command parsing and the path scrubbing. Its art is not used.
- **VIctory-NVIDIA** (github.com/trustno1-coder/VIctory-NVIDIA), which Project Alpha is based on:
  the runtime this launcher starts, its F1 menu and its command line.
- **launcher-sp** (this repository): the hardware detection, the automatic settings and their
  reasons, the environment of a start and the exit reasons are ported from its `common.ps1`.
- Art in `assets/`: Project Alpha's own.
- Fonts: Segoe UI from Windows, read at run time (none shipped).
- NVIDIA Streamline / DLSS and Microsoft's D3D12 Agility runtime are fetched only when the player
  asks, from NVIDIA's and Microsoft's own sources, under their licences.

License: GPL-3.0-or-later.
