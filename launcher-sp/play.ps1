# launcher-sp: starts the game with the launcher's saved settings (%LOCALAPPDATA%\victory\launcher-sp.json),
# without the window. The F1 menu's SAVE AND RESTART NOW runs this (VICTORY_MENU_PLAY); what the menu saved
# in victory-settings.txt after the launcher's last save stands in for the launcher's choices.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File launcher-sp\play.ps1
#
# No saved settings yet: detects the PC and uses the recommendation. Exit code 0 when the game started.
param(
    [switch]$FromMenu
)
$ErrorActionPreference = 'Stop'
try {
    . (Join-Path $PSScriptRoot 'common.ps1')
    $cfg = Read-VnConfig
    if (-not $cfg) {
        Write-Host 'Sem configuração salva do launcher: detectando o PC e usando a recomendação...'
        $hw = Get-VnHardware $null
        $rec = Get-VnRecommendation $hw
        $cfg = New-VnConfigFromRecommendation $rec $hw
    }
    $r = Start-VnGame $cfg
    $fg = if ($r.framegen -ne '0') { "$($r.framegen)x" } else { 'desligada' }
    Write-Host ("Jogo iniciado (pid {0}): {1}, DLSS {2}, geração de quadros {3}, build {4}" -f $r.pid, $r.console, $r.dlss, $fg, $r.build)
    if ($r.from_menu.Count) { Write-Host ("Do menu F1 (victory-settings.txt): {0}" -f ($r.from_menu -join ', ')) }
    Write-Host "Logs: $($r.err_log)"
    exit 0
} catch {
    Write-Host "Falha ao iniciar: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
