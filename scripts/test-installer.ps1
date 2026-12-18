# Installs the MSI, checks what it put in place, uninstalls it and checks it is all gone.
# Run from an administrator terminal (the MSI installs for everyone). A running Partition Studio is closed.
param([Parameter(Mandatory)] [string] $Msi)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$folder = Join-Path $env:ProgramFiles 'Partition Studio'
$app = Join-Path $folder 'partition-studio.exe'
$shortcut = Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'Partition Studio.lnk'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$msiPath = (Resolve-Path $Msi).Path

function Invoke-Msiexec([string] $arguments, [string] $log) {
    # /norestart: files still in use must fail the test (3010), not restart the machine.
    $process = Start-Process msiexec.exe -ArgumentList "$arguments /qn /norestart /l*v `"$log`"" -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "msiexec $arguments failed with $($process.ExitCode); see $log" }
}

function Assert-That([bool] $condition, [string] $message) {
    if (-not $condition) { throw "FAILED: $message" }
    Write-Host "ok: $message"
}

if (Test-Path $folder) { throw "$folder already exists; uninstall Partition Studio first." }
$earlierSignIn = (Get-ItemProperty $runKey -Name 'Partition Studio' -ErrorAction SilentlyContinue)?.'Partition Studio'

Invoke-Msiexec "/i `"$msiPath`"" (Join-Path $env:TEMP 'partition-studio-install.log')
Assert-That (Test-Path $app) 'the program is installed'
Assert-That (Test-Path $shortcut) 'the Start menu shortcut exists'

Set-ItemProperty $runKey 'Partition Studio' "`"$app`" --background"
$running = Start-Process $app -ArgumentList '--background' -PassThru
Start-Sleep -Seconds 5
Assert-That (-not $running.HasExited) 'the installed program starts'

Invoke-Msiexec "/x `"$msiPath`"" (Join-Path $env:TEMP 'partition-studio-uninstall.log')
Assert-That $running.HasExited 'the uninstaller closed the running program'
Assert-That (-not (Test-Path $folder)) 'the program folder is removed'
Assert-That (-not (Test-Path $shortcut)) 'the Start menu shortcut is removed'
Assert-That (-not (Test-Path 'HKCU:\Software\Partition Studio')) 'the installer registry key is removed'
Assert-That ($null -eq (Get-ItemProperty $runKey -Name 'Partition Studio' -ErrorAction SilentlyContinue)) 'the start-with-Windows entry is removed'
if ($earlierSignIn) { Set-ItemProperty $runKey 'Partition Studio' $earlierSignIn }
Write-Host 'The installer and uninstaller work.'
