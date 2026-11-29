# A/B runs of the title's optional effects left out (docs/effects-candidates.md, "Verification plan").
# Boots the title into the world once per configuration from the same save slot (a copy of one base
# slot each run), records every present in frames.csv, saves a picture every -ShotEvery frames in the
# world, reads the card memory budget lines and the count of draws left out on purpose from the log,
# and writes one summary table. Nothing is run by this file unless you start it.
#
# Every run goes through the Project Alpha launcher (launcher/src/headless.rs):
#   ProjectAlpha.exe --play --wait --report --experiment <config> --exe <diag victory.exe>
#                    --stay-in-world <s> --boot-timeout <s> --set VICTORY_...=... (one per switch)
# so the start is the launcher's own (its saved settings: console, DLSS, mip drop, the switches it
# always passes), the run lands in its history, and the session report reaches the project's server
# tagged with the configuration's name (the admin's "Experimentos A/B" page; tagged sessions stay out
# of the community numbers). --report is the consent for these runs' reports even when session
# reports are off in the launcher; -NoReport sends none (--no-report). The bench's own switches
# below go with --set (this run only, never saved in the launcher); those whose value is a path
# (capture folder, press file, data and cache folders) are used here but never leave the PC.
#
# Needs a diagnostics build of THIS branch (VICTORY_LEAVE_OUT_NAMES, VICTORY_LEAVE_OUT_AB and the
# bench switches VICTORY_FAST_BOOT, VICTORY_CAPTURE_LOG, VICTORY_CAPTURE_WORLD, VICTORY_PRESS_FILE,
# VICTORY_SAVE_SLOT) and the launcher:
#   cargo build --profile diag -p victory --features diagnostics --locked
#   cd launcher; cargo build --release
#
# Usage (the PC otherwise idle: no cargo, no agents, no other game; docs/effects-candidates.md):
#   .\scripts\effects-ab.ps1 -List
#   .\scripts\effects-ab.ps1 -DryRun -Only fx-base,fx-bloom-off      # the launcher command lines only
#   .\scripts\effects-ab.ps1 -Only fx-base,fx-bloom-off -Repeats 3
#   .\scripts\effects-ab.ps1 -Live -Only fx-sunshadow-off              # one run, the effect on and off by turns
#   .\scripts\effects-ab.ps1 -NoReport ...                             # no session reports
#
# -Title: the game folder for these runs (default: the launcher's). -Live: one run per configuration;
# the configuration's shaders go to VICTORY_LEAVE_OUT_AB and VICTORY_AB=<-PhaseSeconds>,
# VICTORY_LEAVE_OUT_AB_ON turns them off and on again every so many seconds in the same scene. The
# log's "A/B phase" lines give each phase's frame times; the summary compares the phases with the
# effect left out (bits 1) with those with it drawn (bits 0). Live runs are tagged <config>.live
# (their fps mixes both states, so they never count with the separate runs).
param(
    [string]$Title = $env:VICTORY_GAME_DIR,
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\diag\victory.exe'),
    [string]$Launcher = (Join-Path $PSScriptRoot '..\launcher\target\release\ProjectAlpha.exe'),
    [string]$Cache = (Join-Path $env:LOCALAPPDATA 'VILauncher\cache\trustno1-coder_VIctory-NVIDIA'),
    # A data folder of the bench's own: the player's saves are never read or written.
    [string]$Data = (Join-Path $env:LOCALAPPDATA 'VILauncher\data\vn-bench'),
    # The save slot every run starts from a copy of (made on first use, as bench-vn.ps1 makes it).
    [string]$BaseSlot = 'bench-base',
    [string[]]$Only = @(),
    [int]$Repeats = 3,
    [int]$WorldSeconds = 200,
    # Frames measured, counted from the first frame with 1,000+ draws (the opening scene advances
    # by frame: the same numbers are the same picture in every run).
    [int]$FrameFrom = 1400,
    [int]$FrameTo = 2200,
    # A picture every so many frames in the world (VICTORY_CAPTURE_WORLD_EVERY).
    [int]$ShotEvery = 150,
    [int]$BootTimeoutS = 900,
    [switch]$Live,
    [int]$PhaseSeconds = 20,
    # More switches for every run: 'NAME=value' lines (each goes as --set).
    [string]$ExtraEnv = '',
    # No session reports for these runs (the launcher's --no-report).
    [switch]$NoReport,
    # Print the launcher command line of every run, start nothing.
    [Alias('WhatIf')] [switch]$DryRun,
    [switch]$List
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

# ---- What every run gets on top of the launcher's own start ------------------------------------
# The launcher passes its switches (VILauncher's settings.json, else launcher/src/env.rs
# FALLBACK_SWITCHES) and its saved settings; its default leave-out list (heat haze, decal defrag;
# launcher/src/graphics.rs LEAVE_OUT) is extended by the configurations' hashes.
$defaultLeaveOut = '02384a60fda6f2d0,731a39171b568298'

# ---- Configurations: what is left out, as shader hashes (16 hex digits) or parts of entry points --
# The hashes and what they draw: docs/effects-candidates.md. Parts of names go to
# VICTORY_LEAVE_OUT_NAMES (hashes to VICTORY_LEAVE_OUT, on top of the default); with -Live all go to
# VICTORY_LEAVE_OUT_AB. 'Probe' marks a configuration expected to break the picture (it measures what
# the pass costs and shows what a passthrough would have to stand in for). The name is the session's
# experiment tag on the server ([a-z0-9._-], up to 48); fx-base is the reference the others compare to.
$configs = [ordered]@{
    'fx-base'             = @{ Set = @(); Note = 'the launcher default (decal defrag and indirect heat haze left out)' }
    'fx-none-left-out'    = @{ Set = @(); Env = @{ VICTORY_LEAVE_OUT = '' }; Note = 'nothing left out: what the default buys' }
    'fx-heathaze-all'     = @{ Set = @('2c2075d881142585', '0ae87df57872cddb', 'a9f81cb27f8acf70'); Note = 'heat haze: direct apply, mask and dilate too' }
    'fx-motionblur-off'   = @{ Set = @('51e19585b4753814', 'c19a0b6c544d5e78', 'e2074561159aaa87'); Note = 'probe: motion blur passes (composite still reads them)' }
    'fx-glare-off'        = @{ Set = @('d141233c6ef29641'); Note = 'additive glare blur' }
    'fx-bloom-off'        = @{ Set = @('93cbd0fbe56c13e3', '78f54f95839e3adf', '84cab312955c0693', 'a1f08b8b7d514a39', '98bd9f9ae5f9c7e3', '5460ce5f3b925eee', 'd141233c6ef29641'); Note = 'probe: whole bloom chain' }
    'fx-lens-off'         = @{ Set = @('5c17e1c5b8bbec23', '9932994fa054f8b4'); Note = 'probe: lens distortion copy pass (breaks the chain)' }
    'fx-dof-off'          = @{ Set = @('291822a279c07067', 'f987c56098b9faff'); Note = 'depth of field tiles and CoC downsample' }
    'fx-ao-off'           = @{ Set = @('117143a278e9a631', '3811b0734e389cd6'); Note = 'probe: screen-space bent cones (ambient occlusion of indirect light)' }
    'fx-volbeams-off'     = @{ Set = @('15c34c906ac8b908', '5034b73086ccafec', '758649b5598455c8'); Note = 'additive light beams of spot lights and the sun' }
    'fx-volgather-off'    = @{ Set = @('GatherRaymarchedLocalLights', 'CS_Gather_Classified_'); Note = 'probe: ray-marched in-scattering gathers' }
    'fx-fogvolume-off'    = @{ Set = @('b7de1a805fbbac3c', '7ddd1b511732d145', 'e10bafd88a7467ad', 'c3f65a5eb6b8cbb3'); Note = 'probe: froxel fog volume fill' }
    'fx-waterlight-off'   = @{ Set = @('5dc3b25986622949', '6f225b641c5b0708'); Note = "the water's tiled light (as VICTORY_WATER_LIGHT=0)" }
    'fx-sunshadow-off'    = @{ Set = @('CascadeShadows_', 'ShadowRenderTiled'); Note = 'sun shadow maps: every cascade draw and tiled render' }
    'fx-farshadow-off'    = @{ Set = @('a1b20bc47e3c9597', 'e8c962358d862e3f', '17829ac71aab4e8d', 'afeea48bbb9913ad'); Note = 'distant ray-traced sun shadows (rays all miss without BVH)' }
    'fx-rtshadow-off'     = @{ Set = @('0873f80dd84a3c5c', '559d9f0184e15fe3'); Note = 'ray-traced local shadows (rays all miss without BVH)' }
    'fx-localshadow-off'  = @{ Set = @('764ca63daec9c616', '87bf9e3f2bf2f052'); Note = 'probe: local light shadow caster culling' }
    'fx-ssr-off'          = @{ Set = @('7168dd781ca7efb9', '11276d0c8bbe180a'); Note = 'probe: screen-space reflection ray pre-passes' }
    'fx-mirror-off'       = @{ Set = @('mirror'); Note = 'planar mirror pass (all of its programs)' }
    'fx-particles-off'    = @{ Set = @('ptfx_ps'); Note = 'particle draws (simulation still runs)' }
    'fx-grass-off'        = @{ Set = @('9209777e8face9dd'); Note = 'probe: grass instance culling' }
    'fx-trails-off'       = @{ Set = @('TrailMap'); Note = 'trail and grass flattening maps' }
    # What the reference PC title does with card memory (docs/reference-pc-title.md), one lever each
    'rdr-budget-6000'     = @{ Set = @(); Env = @{ VICTORY_VRAM_BUDGET_MB = '6000' }; Note = 'a fixed, smaller budget: the reference keeps its pool far under the card' }
    'rdr-margin-20'       = @{ Set = @(); Env = @{ VICTORY_VRAM_BUDGET_MARGIN_PCT = '20' }; Note = 'a fifth of the budget kept free of textures' }
    'rdr-mip2'            = @{ Set = @(); Env = @{ VICTORY_TEXTURE_MIP_DROP = '2' }; Note = 'smallest levels first: two levels fewer on large textures' }
    'rdr-ondemand'        = @{ Set = @(); Env = @{ VICTORY_LEVELS_ON_DEMAND = '1' }; Note = 'levels get memory only when read (tiled resources)' }
    'rdr-slot-evict'      = @{ Set = @(); Env = @{ VICTORY_SLOT_EVICT = '1' }; Note = 'the runtime lets idle copies go itself, inside its budget' }
    'rdr-stage-16'        = @{ Set = @(); Env = @{ VICTORY_TEXTURE_STAGE_MB = '16' }; Note = 'small transfers per frame (the reference: ~100 x 1 MB uploads a second)' }
    # The smaller battery: this fork, upstream as it is, upstream + VIctory-Hydra's engine settings (pass -Exe per run)
    'sm-ours'             = @{ Set = @(); Note = 'this fork (main of 2026-11-29)' }
    'sm-upstream'         = @{ Set = @(); Note = 'trustno1-coder/VIctory-NVIDIA main + this fork''s bench mode' }
    'sm-hydra-low'        = @{ Set = @(); Env = @{ VICTORY_LOW_SHADOWS = '1'; VICTORY_LOD_SCALE = '0.35'; VICTORY_SMALL_CULL = '2.5'; VICTORY_LOW_VOLUMETRIC = '1' }; Note = 'upstream + Hydra engine settings: 1280 px shadows, LOD 0.35, small cull 2.5, low volumetric' }
    'hy-ours'             = @{ Set = @(); Note = 'this fork with the Hydra engine settings built in, all off' }
    'hy-low'              = @{ Set = @(); Env = @{ VICTORY_LOW_SHADOWS = '1'; VICTORY_LOD_SCALE = '0.35'; VICTORY_SMALL_CULL = '2.5'; VICTORY_LOW_VOLUMETRIC = '1' }; Note = 'this fork + Hydra engine settings: 1280 px shadows, LOD 0.35, small cull 2.5, low volumetric' }
    'pk-before'           = @{ Set = @(); Note = 'gfx-hydra, before the upstream picks (pass -Exe)' }
    'pk-after'            = @{ Set = @(); Note = 'upstream-picks: watchdog, plane-same, room-real, fault-ask, wave-wide fallback, 6,000 MB on 8 GB (pass -Exe)' }
}

function ConvertFrom-Switches([string]$text) {
    $h = [ordered]@{}
    foreach ($line in ($text -split "`r?`n")) {
        $l = $line.Trim()
        if (-not $l -or $l.StartsWith('#')) { continue }
        $i = $l.IndexOf('=')
        if ($i -lt 1) { continue }
        $h[$l.Substring(0, $i).Trim()] = $l.Substring($i + 1).Trim()
    }
    $h
}

function Test-Hash([string]$s) { $s -match '^[0-9a-fA-F]{16}$' }

# The switches of one configuration.
function Get-ConfigEnv([string]$name) {
    $c = $configs[$name]
    $e = [ordered]@{}
    $hashes = @($c.Set | Where-Object { Test-Hash $_ })
    $names = @($c.Set | Where-Object { -not (Test-Hash $_) })
    if ($Live) {
        if ($c.Set.Count) {
            $e['VICTORY_LEAVE_OUT_AB'] = ($c.Set -join ',')
            $e['VICTORY_AB'] = "$PhaseSeconds,VICTORY_LEAVE_OUT_AB_ON"
        }
    } else {
        if ($hashes.Count) { $e['VICTORY_LEAVE_OUT'] = (@($defaultLeaveOut) + $hashes) -join ',' }
        if ($names.Count) { $e['VICTORY_LEAVE_OUT_NAMES'] = $names -join ',' }
    }
    if ($c.Env) { foreach ($k in $c.Env.Keys) { $e[$k] = $c.Env[$k] } }
    $e
}

# The session's experiment tag on the server.
function Get-Tag([string]$name) { if ($Live) { "$name.live" } else { $name } }

$Exe = [IO.Path]::GetFullPath($Exe)
$Launcher = [IO.Path]::GetFullPath($Launcher)
$extra = ConvertFrom-Switches $ExtraEnv
$bench = [ordered]@{
    VICTORY_FAST_BOOT = '1'; VICTORY_SKIP_CUTSCENES = '1'; VICTORY_CAPTURE_LOG = '1'
    VICTORY_CAPTURE_WORLD = '1'; VICTORY_CAPTURE_WORLD_EVERY = "$ShotEvery"; VICTORY_FAST_BOOT_ESC = '0'
}

if ($List) {
    "Through the launcher ($Launcher): its saved settings and switches; bench: $(($bench.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' ')"
    "Mode: $(if ($Live) { "live A/B, phases of $PhaseSeconds s" } else { "separate runs, $Repeats each, interleaved" }); session reports: $(if ($NoReport) { 'none (--no-report)' } else { 'sent (--report), tagged with the name' })"
    ''
    foreach ($k in $configs.Keys) {
        $env1 = Get-ConfigEnv $k
        $text = if ($env1.Count) { ($env1.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' ' } else { '(launcher default only)' }
        '{0,-20} {1}' -f $k, $configs[$k].Note
        '{0,-20} {1}' -f '', $text
    }
    exit 0
}

# ---- Paths --------------------------------------------------------------------------------------
$userData = Join-Path $env:LOCALAPPDATA 'VILauncher\data\trustno1-coder_VIctory-NVIDIA'
if ([IO.Path]::GetFullPath($Data).TrimEnd('\') -ieq [IO.Path]::GetFullPath($userData).TrimEnd('\')) {
    throw "The bench data folder must not be the player's ($userData)."
}
$names = if ($Only.Count) { $Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ } } else { @($configs.Keys) }
foreach ($n in $names) {
    if (-not $configs.Contains($n)) { throw "Unknown configuration '$n' (see -List)." }
    if ((Get-Tag $n) -cnotmatch '^[a-z0-9._-]{1,48}$') { throw "Configuration name '$n' is not a valid experiment tag ([a-z0-9._-], up to 48)." }
}
if ($Live) { $Repeats = 1 }
if (-not $DryRun) {
    if ($Title -and -not (Test-Path (Join-Path $Title 'game_scarlett_master.exe'))) { throw "No game_scarlett_master.exe in '$Title'." }
    if (-not (Test-Path $Exe)) { throw "No runtime at '$Exe': cargo build --profile diag -p victory --features diagnostics --locked" }
    if (-not (Test-Path $Launcher)) { throw "No launcher at '$Launcher': cd launcher; cargo build --release" }
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $root "out\effects-ab-$stamp"
if (-not $DryRun) {
    New-Item -ItemType Directory -Force $out | Out-Null
    New-Item -ItemType Directory -Force $Data | Out-Null
}

# ---- Helpers ------------------------------------------------------------------------------------
function Get-Quantile([double[]]$sorted, [double]$q) {
    if ($sorted.Count -eq 0) { return [double]::NaN }
    $sorted[[math]::Min($sorted.Count - 1, [math]::Max(0, [int][math]::Ceiling($q * $sorted.Count) - 1))]
}

# Frame times in the window, from the first frame with 1,000+ draws.
function Measure-Frames([string]$csv) {
    if (-not (Test-Path $csv)) { return $null }
    $rows = @(Import-Csv $csv | Where-Object { $_.frame_ms -ne '' })
    $heavy = $rows | Where-Object { [double]$_.drawn -ge 1000 } | Select-Object -First 1
    if (-not $heavy) { return [pscustomobject]@{ draws = 0; anchor = $null } }
    $h = [int]$heavy.frame
    $win = @($rows | Where-Object { [int]$_.frame -ge $h + $FrameFrom -and [int]$_.frame -lt $h + $FrameTo })
    $ms = [double[]]@($win | ForEach-Object { [double]$_.frame_ms } | Sort-Object)
    if ($ms.Count -lt 0.75 * ($FrameTo - $FrameFrom)) { return [pscustomobject]@{ draws = -1; anchor = $h } }
    $span = ([double]$win[-1].wall_ms - [double]$win[0].wall_ms) / 1000.0
    $draws = [double[]]@($win | ForEach-Object { [double]$_.drawn } | Sort-Object)
    [pscustomobject]@{
        anchor = $h; draws = [math]::Round((Get-Quantile $draws 0.5)); frames = $ms.Count
        fps = if ($span -gt 0) { [math]::Round(($ms.Count - 1) / $span, 2) } else { [double]::NaN }
        median_ms = [math]::Round((Get-Quantile $ms 0.5), 1); p95_ms = [math]::Round((Get-Quantile $ms 0.95), 1)
        p99_ms = [math]::Round((Get-Quantile $ms 0.99), 1)
    }
}

# The card memory budget lines (most in use, and the last state) and the draws left out on purpose a
# frame (the frame lines), from the log.
function Measure-Log([string[]]$logs) {
    $inUse = @(); $state = ''; $leftOut = @()
    foreach ($l in (Get-Content $logs -ErrorAction SilentlyContinue)) {
        if ($l -match 'card memory budget \(VICTORY_VRAM_BUDGET\): (\w+).* - (\d+) MB in use against a limit of (\d+) MB') {
            $state = $Matches[1]; $inUse += [double]$Matches[2]
        } elseif ($l -match '\(([\d.]+) of all these left out on purpose') {
            $leftOut += [double]$Matches[1]
        }
    }
    [pscustomobject]@{
        vram_max_mb = if ($inUse.Count) { ($inUse | Measure-Object -Maximum).Maximum } else { $null }
        vram_last_state = $state
        left_out_per_frame = if ($leftOut.Count) { [math]::Round((($leftOut | Sort-Object)[[int]($leftOut.Count / 2)]), 1) } else { $null }
    }
}

# The "A/B phase" lines of a live run: median of the phases' medians with the effect drawn (bits 0)
# and left out (bits 1), gameplay phases only (500+ draws a frame).
function Measure-Phases([string[]]$logs) {
    $on = @(); $off = @()
    foreach ($l in (Get-Content $logs -ErrorAction SilentlyContinue)) {
        if ($l -match 'A/B phase (\d+) bits (\d+) on \[[^\]]*\]: (\d+) frames, mean ([\d.]+) ms, median ([\d.]+), p90 ([\d.]+), ([\d.]+) draws') {
            if ([double]$Matches[7] -lt 500 -or [int]$Matches[3] -lt 30) { continue }
            if ($Matches[2] -eq '0') { $on += [double]$Matches[5] } else { $off += [double]$Matches[5] }
        }
    }
    $mid = { param($a) if ($a.Count) { ($a | Sort-Object)[[int]($a.Count / 2)] } else { $null } }
    [pscustomobject]@{ phases_drawn = $on.Count; median_drawn_ms = (& $mid $on); phases_left_out = $off.Count; median_left_out_ms = (& $mid $off) }
}

# The run's pictures after the anchor, copied as world+<frames>.png for side-by-side comparison.
function Copy-Shots([string]$dir, $anchor) {
    if ($null -eq $anchor) { return }
    $shots = Join-Path $dir 'shots'
    New-Item -ItemType Directory -Force $shots | Out-Null
    Get-ChildItem $dir -Filter 'frame-*.png' | ForEach-Object {
        if ($_.BaseName -match '^frame-(\d+)$' -and [int]$Matches[1] -gt $anchor) {
            Copy-Item $_.FullName (Join-Path $shots ('world+{0:d5}.png' -f ([int]$Matches[1] - $anchor)))
        }
    }
}

function Find-Slot([string]$slot) {
    Get-ChildItem $Data -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName "slots\$slot" } | Where-Object { Test-Path $_ } | Select-Object -First 1
}

# One argument as the Windows command line rules want it (quotes and the backslashes before them).
function Format-Arg([string]$a) {
    if ($a -eq '') { return '""' }
    if ($a -notmatch '[\s"]') { return $a }
    '"' + (($a -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1') + '"'
}

# The launcher's arguments for one run.
function Get-LauncherArgs([string]$name, [string]$slot, [string]$dir, [int]$stayS) {
    $sets = [ordered]@{}
    foreach ($k in $extra.Keys) { $sets[$k] = $extra[$k] }
    foreach ($k in $bench.Keys) { $sets[$k] = $bench[$k] }
    $cfg = Get-ConfigEnv $name
    foreach ($k in $cfg.Keys) { $sets[$k] = $cfg[$k] }
    $sets['VICTORY_CACHE_DIR'] = $Cache
    $sets['VICTORY_DATA_DIR'] = $Data
    $sets['VICTORY_SAVE_SLOT'] = $slot
    $sets['VICTORY_CAPTURE'] = $dir
    $sets['VICTORY_PRESS_FILE'] = Join-Path $dir 'press.txt'
    $a = @('--play', '--wait', $(if ($NoReport) { '--no-report' } else { '--report' }), '--experiment', (Get-Tag $name), '--exe', $Exe,
        '--stay-in-world', "$stayS", '--boot-timeout', "$BootTimeoutS")
    if ($Title) { $a += @('--game', $Title) }
    foreach ($k in $sets.Keys) { $a += @('--set', "$k=$($sets[$k])") }
    $a
}

# Runs the launcher and waits for it; its JSON lines (started, finished) and stderr are kept in $dir.
function Invoke-Launcher([string[]]$launcherArgs, [string]$dir) {
    $outFile = Join-Path $dir 'launcher.jsonl'; $errFile = Join-Path $dir 'launcher.err.txt'
    $line = ($launcherArgs | ForEach-Object { Format-Arg $_ }) -join ' '
    Set-Content -Path (Join-Path $dir 'launcher-command.txt') -Value "$(Format-Arg $Launcher) $line"
    $p = Start-Process -FilePath $Launcher -ArgumentList $line -WorkingDirectory (Split-Path $Launcher) `
        -RedirectStandardOutput $outFile -RedirectStandardError $errFile -PassThru -NoNewWindow
    $null = $p.Handle  # keeps the exit code readable after the end
    $p.WaitForExit()
    $events = @(Get-Content $outFile -ErrorAction SilentlyContinue | Where-Object { $_.TrimStart().StartsWith('{') } | ForEach-Object {
        try { $_ | ConvertFrom-Json } catch { $null }
    } | Where-Object { $_ })
    [pscustomobject]@{
        code = $p.ExitCode
        started = $events | Where-Object { $_.event -eq 'started' } | Select-Object -Last 1
        finished = $events | Where-Object { $_.event -eq 'finished' } | Select-Object -Last 1
        error = ($events | Where-Object { $_.event -eq 'error' } | Select-Object -Last 1).error
    }
}

# The bench's status of a run from the launcher's summary.
function Get-RunStatus($f, $launch) {
    if (-not $f) { return "launcher failed (exit $($launch.code)$(if ($launch.error) { ": $($launch.error)" }))" }
    switch ($f.stopped_by) {
        'stay' { 'ok' }
        'boot_timeout' { 'boot timeout' }
        'no_world' { 'no world' }
        default { "exited $($f.exit_code) ($($f.exit_reason))" }
    }
}

# ---- Dry run: the command lines only ------------------------------------------------------------
$stay = if ($Live) { [math]::Max($WorldSeconds, 8 * $PhaseSeconds) } else { $WorldSeconds }
if ($DryRun) {
    "# Effects A/B dry run: $($names.Count) configuration(s) x $Repeats; nothing is started."
    "# Outputs would go to $out\<config>-<repeat>; runtime $Exe$(if (-not (Test-Path $Exe)) { ' (NOT BUILT)' }); launcher $Launcher$(if (-not (Test-Path $Launcher)) { ' (NOT BUILT)' })"
    foreach ($rep in 1..$Repeats) {
        foreach ($name in $names) {
            $tag = "$name-$rep"
            $a = Get-LauncherArgs $name "fx-$stamp-$tag" (Join-Path $out $tag) $stay
            ''
            "# $tag : $($configs[$name].Note)"
            "$(Format-Arg $Launcher) $(($a | ForEach-Object { Format-Arg $_ }) -join ' ')"
        }
    }
    exit 0
}

# ---- Runs ---------------------------------------------------------------------------------------
$results = New-Object System.Collections.Generic.List[object]
$basePath = Find-Slot $BaseSlot
if (-not $basePath) { throw "No save slot '$BaseSlot' under ${Data}: make it once with bench-vn.ps1 (it makes 'bench-base')." }
foreach ($rep in 1..$Repeats) {
    foreach ($name in $names) {
        $tag = "$name-$rep"; $dir = Join-Path $out $tag
        New-Item -ItemType Directory -Force $dir | Out-Null
        $slot = "fx-$stamp-$tag"
        Copy-Item $basePath (Join-Path (Split-Path $basePath) $slot) -Recurse -Force
        Set-Content -Path (Join-Path $dir 'press.txt') -Value '' -NoNewline
        $a = Get-LauncherArgs $name $slot $dir $stay
        Write-Host ("==> [{0}] {1}: {2}" -f (Get-Date -Format 'HH:mm:ss'), $tag, $configs[$name].Note) -ForegroundColor Cyan
        $launch = Invoke-Launcher $a $dir
        $f = $launch.finished
        # the run's logs beside its pictures (the launcher keeps them in %LOCALAPPDATA%\victory\logs)
        $logs = @((Join-Path $dir 'victory.log'), (Join-Path $dir 'victory.err.log'))
        if ($f) {
            if ($f.log -and (Test-Path $f.log)) { Copy-Item $f.log $logs[0] -Force }
            if ($f.err_log -and (Test-Path $f.err_log)) { Copy-Item $f.err_log $logs[1] -Force }
            if ($f.switches -and (Test-Path $f.switches)) { Copy-Item $f.switches (Join-Path $dir 'switches.txt') -Force }
        }
        $m = if ($f -and $f.world) { Measure-Frames (Join-Path $dir 'frames.csv') } else { $null }
        $g = Measure-Log $logs
        $ph = if ($Live) { Measure-Phases $logs } else { $null }
        if ($m) { Copy-Shots $dir $m.anchor }
        $status = Get-RunStatus $f $launch
        if ($m -and $m.draws -eq -1) { $status = 'window not reached' } elseif ($m -and $m.draws -lt 500) { $status = "not gameplay ($($m.draws) draws)" }
        $rp = if ($f) { $f.report } else { $null }
        $row = [ordered]@{
            config = $name; repeat = $rep; status = $status; boot_s = $(if ($f) { $f.boot_s }); draws = $m.draws; fps = $m.fps
            median_ms = $m.median_ms; p95_ms = $m.p95_ms; p99_ms = $m.p99_ms
            vram_max_mb = $g.vram_max_mb; vram_state = $g.vram_last_state; left_out_per_frame = $g.left_out_per_frame
            live_drawn_ms = $ph.median_drawn_ms; live_left_out_ms = $ph.median_left_out_ms; live_phases = $(if ($ph) { "$($ph.phases_drawn)/$($ph.phases_left_out)" })
            exit_reason = $(if ($f) { $f.exit_reason }); session_fps = $(if ($f) { $f.fps.avg }); report = $(if ($rp) { $rp.status }); session_id = $(if ($rp) { $rp.id })
            experiment = (Get-Tag $name); setup = $(if ($f) { $f.setup }); runtime = $(if ($f) { $f.runtime_commit })
        }
        $results.Add([pscustomobject]$row)
        Write-Host ("    {0} fps, median {1} ms, p95 {2} ms; VRAM max {3} MB ({4}); left out/frame {5}{6}; {7}; report {8} {9}" -f $m.fps, $m.median_ms, $m.p95_ms,
            $g.vram_max_mb, $g.vram_last_state, $g.left_out_per_frame, $(if ($ph) { "; live: drawn $($ph.median_drawn_ms) ms vs left out $($ph.median_left_out_ms) ms" }),
            $status, $row.report, $row.session_id) -ForegroundColor Green
        $s = Find-Slot $slot
        if ($s) { Remove-Item $s -Recurse -Force -ErrorAction SilentlyContinue }
        $results | Export-Csv (Join-Path $out 'summary.csv') -NoTypeInformation
    }
}

# ---- Summary: mean of the repeats per configuration, against fx-base -----------------------------
$ok = $results | Where-Object { $_.status -eq 'ok' -and $_.fps }
$ref = ($ok | Where-Object { $_.config -eq 'fx-base' } | Measure-Object -Property fps -Average).Average
$first = $results | Where-Object { $_.setup } | Select-Object -First 1
$sent = @($results | Where-Object { $_.report -eq 'sent' }).Count
$md = @("# Effects A/B $stamp", '', "Runtime: $Exe ($((Get-Item $Exe).LastWriteTime.ToString('yyyy-MM-dd HH:mm'))$(if ($first) { ", $($first.runtime)" }))",
    "Started by: $Launcher$(if ($first) { " ($($first.setup))" })",
    "Session reports: $(if ($NoReport) { 'none (-NoReport)' } else { "$sent of $($results.Count) sent, tagged with the configuration (admin: Experimentos A/B)" })",
    "Window: frames $FrameFrom to $FrameTo after the first 1,000-draw frame; pictures every $ShotEvery frames in each run's shots\",
    '', '| config | runs ok | fps (mean) | vs fx-base | median ms | p95 ms | VRAM max MB | left out/frame | live drawn ms | live left out ms | note |',
    '|---|---|---|---|---|---|---|---|---|---|---|')
foreach ($name in $names) {
    $r = @($ok | Where-Object { $_.config -eq $name })
    $all = @($results | Where-Object { $_.config -eq $name })
    $avg = { param($p) if ($r.Count) { [math]::Round(($r | Measure-Object -Property $p -Average).Average, 1) } else { '' } }
    $fps = & $avg 'fps'
    $delta = if ($ref -and $fps -ne '') { '{0:+0.0;-0.0}%' -f (100.0 * ($fps / $ref - 1)) } else { '' }
    $first = $all | Select-Object -First 1 # not $live: names are case-insensitive and $Live is the [switch] parameter
    $md += "| $name | $($r.Count)/$($all.Count) | $fps | $delta | $(& $avg 'median_ms') | $(& $avg 'p95_ms') | $(& $avg 'vram_max_mb') | $(& $avg 'left_out_per_frame') | $($first.live_drawn_ms) | $($first.live_left_out_ms) | $($configs[$name].Note) |"
}
$md | Set-Content (Join-Path $out 'summary.md')
$md | ForEach-Object { Write-Host $_ }
Write-Host "Results: $out" -ForegroundColor Green
