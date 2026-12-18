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

# The MSI's Apps & features entry, found by name under the machine-wide uninstall keys.
function Get-UninstallEntry {
    Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Partition Studio' -and $_.PSObject.Properties['WindowsInstaller'] }
}

# True when the file holds an icon of its own (not the default one Windows shows for any program).
Add-Type -Namespace Win32 -Name Shell -MemberDefinition '[DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern uint ExtractIconEx(string file, int index, IntPtr[] large, IntPtr[] small, uint count);'
function Test-HasIcon([string] $path) { [Win32.Shell]::ExtractIconEx($path, -1, $null, $null, 0) -gt 0 }

function Assert-That([bool] $condition, [string] $message) {
    if (-not $condition) { throw "FAILED: $message" }
    Write-Host "ok: $message"
}

if (Test-Path $folder) { throw "$folder already exists; uninstall Partition Studio first." }
$earlierSignIn = (Get-ItemProperty $runKey -Name 'Partition Studio' -ErrorAction SilentlyContinue)?.'Partition Studio'

Invoke-Msiexec "/i `"$msiPath`"" (Join-Path $env:TEMP 'partition-studio-install.log')
Assert-That (Test-Path $app) 'the program is installed'
Assert-That (Test-Path $shortcut) 'the Start menu shortcut exists'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
Assert-That ($link.TargetPath -eq $app) 'the shortcut opens the installed program'
Assert-That (Test-HasIcon $app) 'the program file carries its icon (shown by the shortcut)'
$entry = Get-UninstallEntry
Assert-That ($null -ne $entry) 'Apps & features lists Partition Studio'
Assert-That ($entry.UninstallString -match 'MsiExec') 'Apps & features uninstalls through Windows Installer'
# Apps & features takes an MSI's icon from Windows Installer (ARPPRODUCTICON), not from DisplayIcon.
$windowsInstaller = New-Object -ComObject WindowsInstaller.Installer
$icon = $windowsInstaller.GetType().InvokeMember('ProductInfo', 'GetProperty', $null, $windowsInstaller, @($entry.PSChildName, 'ProductIcon'))
Assert-That ($icon -and (Test-Path $icon) -and (Test-HasIcon $icon)) "Apps & features shows the icon ($icon)"

Set-ItemProperty $runKey 'Partition Studio' "`"$app`" --background"
$running = Start-Process $app -ArgumentList '--background' -PassThru
Start-Sleep -Seconds 5
Assert-That (-not $running.HasExited) 'the installed program starts'

Invoke-Msiexec "/x `"$msiPath`"" (Join-Path $env:TEMP 'partition-studio-uninstall.log')
Assert-That $running.HasExited 'the uninstaller closed the running program'
Assert-That (-not (Test-Path $folder)) 'the program folder is removed'
Assert-That (-not (Test-Path $shortcut)) 'the Start menu shortcut is removed'
Assert-That ($null -eq (Get-UninstallEntry)) 'Apps & features no longer lists Partition Studio'
Assert-That (-not (Test-Path 'HKCU:\Software\Partition Studio')) 'the installer registry key is removed'
Assert-That ($null -eq (Get-ItemProperty $runKey -Name 'Partition Studio' -ErrorAction SilentlyContinue)) 'the start-with-Windows entry is removed'
if ($earlierSignIn) { Set-ItemProperty $runKey 'Partition Studio' $earlierSignIn }
Write-Host 'The installer and uninstaller work.'
