# A/B runs of the title's optional effects left out (docs/effects-candidates.md, "Verification plan").
# Boots the title into the world once per configuration from the same save slot (a copy of one base
# slot each run), records every present in frames.csv, saves a picture every -ShotEvery frames in the
# world, reads the card memory budget lines and the count of draws left out on purpose from the log,
# and writes one summary table. Nothing is run by this file unless you start it.
#
# Needs a diagnostics build of THIS branch (VICTORY_LEAVE_OUT_NAMES, VICTORY_LEAVE_OUT_AB and the
# bench switches VICTORY_FAST_BOOT, VICTORY_CAPTURE_LOG, VICTORY_CAPTURE_WORLD, VICTORY_PRESS_FILE,
# VICTORY_SAVE_SLOT):
#   cargo build --profile diag -p victory --features diagnostics --locked
#
# Usage (the PC otherwise idle: no cargo, no agents, no other game; docs/effects-candidates.md):
#   .\scripts\effects-ab.ps1 -List
#   .\scripts\effects-ab.ps1 -Title <folder of game_scarlett_master.exe> -Only fx-base,fx-bloom-off -Repeats 3
#   .\scripts\effects-ab.ps1 -Title <folder> -Live -Only fx-sunshadow-off     # one run, the effect on and off by turns
#
# -Live: one run per configuration; the configuration's shaders go to VICTORY_LEAVE_OUT_AB and
# VICTORY_AB=<-PhaseSeconds>,VICTORY_LEAVE_OUT_AB_ON turns them off and on again every so many seconds
# in the same scene. The log's "A/B phase" lines give each phase's frame times; the summary compares
# the phases with the effect left out (bits 1) with those with it drawn (bits 0).
param(
    [string]$Title = $env:VICTORY_GAME_DIR,
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\diag\victory.exe'),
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
    [ValidateSet('series-s', 'series-x')] [string]$Console = 'series-s',
    [switch]$Live,
    [int]$PhaseSeconds = 20,
    # More switches for every run: 'NAME=value' lines.
    [string]$ExtraEnv = '',
    [switch]$List
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

# ---- What every run gets: the launcher's switches (launcher/src/env.rs FALLBACK_SWITCHES) -----
$defaultLeaveOut = '02384a60fda6f2d0,731a39171b568298'
$switchesText = @"
VICTORY_ALLOCATOR_TRIM=1
VICTORY_AMBIENT=0.8
VICTORY_AMBIENT_AIR=1.5
VICTORY_AMBIENT_SPECULAR=1
VICTORY_BUDGET_PACK=1
VICTORY_CARD_AWAKE=1
VICTORY_CARD_BUFFERS_MIN_KB=64
VICTORY_CARD_REHASH_RUNS=1
VICTORY_CARD_STEPS=2
VICTORY_EARLY_DEPTH=1
VICTORY_HEAP_SYNC_AT_SUBMIT=1
VICTORY_HEAP_SYNC_FIRST=1
VICTORY_INDIRECT_BATCH=2
VICTORY_INDIRECT_WINDOW=1
VICTORY_JOIN_COPIES=1
VICTORY_JOIN_PARTS=8
VICTORY_LEAVE_OUT=$defaultLeaveOut
VICTORY_LEVELS_ON_DEMAND=0
VICTORY_MAP_THREADS=1
VICTORY_PIPELINE_BOOK=1
VICTORY_POOL_SMALL=0
VICTORY_PRELUDE_UPLOADS=1
VICTORY_QUEUE_HOST_TEXTURES=0
VICTORY_RELAY=2
VICTORY_RELAY_COPY=1
VICTORY_RIPE_BLOCKS=0
VICTORY_SHOW_AFTER=1
VICTORY_SHOW_NEW_LATER=1
VICTORY_SLOT_EVICT=1
VICTORY_SOFT_VIEWS=copies
VICTORY_SPANS_QUICK=1
VICTORY_SYNC_FINE=1
VICTORY_SYNC_IN_PLACE=1
VICTORY_TABLED_REREAD=1
VICTORY_TEXTURE_CATCHUP=0
VICTORY_TEXTURE_NO_WAIT=1
VICTORY_TEXTURE_POOL=1
VICTORY_TEXTURE_STAGE_MS=16
VICTORY_THIN=1
VICTORY_UPLOAD_AHEAD=1
VICTORY_WC_NO_BACK=1
VICTORY_WC_NO_BACK_MIN_KB=1024
VICTORY_WIDE_BACK=1
VICTORY_TEXTURE_MIP_DROP=1
"@

# ---- Configurations: what is left out, as shader hashes (16 hex digits) or parts of entry points --
# The hashes and what they draw: docs/effects-candidates.md. Parts of names go to
# VICTORY_LEAVE_OUT_NAMES (hashes to VICTORY_LEAVE_OUT, on top of the default); with -Live all go to
# VICTORY_LEAVE_OUT_AB. 'Probe' marks a configuration expected to break the picture (it measures what
# the pass costs and shows what a passthrough would have to stand in for).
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

# The environment of one configuration over the base.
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

$base = ConvertFrom-Switches $switchesText
foreach ($kv in (ConvertFrom-Switches $ExtraEnv).GetEnumerator()) { $base[$kv.Key] = $kv.Value }
$bench = [ordered]@{
    VICTORY_FAST_BOOT = '1'; VICTORY_SKIP_CUTSCENES = '1'; VICTORY_CAPTURE_LOG = '1'
    VICTORY_CAPTURE_WORLD = '1'; VICTORY_CAPTURE_WORLD_EVERY = "$ShotEvery"; VICTORY_FAST_BOOT_ESC = '0'
}

if ($List) {
    "Base: $($base.Count) switches (launcher defaults), console $Console; bench: $(($bench.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' ')"
    "Mode: $(if ($Live) { "live A/B, phases of $PhaseSeconds s" } else { "separate runs, $Repeats each, interleaved" })"
    ''
    foreach ($k in $configs.Keys) {
        $env1 = Get-ConfigEnv $k
        $text = if ($env1.Count) { ($env1.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' ' } else { '(base only)' }
        '{0,-20} {1}' -f $k, $configs[$k].Note
        '{0,-20} {1}' -f '', $text
    }
    exit 0
}

# ---- Paths --------------------------------------------------------------------------------------
if (-not $Title) { throw 'Give -Title <folder of game_scarlett_master.exe> (or set VICTORY_GAME_DIR).' }
$titleExe = Join-Path $Title 'game_scarlett_master.exe'
if (-not (Test-Path $titleExe)) { throw "No game_scarlett_master.exe in '$Title'." }
$Exe = [IO.Path]::GetFullPath($Exe)
if (-not (Test-Path $Exe)) { throw "No runtime at '$Exe': cargo build --profile diag -p victory --features diagnostics --locked" }
$userData = Join-Path $env:LOCALAPPDATA 'VILauncher\data\trustno1-coder_VIctory-NVIDIA'
if ([IO.Path]::GetFullPath($Data).TrimEnd('\') -ieq [IO.Path]::GetFullPath($userData).TrimEnd('\')) {
    throw "The bench data folder must not be the player's ($userData)."
}
$names = if ($Only.Count) { $Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ } } else { @($configs.Keys) }
foreach ($n in $names) { if (-not $configs.Contains($n)) { throw "Unknown configuration '$n' (see -List)." } }
if ($Live) { $Repeats = 1 }

$touched = @($base.Keys) + @($bench.Keys) + @('VICTORY_LEAVE_OUT', 'VICTORY_LEAVE_OUT_NAMES', 'VICTORY_LEAVE_OUT_AB', 'VICTORY_AB',
    'VICTORY_CAPTURE', 'VICTORY_SAVE_SLOT', 'VICTORY_PRESS_FILE', 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR',
    'VICTORY_MENU_CONSOLE', 'VICTORY_EFFECTS_MAP', 'VICTORY_EFFECTS_OFF') +
    @($configs.Values | Where-Object { $_.Env } | ForEach-Object { $_.Env.Keys }) | Sort-Object -Unique
$saved = @{}
foreach ($k in $touched) { $saved[$k] = [Environment]::GetEnvironmentVariable($k, 'Process') }

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $root "out\effects-ab-$stamp"
New-Item -ItemType Directory -Force $out | Out-Null
New-Item -ItemType Directory -Force $Data | Out-Null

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

function Set-RunEnv([string]$name, [string]$slot, [string]$dir) {
    foreach ($k in $touched) { if ($k -notin @('VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR')) { Remove-Item "env:$k" -ErrorAction SilentlyContinue } }
    foreach ($k in $base.Keys) { Set-Item "env:$k" $base[$k] }
    foreach ($k in $bench.Keys) { Set-Item "env:$k" $bench[$k] }
    $cfg = Get-ConfigEnv $name
    foreach ($k in $cfg.Keys) { Set-Item "env:$k" $cfg[$k] }
    $env:VICTORY_MENU_CONSOLE = $Console
    $env:VICTORY_SAVE_SLOT = $slot
    $env:VICTORY_CAPTURE = $dir
    $env:VICTORY_PRESS_FILE = Join-Path $dir 'press.txt'
    Set-Content -Path $env:VICTORY_PRESS_FILE -Value '' -NoNewline
    Get-ChildItem env: | Where-Object { $_.Name -like 'VICTORY_*' } | Sort-Object Name |
        ForEach-Object { "$($_.Name)=$($_.Value)" } | Set-Content -Path (Join-Path $dir 'switches.txt')
}

function Start-Boot([string]$dir, [int]$stayS) {
    $log = Join-Path $dir 'victory.log'; $err = Join-Path $dir 'victory.err.log'
    $p = Start-Process -FilePath $Exe -ArgumentList @('run', "`"$titleExe`"", '--execute', '--console', $Console) `
        -WorkingDirectory (Split-Path $Exe) -RedirectStandardOutput $log -RedirectStandardError $err -PassThru -WindowStyle Normal
    $t0 = Get-Date; $worldAt = $null; $status = 'ok'
    while ($true) {
        Start-Sleep -Seconds 2
        if ($p.HasExited) { $status = "exited $($p.ExitCode)"; break }
        if (-not $worldAt) {
            $hit = Select-String -Path $log, $err -Pattern 'fast boot: in world after .*\((render targets|frame limit|time limit)\)' -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($hit) {
                if ($hit.Matches[0].Groups[1].Value -ne 'render targets') { $status = 'no world'; break }
                $worldAt = Get-Date
            } elseif (((Get-Date) - $t0).TotalSeconds -gt $BootTimeoutS) { $status = 'boot timeout'; break }
        } elseif (((Get-Date) - $worldAt).TotalSeconds -ge $stayS) { break }
    }
    if (-not $p.HasExited) { & taskkill.exe /PID $p.Id /T /F 2>&1 | Out-Null; Start-Sleep -Seconds 3 }
    @{ status = $status; world = [bool]$worldAt; boot_s = $(if ($worldAt) { [math]::Round(($worldAt - $t0).TotalSeconds) }) }
}

# ---- Runs ---------------------------------------------------------------------------------------
$results = New-Object System.Collections.Generic.List[object]
try {
    $env:VICTORY_GAME_DIR = $Title; $env:VICTORY_CACHE_DIR = $Cache; $env:VICTORY_DATA_DIR = $Data
    $basePath = Find-Slot $BaseSlot
    if (-not $basePath) { throw "No save slot '$BaseSlot' under ${Data}: make it once with bench-vn.ps1 (it makes 'bench-base')." }
    foreach ($rep in 1..$Repeats) {
        foreach ($name in $names) {
            $tag = "$name-$rep"; $dir = Join-Path $out $tag
            New-Item -ItemType Directory -Force $dir | Out-Null
            $slot = "fx-$stamp-$tag"
            Set-RunEnv $name $slot $dir
            Copy-Item $basePath (Join-Path (Split-Path $basePath) $slot) -Recurse -Force
            Write-Host ("==> [{0}] {1}: {2}" -f (Get-Date -Format 'HH:mm:ss'), $tag, $configs[$name].Note) -ForegroundColor Cyan
            $stay = if ($Live) { [math]::Max($WorldSeconds, 8 * $PhaseSeconds) } else { $WorldSeconds }
            $b = Start-Boot $dir $stay
            $logs = @((Join-Path $dir 'victory.log'), (Join-Path $dir 'victory.err.log'))
            $m = if ($b.world) { Measure-Frames (Join-Path $dir 'frames.csv') } else { $null }
            $g = Measure-Log $logs
            $ph = if ($Live) { Measure-Phases $logs } else { $null }
            if ($m) { Copy-Shots $dir $m.anchor }
            $status = $b.status
            if ($m -and $m.draws -eq -1) { $status = 'window not reached' } elseif ($m -and $m.draws -lt 500) { $status = "not gameplay ($($m.draws) draws)" }
            $row = [ordered]@{
                config = $name; repeat = $rep; status = $status; boot_s = $b.boot_s; draws = $m.draws; fps = $m.fps
                median_ms = $m.median_ms; p95_ms = $m.p95_ms; p99_ms = $m.p99_ms
                vram_max_mb = $g.vram_max_mb; vram_state = $g.vram_last_state; left_out_per_frame = $g.left_out_per_frame
                live_drawn_ms = $ph.median_drawn_ms; live_left_out_ms = $ph.median_left_out_ms; live_phases = if ($ph) { "$($ph.phases_drawn)/$($ph.phases_left_out)" }
            }
            $results.Add([pscustomobject]$row)
            Write-Host ("    {0} fps, median {1} ms, p95 {2} ms; VRAM max {3} MB ({4}); left out/frame {5}{6}" -f $m.fps, $m.median_ms, $m.p95_ms,
                $g.vram_max_mb, $g.vram_last_state, $g.left_out_per_frame, $(if ($ph) { "; live: drawn $($ph.median_drawn_ms) ms vs left out $($ph.median_left_out_ms) ms" })) -ForegroundColor Green
            $s = Find-Slot $slot
            if ($s) { Remove-Item $s -Recurse -Force -ErrorAction SilentlyContinue }
            $results | Export-Csv (Join-Path $out 'summary.csv') -NoTypeInformation
        }
    }
} finally {
    foreach ($k in $touched) { if ($null -eq $saved[$k]) { Remove-Item "env:$k" -ErrorAction SilentlyContinue } else { Set-Item "env:$k" $saved[$k] } }
}

# ---- Summary: mean of the repeats per configuration, against fx-base -----------------------------
$ok = $results | Where-Object { $_.status -eq 'ok' -and $_.fps }
$ref = ($ok | Where-Object { $_.config -eq 'fx-base' } | Measure-Object -Property fps -Average).Average
$md = @("# Effects A/B $stamp", '', "Runtime: $Exe ($((Get-Item $Exe).LastWriteTime.ToString('yyyy-MM-dd HH:mm')))",
    "Window: frames $FrameFrom to $FrameTo after the first 1,000-draw frame; pictures every $ShotEvery frames in each run's shots\",
    '', '| config | runs ok | fps (mean) | vs fx-base | median ms | p95 ms | VRAM max MB | left out/frame | live drawn ms | live left out ms | note |',
    '|---|---|---|---|---|---|---|---|---|---|---|')
foreach ($name in $names) {
    $r = @($ok | Where-Object { $_.config -eq $name })
    $all = @($results | Where-Object { $_.config -eq $name })
    $avg = { param($p) if ($r.Count) { [math]::Round(($r | Measure-Object -Property $p -Average).Average, 1) } else { '' } }
    $fps = & $avg 'fps'
    $delta = if ($ref -and $fps -ne '') { '{0:+0.0;-0.0}%' -f (100.0 * ($fps / $ref - 1)) } else { '' }
    $live = $all | Select-Object -First 1
    $md += "| $name | $($r.Count)/$($all.Count) | $fps | $delta | $(& $avg 'median_ms') | $(& $avg 'p95_ms') | $(& $avg 'vram_max_mb') | $(& $avg 'left_out_per_frame') | $($live.live_drawn_ms) | $($live.live_left_out_ms) | $($configs[$name].Note) |"
}
$md | Set-Content (Join-Path $out 'summary.md')
$md | ForEach-Object { Write-Host $_ }
Write-Host "Results: $out" -ForegroundColor Green
