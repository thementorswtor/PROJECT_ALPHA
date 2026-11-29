# Project Alpha launcher

Native Rust launcher (eframe/egui) for the Project Alpha fork, based on VIctory-NVIDIA. In one
program with a window it reads the PC, picks the settings with rules tested on an RTX 4060 8 GB
with 16 GB of RAM, checks what would stop the game, starts
`victory.exe` with the same environment, and says why a run ended. Adapted from ScarlettPort's
launcher (see [CREDITS.md](CREDITS.md)). UI in Brazilian Portuguese and English.

## Build and run

```
cd launcher
cargo build --release          # -> launcher\target\release\ProjectAlpha.exe
cargo test
```

**Portable mode (the release zip).** The zip holds `ProjectAlpha.exe`, `victory.exe` and the
players' guide in `release/`: `LEIA-ME.txt` (Portuguese) and `README.txt` (English), kept in step
with each other. Without a repository, the launcher uses its own folder:
`victory.exe` beside `ProjectAlpha.exe` (or in `bin\`), the F1 menu's `victory-settings.txt` beside
them (in `%LOCALAPPDATA%\victory\` when the folder cannot be written, e.g. under Program Files). A
repository, when found, takes precedence. Nothing is built there and no Rust is needed: the
"victory.exe" card says "Incluído na versão" with `victory.exe --version`; missing pieces are fetched
by victory.exe itself, on an explicit click with the size and source shown first (`get-dlss`: NVIDIA's
GitHub, ~70 MB, to `%LOCALAPPDATA%\victory\nvidia-sdk`; `get-d3d12`: nuget.org, ~22 MB, to `D3D12\`
beside victory.exe, or a message to move the folder when it cannot be written). New versions: the launcher
releases of thementorswtor/PROJECT_ALPHA (see Updates below), at most once an hour (User-Agent
`ProjectAlpha-Launcher`, nothing about the PC), shown at the top as "Atualizar launcher"; nothing
is downloaded or replaced. Session reports name the runtime by `victory.exe --version` when its log has no commit.

**Releasing** (`.github/workflows/release.yml`). Bump `version` in `Cargo.toml` (and the
manifest's `assemblyIdentity` in `build.rs`), merge, then push a tag with that version:
`git tag v0.2.1 && git push alpha v0.2.1`. GitHub-hosted runners build both programs from the
tagged commit, run the launcher's tests, sign them through SignPath when it is configured, package
`ProjectAlpha-v<version>.zip` (the layout above), write `SHA256SUMS.txt`, attest build provenance
(`gh attestation verify <file> -R thementorswtor/PROJECT_ALPHA`) and open a **draft** release
to review and publish. A tag that is not the launcher's version fails; "Run workflow" makes a test
build (artifact only). Why signing: the unsigned 0.2.0 was flagged by Windows Defender's
machine-learning model (`Trojan:Win32/Wacatac.C!ml`) and SmartScreen; a signature carries the
publisher's reputation from one release to the next. SignPath (free for open source, signpath.org)
is turned on with the secret `SIGNPATH_API_TOKEN` and the variables `SIGNPATH_ORGANIZATION_ID`,
`SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG` (and optionally
`SIGNPATH_ARTIFACT_CONFIGURATION_SLUG`). The workflow uploads a GitHub artifact holding only the
two programs at its root (a zip); paste this artifact configuration into the SignPath project
(it lives here, not as an .xml file, because the asset policy allows no .xml in the repository):

```xml
<?xml version="1.0" encoding="utf-8"?>
<artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
  <zip-file>
    <pe-file path="ProjectAlpha.exe">
      <authenticode-sign description="Project Alpha Launcher" description-url="https://github.com/thementorswtor/PROJECT_ALPHA" />
    </pe-file>
    <pe-file path="victory.exe">
      <authenticode-sign description="Project Alpha runtime (victory.exe)" description-url="https://github.com/thementorswtor/PROJECT_ALPHA" />
    </pe-file>
  </zip-file>
</artifact-configuration>
```

A standalone crate (its own `[workspace]` and `Cargo.lock`), not a member of the repository's
workspace. It finds the repository from its own place (it is built in `<repo>\launcher\target\release`),
from `VICTORY_REPO`, or from the folder picked in Settings.

```
ProjectAlpha.exe            the window
ProjectAlpha.exe --detect   the hardware detection, the recommendation and the start it would make (JSON)
ProjectAlpha.exe --play     starts the game with the saved settings, without the window
ProjectAlpha.exe --play --wait ...
                            a run for scripts: waits for the end, prints JSON, reports the session
ProjectAlpha.exe --screenshot <file.png> [--page <name>] [--size <W>x<H>] [--lang en|pt-BR]
                            renders one page (home, pc, graphics, checks, prep, saves, logs, settings,
                            keys, pad, advanced, ai, about, wizard), saves it as a PNG and exits; it does not follow
                            a running game nor write the history (`--gfx-preset low|balanced|high|ultra`:
                            the Graphics page with that preset, not saved; `--scroll <px>`: scrolled)
```

`--play` is what the F1 menu's SAVE AND RESTART runs (`VICTORY_MENU_PLAY` = this program,
`VICTORY_MENU_ARGS` = `--play`). With PRELOAD SHADERS the menu sets `VICTORY_PRELOAD=1`; `victory
run` does not read it (only `victory play` does), so `--play` runs `victory.exe preload <game>`
itself first, with the start's environment, in a console window of its own (closing it stops it;
the next preload goes on from there), and starts the game when it ends.

### Headless runs for scripts (`src/headless.rs`)

```
ProjectAlpha.exe --play --wait [--report | --no-report] [--experiment <tag>] [--exe <victory.exe>] [--game <folder>]
                 [--set VICTORY_X=value]... [--args "<victory args>"]
                 [--stay-in-world <s>] [--boot-timeout <s>] [--dry-run] [--lang en|pt-BR]
```

`--wait` starts the game as PLAY does (saved settings, the F1 menu's file, the switches), waits
for it to end, classifies the end as the window does, reads the frame rate (the log's `N fps`
lines after the fast boot's "in world" line when there is one, else the whole run; the 1% low from
`frames.csv` when `VICTORY_CAPTURE` and `VICTORY_CAPTURE_LOG=1` are set), adds the run to the
history and prints JSON lines on stdout: `{"event":"started",...}` (pid, log files), then
`{"event":"finished",...}` (exit reason and code, duration, fps, world/boot time, why the launcher
ended it, the session report's status and id, runtime commit, log files). Its own exit code is 0
when the game ran (the game's is in `exit_code`), 1 when it could not start, 2 for wrong arguments.
Messages for people go to stderr. The F1 menu's plain `--play` is unchanged.

- `--report`: this run's session report is sent **even when session reports are off**. Whoever
  types it consents for that run only (the setting is not changed). Without it the saved choice
  decides, as after a run from the window; `--no-report` sends none for that run. The report is the same scrubbed, gzip-compressed one,
  kept in the outbox when it cannot go. Nothing is sent with `--dry-run` or from tests.
- `--experiment <tag>` (`[a-z0-9._-]{1,48}`): marks an A/B run. The tag goes in the overrides as
  `VICTORY_AB_TAG=<tag>` (every server stores it; the runtime ignores it) and as the report's
  `experiment` field when `GET /v1/health` lists `"features":["experiment"]`. The server keeps
  such sessions out of its community numbers and shows them under Experimentos A/B.
- `--set VICTORY_X=value` (repeatable, `""` removes the variable): this run's only, never saved,
  applied last like the Avançado page's; the report carries them as overrides except values that
  look like paths. `--exe` runs another victory.exe (its `--version` or its repository's HEAD is the
  report's runtime_commit); `--game` another game folder; `--args` more arguments after
  `victory.exe run <game> --execute --console <c>`.
- `--stay-in-world <s>` ends the game (taskkill /T /F) `s` seconds after its log says
  `fast boot: in world after ... (render targets)`, at once when the fast boot gave up (frame or
  time limit); `--boot-timeout <s>` when the world does not come in time. A game ended after its
  stay with nothing wrong in its log counts as closed normally.
- `--dry-run` prints the command line, the environment and the report a finished run would send
  (a made-up 200 s run); nothing is started or sent (the server's health is read).

`scripts/effects-ab.ps1` runs every configuration this way.

The first-run wizard has a Shaders step (after Verificação): "Preparar agora" runs `preload`
(on a fresh install that is `shaders`, since no session has noted pipelines yet), recommended and
skippable.

## What it does

- **Start** (`src/launch.rs`, `src/env.rs`): `<repo>\target\<release|diag>\victory.exe run
  "<game>\game_scarlett_master.exe" --execute --console <series-s|series-x>`, detached, with the
  environment built in this order: VILauncher's switches for
  `trustno1-coder/victory-nvidia` (`%APPDATA%\VILauncher\settings.json`, else the embedded list),
  DLSS / frame generation (`VICTORY_STREAMLINE_DIR`), the F1 menu's saved switches
  (`victory-settings.txt`), ray tracing / mip drop / residency, `VICTORY_MENU_*`, `VICTORY_GAME_DIR`,
  `VICTORY_CACHE_DIR` / `VICTORY_DATA_DIR` (VILauncher's VIctory-NVIDIA folders when present, else
  `%LOCALAPPDATA%\victory\cache|data`). When the F1 menu saved after the launcher, its console /
  DLSS / frame generation / ray tracing / mip drop / residency stand in. Logs:
  `%LOCALAPPDATA%\victory\logs\play-<stamp>.{log,err.log,switches.txt}`.
- **Your PC** (`src/hw.rs`, `src/rules.rs`): GPU and VRAM (the driver's registry
  `HardwareInformation.qwMemorySize`, nvidia-smi as a second opinion), RTX generation, driver, RAM,
  page file, CPU and AVX2, Windows, HAGS (`HwSchMode`), Resizable BAR (nvidia-smi's BAR1), heavy
  apps. Automatic settings with a reason each (`src/rules.rs`): Series S at
  VRAM <= 10 GB or RAM <= 24 GB; DLSS performance / balanced / quality by VRAM, off without an RTX
  or Streamline; frame generation only on RTX 40/50 + HAGS + RAM >= 32 + VRAM >= 12; ray tracing
  allowed at VRAM >= 16 + RAM >= 32 (off by default); mip drop 2 at <= 6 GB, 1 at <= 8 GB VRAM with
  <= 16 GB RAM, else adaptive; residency eviction off. Every choice can be changed; "Restaurar
  recomendado" puts them back. A first-run wizard walks through the game folder, the PC and the checks.
- **Page file** (`src/pagefile.rs`, on Your PC): what is in use now and what Windows will use
  after a restart (the registry's `PagingFiles`); a drive and a fixed size (16/24/32/48 GB) or
  "Deixar o Windows gerenciar". The change runs as a small PowerShell script elevated through UAC
  (`Win32_ComputerSystem.AutomaticManagedPagefile`, `Win32_PageFileSetting`) and takes effect at the
  next restart. The page-file check's button opens this card.
- **Checks before Play** (`src/checks.rs`): game folder; victory.exe built (offers
  `cargo build --release -p victory --locked`); `D3D12\D3D12Core.dll` beside victory.exe (copied
  from VILauncher's Agility folder or another build when there is one, else fetched with
  `victory get-d3d12` / `scripts\get-d3d12.ps1` after asking); NVIDIA's Streamline files (fetched
  with `scripts\get-nvidia-sdks.ps1`, what Get-NVIDIA-DLSS.cmd runs, after asking); HAGS for frame
  generation; free RAM < 6 GB; heavy apps, each closed only after asking; page file < 16 GB;
  another victory.exe already running. Risky choices (Series X, frame generation, ray tracing
  against the recommendation) ask before starting.
- **Shaders and pipelines** (`src/jobs.rs`): the commands `victory.exe --help` lists (`preload`,
  `shaders`, `warm`), run with the start's environment; the page is hidden when there are none.
- **After a run** (`src/exitreason.rs`, `src/history.rs`): the reason from the err.log tail
  (window closed, title suspended, out of RAM, GPU hung 0x887A0006, GPU command error
  0x887A0001/5, crash with its module), the average fps of the log's `N fps` lines, and a history
  of the last 30 runs. A run the F1 menu restarted is followed. The exit-reason dialog shows
  only for runs this launcher started (or followed from its own F1 restart), never over the
  first-run wizard; a run found already open at start just goes to the history.
- **Teclado e mouse** (`src/keys.rs`): "Jogar com teclado e mouse" sets `VICTORY_MNK=1` and
  `VICTORY_MNK_BINDINGS=%LOCALAPPDATA%\victory\bindings.ini` (the repository's `bindings.ini`
  written there the first time, as victory.exe does; the F1 menu's MOUSE AND KEYBOARD saved later
  stands in, like the other choices). The page edits that file: each pad control's keys as chips
  (+ captures the next key or mouse button with GetAsyncKeyState, Esc or Cancelar stops), the
  mouse sensitivity, a warning for a key on two controls, "Restaurar padrão", "Salvar". The file is
  read and written with the runtime's own rules (`mnk.rs`): A-Z, 0-9, its named keys, otherwise
  `0xNN` virtual-key codes; changes apply at the next start.
- **Gráficos** (`src/graphics.rs`): the levers the layer controls, as a PC game's graphics menu
  (the game itself picks its quality by console profile): a preset (Baixo / Equilibrado / Alto /
  Ultra / Personalizado; Equilibrado is the rules' recommendation, the same as Seu PC's), then
  console profile, texture quality (`VICTORY_TEXTURE_MIP_DROP`), upscaler (DLSS modes or the game's
  FSR), frame generation, ray tracing, anisotropic filter (`VICTORY_ANISOTROPY`), frame rate cap
  (`VICTORY_FRAME_INTERVAL_US`, as `victory play` sets it for the F1 menu's FRAME RATE CAP), VSync
  (`VICTORY_VSYNC`) and heat haze / decal defrag (`VICTORY_LEAVE_OUT`, the F1 menu's value), each
  with its impact on VRAM and speed. At the top, an estimate of the card's memory against its
  budget (a model seeded from this project's RTX 4060 8 GB runs, not a measurement) and, when the
  project's server has it, what the community measured for the PC's VRAM/RAM class
  (`GET /v1/insights`, cached 6 h in `%LOCALAPPDATA%\victory\insights.json`, asked in the
  background). Applies at the next start; Avançado's values still apply last (the row says so).
- **Avançado** (`src/switches.rs`): every `VICTORY_*` variable the runtime reads, from
  `assets/switches.json`, which `ProjectAlpha.exe --gen-switches <repo> [out.json]` makes from the
  sources (crates/ and apps/: names read through `var`/`var_os`/`toggled!`/`asked_for!`/`on`/...,
  the nearest comment as the description, a guessed kind and default; tests left out). Searchable
  and grouped by crate and module; each variable can be set by hand (on/off, number or text) and
  reset; values set here are saved in project-alpha.json and applied last to a start, over the
  rules, VILauncher's switches and the F1 menu (the page shows what those already set). Presets
  export and import as `NAME=value` text files; "Restaurar tudo" clears them.
- **Controle** (`src/pad.rs`): the connected controllers and their kind, decided as the
  runtime's generic reader does (`gameinput/generic.rs`): XInput slots are Xbox; WinMM joysticks
  (joyGetDevCapsW's wMid/wPid are the USB VID/PID) with Microsoft's vendor id or an XInput HID
  collection (`&ig_` in the device path) are left to XInput, Sony's (054C) are PlayStation,
  anything else generic, with its VID/PID, SDL GUID and whether it is mapped. Looked at every
  second; a new unmapped generic pad gets a notice with "Mapear". A glass pad diagram lights what
  is pressed (XInput state, or WinMM through the mapping or the built-in layout), with the raw WinMM
  inputs below. The wizard steps through A, B, X, Y, LB, RB, LT, RT, LS, RS, View, Menu, the D-pad
  and both sticks (skip/back/cancel), records the raw WinMM button bit, hat direction or axis
  (`+z`/`-z` halves for triggers on a shared axis, `~` for an inverted stick) and writes one line
  per pad to `%LOCALAPPDATA%\victory\gamepad-mappings.txt` (`VVVV:PPPP,Name,target:source,...`,
  the runtime's format; that pad's earlier line replaced). A start sets `VICTORY_PAD_MAPPINGS` to
  it when it exists, `VICTORY_PAD_GENERIC=0` when "Controles genéricos" is off, `VICTORY_DINPUT_PAD`
  for "Estilo Xbox" and `VICTORY_PAD_DEADZONE` when the slider is off the default 0.04.
- **Configurar com IA** (`src/ai.rs`): a recommendation from Claude. On the page it is applied
  only item by item after the player ticks it; in the wizard's Seu PC step ("Configurar com IA")
  the items within this PC's rules (settings and `VICTORY_*` switches) are applied as the answer
  arrives, risky and experimental ones are listed but not applied, and "Desfazer" puts the old
  values back. By default through the project's server (`server/` in the
  repository; `POST <server>/v1/recommend` with `X-Project-Alpha: <version>`; the API key lives
  there; the address is never shown: the project's deployment, or `server_url` in
  project-alpha.json, or `PROJECT_ALPHA_SERVER`). As an advanced option, the player's own Anthropic key (raw HTTP to the
  Messages API, `anthropic-version: 2026-10-21`, Opus 5.5 by default or Sonnet 5.5 / Haiku 5.5,
  structured JSON output, the instructions and the switch catalog in a cached system block,
  server-side refusal fallbacks unless turned off); the key is stored encrypted for the Windows user
  (DPAPI) in project-alpha.json and never goes into "Exportar logs". Both send the same data,
  which the page shows first ("Ver o que será enviado"; `ProjectAlpha.exe --ai-dry-run` prints it):
  hardware, current settings and overrides (values that look like paths left out), the last five
  runs with their VRAM budget line, a random install id, the language; no user name, no paths. The
  answer is checked (switches not in the catalog and values outside the schema dropped; settings
  the hard rules forbid for this PC marked and unticked) and shown as current -> proposed with the
  reason. Refusal, rate limit, the server's daily budget, no network: a message, and the rules stay.
- **Instalação** (`src/setup.rs`; a page and a first-run wizard step): the graphics card's files,
  fetched by victory.exe itself from the official sources on one click after a list of what, from
  where and how big: NVIDIA RTX -> `get-dlss` (NVIDIA's GitHub, ~70 MB), any other card -> `get-fsr`
  (AMD's GitHub, ~30 MB), Windows 10 -> `get-d3d12` (nuget.org, ~22 MB; recommended on 11); then
  checked again, and on NVIDIA `victory.exe upscaler-check` gives its verdict. DLSS is picked by the
  rules once Streamline is there; the runtime uses FSR 3 frame generation only with DLSS upscaling,
  so nothing is switched on for FSR. Never `get-mfg`. A choice "Versão pronta (recomendado) /
  Código-fonte (desenvolvedor)" (also from Avançado) opens the developer path: a checklist with
  versions (Git, rustup, cargo, Visual Studio Build Tools with the C++ tools via vswhere, the Windows
  SDK, free disk space against ~8 GB), each missing one installed only on a click, with winget when
  it is there (the license-accepting flags shown and explained first) or the official download
  page otherwise, PATH read again from the registry after an install; `git clone --depth 1` (or
  GitHub's branch zip without Git) into a folder (default `%USERPROFILE%\ProjectAlpha-src`), then
  `cargo build --release -p victory --locked` with progress (packages built of those in Cargo.lock),
  an estimate, Parar, the last lines with "Copiar erro" and a fix for common failures (no link.exe,
  disk full, no Windows SDK); the launcher then uses that folder as its repository. "Atualizar
  código-fonte" runs `git pull --ff-only` and builds (local changes that block it are reported,
  never discarded). A "Tudo pronto?" summary lists the game folder, victory.exe (included vX or
  built at commit), the upscaler, Direct3D 12, the controller and the settings, with JOGAR.
- **Session reports** (`src/sessions.rs`, opt-out): on by default; a step of the first-run
  wizard and a switch in Configurações turn them off, with a plain list of what is
  sent, "Ver o que será enviado" (the last run's report, exactly as it would go) and "Apagar meus
  dados" (`DELETE <server>/v1/sessions/mine` with `{"install_id"}`). After a run the launcher started or followed, a
  report in the shape of `server/app/sessions.py` `SessionReport` goes gzip-compressed to
  `POST <server>/v1/sessions` (the AI page's server) off the UI thread: hardware, settings, controller type (from the log), duration, exit reason and code, FPS,
  VRAM peak/budget from the budget lines, the device-removed code, the runtime's version line, the
  launcher version, and the log filtered to WARN/ERROR, budget and generic-pad lines plus the last
  300 lines (at most 4000 lines of 500 characters). Everything is scrubbed first: the game folder ->
  `<GAME>`, the user folders and any `X:\Users\<name>` -> `<USER>`, the computer and user names ->
  `<PC>`/`<USER>`, any other drive or `\\server` path -> `<PATH>`, e-mails -> `<EMAIL>`, backslashes
  left -> `/`. A report that cannot go waits in `%LOCALAPPDATA%\victory\outbox\` (20 files / 20 MB,
  oldest dropped) and is retried at the next start (on 429, 5xx or no connection; a report refused
  for good, 400/403/413/415/422, is dropped); the runtime commit is a `commit <id>` from the log or
  the repository's HEAD; turning the switch off deletes the outbox and
  nothing is ever sent while it is off. `ProjectAlpha.exe --session-dry-run` prints the last run's
  report.
- **Languages** (`src/i18n.rs`): Brazilian Portuguese and English. Every user-facing text is a
  pair at the place it is used (`t!("Salvar", "Save")`, `tf!(...)` for formatted ones: both halves
  go through `format!`, so the compiler checks that their placeholders agree); a test fails on
  Portuguese text left outside a pair. The language comes from Windows' display language at the
  first start (Portuguese -> Português, anything else -> English), can be switched live in
  Configurações ("Idioma / Language"), is saved in project-alpha.json and `--lang en|pt-BR`
  overrides it. Technical tokens (VICTORY_* names, paths, pad names, error codes) stay as they are;
  the history keeps a run's detail text in the language it ended in.
- **Saves** (`src/saves.rs`): zips of each title's `saves` and `storage` in the data folder
  (`%LOCALAPPDATA%\victory\save-backups`); a restore backs up what is there first and writes only
  those folders. "Importar pasta/zip" takes a save from anywhere: the data folder's layout, an F1
  menu export, or VILauncher's save folders (`<name>\7952987A\saves`, zipped or not). It backs up
  first, never brings someone else's game settings (`SettingsProfileSettings~*`) and keeps the
  player's own.
- **Moving the big folders** (`src/storage.rs`, Configurações > Pastas): the shader cache (3 GB and
  more), the data and saves and the logs move under one folder on another drive (`storage_dir`;
  `VICTORY_CACHE_DIR` and `VICTORY_DATA_DIR` follow). Everything is copied and checked first, then
  the settings switch, then the old folders are removed; on the same drive they are renamed.
  VILauncher's own data folder is copied and left in place.
- **Updates** (`src/update.rs`), on github.com/thementorswtor/PROJECT_ALPHA, shown as a chip at the
  top and a row on the home page; nothing is downloaded by itself. Can be turned off.
  - From source (a repository): the commits of its branch (else the default branch) it lacks:
    "Atualizar código · N commit(s)", which opens Instalação ("Atualizar código-fonte": git pull
    --ff-only and build). Asked at start and every hour while open.
  - The release zip: the newest launcher release newer than this version: "Atualizar launcher ·
    vX", which opens the release page. A launcher release is one whose assets hold
    `ProjectAlpha-<version>.zip` and whose tag is the launcher's version (`v0.2.0`); releases of
    victory.exe alone (date tags) are skipped. Asked at most once an hour; the release found is kept
    in project-alpha.json (`update_release`) so the notice stays until then.
- **Exportar logs** (`src/report.rs`): a zip of the last run's logs and switches, the hardware,
  the recommendation, the settings and the history, with the folders and the user name replaced.

Settings: `%LOCALAPPDATA%\victory\project-alpha.json` (an existing `launcher-sp.json` from the
earlier PowerShell launcher is imported once when there is none). Art: `assets\` (the icon is made from `resource_150.png` at build time;
the window's backdrop is `resource_splash.png` blurred at start). Look: Apple's "Liquid Glass"
approximated in egui (`src/theme.rs`, module `glass`): translucent panels with a light rim, a top
highlight and a soft shadow over the blurred art, capsule buttons, one magenta-to-violet primary
action. Discord and GitHub marks: Simple Icons (CC0 1.0), `assets\icons`. The window is 1280x800
by default and resizes down to 960x640 (drag the right or bottom edge; double-click the title area
to maximize).

Left out from ScarlettPort's launcher: Discord Rich Presence, the bundled runtime and
`scarlett.exe`, its presets (`SCARLETT_*`), its shader build steps, self-updating.
