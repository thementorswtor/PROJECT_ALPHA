<p align="center">
  <img src="launcher/assets/resource_splash.png" alt="Project Alpha" width="100%">
</p>

<h1 align="center">Project Alpha</h1>

<p align="center">
  <b>An Xbox Series → Windows compatibility layer, tuned for 8 GB NVIDIA cards and 16 GB PCs.</b>
</p>

<p align="center">
  <a href="https://discord.gg/YhvqMpd7d"><img alt="Discord" src="https://img.shields.io/badge/Discord-Project%20Alpha-5865F2?logo=discord&logoColor=white"></a>
  <img alt="License GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue">
  <img alt="Rust" src="https://img.shields.io/badge/made%20with-Rust-orange?logo=rust">
  <img alt="Direct3D 12" src="https://img.shields.io/badge/API-Direct3D%2012-0078D4">
  <img alt="NVIDIA RTX" src="https://img.shields.io/badge/GPU-NVIDIA%20RTX-76B900?logo=nvidia&logoColor=white">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows">
</p>

<p align="center">
  <a href="#️-architecture">Architecture</a> ·
  <a href="#-what-project-alpha-changes">What changes</a> ·
  <a href="#-how-to-play">How to play</a> ·
  <a href="#-launcher">Launcher</a> ·
  <a href="#-troubleshooting">Troubleshooting</a> ·
  <a href="README.md">Português</a>
</p>

> [!IMPORTANT]
> **This repository contains no game files, keys or NVIDIA files.** You need your own legally obtained copy of the
> game. The DLSS files are downloaded straight from NVIDIA by `Get-NVIDIA-DLSS.cmd`.

---

## ✨ In short

Project Alpha runs **Xbox Series** games on **Windows** by translating, at run time, what the game asks of the console
(memory, system, graphics, audio, input) into what the PC understands. It is a fork of
[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) with one focus: **running stably on ordinary PCs**,
with an 8 GB card and 16 GB of RAM, where the original closes within minutes.

<table>
<tr>
<td align="center" width="25%">🧠<br><b>Active VRAM budget</b><br><sub>the card never overflows into RAM</sub></td>
<td align="center" width="25%">🖼️<br><b>No black textures</b><br><sub>smaller mips instead of holes</sub></td>
<td align="center" width="25%">🛡️<br><b>Memory protection</b><br><sub>safe reclaim before it runs out</sub></td>
<td align="center" width="25%">🚀<br><b>Smart launcher</b><br><sub>detects your PC and sets itself up</sub></td>
</tr>
</table>

---

## 🏗️ Architecture

The game is a native x64 executable, so **the PC's processor runs the game's code directly**: there is no CPU emulation.
The work is everything the game expects from the console: its operating system, its unified memory, its graphics API
and the shaders compiled for its GPU.

```mermaid
flowchart LR
    subgraph GAME["🎮 Game (Xbox Series executable)"]
        CODE["Game's x64 code"]
    end

    subgraph ALPHA["⚙️ Project Alpha"]
        direction TB
        LOADER["<b>Loader</b><br/>maps the executable,<br/>resolves imports,<br/>threads and TLS"]
        HLE["<b>HLE</b><br/>console system:<br/>memory, files, saves,<br/>input, audio, network"]
        GPU["<b>Graphics layer</b><br/>console API → Direct3D 12"]
        SHADER["<b>Shader translator</b><br/>console GPU ISA → DXIL"]
        GUARD["<b>Memory guard</b><br/>VRAM budget,<br/>mips, reclaim"]
    end

    subgraph PC["🖥️ PC"]
        CPU["x64 CPU"]
        D3D["Direct3D 12 + NVIDIA driver"]
        DLSS["DLSS (Streamline)"]
    end

    CODE -- runs directly --> CPU
    CODE -- system calls --> HLE
    CODE -- graphics commands --> GPU
    LOADER --> CODE
    GPU --> SHADER
    GPU <--> GUARD
    SHADER --> D3D
    GPU --> D3D
    GPU --> DLSS
```

### The pieces, one by one

| Module | Folder | What it does |
|---|---|---|
| 📦 **PE** | `crates/victory-pe` | Reads the console executable (PE format) and its import tables. |
| 🚚 **Loader** | `crates/victory-loader` | Maps the game into memory, binds every imported function to the right implementation, creates threads and TLS, and handles the few instructions the console has and the PC does not. |
| 🧩 **HLE** | `crates/victory-hle` | *High-Level Emulation*: re-implements the console's and the GDK's system APIs (`XGameRuntime`, `XMem` memory, files, saves, `GameInput`, audio, network) on top of Windows. |
| 🎨 **GPU** | `crates/victory-gpu` | Translates the console's graphics API (Direct3D 12.X, `d3d12_xs.dll`) to PC Direct3D 12: resources, descriptors, command lists, submission, textures, upscaling and Project Alpha's memory guard. |
| 🔤 **Shaders** | `crates/victory-shader` | Converts shaders already compiled for the console GPU (RDNA ISA, *wave64*) into DXIL for the PC GPU (*wave32* on NVIDIA). |
| 🗃️ **Pipelines** | `crates/victory-pipeline` | Cache of translated shaders and the pipeline library, so nothing is rebuilt every start. |
| 🎞️ **Formats** | `crates/victory-formats` | Console textures (tiling, compression) and XMA audio. |
| ⚙️ **Core** | `crates/victory-core` | Configuration, save slots, logging and policies. |
| ▶️ **App** | `apps/victory` | The `victory.exe` executable: prepares, maps and runs the game. |

### The path of a frame

```mermaid
sequenceDiagram
    autonumber
    participant J as 🎮 Game
    participant G as 🎨 Graphics layer
    participant M as 🧠 Memory guard
    participant S as 🔤 Shaders
    participant D as 🖥️ D3D12 / GPU

    J->>G: records command lists (console API)
    G->>S: new shader? translate to DXIL (once, then cached)
    S-->>G: pipeline ready (pipeline library)
    G->>M: I need card memory for textures and copies
    M-->>G: within budget? reclaim or lower mips
    G->>D: translated lists + copies of game memory
    D-->>G: frame done
    G->>D: upscaling (DLSS) and Present
    G-->>J: gives back what the GPU wrote to game memory
```

### Why memory is the critical point

On the console, CPU and GPU share **one memory**. On the PC there are **two**: RAM and VRAM. The layer keeps copies of
game memory on the card and keeps both in sync every frame. On an 8 GB card that gets tight: once VRAM goes over budget,
Windows moves the excess into **shared memory**, which is **locked system RAM**. With 16 GB, it runs out and the game
dies.

```mermaid
flowchart LR
    A["Textures + copies<br/>+ render targets"] --> B{"VRAM within<br/>budget?"}
    B -- yes --> OK["✅ everything on the card<br/>stable frames"]
    B -- no --> C["Windows moves the excess<br/>into shared RAM"]
    C --> D["locked RAM grows"]
    D --> E["💥 GPU hangs or<br/>memory runs out"]
    B -. "Project Alpha" .-> F["🧠 lowers mips,<br/>gives blocks back,<br/>reclaims idle memory"]
    F --> OK
```

---

## 🧠 What Project Alpha changes

### The active VRAM budget

Every second the guard reads the card's real usage and reacts, with hysteresis so it does not flap:

```mermaid
stateDiagram-v2
    direction LR
    [*] --> Room
    Room --> Tight: use above 90% of the limit
    Tight --> Over: at the limit or shared RAM above 80%
    Over --> Tight: use below 97%
    Tight --> Room: use below 85%
    Room: Room - textures at full resolution
    Tight: Tight - new textures one mip down
    Over: Over - two mips down, nothing grows, idle blocks given back
```

### Every change

<details open>
<summary><b>🧠 Video memory</b></summary>

| Change | Switch (default) |
|---|---|
| Active VRAM budget (`QueryVideoMemoryInfo` + budget-change notifications) | `VICTORY_VRAM_BUDGET` (on) |
| Smaller mips instead of black textures (adaptive 0/1/2, or fixed) | `VICTORY_TEXTURE_MIP_DROP` (adaptive) |
| Every texture gets at least its small mips | `VICTORY_TILES_TAIL_ALWAYS` (on) |
| Near-empty texture blocks emptied and given back | `VICTORY_POOL_DRAIN` (on) |
| Residency priorities; empty blocks evicted when over budget | `VICTORY_RESIDENCY_PRIORITY` (**experimental**) |
| Render-target reserve sized for the Series S profile (1,536 MB) | `VICTORY_CARD_ROOM_FOR_TARGETS_MB` |
| Copies of game memory in VRAM through ReBAR on PCs with ≤ 20 GB RAM | `VICTORY_WINDOWS_BAR_MB` (1024 there) |

</details>

<details open>
<summary><b>🛡️ Stability and RAM</b></summary>

| Change | Switch (default) |
|---|---|
| Idle memory reclaimed when RAM gets tight, only after the GPU is done with it | `VICTORY_EMERGENCY_RECLAIM` (on) |
| A floor sized to demand and a growing back-off (1 s → 30 s) | `VICTORY_RECLAIM_BACKOFF` (on) |
| Retries when creating and closing command lists without memory | `VICTORY_PRELUDE_RETRY` (on) |
| Pipelines built one at a time while RAM is short (protects the driver) | `VICTORY_PIPELINE_RAM_GATE` (on) |

</details>

<details>
<summary><b>🎨 Picture and performance</b></summary>

| Change | Switch (default) |
|---|---|
| Rays "miss" while ray-tracing structures are not built (no speckle) | `VICTORY_RT_MISS` (on) |
| This build's own pipeline library (no rebuild every start) | `VICTORY_LIBRARY_OWN` (on) |

</details>

<details>
<summary><b>🧪 Test tools</b></summary>

| Change | Switch (default) |
|---|---|
| Fast boot: reaches the world by itself, for repeatable tests | `VICTORY_FAST_BOOT` (off) |
| Separate save slots for tests | `VICTORY_SAVE_SLOT` (off) |
| Per-frame log (`frames.csv`) and screenshots | `VICTORY_CAPTURE_LOG` (off) |

</details>

### 📊 Measured results

> RTX 4060 8 GB · 16 GB DDR5 · i5-14600KF · Series S profile · DLSS Performance · no frame generation · no ray tracing

| | Original | Project Alpha |
|---|:---:|:---:|
| fps in the world | ~13–17 (VRAM over budget) | **26–28** |
| Cutscenes | unstable | **30 fps** (the game's cap) |
| VRAM | ~0.9 GB over budget | **at the limit** |
| Time before closing | minutes | being verified (see below) |

> [!NOTE]
> Builds `f728a52`–`92c2e25` could close with `0x887A0001` after a few minutes. An automated bisection found the cause
> (the per-frame texture upgrade cap, `f728a52`), now reverted in `18b0aab`. Re-verification in play is in progress.

---

## 🎮 How to play

### Requirements

| | Minimum | Recommended |
|---|---|---|
| System | Windows 10 64-bit | Windows 11 |
| GPU | NVIDIA RTX, 8 GB | RTX 40/50, 12 GB or more |
| RAM | 16 GB | **32 GB** (unlocks frame generation and ray tracing) |
| Page file | 16 GB | 32 GB or more, on an SSD |
| Other | HAGS on for frame generation · your own copy of the game · [Rust](https://rustup.rs) and Visual Studio Build Tools to build | |

### Step by step

```powershell
# 1. Build once
cargo build --release -p victory --locked

# 2. Get the DLSS files (from NVIDIA itself)
.\Get-NVIDIA-DLSS.cmd

# 3. Build and open the launcher (or download the ready ProjectAlpha.exe from Releases)
cargo build --release --manifest-path launcher\Cargo.toml
.\launcher\target\release\ProjectAlpha.exe
```

> [!TIP]
> The Agility SDK (`D3D12\D3D12Core.dll`) must sit next to `victory.exe`. See
> [how to get it in VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA).

---

## 🚀 Launcher

The launcher detects your PC and picks the settings, always explaining why.

```mermaid
flowchart LR
    A["🔍 Detects<br/>GPU · VRAM · RAM<br/>CPU · HAGS · ReBAR"] --> B["🧮 Project Alpha<br/>rules"]
    B --> C["⚙️ Settings<br/>profile · DLSS · FG<br/>RT · mips"]
    C --> D["✅ Checks<br/>files · free RAM<br/>heavy apps"]
    D --> E["▶️ Plays"]
    E --> F["📋 Explains<br/>why it closed"]
```

| Your PC | The launcher picks |
|---|---|
| VRAM ≤ 10 GB **or** RAM ≤ 24 GB | **Series S** profile |
| RTX with 8 GB · 12 GB · more | DLSS **Performance** · **Balanced** · **Quality** |
| RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB | frame generation available |
| VRAM ≥ 16 GB + RAM ≥ 32 GB | ray tracing available |
| VRAM ≤ 8 GB with RAM ≤ 16 GB | one mip down, fixed |
| VRAM ≤ 6 GB | two mips down |

Every choice can be changed by hand, and **Restore recommended** brings back the automatic ones. In game, the **F1**
menu saves your changes and **SAVE AND RESTART NOW** relaunches through the launcher.

---

## 🩺 Troubleshooting

| Message | Likely cause | What to do |
|---|---|---|
| **Out of RAM** (`0x8007000E`) | RAM ran out | close your browser and Discord; use Series S; turn off frame generation and ray tracing |
| **GPU hung** (`0x887A0006`) | VRAM over budget | Series S; mips on adaptive or 1; ray tracing off |
| **GPU command error** (`0x887A0001` / `0x887A0005`) | invalid command | update to the latest `main`; if it persists, send the logs on Discord |
| **Closed / lost focus** | the window lost focus | avoid Alt+Tab and clicking outside the window |
| Missing objects at the start | first pipeline build | gets better from the second run |

Logs are in `%LOCALAPPDATA%\victory\logs\`. When asking for help, send the `play-vn-<date>.err.log` and the
`switches.txt` of the same session.

---

## 🤝 Community

<p align="center">
  <a href="https://discord.gg/YhvqMpd7d"><img src="launcher/assets/resource_480.png" alt="Project Alpha" width="260"></a><br>
  <b><a href="https://discord.gg/YhvqMpd7d">Join the Project Alpha Discord</a></b><br>
  <sub>questions · testing · news</sub>
</p>

## 🙏 Credits

- **Base:** [trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) and everyone it credits.
- **Code and ideas ported**, credited in each commit:
  - [ZigZagBoi1/ScarlettPort](https://github.com/ZigZagBoi1/ScarlettPort): fast boot, test tools, prelude pool and retries.
  - [crossducking/RAZDA4A-XEN](https://github.com/crossducking/RAZDA4A-XEN): emergency memory reclaim.
  - [readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound): Series S render-target reserve, the real VRAM budget margin (`VICTORY_ROOM_REAL`), texture uploads without repeated planes (`VICTORY_PLANE_SAME`) and write-fault waits without `VirtualQuery` (`VICTORY_FAULT_ASK`), through upstream.
  - [ToLIManl/VIctory-Hydra](https://github.com/ToLIManl/VIctory-Hydra): the game engine's own settings (shadows, detail distance, small objects, volumetric) and the byte-checked patch core.
  - [Op-lite/victory-scarlett](https://github.com/Op-lite/victory-scarlett) (fork for 8 GB cards): mip drop, pool drain and `RT_MISS`.
  - [fxceless/victory-fork](https://github.com/fxceless/victory-fork) and [Marvisak/VIctory](https://github.com/Marvisak/VIctory).

## 📄 License

GPL-3.0-or-later, like the original project. Independent project, not affiliated with any developer, publisher or
hardware vendor.
