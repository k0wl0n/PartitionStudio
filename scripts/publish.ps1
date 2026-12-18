# Builds the Windows downloads in artifacts/: an MSI installer, a zip with the program, and SHA256SUMS.txt.
# The version comes from Cargo.toml.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$appRoot = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path (Join-Path $appRoot 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$artifacts = Join-Path $appRoot 'artifacts'
$staging = Join-Path $artifacts 'staging'
Remove-Item -Recurse -Force $artifacts -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $staging | Out-Null

cargo build --release --locked --manifest-path (Join-Path $appRoot 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
Copy-Item (Join-Path $appRoot 'target/release/partition-studio.exe') $staging

# MSI versions are numbers only, so 1.2.0-beta.1 installs as 1.2.0.
$msiVersion = ($version -split '[-+]')[0]
$installerOutput = Join-Path $artifacts 'msi'
dotnet build (Join-Path $appRoot 'installer/PartitionStudio.Installer.wixproj') -c Release --no-incremental `
    -p:Platform=x64 -p:RestoreLockedMode=true -p:ProductVersion=$msiVersion -p:PayloadDir=$staging -o $installerOutput
if ($LASTEXITCODE -ne 0) { throw 'building the installer failed' }
Copy-Item (Join-Path $installerOutput 'PartitionStudio.msi') (Join-Path $artifacts "PartitionStudio-$version-windows-x64.msi")
Compress-Archive -Path (Join-Path $staging '*') -DestinationPath (Join-Path $artifacts "PartitionStudio-$version-windows-x64.zip")

Remove-Item -Recurse -Force $staging, $installerOutput
$checksums = Get-ChildItem $artifacts | Where-Object Extension -in '.zip', '.msi' | Sort-Object Name | ForEach-Object {
    "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
}
Set-Content -Path (Join-Path $artifacts 'SHA256SUMS.txt') -Value $checksums -Encoding ascii
Get-ChildItem $artifacts | Select-Object Name, Length
