# launcher-sp: shared logic for launcher.ps1 (the window) and play.ps1 (the non-interactive start the
# F1 menu's SAVE AND RESTART uses). Windows PowerShell 5.1 compatible; dot-source it.
#
# What a start does is what ScarlettPort's scripts\play-vn.ps1 does: your VILauncher switches (or the
# same set embedded), DLSS / frame generation / console, the F1 menu's saved switches, the VICTORY_MENU_*
# variables, the game / cache / data folders, logs under %LOCALAPPDATA%\victory\logs, the game detached.

$script:VnRepo = Split-Path -Parent $PSScriptRoot
$script:VnMenuFile = Join-Path $script:VnRepo 'victory-settings.txt'
$script:VnPlayScript = Join-Path $PSScriptRoot 'play.ps1'
$script:VnConfigDir = Join-Path $env:LOCALAPPDATA 'victory'
$script:VnConfigFile = Join-Path $script:VnConfigDir 'launcher-sp.json'
$script:VnLogDir = Join-Path $env:LOCALAPPDATA 'victory\logs'
# The game folder: the one VILauncher knows (settings.json game_dir) if any, else none (the window asks).
$script:VnDefaultGame = ''
try { $script:VnDefaultGame = [string]((Get-Content (Join-Path $env:APPDATA 'VILauncher\settings.json') -Raw -ErrorAction Stop | ConvertFrom-Json).game_dir) } catch { }
# NVIDIA's Streamline files where Get-NVIDIA-DLSS.cmd puts them (they are not in the repository).
$script:VnDefaultStreamline = Join-Path $script:VnRepo 'nvidia-sdk\Streamline\bin\x64'
# Shader cache and saves: VILauncher's VIctory-NVIDIA folders when they exist (same shaders, your saves), else
# VIctory's own defaults under %LOCALAPPDATA%\victory.
$script:VnCacheDir = Join-Path $env:LOCALAPPDATA 'VILauncher\cache\trustno1-coder_VIctory-NVIDIA'
$script:VnDataDir = Join-Path $env:LOCALAPPDATA 'VILauncher\data\trustno1-coder_VIctory-NVIDIA'
if (-not (Test-Path -LiteralPath $script:VnCacheDir)) { $script:VnCacheDir = Join-Path $env:LOCALAPPDATA 'victory\cache' }
if (-not (Test-Path -LiteralPath $script:VnDataDir)) { $script:VnDataDir = Join-Path $env:LOCALAPPDATA 'victory\data' }
$script:VnGameExe = 'game_scarlett_master.exe'

# The VILauncher switches play-vn.ps1 embeds, used when settings.json has none.
$script:VnFallbackSwitches = "VICTORY_ALLOCATOR_TRIM=1`nVICTORY_AMBIENT=0.8`nVICTORY_AMBIENT_AIR=1.5`nVICTORY_AMBIENT_SPECULAR=1`nVICTORY_BUDGET_PACK=1`nVICTORY_CARD_AWAKE=1`nVICTORY_CARD_BUFFERS_MIN_KB=64`nVICTORY_CARD_REHASH_RUNS=1`nVICTORY_CARD_STEPS=2`nVICTORY_EARLY_DEPTH=1`nVICTORY_HEAP_SYNC_AT_SUBMIT=1`nVICTORY_HEAP_SYNC_FIRST=1`nVICTORY_INDIRECT_BATCH=2`nVICTORY_INDIRECT_WINDOW=1`nVICTORY_JOIN_COPIES=1`nVICTORY_JOIN_PARTS=8`nVICTORY_LEAVE_OUT=02384a60fda6f2d0,731a39171b568298`nVICTORY_LEVELS_ON_DEMAND=0`nVICTORY_MAP_THREADS=1`nVICTORY_PIPELINE_BOOK=1`nVICTORY_POOL_SMALL=0`nVICTORY_PRELUDE_UPLOADS=1`nVICTORY_QUEUE_HOST_TEXTURES=0`nVICTORY_RELAY=2`nVICTORY_RELAY_COPY=1`nVICTORY_RIPE_BLOCKS=0`nVICTORY_SHOW_AFTER=1`nVICTORY_SHOW_NEW_LATER=1`nVICTORY_SLOT_EVICT=1`nVICTORY_SOFT_VIEWS=copies`nVICTORY_SPANS_QUICK=1`nVICTORY_SYNC_FINE=1`nVICTORY_SYNC_IN_PLACE=1`nVICTORY_TABLED_REREAD=1`nVICTORY_TEXTURE_CATCHUP=0`nVICTORY_TEXTURE_NO_WAIT=1`nVICTORY_TEXTURE_POOL=1`nVICTORY_TEXTURE_STAGE_MS=16`nVICTORY_THIN=1`nVICTORY_UPLOAD_AHEAD=1`nVICTORY_WC_NO_BACK=1`nVICTORY_WC_NO_BACK_MIN_KB=1024`nVICTORY_WIDE_BACK=1"

# Apps that hold a lot of RAM while the game needs it (process names, no .exe).
$script:VnHeavyApps = @('chrome', 'msedge', 'firefox', 'opera', 'opera_gx', 'brave', 'vivaldi', 'Discord', 'steamwebhelper',
    'obs64', 'obs32', 'Spotify', 'ms-teams', 'Teams', 'slack', 'EpicGamesLauncher', 'EpicWebHelper', 'Battle.net',
    'EADesktop', 'WhatsApp', 'Telegram', 'cargo', 'rustc', 'rust-analyzer', 'Code', 'devenv', 'Photoshop', 'Adobe Premiere Pro')

# The settings the launcher decides, the F1 menu variable each corresponds to.
$script:VnDlssModes = @('off', 'dlaa', 'quality', 'balanced', 'performance')

# ------------------------------------------------------------------------------------------------ helpers

function Invoke-VnCapture([string]$File, [string]$Arguments, [int]$TimeoutMs = 6000) {
    try {
        $psi = New-Object System.Diagnostics.ProcessStartInfo $File
        $psi.Arguments = $Arguments
        $psi.UseShellExecute = $false
        $psi.RedirectStandardOutput = $true
        $psi.RedirectStandardError = $true
        $psi.CreateNoWindow = $true
        $p = [System.Diagnostics.Process]::Start($psi)
        $out = $p.StandardOutput.ReadToEndAsync()
        $null = $p.StandardError.ReadToEndAsync()
        if (-not $p.WaitForExit($TimeoutMs)) { try { $p.Kill() } catch { }; return $null }
        return $out.Result
    } catch { return $null }
}

function Get-VnRegValue([string]$Path, [string]$Name) {
    try { return (Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction Stop).$Name } catch { return $null }
}

function ConvertTo-VnBytes($v) {
    if ($null -eq $v) { return [uint64]0 }
    if ($v -is [byte[]]) {
        if ($v.Length -ge 8) { return [BitConverter]::ToUInt64($v, 0) }
        if ($v.Length -ge 4) { return [uint64][BitConverter]::ToUInt32($v, 0) }
        return [uint64]0
    }
    if ($v -is [int]) { return [uint64]([int64]$v -band 0xFFFFFFFFL) }
    try { return [uint64]$v } catch { return [uint64]0 }
}

function Format-VnGB([double]$bytes) { '{0:N1} GB' -f ($bytes / 1GB) }

function Get-VnRtxGen([string]$name) {
    if ($name -match 'RTX\s*([2-5])0[5-9]0') { return [int]$Matches[1] * 10 }
    if ($name -match 'RTX\s*PRO\s*\d{4}') { return 50 }
    if ($name -match 'RTX\s*\d{4}\s*Ada') { return 40 }
    if ($name -match 'RTX\s*A\d{3,4}') { return 30 }
    if ($name -match 'Quadro\s*RTX|TITAN\s*RTX') { return 20 }
    return 0
}

# NVIDIA's WMI driver version 32.0.15.6094 is driver 560.94: the last five digits.
function Convert-VnNvidiaDriver([string]$wmi) {
    $digits = ($wmi -replace '[^0-9]', '')
    if ($digits.Length -lt 5) { return $wmi }
    $last = $digits.Substring($digits.Length - 5)
    return '{0}.{1}' -f [int]$last.Substring(0, 3), $last.Substring(3)
}

# ------------------------------------------------------------------------------------------------ detection

function Get-VnGpus {
    $classRoots = @('HKLM:\SYSTEM\ControlSet001\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}',
        'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}')
    $regs = @()
    foreach ($root in $classRoots) {
        $keys = Get-ChildItem -LiteralPath $root -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -match '^\d{4}$' }
        foreach ($k in $keys) {
            $path = $k.PSPath
            $qw = Get-VnRegValue $path 'HardwareInformation.qwMemorySize'
            $dw = Get-VnRegValue $path 'HardwareInformation.MemorySize'
            $regs += [pscustomobject]@{
                Key = $k.PSChildName
                Desc = [string](Get-VnRegValue $path 'DriverDesc')
                Match = [string](Get-VnRegValue $path 'MatchingDeviceId')
                Qw = ConvertTo-VnBytes $qw
                Dw = ConvertTo-VnBytes $dw
            }
        }
        if ($regs.Count) { break }
    }
    $list = @()
    $ctrls = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue)
    foreach ($c in $ctrls) {
        $pnp = [string]$c.PNPDeviceID
        $ven = ''; $dev = ''
        if ($pnp -match 'VEN_([0-9A-F]{4})&DEV_([0-9A-F]{4})') { $ven = $Matches[1].ToUpper(); $dev = $Matches[2].ToUpper() }
        $vendor = switch ($ven) { '10DE' { 'NVIDIA' } '1002' { 'AMD' } '8086' { 'Intel' } '1414' { 'Microsoft' } default { [string]$c.AdapterCompatibility } }
        $reg = $null
        if ($ven) { $reg = $regs | Where-Object { $_.Match -match "ven_$ven&dev_$dev" } | Select-Object -First 1 }
        if (-not $reg) { $reg = $regs | Where-Object { $_.Desc -eq $c.Name } | Select-Object -First 1 }
        $vram = [uint64]0; $src = ''
        if ($reg -and $reg.Qw -gt 0) { $vram = $reg.Qw; $src = "registro (qwMemorySize, $($reg.Key))" }
        elseif ($reg -and $reg.Dw -gt 0) { $vram = $reg.Dw; $src = "registro (MemorySize, $($reg.Key))" }
        elseif ($c.AdapterRAM) { $vram = ConvertTo-VnBytes $c.AdapterRAM; $src = 'WMI AdapterRAM (limitado a 4 GB)' }
        $list += [pscustomobject]@{
            name = [string]$c.Name
            vendor = $vendor
            pci = $pnp -like 'PCI\*'
            active = [bool]($c.CurrentHorizontalResolution -gt 0)
            vram_bytes = $vram
            vram_source = $src
            driver_wmi = [string]$c.DriverVersion
        }
    }
    return , $list
}

function Get-VnNvidiaSmi {
    $exe = $null
    $cmd = Get-Command nvidia-smi.exe -ErrorAction SilentlyContinue
    if ($cmd) { $exe = $cmd.Source }
    foreach ($c in @("$env:WINDIR\System32\nvidia-smi.exe", "$env:ProgramFiles\NVIDIA Corporation\NVSMI\nvidia-smi.exe")) {
        if (-not $exe -and (Test-Path -LiteralPath $c)) { $exe = $c }
    }
    if (-not $exe) { return $null }
    $r = [ordered]@{ name = $null; vram_mb = 0; driver = $null; bar1_mb = 0 }
    $q = Invoke-VnCapture $exe '--query-gpu=name,memory.total,driver_version --format=csv,noheader,nounits'
    if ($q) {
        $f = ($q -split "`r?`n")[0] -split ',\s*'
        if ($f.Count -ge 3) { $r.name = $f[0].Trim(); [int]::TryParse($f[1].Trim(), [ref]$r.vram_mb) | Out-Null; $r.driver = $f[2].Trim() }
    }
    $m = Invoke-VnCapture $exe '-q -d MEMORY'
    if ($m -and $m -match '(?s)BAR1 Memory Usage\s+Total\s*:\s*(\d+)\s*MiB') { $r.bar1_mb = [int]$Matches[1] }
    return [pscustomobject]$r
}

function Test-VnAvx2 {
    try {
        if (-not ('VnLauncherCpu' -as [type])) {
            Add-Type -TypeDefinition 'using System.Runtime.InteropServices; public static class VnLauncherCpu { [DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint feature); }' -ErrorAction Stop
        }
        return [VnLauncherCpu]::IsProcessorFeaturePresent(40)  # PF_AVX2_INSTRUCTIONS_AVAILABLE
    } catch { return $null }
}

function Get-VnHeavyApps {
    $procs = Get-Process -ErrorAction SilentlyContinue | Where-Object { $script:VnHeavyApps -contains $_.ProcessName }
    $groups = $procs | Group-Object ProcessName | ForEach-Object {
        $mb = [math]::Round((($_.Group | Measure-Object WorkingSet64 -Sum).Sum) / 1MB)
        [pscustomobject]@{ name = $_.Name; count = $_.Count; ram_mb = [int]$mb }
    }
    return , @($groups | Sort-Object ram_mb -Descending)
}

function Find-VnStreamline([string]$configured) {
    $cands = @()
    if ($configured) { $cands += $configured }
    $cands += $script:VnDefaultStreamline
    $cands += (Join-Path $script:VnRepo 'nvidia-sdk\Streamline\bin\x64')
    foreach ($c in $cands) {
        if ($c -and (Test-Path -LiteralPath (Join-Path $c 'sl.interposer.dll'))) { return $c }
    }
    return $null
}

function Get-VnFreeRamBytes {
    try { return [uint64]((Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).FreePhysicalMemory) * 1KB } catch { return [uint64]0 }
}

# Everything the panel shows and the rules read. $Config gives the game / Streamline folders to check.
function Get-VnHardware($Config) {
    $gpus = Get-VnGpus
    $pci = @($gpus | Where-Object { $_.pci -and $_.vendor -ne 'Microsoft' })
    $gpu = $pci | Where-Object { $_.vendor -eq 'NVIDIA' } | Sort-Object vram_bytes -Descending | Select-Object -First 1
    if (-not $gpu) { $gpu = $pci | Sort-Object vram_bytes -Descending | Select-Object -First 1 }
    if (-not $gpu) { $gpu = $gpus | Sort-Object vram_bytes -Descending | Select-Object -First 1 }
    $smi = $null
    if ($gpu -and $gpu.vendor -eq 'NVIDIA') { $smi = Get-VnNvidiaSmi }
    $vram = if ($gpu) { [uint64]$gpu.vram_bytes } else { [uint64]0 }
    $vramSrc = if ($gpu) { $gpu.vram_source } else { '' }
    if ($smi -and $smi.vram_mb -gt 0 -and ($vram -le 4GB)) { $vram = [uint64]$smi.vram_mb * 1MB; $vramSrc = 'nvidia-smi' }
    $driver = ''
    if ($gpu) { $driver = if ($smi -and $smi.driver) { $smi.driver } elseif ($gpu.vendor -eq 'NVIDIA') { Convert-VnNvidiaDriver $gpu.driver_wmi } else { $gpu.driver_wmi } }
    $rtx = if ($gpu -and $gpu.vendor -eq 'NVIDIA') { Get-VnRtxGen $gpu.name } else { 0 }

    $rebar = 'desconhecido'; $bar1 = 0
    if ($smi -and $smi.bar1_mb -gt 0) {
        $bar1 = $smi.bar1_mb
        $rebar = if ($smi.bar1_mb -gt 256) { 'ligado' } else { 'desligado' }
    }

    $cs = Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue
    $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
    $cpu = Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -First 1
    $pf = @(Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue)
    $pfMb = ($pf | Measure-Object AllocatedBaseSize -Sum).Sum
    if (-not $pfMb) { $pfMb = 0 }
    $ramTotal = if ($cs) { [uint64]$cs.TotalPhysicalMemory } else { [uint64]0 }
    $ramFree = if ($os) { [uint64]$os.FreePhysicalMemory * 1KB } else { [uint64]0 }
    $commit = if ($os) { [uint64]$os.TotalVirtualMemorySize * 1KB } else { [uint64]0 }

    $nt = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $build = [string](Get-VnRegValue $nt 'CurrentBuild')
    $ubr = Get-VnRegValue $nt 'UBR'
    $product = [string](Get-VnRegValue $nt 'ProductName')
    if ([int]('0' + $build) -ge 22000) { $product = $product -replace 'Windows 10', 'Windows 11' }
    $hagsMode = Get-VnRegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' 'HwSchMode'

    $gameDir = if ($Config -and $Config.game_dir) { [string]$Config.game_dir } else { $script:VnDefaultGame }
    $slConf = if ($Config -and $Config.streamline_dir) { [string]$Config.streamline_dir } else { $script:VnDefaultStreamline }
    $slFound = Find-VnStreamline $slConf
    $exeRel = Join-Path $script:VnRepo 'target\release\victory.exe'
    $exeDiag = Join-Path $script:VnRepo 'target\diag\victory.exe'
    $running = @(Get-Process -Name victory -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })

    $vramGb = [math]::Round($vram / 1GB, 1)
    $ramGb = [math]::Round($ramTotal / 1GB, 1)
    [pscustomobject][ordered]@{
        gpu = [pscustomobject][ordered]@{
            name = if ($gpu) { $gpu.name } else { 'desconhecida' }
            vendor = if ($gpu) { $gpu.vendor } else { '' }
            vram_bytes = $vram
            vram_gb = $vramGb
            vram_class_gb = [int][math]::Round($vram / 1GB)
            vram_source = $vramSrc
            rtx_generation = $rtx
            driver = $driver
            others = @($gpus | Where-Object { $gpu -and $_.name -ne $gpu.name } | ForEach-Object { $_.name })
        }
        ram = [pscustomobject][ordered]@{
            total_gb = $ramGb
            class_gb = [int][math]::Round($ramTotal / 1GB)
            free_gb = [math]::Round($ramFree / 1GB, 1)
            commit_limit_gb = [math]::Round($commit / 1GB, 1)
        }
        pagefile = [pscustomobject][ordered]@{
            total_gb = [math]::Round($pfMb / 1024, 1)
            files = @($pf | ForEach-Object { $_.Name })
            system_managed = if ($cs) { [bool]$cs.AutomaticManagedPagefile } else { $null }
        }
        cpu = [pscustomobject][ordered]@{
            name = if ($cpu) { ([string]$cpu.Name).Trim() } else { '' }
            cores = if ($cpu) { [int]$cpu.NumberOfCores } else { 0 }
            logical = if ($cpu) { [int]$cpu.NumberOfLogicalProcessors } else { 0 }
            avx2 = Test-VnAvx2
        }
        windows = [pscustomobject][ordered]@{
            product = $product
            version = [string](Get-VnRegValue $nt 'DisplayVersion')
            build = if ($null -ne $ubr) { "$build.$ubr" } else { $build }
        }
        hags = ($hagsMode -eq 2)
        hags_raw = $hagsMode
        resizable_bar = $rebar
        bar1_mb = $bar1
        heavy_apps = Get-VnHeavyApps
        victory_running = $running
        paths = [pscustomobject][ordered]@{
            repo = $script:VnRepo
            game_dir = $gameDir
            game_valid = (Test-Path -LiteralPath (Join-Path $gameDir $script:VnGameExe))
            streamline_configured = $slConf
            streamline_found = $slFound
            streamline_present = [bool]$slFound
            exe_release = $exeRel
            exe_release_present = (Test-Path -LiteralPath $exeRel)
            exe_diag = $exeDiag
            exe_diag_present = (Test-Path -LiteralPath $exeDiag)
            menu_file = $script:VnMenuFile
            menu_file_present = (Test-Path -LiteralPath $script:VnMenuFile)
        }
    }
}

# ------------------------------------------------------------------------------------------------ rules

# Measured on this project's RTX 4060 8 GB / 16 GB RAM / i5-14600KF: Series X, ray tracing or frame
# generation used up the memory (the card overflowed into shared memory, then the device hung); Series S
# + DLSS Performance + no frame generation + no ray tracing ran 23 minutes stable at ~17-23 fps in the
# world; dropping a texture mip level helps 8 GB cards.
function Get-VnRecommendation($hw) {
    $v = [int]$hw.gpu.vram_class_gb
    $r = [int]$hw.ram.class_gb
    $isNv = $hw.gpu.vendor -eq 'NVIDIA'
    $gen = [int]$hw.gpu.rtx_generation
    $rtx = $isNv -and $gen -ge 20
    $s = [ordered]@{}
    $why = [ordered]@{}

    if ($v -le 10 -or $r -le 24) {
        $s.console = 'series-s'
        $why.console = "VRAM $v GB / RAM $r GB: o Series X esgotou a memória nos testes com 8 GB + 16 GB (GPU travou); Series S rodou 23 min estável."
    } else {
        $s.console = 'series-x'
        $why.console = "VRAM $v GB e RAM $r GB: folga suficiente para o Series X (imagem maior)."
    }

    if (-not $rtx) {
        $s.dlss = 'off'
        $why.dlss = if ($isNv) { 'DLSS precisa de uma NVIDIA RTX: desligado (use o upscaler do próprio jogo).' } else { "GPU $($hw.gpu.vendor) não tem DLSS: desligado (use o upscaler do próprio jogo)." }
    } elseif (-not $hw.paths.streamline_present) {
        $s.dlss = 'off'
        $why.dlss = 'Pasta do Streamline (sl.interposer.dll) não encontrada: DLSS desligado até configurá-la.'
    } elseif ($v -le 8) {
        $s.dlss = 'performance'
        $why.dlss = "RTX com $v GB: Desempenho renderiza menos pixels e economiza VRAM (configuração dos 23 min estáveis)."
    } elseif ($v -le 12) {
        $s.dlss = 'balanced'
        $why.dlss = "RTX com $v GB: Equilibrado é um meio-termo entre nitidez e memória."
    } else {
        $s.dlss = 'quality'
        $why.dlss = "RTX com $v GB: memória de sobra para Qualidade."
    }

    $fgMiss = @()
    if (-not ($isNv -and $gen -ge 40)) { $fgMiss += 'precisa RTX 40/50' }
    if (-not $hw.hags) { $fgMiss += 'HAGS desligado' }
    if ($r -lt 32) { $fgMiss += "RAM $r GB (< 32)" }
    if ($v -lt 12) { $fgMiss += "VRAM $v GB (< 12)" }
    if ($s.dlss -eq 'off') { $fgMiss += 'DLSS desligado' }
    if ($fgMiss.Count) {
        $s.framegen = '0'
        $why.framegen = 'Desligada: ' + ($fgMiss -join ', ') + '. Nos testes com 8 GB/16 GB ela esgotou a memória.'
    } else {
        $s.framegen = '2'
        $why.framegen = if ($gen -ge 50 -and $v -ge 16) { "RTX 50 com $v GB: 2x recomendado; 3x/4x permitidos (custam mais memória)." } else { 'RTX 40/50 + HAGS + RAM ≥ 32 GB + VRAM ≥ 12 GB: 2x.' }
    }

    if ($v -ge 16 -and $r -ge 32) {
        $s.ray_tracing = $false
        $why.ray_tracing = 'Memória suficiente para testar, mas o ray tracing ainda é lento/quebrado no build: desligado por padrão.'
    } else {
        $s.ray_tracing = $false
        $why.ray_tracing = "Precisa VRAM ≥ 16 GB e RAM ≥ 32 GB (aqui $v GB / $r GB); nos testes esgotou a memória."
    }
    if ($v -ge 16 -and $r -ge 32) { $s.ray_tracing_allowed = $true } else { $s.ray_tracing_allowed = $false }

    if ($v -le 6) {
        $s.mip_drop = '2'
        $why.mip_drop = "VRAM $v GB: texturas grandes começam 2 níveis abaixo para caber."
    } elseif ($v -le 8 -and $r -le 16) {
        $s.mip_drop = '1'
        $why.mip_drop = "VRAM $v GB + RAM $r GB: 1 nível fixo a menos nas texturas grandes ajuda placas de 8 GB."
    } else {
        $s.mip_drop = 'auto'
        $why.mip_drop = "VRAM $v GB / RAM $r GB: adaptativo (o build escolhe 0/1/2 pelo orçamento da placa)."
    }

    $s.residency_off = $true
    $why.residency_off = 'Experimental: VICTORY_RESIDENCY_PRIORITY=0 (despejo por prioridade em investigação).'

    if ($hw.paths.exe_release_present) { $s.build = 'release'; $why.build = 'Build normal (mais rápido).' }
    elseif ($hw.paths.exe_diag_present) { $s.build = 'diag'; $why.build = 'Só o build diag foi encontrado (mais lento).' }
    else { $s.build = 'release'; $why.build = 'Nenhum victory.exe encontrado: compile com cargo build --release.' }

    $why.bar = 'Janelas BAR / reserva de render targets: padrão do build (já se adapta a ≤ 20 GiB de RAM / Series S).'

    $warn = @()
    if ($r -le 16) {
        $apps = @($hw.heavy_apps | Where-Object { $_.ram_mb -ge 50 })
        $list = if ($apps.Count) { ($apps | ForEach-Object { "$($_.name) ~$($_.ram_mb) MB" }) -join ', ' } else { 'nenhum aberto agora' }
        $warn += "RAM de $r GB: feche Chrome/Discord/etc. antes de jogar ($list)."
    }
    if (-not $hw.hags) { $warn += 'HAGS (agendamento de GPU acelerado por hardware) desligado: geração de quadros indisponível.' }
    if ($hw.ram.free_gb -lt 6) { $warn += "Só $($hw.ram.free_gb) GB de RAM livre agora (< 6 GB): risco de falta de memória." }
    if ($hw.pagefile.total_gb -lt 16) { $warn += "Arquivo de paginação com $($hw.pagefile.total_gb) GB (< 16 GB): aumente para evitar falta de memória." }
    if ($hw.cpu.avx2 -eq $false) { $warn += 'CPU sem AVX2 detectado: o build precisa de AVX2.' }
    if (-not $hw.paths.streamline_present) { $warn += "Streamline não encontrado em $($hw.paths.streamline_configured): DLSS indisponível." }
    elseif ($hw.paths.streamline_found -ne $hw.paths.streamline_configured) { $warn += "Streamline não está em $($hw.paths.streamline_configured); usando $($hw.paths.streamline_found)." }
    if (-not $hw.paths.exe_release_present -and -not $hw.paths.exe_diag_present) { $warn += 'victory.exe não encontrado em target\release nem target\diag.' }
    if (-not $hw.paths.game_valid) { $warn += "Pasta do jogo inválida: $($hw.paths.game_dir) não tem $script:VnGameExe." }
    if ($hw.victory_running.Count) { $warn += "victory.exe já está rodando (pid $($hw.victory_running -join ', '))." }

    [pscustomobject]@{ settings = [pscustomobject]$s; reasons = [pscustomobject]$why; warnings = $warn }
}

# ------------------------------------------------------------------------------------------------ config

function New-VnConfigFromRecommendation($rec, $hw) {
    [pscustomobject][ordered]@{
        version = 1
        saved_at = $null
        game_dir = if ($hw) { $hw.paths.game_dir } else { $script:VnDefaultGame }
        streamline_dir = if ($hw -and $hw.paths.streamline_found) { $hw.paths.streamline_found } else { $script:VnDefaultStreamline }
        build = $rec.settings.build
        console = $rec.settings.console
        dlss = $rec.settings.dlss
        framegen = $rec.settings.framegen
        ray_tracing = [bool]$rec.settings.ray_tracing
        mip_drop = $rec.settings.mip_drop
        residency_off = [bool]$rec.settings.residency_off
    }
}

function Read-VnConfig {
    if (-not (Test-Path -LiteralPath $script:VnConfigFile)) { return $null }
    try { return (Get-Content -LiteralPath $script:VnConfigFile -Raw -Encoding UTF8 | ConvertFrom-Json) } catch { return $null }
}

function Save-VnConfig($cfg) {
    New-Item -ItemType Directory -Force $script:VnConfigDir | Out-Null
    $cfg.saved_at = [DateTime]::UtcNow.ToString('o')
    $cfg | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $script:VnConfigFile -Encoding UTF8
}

function Get-VnSavedAtUtc($cfg) {
    if (-not $cfg -or -not $cfg.saved_at) { return $null }
    if ($cfg.saved_at -is [DateTime]) { return $cfg.saved_at.ToUniversalTime() }
    try { return [DateTime]::Parse([string]$cfg.saved_at, [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::RoundtripKind).ToUniversalTime() } catch { return $null }
}

function Read-VnMenuFile {
    $menu = [ordered]@{}
    if (Test-Path -LiteralPath $script:VnMenuFile) {
        foreach ($line in Get-Content -LiteralPath $script:VnMenuFile) {
            if ($line -match '^\s*(VICTORY_[A-Z0-9_]+)\s*=(.*)$') { $menu[$Matches[1]] = $Matches[2].Trim() }
        }
    }
    return $menu
}

# The choices a start uses: the launcher's saved ones, unless the F1 menu saved after them (its file is
# newer), in which case the menu's console / DLSS / frame generation / ray tracing / mip drop / residency
# stand in, as in play-vn.ps1. Returns the choices and the names the menu decided.
function Resolve-VnChoices($cfg) {
    $c = [ordered]@{}
    foreach ($p in $cfg.PSObject.Properties) { $c[$p.Name] = $p.Value }
    $from = @()
    $menu = Read-VnMenuFile
    if ($menu.Count) {
        $saved = Get-VnSavedAtUtc $cfg
        $menuTime = (Get-Item -LiteralPath $script:VnMenuFile).LastWriteTimeUtc
        if ($null -eq $saved -or $menuTime -gt $saved) {
            if ($menu['VICTORY_MENU_CONSOLE'] -in 'series-s', 'series-x') { $c.console = $menu['VICTORY_MENU_CONSOLE']; $from += 'console' }
            if ($menu['VICTORY_MENU_DLSS'] -in $script:VnDlssModes) { $c.dlss = $menu['VICTORY_MENU_DLSS']; $from += 'dlss' }
            if ($menu.Contains('VICTORY_MENU_FRAMEGEN')) {
                $fg = $menu['VICTORY_MENU_FRAMEGEN']
                $c.framegen = if ($fg -match '^[2-6]$') { $fg } elseif ($fg -eq '1') { '2' } else { '0' }
                $from += 'framegen'
            }
            if ($menu.Contains('VICTORY_BVH_BUILDER')) { $c.ray_tracing = ($menu['VICTORY_BVH_BUILDER'] -eq '1'); $from += 'ray_tracing' }
            if ($menu.Contains('VICTORY_TEXTURE_MIP_DROP')) {
                $c.mip_drop = if ($menu['VICTORY_TEXTURE_MIP_DROP'] -match '^[0-3]$') { $menu['VICTORY_TEXTURE_MIP_DROP'] } else { 'auto' }
                $from += 'mip_drop'
            }
            if ($menu.Contains('VICTORY_RESIDENCY_PRIORITY')) { $c.residency_off = ($menu['VICTORY_RESIDENCY_PRIORITY'] -eq '0'); $from += 'residency_off' }
        }
    }
    return [pscustomobject]@{ choices = [pscustomobject]$c; from_menu = $from; menu = $menu }
}

# ------------------------------------------------------------------------------------------------ start

# The environment of a start, in the order play-vn.ps1 builds it.
function Get-VnEnvironment($choices, $menu) {
    $set = [ordered]@{}
    $switches = $null
    try { $switches = ((Get-Content (Join-Path $env:APPDATA 'VILauncher\settings.json') -Raw -ErrorAction Stop | ConvertFrom-Json).project_launch.'trustno1-coder/victory-nvidia').switches } catch { }
    $switchSource = 'VILauncher settings.json'
    if (-not $switches) { $switches = $script:VnFallbackSwitches; $switchSource = 'lista embutida (play-vn.ps1)' }
    foreach ($line in ($switches -split "`r?`n")) { if ($line -match '^\s*(VICTORY_[A-Z0-9_]+)\s*=(.*)$') { $set[$Matches[1]] = $Matches[2].Trim() } }

    $dlss = [string]$choices.dlss
    $fgX = [string]$choices.framegen
    $fgOn = $fgX -match '^[2-6]$'
    $sl = Find-VnStreamline ([string]$choices.streamline_dir)
    if (-not $sl) { $sl = [string]$choices.streamline_dir }
    if ($dlss -ne 'off') {
        $set.VICTORY_DLSS = '1'; $set.VICTORY_DLSS_MODE = $dlss
        $set.VICTORY_STREAMLINE_DIR = $sl
        if ($fgOn) { $set.VICTORY_FRAMEGEN = '1'; $set.VICTORY_FRAMEGEN_X = $fgX }
    }
    $controlled = @('VICTORY_BVH_BUILDER', 'VICTORY_TEXTURE_MIP_DROP', 'VICTORY_RESIDENCY_PRIORITY')
    foreach ($k in $menu.Keys) { if ($k -notlike 'VICTORY_MENU_*' -and $controlled -notcontains $k) { $set[$k] = $menu[$k] } }
    foreach ($k in $controlled) { if ($set.Contains($k)) { $set.Remove($k) } }
    if ($choices.ray_tracing) { $set.VICTORY_BVH_BUILDER = '1' }
    if ([string]$choices.mip_drop -match '^[0-3]$') { $set.VICTORY_TEXTURE_MIP_DROP = [string]$choices.mip_drop }
    if ($choices.residency_off) { $set.VICTORY_RESIDENCY_PRIORITY = '0' }

    $set.VICTORY_MENU_CONSOLE = [string]$choices.console
    $set.VICTORY_MENU_DLSS = $dlss
    $set.VICTORY_MENU_FRAMEGEN = if ($set.VICTORY_FRAMEGEN -eq '1') { $fgX } else { '0' }
    $set.VICTORY_MENU_FILE = $script:VnMenuFile
    $set.VICTORY_MENU_PLAY = $script:VnPlayScript
    $set.VICTORY_MENU_ARGS = '-FromMenu'
    $set.VICTORY_GAME_DIR = [string]$choices.game_dir
    $set.VICTORY_CACHE_DIR = $script:VnCacheDir
    $set.VICTORY_DATA_DIR = $script:VnDataDir
    return [pscustomobject]@{ set = $set; switch_source = $switchSource }
}

function Get-VnExePath($choices) { Join-Path $script:VnRepo ("target\{0}\victory.exe" -f $choices.build) }

# Starts the game detached; returns the process and the log paths. Throws on a missing piece.
function Start-VnGame($cfg) {
    $res = Resolve-VnChoices $cfg
    $choices = $res.choices
    $exe = Get-VnExePath $choices
    if (-not (Test-Path -LiteralPath $exe)) { throw "victory.exe não encontrado: $exe" }
    $gameExe = Join-Path ([string]$choices.game_dir) $script:VnGameExe
    if (-not (Test-Path -LiteralPath $gameExe)) { throw "Jogo não encontrado: $gameExe" }
    if ($choices.dlss -ne 'off' -and -not (Find-VnStreamline ([string]$choices.streamline_dir))) {
        throw "DLSS ligado, mas a pasta do Streamline não tem sl.interposer.dll: $($choices.streamline_dir)"
    }
    $envInfo = Get-VnEnvironment $choices $res.menu
    $set = $envInfo.set
    $preload = $env:VICTORY_PRELOAD  # the F1 menu's PRELOAD SHADERS asks for it, for that start alone

    Get-ChildItem Env:VICTORY_* -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item "Env:$($_.Name)" }
    if ($preload -eq '1') { $set.VICTORY_PRELOAD = '1' }
    foreach ($k in $set.Keys) {
        $val = [string]$set[$k]
        if ($val -eq '') { [Environment]::SetEnvironmentVariable($k, $null, 'Process') } else { [Environment]::SetEnvironmentVariable($k, $val, 'Process') }
    }
    New-Item -ItemType Directory -Force $script:VnLogDir | Out-Null
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $base = Join-Path $script:VnLogDir "play-vn-$stamp"
    ($set.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) | Set-Content "$base.switches.txt"
    $p = Start-Process -FilePath $exe -ArgumentList @('run', "`"$gameExe`"", '--execute', '--console', [string]$choices.console) `
        -WorkingDirectory (Split-Path $exe) -RedirectStandardOutput "$base.log" -RedirectStandardError "$base.err.log" -PassThru
    [pscustomobject]@{
        process = $p; pid = $p.Id; log = "$base.log"; err_log = "$base.err.log"; switches = "$base.switches.txt"
        console = $choices.console; dlss = $choices.dlss; framegen = $set.VICTORY_MENU_FRAMEGEN; build = $choices.build
        from_menu = $res.from_menu; switch_source = $envInfo.switch_source
    }
}

# ------------------------------------------------------------------------------------------------ after a run

function Get-VnLogTail([string]$path, [int]$bytes = 524288) {
    if (-not (Test-Path -LiteralPath $path)) { return '' }
    try {
        $fs = New-Object System.IO.FileStream($path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
        try {
            $len = $fs.Length
            $start = [math]::Max(0, $len - $bytes)
            $null = $fs.Seek($start, [IO.SeekOrigin]::Begin)
            $buf = New-Object byte[] ($len - $start)
            $n = $fs.Read($buf, 0, $buf.Length)
            $text = [Text.Encoding]::UTF8.GetString($buf, 0, $n)
        } finally { $fs.Dispose() }
        return ($text -replace "\x1b\[[0-9;]*m", '')
    } catch { return '' }
}

# A friendly reason for the end of a run, from the err.log tail (and the exit code).
function Get-VnExitReason([string]$errLog, $exitCode) {
    $t = Get-VnLogTail $errLog
    $lines = $t -split "`r?`n"
    $pick = { param($rx) $lines | Where-Object { $_ -match $rx } | Select-Object -Last 1 }
    $r = $null
    if ($t -match 'unhandled exception (0x[0-9a-fA-F]+) at ([^\s+]+)') {
        $code = $Matches[1]; $mod = $Matches[2]
        $what = if ($mod -like 'victory-image-*') { 'código do próprio jogo (imagem do título)' } elseif ($mod -like 'victory*') { 'o tradutor (victory)' } else { $mod }
        $r = @{ kind = 'crash'; title = 'O jogo travou (crash)'; detail = "Exceção $code no módulo $mod ($what)."; line = (& $pick 'unhandled exception') }
    } elseif ($t -match '0x887A0006') {
        $r = @{ kind = 'gpu_hung'; title = 'A GPU travou (memória de vídeo)'; detail = 'DXGI_ERROR_DEVICE_HUNG: normalmente a VRAM estourou para a memória compartilhada. Use Series S, DLSS Desempenho, sem geração de quadros e sem ray tracing.'; line = (& $pick '0x887A0006') }
    } elseif ($t -match '0x8007000E|memory\.load_percent') {
        $r = @{ kind = 'out_of_ram'; title = 'Faltou memória RAM'; detail = 'O Windows ficou sem memória (0x8007000E). Feche Chrome/Discord/etc. e verifique o arquivo de paginação (≥ 16 GB).'; line = (& $pick '0x8007000E|memory\.load_percent') }
    } elseif ($t -match '0x887A0001|0x887A0005') {
        $r = @{ kind = 'gpu_command'; title = 'Erro de comando da GPU'; detail = 'O dispositivo da GPU foi removido/suspenso (0x887A0005/0x887A0001). Pode ser falta de VRAM ou um comando inválido; tente configurações mais leves.'; line = (& $pick '0x887A0001|0x887A0005') }
    } elseif ($t -match 'settings menu: restarting') {
        $r = @{ kind = 'menu_restart'; title = 'Reiniciado pelo menu F1'; detail = 'SAVE AND RESTART: uma nova sessão foi iniciada pelo play.ps1 do launcher.'; line = (& $pick 'settings menu: restarting') }
    } elseif ($t -match 'window closed') {
        $r = @{ kind = 'closed'; title = 'Fechado normalmente'; detail = 'A janela do jogo foi fechada.'; line = (& $pick 'window closed') }
    } elseif ($t -match 'title suspended') {
        $r = @{ kind = 'suspended'; title = 'O jogo foi suspenso (perdeu o foco)'; detail = 'O título foi suspenso e encerrou (janela minimizada ou sem foco).'; line = (& $pick 'title suspended') }
    } else {
        $r = @{ kind = 'unknown'; title = 'O jogo saiu'; detail = "Motivo não identificado no log (código de saída $exitCode)."; line = ($lines | Where-Object { $_ -match '\S' } | Select-Object -Last 1) }
    }
    $r.exit_code = $exitCode
    $r.err_log = $errLog
    return [pscustomobject]$r
}
