[CmdletBinding()]
param(
    [string]$MmPath = "mm.exe",
    [string]$TaskName = "MicroMeet",
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

if ($Uninstall) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
    return
}

$resolvedMm = (Get-Command $MmPath -ErrorAction Stop).Source
$action = New-ScheduledTaskAction -Execute $resolvedMm -Argument "serve"
$trigger = New-ScheduledTaskTrigger -AtLogOn
$settings = New-ScheduledTaskSettingsSet `
    -StartWhenAvailable `
    -RestartCount 99 `
    -RestartInterval (New-TimeSpan -Minutes 1) `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -MultipleInstances IgnoreNew

Register-ScheduledTask `
    -TaskName $TaskName `
    -Action $action `
    -Trigger $trigger `
    -Settings $settings `
    -Description "MicroMeet agent coordination daemon" `
    -Force | Out-Null
Start-ScheduledTask -TaskName $TaskName
