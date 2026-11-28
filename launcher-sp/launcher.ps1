# launcher-sp: the window. Detects the PC, recommends settings by rules measured on this project, starts
# the game the way ScarlettPort's scripts\play-vn.ps1 does, and says why it ended.
#
#   launcher-sp.cmd                                   (double-click)
#   powershell -ExecutionPolicy Bypass -File launcher-sp\launcher.ps1 -DetectOnly   (JSON, no window)
param(
    [switch]$DetectOnly
)
. (Join-Path $PSScriptRoot 'common.ps1')

if ($DetectOnly) {
    try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false } catch { }
    $cfg0 = Read-VnConfig
    $hw0 = Get-VnHardware $cfg0
    $rec0 = Get-VnRecommendation $hw0
    [pscustomobject][ordered]@{ hardware = $hw0; recommendation = $rec0 } | ConvertTo-Json -Depth 6
    exit 0
}

$script:ErrLogFile = Join-Path $script:VnConfigDir 'launcher-sp-error.log'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName Microsoft.VisualBasic
[System.Windows.Forms.Application]::EnableVisualStyles()

# ------------------------------------------------------------------------------------------------ options

$script:Opt = @{
    console  = [ordered]@{ 'series-s' = 'Series S (mais leve)'; 'series-x' = 'Series X (imagem maior, mais memória)' }
    dlss     = [ordered]@{ 'off' = 'Desligado (upscaler do jogo)'; 'dlaa' = 'DLAA (nativo, mais pesado)'; 'quality' = 'Qualidade'; 'balanced' = 'Equilibrado'; 'performance' = 'Desempenho (mais leve)' }
    framegen = [ordered]@{ '0' = 'Desligada'; '2' = '2x'; '3' = '3x'; '4' = '4x'; '5' = '5x'; '6' = '6x' }
    mip_drop = [ordered]@{ 'auto' = 'Adaptativo (padrão do build)'; '0' = '0 (texturas completas)'; '1' = '1 nível a menos'; '2' = '2 níveis a menos'; '3' = '3 níveis a menos' }
    build    = [ordered]@{ 'release' = 'release (normal)'; 'diag' = 'diag (diagnóstico, mais lento)' }
}
$script:Names = @{ console = 'console'; dlss = 'DLSS'; framegen = 'geração de quadros'; ray_tracing = 'ray tracing'; mip_drop = 'mip drop'; residency_off = 'residência' }

$script:ui = @{}
$script:game = $null          # the run being watched
$script:attachSince = $null   # after an F1 restart: when to start looking for the new run
$script:loading = $false

$cGreen = [System.Drawing.Color]::FromArgb(0, 110, 40)
$cOrange = [System.Drawing.Color]::FromArgb(185, 95, 0)
$cRed = [System.Drawing.Color]::FromArgb(190, 20, 20)
$cGray = [System.Drawing.Color]::FromArgb(90, 90, 90)
$cBlue = [System.Drawing.Color]::FromArgb(20, 70, 160)
$fNormal = New-Object System.Drawing.Font('Segoe UI', 9)
$fBold = New-Object System.Drawing.Font('Segoe UI', 9, [System.Drawing.FontStyle]::Bold)
$fSmall = New-Object System.Drawing.Font('Segoe UI', 8.25)
$fHead = New-Object System.Drawing.Font('Segoe UI', 10, [System.Drawing.FontStyle]::Bold)

function Show-VnMessage([string]$text, [string]$title = 'Launcher SP', $icon = [System.Windows.Forms.MessageBoxIcon]::Information, $buttons = [System.Windows.Forms.MessageBoxButtons]::OK) {
    return [System.Windows.Forms.MessageBox]::Show($script:ui.form, $text, $title, $buttons, $icon)
}

function Write-VnError($err) {
    try {
        New-Item -ItemType Directory -Force $script:VnConfigDir | Out-Null
        Add-Content -LiteralPath $script:ErrLogFile -Value ("[{0}] {1}`r`n{2}" -f (Get-Date -Format s), $err, $err.ScriptStackTrace)
    } catch { }
}

# Runs an event handler; an error becomes a message instead of a silent failure.
function Invoke-VnSafe([scriptblock]$block) {
    try { & $block } catch {
        Write-VnError $_
        Show-VnMessage ("Erro: {0}" -f $_.Exception.Message) 'Launcher SP' ([System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null
    }
}

# ------------------------------------------------------------------------------------------------ controls

function New-VnLabel($parent, [string]$text, [int]$x, [int]$y, [int]$w, [int]$h, $font = $fNormal, $color = $null) {
    $l = New-Object System.Windows.Forms.Label
    $l.Text = $text; $l.Location = New-Object System.Drawing.Point($x, $y); $l.Size = New-Object System.Drawing.Size($w, $h)
    $l.Font = $font; $l.AutoSize = $false
    if ($color) { $l.ForeColor = $color }
    $parent.Controls.Add($l)
    return $l
}

function New-VnCombo($parent, [string]$key, [int]$x, [int]$y, [int]$w) {
    $cb = New-Object System.Windows.Forms.ComboBox
    $cb.DropDownStyle = [System.Windows.Forms.ComboBoxStyle]::DropDownList
    $cb.Location = New-Object System.Drawing.Point($x, $y); $cb.Size = New-Object System.Drawing.Size($w, 24); $cb.Font = $fNormal
    foreach ($label in $script:Opt[$key].Values) { [void]$cb.Items.Add($label) }
    $cb.Tag = $key
    $cb.Add_SelectedIndexChanged({ if (-not $script:loading) { Invoke-VnSafe { Update-VnReasons } } })
    $parent.Controls.Add($cb)
    return $cb
}

function Get-VnComboValue($cb) {
    $keys = @($script:Opt[$cb.Tag].Keys)
    if ($cb.SelectedIndex -lt 0) { return $keys[0] }
    return $keys[$cb.SelectedIndex]
}

function Set-VnComboValue($cb, $value) {
    $keys = @($script:Opt[$cb.Tag].Keys)
    $i = [array]::IndexOf($keys, [string]$value)
    if ($i -lt 0) { $i = 0 }
    $cb.SelectedIndex = $i
}

function New-VnButton($parent, [string]$text, [int]$x, [int]$y, [int]$w, [scriptblock]$onClick) {
    $b = New-Object System.Windows.Forms.Button
    $b.Text = $text; $b.Location = New-Object System.Drawing.Point($x, $y); $b.Size = New-Object System.Drawing.Size($w, 34); $b.Font = $fNormal
    $b.Add_Click($onClick)
    $parent.Controls.Add($b)
    return $b
}

function Select-VnFolder([string]$current, [string]$description) {
    $d = New-Object System.Windows.Forms.FolderBrowserDialog
    $d.Description = $description
    $d.ShowNewFolderButton = $false
    if ($current -and (Test-Path -LiteralPath $current)) { $d.SelectedPath = $current }
    if ($d.ShowDialog($script:ui.form) -eq [System.Windows.Forms.DialogResult]::OK) { return $d.SelectedPath }
    return $null
}

# ------------------------------------------------------------------------------------------------ state <-> UI

function Get-VnUiConfig {
    [pscustomobject][ordered]@{
        version = 1
        saved_at = $null
        game_dir = $script:ui.game.Text.Trim()
        streamline_dir = $script:ui.streamline.Text.Trim()
        build = Get-VnComboValue $script:ui.build
        console = Get-VnComboValue $script:ui.console
        dlss = Get-VnComboValue $script:ui.dlss
        framegen = Get-VnComboValue $script:ui.framegen
        ray_tracing = [bool]$script:ui.rt.Checked
        mip_drop = Get-VnComboValue $script:ui.mip
        residency_off = [bool]$script:ui.residency.Checked
    }
}

function Set-VnUiChoices($c, [switch]$SettingsOnly) {
    $script:loading = $true
    try {
        if (-not $SettingsOnly) {
            $script:ui.game.Text = [string]$c.game_dir
            $script:ui.streamline.Text = [string]$c.streamline_dir
        }
        Set-VnComboValue $script:ui.console $c.console
        Set-VnComboValue $script:ui.dlss $c.dlss
        Set-VnComboValue $script:ui.framegen $c.framegen
        $script:ui.rt.Checked = [bool]$c.ray_tracing
        Set-VnComboValue $script:ui.mip $c.mip_drop
        $script:ui.residency.Checked = [bool]$c.residency_off
        Set-VnComboValue $script:ui.build $c.build
    } finally { $script:loading = $false }
    Update-VnReasons
}

# The folders typed in the window, checked again, and the rules run on them.
function Update-VnPaths {
    $p = $script:hw.paths
    $p.game_dir = $script:ui.game.Text.Trim()
    $p.game_valid = [bool]($p.game_dir -and (Test-Path -LiteralPath (Join-Path $p.game_dir $script:VnGameExe)))
    $p.streamline_configured = $script:ui.streamline.Text.Trim()
    $p.streamline_found = Find-VnStreamline $p.streamline_configured
    $p.streamline_present = [bool]$p.streamline_found
    $script:rec = Get-VnRecommendation $script:hw
}

function Set-VnReason($label, [string]$text, $color) { $label.Text = $text; $label.ForeColor = $color }

function Update-VnReasons {
    if (-not $script:rec) { return }
    $c = Get-VnUiConfig
    $rs = $script:rec.settings; $why = $script:rec.reasons
    $p = $script:hw.paths

    if ($p.game_valid) { Set-VnReason $script:ui.r_game "✓ $script:VnGameExe encontrado." $cGreen }
    else { Set-VnReason $script:ui.r_game "✗ $script:VnGameExe não está nesta pasta: escolha a pasta do jogo." $cRed }
    if ($p.streamline_present -and $p.streamline_found -eq $p.streamline_configured) { Set-VnReason $script:ui.r_streamline '✓ sl.interposer.dll encontrado (DLSS / geração de quadros).' $cGreen }
    elseif ($p.streamline_present) { Set-VnReason $script:ui.r_streamline "⚠ Não encontrado aqui; será usado $($p.streamline_found)." $cOrange }
    else { Set-VnReason $script:ui.r_streamline '✗ sl.interposer.dll não encontrado: DLSS indisponível (baixe com Get-NVIDIA-DLSS.cmd).' $cRed }

    $rows = @(
        @{ key = 'console'; label = $script:ui.r_console; cur = $c.console; rec = $rs.console; show = $script:Opt.console[[string]$rs.console] },
        @{ key = 'dlss'; label = $script:ui.r_dlss; cur = $c.dlss; rec = $rs.dlss; show = $script:Opt.dlss[[string]$rs.dlss] },
        @{ key = 'framegen'; label = $script:ui.r_framegen; cur = $c.framegen; rec = $rs.framegen; show = $script:Opt.framegen[[string]$rs.framegen] },
        @{ key = 'ray_tracing'; label = $script:ui.r_rt; cur = $c.ray_tracing; rec = $rs.ray_tracing; show = $(if ($rs.ray_tracing) { 'ligado' } else { 'desligado' }) },
        @{ key = 'mip_drop'; label = $script:ui.r_mip; cur = $c.mip_drop; rec = $rs.mip_drop; show = $script:Opt.mip_drop[[string]$rs.mip_drop] },
        @{ key = 'residency_off'; label = $script:ui.r_residency; cur = $c.residency_off; rec = $rs.residency_off; show = $(if ($rs.residency_off) { 'marcado (=0)' } else { 'desmarcado' }) },
        @{ key = 'build'; label = $script:ui.r_build; cur = $c.build; rec = $rs.build; show = $script:Opt.build[[string]$rs.build] }
    )
    foreach ($row in $rows) {
        $reason = [string]$why.($row.key)
        if ([string]$row.cur -eq [string]$row.rec) { Set-VnReason $row.label "✓ Recomendado — $reason" $cGreen }
        else { Set-VnReason $row.label "⚠ Diferente do recomendado ($($row.show)) — $reason" $cOrange }
    }
    if ($c.framegen -ne '0' -and $c.dlss -eq 'off') { Set-VnReason $script:ui.r_framegen '⚠ Sem efeito: a geração de quadros precisa do DLSS ligado.' $cOrange }
    elseif ([int]$c.framegen -gt 2 -and -not ($script:hw.gpu.rtx_generation -ge 50 -and $script:hw.gpu.vram_class_gb -ge 16)) {
        Set-VnReason $script:ui.r_framegen '⚠ 3x ou mais só em RTX 50 com ≥ 16 GB de VRAM; aqui deve esgotar a memória.' $cOrange
    }
    if ($c.dlss -ne 'off' -and -not $p.streamline_present) { Set-VnReason $script:ui.r_dlss '✗ DLSS escolhido, mas o Streamline não foi encontrado: o jogo não vai iniciar assim.' $cRed }
    $exe = Get-VnExePath $c
    if (-not (Test-Path -LiteralPath $exe)) { Set-VnReason $script:ui.r_build "✗ Não existe: $exe" $cRed }

    $warn = @($script:rec.warnings)
    $script:ui.warnings.Text = if ($warn.Count) { ($warn | ForEach-Object { "• $_" }) -join "`r`n" } else { '• Nenhum aviso: o PC está pronto.' }
}

# ------------------------------------------------------------------------------------------------ "Seu PC"

function Add-VnLine($rtb, [string]$text, $color = $null, [switch]$Bold) {
    $rtb.SelectionStart = $rtb.TextLength
    $rtb.SelectionLength = 0
    $rtb.SelectionFont = if ($Bold) { $fHead } else { $fNormal }
    $rtb.SelectionColor = if ($color) { $color } else { [System.Drawing.SystemColors]::ControlText }
    $rtb.AppendText($text + "`n")
}

function Show-VnHardware {
    $h = $script:hw
    $t = $script:ui.pc
    $t.Clear()
    $ok = { param($b) if ($b) { $cGreen } else { $cRed } }
    Add-VnLine $t 'Placa de vídeo' -Bold
    Add-VnLine $t ("  {0}" -f $h.gpu.name)
    $gen = if ($h.gpu.rtx_generation) { " · RTX {0}" -f $h.gpu.rtx_generation } else { ' · sem RTX' }
    Add-VnLine $t ("  Fabricante: {0}{1}" -f $h.gpu.vendor, $gen)
    Add-VnLine $t ("  VRAM dedicada: {0} GB" -f $h.gpu.vram_gb)
    Add-VnLine $t ("     fonte: {0}" -f $h.gpu.vram_source) $cGray
    Add-VnLine $t ("  Driver: {0}" -f $h.gpu.driver)
    $hagsText = if ($h.hags) { 'ligado' } else { 'desligado' }
    Add-VnLine $t ("  HAGS (agendamento por hardware): {0}" -f $hagsText) (& $ok $h.hags)
    $barText = if ($h.bar1_mb) { "{0} (BAR1 {1} MiB)" -f $h.resizable_bar, $h.bar1_mb } else { $h.resizable_bar }
    Add-VnLine $t ("  Resizable BAR: {0}" -f $barText)
    if ($h.gpu.others.Count) { Add-VnLine $t ("  Outras: {0}" -f ($h.gpu.others -join '; ')) $cGray }

    Add-VnLine $t ''
    Add-VnLine $t 'Sistema' -Bold
    Add-VnLine $t ("  RAM: {0} GB no total" -f $h.ram.total_gb)
    $pfMode = if ($h.pagefile.system_managed) { ', gerenciado pelo Windows' } else { '' }
    Add-VnLine $t ("  Arquivo de paginação: {0} GB{1}" -f $h.pagefile.total_gb, $pfMode) (& $ok ($h.pagefile.total_gb -ge 16))
    Add-VnLine $t ("  Limite de memória (commit): {0} GB" -f $h.ram.commit_limit_gb) $cGray
    Add-VnLine $t ("  CPU: {0}" -f $h.cpu.name)
    $avx = if ($h.cpu.avx2 -eq $true) { 'sim' } elseif ($h.cpu.avx2 -eq $false) { 'NÃO' } else { 'desconhecido' }
    Add-VnLine $t ("     {0} núcleos / {1} threads · AVX2: {2}" -f $h.cpu.cores, $h.cpu.logical, $avx)
    Add-VnLine $t ("  {0} {1} (build {2})" -f $h.windows.product, $h.windows.version, $h.windows.build)

    Add-VnLine $t ''
    Add-VnLine $t 'Apps pesados abertos' -Bold
    if ($h.heavy_apps.Count) {
        foreach ($a in $h.heavy_apps) {
            $col = if ($a.ram_mb -ge 500) { $cOrange } else { $null }
            Add-VnLine $t ("  {0} — {1} processo(s), ~{2} MB" -f $a.name, $a.count, $a.ram_mb) $col
        }
    } else { Add-VnLine $t '  nenhum' $cGreen }

    Add-VnLine $t ''
    Add-VnLine $t 'Arquivos' -Bold
    $p = $h.paths
    $mk = { param($b) if ($b) { '✓' } else { '✗' } }
    Add-VnLine $t ("  {0} victory.exe release" -f (& $mk $p.exe_release_present)) (& $ok $p.exe_release_present)
    Add-VnLine $t ("  {0} victory.exe diag" -f (& $mk $p.exe_diag_present)) $(if ($p.exe_diag_present) { $cGreen } else { $cGray })
    $slText = if ($p.streamline_found) { $p.streamline_found } else { "não encontrado ($($p.streamline_configured))" }
    Add-VnLine $t ("  {0} Streamline: {1}" -f (& $mk $p.streamline_present), $slText) (& $ok $p.streamline_present)
    Add-VnLine $t ("  {0} Jogo: {1}" -f (& $mk $p.game_valid), $p.game_dir) (& $ok $p.game_valid)
    $menuText = if ($p.menu_file_present) { 'existe' } else { 'ainda não salvo' }
    Add-VnLine $t ("  Menu F1: {0} ({1})" -f $p.menu_file, $menuText) $cGray
    if ($h.victory_running.Count) { Add-VnLine $t ("  victory.exe rodando agora (pid {0})" -f ($h.victory_running -join ', ')) $cOrange }
    $t.SelectionStart = 0; $t.ScrollToCaret()
}

function Update-VnDetection {
    $cfg = Get-VnUiConfig
    $script:ui.status.Text = 'Detectando o hardware...'
    $script:ui.form.Cursor = [System.Windows.Forms.Cursors]::WaitCursor
    try {
        $script:hw = Get-VnHardware $cfg
        $script:rec = Get-VnRecommendation $script:hw
    } finally { $script:ui.form.Cursor = [System.Windows.Forms.Cursors]::Default }
    Show-VnHardware
    Update-VnReasons
    $script:ui.status.Text = 'Detecção atualizada.'
}

# ------------------------------------------------------------------------------------------------ actions

function Invoke-VnPlay {
    if ($script:game) { Show-VnMessage 'O jogo já está rodando por este launcher.' | Out-Null; return }
    $cfg = Get-VnUiConfig
    $exe = Get-VnExePath $cfg
    if (-not (Test-Path -LiteralPath $exe)) { Show-VnMessage "victory.exe não encontrado:`n$exe`n`nCompile o build ou escolha outro." 'Launcher SP' ([System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null; return }
    if (-not (Test-Path -LiteralPath (Join-Path $cfg.game_dir $script:VnGameExe))) { Show-VnMessage "A pasta do jogo não tem $script:VnGameExe`:`n$($cfg.game_dir)" 'Launcher SP' ([System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null; return }
    if ($cfg.dlss -ne 'off' -and -not (Find-VnStreamline $cfg.streamline_dir)) {
        Show-VnMessage "DLSS está ligado, mas o Streamline (sl.interposer.dll) não foi encontrado em:`n$($cfg.streamline_dir)`n`nEscolha a pasta do Streamline ou desligue o DLSS." 'Launcher SP' ([System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null; return
    }

    $yes = [System.Windows.Forms.DialogResult]::Yes
    $yn = [System.Windows.Forms.MessageBoxButtons]::YesNo
    $warnIcon = [System.Windows.Forms.MessageBoxIcon]::Warning
    $rs = $script:rec.settings
    $risky = @()
    if ($cfg.console -eq 'series-x' -and $rs.console -eq 'series-s') { $risky += 'Series X' }
    if ($cfg.framegen -ne '0' -and $rs.framegen -eq '0') { $risky += 'geração de quadros' }
    if ($cfg.ray_tracing -and -not $rs.ray_tracing_allowed) { $risky += 'ray tracing' }
    if ($risky.Count) {
        $m = "Você ligou: {0}.`n`nNos testes deste projeto (RTX 4060 8 GB + 16 GB de RAM) isso esgotou a memória: a VRAM estourou para a memória compartilhada e a GPU travou.`n`nJogar mesmo assim?" -f ($risky -join ', ')
        if ((Show-VnMessage $m 'Configuração arriscada' $warnIcon $yn) -ne $yes) { return }
    }
    $running = @(Get-Process -Name victory -ErrorAction SilentlyContinue)
    if ($running.Count) {
        if ((Show-VnMessage ("victory.exe já está rodando (pid {0}). Iniciar outro pode esgotar a memória.`n`nIniciar mesmo assim?" -f (($running | ForEach-Object { $_.Id }) -join ', ')) 'Jogo já aberto' $warnIcon $yn) -ne $yes) { return }
    }
    $free = (New-Object Microsoft.VisualBasic.Devices.ComputerInfo).AvailablePhysicalMemory
    if ($free -lt 6GB) {
        $apps = @(Get-VnHeavyApps | Where-Object { $_.ram_mb -ge 100 } | ForEach-Object { "  • $($_.name) ~$($_.ram_mb) MB" })
        $list = if ($apps.Count) { "`n`nApps pesados abertos:`n" + ($apps -join "`n") } else { '' }
        $m = "Só {0} de RAM livre (menos de 6 GB). O jogo pode fechar por falta de memória.{1}`n`nJogar mesmo assim?" -f (Format-VnGB $free), $list
        if ((Show-VnMessage $m 'Pouca RAM livre' $warnIcon $yn) -ne $yes) { return }
    }

    Save-VnConfig $cfg
    $script:ui.menuNote.Text = ''
    $r = Start-VnGame $cfg
    $null = $r.process.Handle   # keeps the exit code readable after the process ends
    $script:game = $r
    $script:attachSince = $null
    $script:ui.play.Enabled = $false
    $fg = if ($r.framegen -ne '0') { "$($r.framegen)x" } else { 'sem geração de quadros' }
    $script:ui.status.ForeColor = $cBlue
    $script:ui.status.Text = ("Jogo rodando (pid {0}, iniciado {1:HH:mm}): {2}, DLSS {3}, {4}. Logs: {5}" -f $r.pid, (Get-Date), $r.console, $r.dlss, $fg, (Split-Path -Leaf $r.err_log))
}

function Complete-VnRun {
    $g = $script:game
    $script:game = $null
    $code = $null
    try { $code = $g.process.ExitCode } catch { }
    $why = Get-VnExitReason $g.err_log $code
    $script:ui.play.Enabled = $true
    $color = switch ($why.kind) { 'closed' { $cGreen } 'menu_restart' { $cBlue } 'suspended' { $cOrange } default { $cRed } }
    $script:ui.status.ForeColor = $color
    $script:ui.status.Text = "{0:HH:mm} — {1}: {2}" -f (Get-Date), $why.title, $why.detail
    if ($why.kind -eq 'menu_restart') {
        $script:attachSince = Get-Date
        $script:ui.status.Text += ' Procurando a nova sessão...'
        return
    }
    $icon = if ($why.kind -in 'closed', 'suspended') { [System.Windows.Forms.MessageBoxIcon]::Information } else { [System.Windows.Forms.MessageBoxIcon]::Warning }
    $line = if ($why.line) { "`n`nLinha do log:`n" + ([string]$why.line).Trim().Substring(0, [math]::Min(300, ([string]$why.line).Trim().Length)) } else { '' }
    Show-VnMessage ("{0}`n`n{1}{2}`n`nCódigo de saída: {3}`nLog: {4}" -f $why.title, $why.detail, $line, $code, $why.err_log) 'O jogo terminou' $icon | Out-Null
}

# After an F1 SAVE AND RESTART: play.ps1 starts a new victory.exe a few seconds on; follow it.
function Find-VnRestartedRun {
    if (((Get-Date) - $script:attachSince).TotalSeconds -gt 90) {
        $script:attachSince = $null
        $script:ui.status.Text += ' (nova sessão não encontrada)'
        return
    }
    $since = $script:attachSince
    $proc = Get-Process -Name victory -ErrorAction SilentlyContinue | Where-Object { try { $_.StartTime -gt $since } catch { $false } } | Sort-Object StartTime -Descending | Select-Object -First 1
    if (-not $proc) { return }
    $log = Get-ChildItem -LiteralPath $script:VnLogDir -Filter 'play-vn-*.err.log' -ErrorAction SilentlyContinue | Where-Object { $_.CreationTime -gt $since.AddSeconds(-2) } | Sort-Object CreationTime -Descending | Select-Object -First 1
    if (-not $log) { return }
    $null = $proc.Handle
    $script:game = [pscustomobject]@{ process = $proc; pid = $proc.Id; err_log = $log.FullName }
    $script:attachSince = $null
    $script:ui.play.Enabled = $false
    $script:ui.status.ForeColor = $cBlue
    $script:ui.status.Text = ("Jogo reiniciado pelo menu F1 (pid {0}). Logs: {1}" -f $proc.Id, $log.Name)
}

function Close-VnHeavyApps {
    $apps = @(Get-VnHeavyApps)
    if (-not $apps.Count) { Show-VnMessage 'Nenhum app pesado aberto.' | Out-Null; return }
    $closed = @()
    foreach ($a in $apps) {
        $m = "Fechar {0}? ({1} processo(s), ~{2} MB de RAM)`n`nAbas, chamadas e trabalho não salvo nesse app podem ser perdidos." -f $a.name, $a.count, $a.ram_mb
        $ans = Show-VnMessage $m 'Fechar apps pesados' ([System.Windows.Forms.MessageBoxIcon]::Question) ([System.Windows.Forms.MessageBoxButtons]::YesNoCancel)
        if ($ans -eq [System.Windows.Forms.DialogResult]::Cancel) { break }
        if ($ans -ne [System.Windows.Forms.DialogResult]::Yes) { continue }
        $procs = @(Get-Process -Name $a.name -ErrorAction SilentlyContinue)
        foreach ($p in $procs) { try { if ($p.MainWindowHandle -ne [IntPtr]::Zero) { [void]$p.CloseMainWindow() } } catch { } }
        $deadline = (Get-Date).AddSeconds(3)
        while ((Get-Date) -lt $deadline -and @(Get-Process -Name $a.name -ErrorAction SilentlyContinue).Count) {
            [System.Windows.Forms.Application]::DoEvents()
            Start-Sleep -Milliseconds 150
        }
        Get-Process -Name $a.name -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
        $closed += $a.name
    }
    if ($closed.Count) { $script:ui.status.ForeColor = $cGreen; $script:ui.status.Text = "Fechados: $($closed -join ', ')." }
    Update-VnDetection
}

# ------------------------------------------------------------------------------------------------ window

function New-VnWindow {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = 'VIctory-NVIDIA — Launcher SP'
    $form.ClientSize = New-Object System.Drawing.Size(1180, 830)
    $form.StartPosition = [System.Windows.Forms.FormStartPosition]::CenterScreen
    $form.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::FixedSingle
    $form.MaximizeBox = $false
    $form.Font = $fNormal
    $script:ui.form = $form

    # Left: "Seu PC"
    $left = New-Object System.Windows.Forms.GroupBox
    $left.Text = 'Seu PC'; $left.Font = $fBold
    $left.Location = New-Object System.Drawing.Point(12, 10); $left.Size = New-Object System.Drawing.Size(450, 640)
    $form.Controls.Add($left)
    $script:ui.freeRam = New-VnLabel $left 'RAM livre agora: ...' 12 24 426 20 $fBold
    $pc = New-Object System.Windows.Forms.RichTextBox
    $pc.Location = New-Object System.Drawing.Point(12, 48); $pc.Size = New-Object System.Drawing.Size(426, 580)
    $pc.ReadOnly = $true; $pc.BorderStyle = [System.Windows.Forms.BorderStyle]::None; $pc.BackColor = [System.Drawing.SystemColors]::Window
    $pc.Font = $fNormal; $pc.DetectUrls = $false
    $left.Controls.Add($pc)
    $script:ui.pc = $pc

    # Right: "Configuração"
    $right = New-Object System.Windows.Forms.GroupBox
    $right.Text = 'Configuração — Detecção inteligente'; $right.Font = $fBold
    $right.Location = New-Object System.Drawing.Point(474, 10); $right.Size = New-Object System.Drawing.Size(694, 640)
    $form.Controls.Add($right)
    $script:ui.menuNote = New-VnLabel $right '' 14 22 666 32 $fSmall $cBlue

    $y = 58; $rowH = 60; $lx = 14; $cx = 178
    $row = {
        param([string]$title)
        New-VnLabel $right $title $lx ($script:rowY + 3) 160 20 $fNormal | Out-Null
        New-VnLabel $right '' $cx ($script:rowY + 27) 500 30 $fSmall $cGray
    }

    $script:rowY = $y
    $script:ui.r_game = & $row 'Pasta do jogo'
    $tb = New-Object System.Windows.Forms.TextBox
    $tb.Location = New-Object System.Drawing.Point($cx, $script:rowY); $tb.Size = New-Object System.Drawing.Size(456, 24); $tb.Font = $fNormal
    $tb.Add_Leave({ Invoke-VnSafe { Update-VnPaths; Update-VnReasons } })
    $right.Controls.Add($tb); $script:ui.game = $tb
    New-VnButton $right '...' 640 ($script:rowY - 1) 38 { Invoke-VnSafe {
            $f = Select-VnFolder $script:ui.game.Text "Escolha a pasta do jogo (a que tem $script:VnGameExe)"
            if ($f) { $script:ui.game.Text = $f; Update-VnPaths; Update-VnReasons }
        } } | ForEach-Object { $_.Height = 26 }

    $script:rowY += $rowH
    $script:ui.r_streamline = & $row 'Pasta do Streamline'
    $tb2 = New-Object System.Windows.Forms.TextBox
    $tb2.Location = New-Object System.Drawing.Point($cx, $script:rowY); $tb2.Size = New-Object System.Drawing.Size(456, 24); $tb2.Font = $fNormal
    $tb2.Add_Leave({ Invoke-VnSafe { Update-VnPaths; Update-VnReasons } })
    $right.Controls.Add($tb2); $script:ui.streamline = $tb2
    New-VnButton $right '...' 640 ($script:rowY - 1) 38 { Invoke-VnSafe {
            $f = Select-VnFolder $script:ui.streamline.Text 'Escolha a pasta do Streamline (bin\x64, com sl.interposer.dll)'
            if ($f) { $script:ui.streamline.Text = $f; Update-VnPaths; Update-VnReasons }
        } } | ForEach-Object { $_.Height = 26 }

    $script:rowY += $rowH
    $script:ui.r_console = & $row 'Console'
    $script:ui.console = New-VnCombo $right 'console' $cx $script:rowY 300

    $script:rowY += $rowH
    $script:ui.r_dlss = & $row 'DLSS'
    $script:ui.dlss = New-VnCombo $right 'dlss' $cx $script:rowY 300

    $script:rowY += $rowH
    $script:ui.r_framegen = & $row 'Geração de quadros'
    $script:ui.framegen = New-VnCombo $right 'framegen' $cx $script:rowY 300

    $script:rowY += $rowH
    $script:ui.r_rt = & $row 'Ray tracing'
    $rt = New-Object System.Windows.Forms.CheckBox
    $rt.Text = 'Ligar (VICTORY_BVH_BUILDER=1 — lento, ainda quebrado)'; $rt.Font = $fNormal
    $rt.Location = New-Object System.Drawing.Point($cx, $script:rowY); $rt.Size = New-Object System.Drawing.Size(480, 24)
    $rt.Add_CheckedChanged({ if (-not $script:loading) { Invoke-VnSafe { Update-VnReasons } } })
    $right.Controls.Add($rt); $script:ui.rt = $rt

    $script:rowY += $rowH
    $script:ui.r_mip = & $row 'Mip drop de texturas'
    $script:ui.mip = New-VnCombo $right 'mip_drop' $cx $script:rowY 300

    $script:rowY += $rowH
    $script:ui.r_residency = & $row 'Residência (experimental)'
    $rc = New-Object System.Windows.Forms.CheckBox
    $rc.Text = 'Desligar despejo por prioridade (VICTORY_RESIDENCY_PRIORITY=0)'; $rc.Font = $fNormal
    $rc.Location = New-Object System.Drawing.Point($cx, $script:rowY); $rc.Size = New-Object System.Drawing.Size(480, 24)
    $rc.Add_CheckedChanged({ if (-not $script:loading) { Invoke-VnSafe { Update-VnReasons } } })
    $right.Controls.Add($rc); $script:ui.residency = $rc

    $script:rowY += $rowH
    $script:ui.r_build = & $row 'Build'
    $script:ui.build = New-VnCombo $right 'build' $cx $script:rowY 300

    $script:rowY += $rowH
    New-VnLabel $right ('Janelas BAR / reserva de render targets: padrão do build (já se adaptam a ≤ 20 GiB de RAM e ao Series S). ' +
        'O menu F1 do jogo (SAVE AND RESTART) reinicia por este launcher.') $lx ($script:rowY - 2) 666 34 $fSmall $cGray | Out-Null

    # Bottom: warnings, status, buttons
    New-VnLabel $form 'Avisos' 12 658 200 18 $fBold | Out-Null
    $w = New-Object System.Windows.Forms.TextBox
    $w.Multiline = $true; $w.ReadOnly = $true; $w.ScrollBars = [System.Windows.Forms.ScrollBars]::Vertical
    $w.Location = New-Object System.Drawing.Point(12, 678); $w.Size = New-Object System.Drawing.Size(1156, 76)
    $w.BackColor = [System.Drawing.Color]::FromArgb(255, 250, 220); $w.Font = $fNormal
    $form.Controls.Add($w); $script:ui.warnings = $w

    $script:ui.status = New-VnLabel $form 'Pronto.' 12 760 1156 22 $fNormal $cGray
    $script:ui.status.AutoEllipsis = $true

    $by = 786
    $play = New-VnButton $form 'Jogar' 12 $by 130 { Invoke-VnSafe { Invoke-VnPlay } }
    $play.Font = New-Object System.Drawing.Font('Segoe UI', 10, [System.Drawing.FontStyle]::Bold)
    $play.BackColor = [System.Drawing.Color]::FromArgb(0, 125, 60); $play.ForeColor = [System.Drawing.Color]::White
    $play.FlatStyle = [System.Windows.Forms.FlatStyle]::Flat
    $script:ui.play = $play
    New-VnButton $form 'Salvar' 150 $by 100 { Invoke-VnSafe {
            Save-VnConfig (Get-VnUiConfig)
            $script:ui.menuNote.Text = ''
            $script:ui.status.ForeColor = $cGreen
            $script:ui.status.Text = "Configuração salva em $script:VnConfigFile (vale também para o reinício pelo menu F1)."
        } } | Out-Null
    New-VnButton $form 'Restaurar recomendado' 258 $by 170 { Invoke-VnSafe {
            Update-VnPaths
            Set-VnUiChoices $script:rec.settings -SettingsOnly
            $script:ui.status.ForeColor = $cGreen
            $script:ui.status.Text = 'Configuração recomendada aplicada (clique em Salvar ou Jogar para usá-la).'
        } } | Out-Null
    New-VnButton $form 'Abrir logs' 436 $by 100 { Invoke-VnSafe {
            New-Item -ItemType Directory -Force $script:VnLogDir | Out-Null
            Start-Process explorer.exe -ArgumentList "`"$script:VnLogDir`""
        } } | Out-Null
    New-VnButton $form 'Abrir pasta do jogo' 544 $by 150 { Invoke-VnSafe {
            $d = $script:ui.game.Text.Trim()
            if ($d -and (Test-Path -LiteralPath $d)) { Start-Process explorer.exe -ArgumentList "`"$d`"" }
            else { Show-VnMessage "Pasta não encontrada:`n$d" | Out-Null }
        } } | Out-Null
    New-VnButton $form 'Fechar apps pesados' 702 $by 160 { Invoke-VnSafe { Close-VnHeavyApps } } | Out-Null
    New-VnButton $form 'Atualizar detecção' 870 $by 150 { Invoke-VnSafe { Update-VnDetection } } | Out-Null
    New-VnButton $form 'Sair' 1068 $by 100 { $script:ui.form.Close() } | Out-Null

    # The run being watched, free RAM: a timer, so the window stays responsive.
    $timer = New-Object System.Windows.Forms.Timer
    $timer.Interval = 2000
    $timer.Add_Tick({
            try {
                $free = (New-Object Microsoft.VisualBasic.Devices.ComputerInfo).AvailablePhysicalMemory
                $script:ui.freeRam.Text = 'RAM livre agora: {0} de {1} GB' -f (Format-VnGB $free), $script:hw.ram.total_gb
                $script:ui.freeRam.ForeColor = if ($free -lt 6GB) { $cRed } else { $cGreen }
                if ($script:game) {
                    $script:game.process.Refresh()
                    if ($script:game.process.HasExited) { Complete-VnRun }
                } elseif ($script:attachSince) { Find-VnRestartedRun }
            } catch { Write-VnError $_ }
        })
    $script:ui.timer = $timer
    $form.Add_Shown({ $script:ui.timer.Start() })
    $form.Add_FormClosed({ $script:ui.timer.Stop() })
    return $form
}

# ------------------------------------------------------------------------------------------------ main

try {
    $form = New-VnWindow
    $saved = Read-VnConfig
    $script:hw = Get-VnHardware $saved
    $script:rec = Get-VnRecommendation $script:hw
    $base = New-VnConfigFromRecommendation $script:rec $script:hw
    if ($saved) {
        # Fields a newer launcher added are taken from the recommendation.
        foreach ($p in $base.PSObject.Properties) {
            if (-not ($saved.PSObject.Properties.Name -contains $p.Name)) { $saved | Add-Member -NotePropertyName $p.Name -NotePropertyValue $p.Value }
        }
        $base = $saved
    }
    $res = Resolve-VnChoices $base
    Show-VnHardware
    Set-VnUiChoices $res.choices
    Update-VnPaths
    Update-VnReasons
    if ($res.from_menu.Count) {
        $names = ($res.from_menu | ForEach-Object { $script:Names[$_] }) -join ', '
        $script:ui.menuNote.Text = "Carregado do menu F1 (victory-settings.txt, salvo depois do launcher): $names. Jogar ou Salvar faz as escolhas desta janela valerem."
    } elseif (-not $saved) {
        $script:ui.menuNote.Text = 'Primeira vez: a configuração abaixo é a recomendada para o seu PC.'
    }
    [void]$form.ShowDialog()
} catch {
    Write-VnError $_
    [System.Windows.Forms.MessageBox]::Show("O launcher falhou ao abrir:`n$($_.Exception.Message)`n`nDetalhes em $script:ErrLogFile", 'Launcher SP',
        [System.Windows.Forms.MessageBoxButtons]::OK, [System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null
    exit 1
}
