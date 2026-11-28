<p align="center">
  <img src="launcher/assets/resource_splash.png" alt="Project Alpha" width="100%">
</p>

<h1 align="center">Project Alpha</h1>

<p align="center">
  <b>An Xbox Series → Windows compatibility layer tuned for 8 GB NVIDIA cards and 16 GB PCs.</b><br>
  <a href="README.md">Português</a> · English · <a href="https://discord.gg/YhvqMpd7d">Discord</a>
</p>

> [!IMPORTANT]
> **This repository contains no game files, keys or NVIDIA files.** You need your own legally obtained copy of the
> game. `Get-NVIDIA-DLSS.cmd` fetches the DLSS files from NVIDIA.

## In short

Project Alpha runs Xbox Series games on Windows by translating, at run time, what the game asks of the console (memory,
system, graphics, audio, input) into what the PC understands. It is a fork of
[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) with one goal: **stay stable on ordinary PCs**
(8 GB card, 16 GB RAM), where the original closes within minutes.

## Architecture

The game is native x64 code, so the PC's CPU runs it directly (no CPU emulation). The work is everything the game
expects from the console:

| Module | Folder | Role |
|---|---|---|
| PE | `crates/victory-pe` | Reads the console executable and its import tables. |
| Loader | `crates/victory-loader` | Maps the game, binds imports, creates threads and TLS, handles the few console-only instructions. |
| HLE | `crates/victory-hle` | Re-implements the console's system APIs (memory, files, saves, input, audio, network) on Windows. |
| GPU | `crates/victory-gpu` | Translates the console's Direct3D 12.X to PC Direct3D 12; Project Alpha's memory guard lives here. |
| Shaders | `crates/victory-shader` | Converts console GPU shaders (RDNA ISA, wave64) to DXIL (wave32 on NVIDIA). |
| Pipelines | `crates/victory-pipeline` | Shader cache and pipeline library. |
| Formats | `crates/victory-formats` | Console textures and XMA audio. |
| App | `apps/victory` | `victory.exe`. |

**Why memory is the critical point:** the console has one memory shared by CPU and GPU; the PC has two. The layer keeps
copies of game memory on the card. On an 8 GB card, video memory over budget is moved by Windows into shared (locked)
system RAM, and with 16 GB the run dies. Project Alpha keeps the card within budget: lower mips instead of black
textures, near-empty texture blocks given back, idle host memory reclaimed safely, pipelines built one at a time while
RAM is short.

## What changes (switch, default)

- Active VRAM budget (`VICTORY_VRAM_BUDGET`, on) · adaptive mip drop (`VICTORY_TEXTURE_MIP_DROP`) · packed mip tail always given (`VICTORY_TILES_TAIL_ALWAYS`, on) · pool drain (`VICTORY_POOL_DRAIN`, on) · residency priority (`VICTORY_RESIDENCY_PRIORITY`, experimental)
- Series S render-target reserve 1,536 MB · ReBAR windows on PCs with ≤ 20 GB RAM (`VICTORY_WINDOWS_BAR_MB`)
- Emergency reclaim with floor and backoff (`VICTORY_EMERGENCY_RECLAIM`, `VICTORY_RECLAIM_BACKOFF`) · list/prelude retries · pipeline RAM gate (`VICTORY_PIPELINE_RAM_GATE`)
- RT miss while structures are not built (`VICTORY_RT_MISS`) · own pipeline library (`VICTORY_LIBRARY_OWN`)
- Test tools: fast boot, save slots, frame log

**Measured** (RTX 4060 8 GB, 16 GB, Series S profile, DLSS Performance, no frame generation, no ray tracing):
26–28 fps in the world (13–17 in the original with VRAM over budget); cutscenes at the game's 30 fps cap. A crash
(`0x887A0001`) in builds `f728a52`–`92c2e25` was bisected to `f728a52` and reverted in `18b0aab`; re-verification in
play is in progress.

## How to play

```powershell
cargo build --release -p victory --locked   # once
.\Get-NVIDIA-DLSS.cmd                        # once
.\launcher-sp\launcher-sp.cmd                # detects your PC and picks the settings
```

The launcher detects GPU, VRAM, RAM, CPU, HAGS and ReBAR, picks console profile, DLSS mode, frame generation, ray
tracing and mip drop (each with its reason), warns about apps holding RAM, and explains why the game closed if it does.

## Credits

Base: [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA). Ported with credit in each
commit: [ZigZagBoi1/ScarlettPort](https://github.com/ZigZagBoi1/ScarlettPort),
[crossducking/RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN),
[readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound),
[Op-lite/victory-scarlett](https://github.com/Op-lite/victory-scarlett),
[fxceless/victory-fork](https://github.com/fxceless/victory-fork), [Marvisak/VIctory](https://github.com/Marvisak/VIctory).
GPL-3.0-or-later. Independent project, not affiliated with any developer, publisher or hardware vendor.
