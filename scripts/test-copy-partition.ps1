# Tests Copy Partition on two throwaway virtual disks (VHDX files) and checks that every file arrives
# intact. Physical disks are never touched: before anything is written, each disk number is checked to
# be the attached VHDX file this script made. Run from an administrator terminal in the repository root.
param([string] $WorkDir = (Join-Path $env:TEMP 'partition-studio-copy-test'))
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$principal = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run this from an administrator terminal.' }

function Assert-That([bool] $condition, [string] $message) {
    if (-not $condition) { throw "FAILED: $message" }
    Write-Host "ok: $message"
}

# Every disk number used below goes through this first.
function Get-TestDisk([string] $path) {
    $disk = Get-DiskImage -ImagePath $path | Get-Disk
    if ($disk.BusType -ne 'File Backed Virtual' -or $disk.Location -ne $path) {
        throw "Disk $($disk.Number) is not the virtual disk $path; stopping without changing anything."
    }
    $disk.Number
}

function New-TestDisk([string] $path, [int] $megabytes, [string] $style) {
    $script = Join-Path $WorkDir 'diskpart.txt'
    Set-Content $script "create vdisk file=`"$path`" maximum=$megabytes type=expandable`r`nattach vdisk" -Encoding ascii
    diskpart /s $script | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "diskpart couldn't make $path" }
    $number = Get-TestDisk $path
    Initialize-Disk -Number $number -PartitionStyle $style -ErrorAction Stop
    $number
}

# The first free offset on a test disk (GPT disks start with a reserved partition), on a 1 MiB boundary.
function Get-FreeOffset([int] $disk) {
    $end = (Get-Partition -DiskNumber $disk -ErrorAction SilentlyContinue | ForEach-Object { $_.Offset + $_.Size } | Measure-Object -Maximum).Maximum
    if (-not $end) { $end = 1MB }
    [uint64]([math]::Ceiling($end / 1MB) * 1MB)
}

function Mount-Folder([int] $disk, [uint64] $offset, [string] $name) {
    $folder = Join-Path $WorkDir $name
    New-Item -ItemType Directory -Force $folder | Out-Null
    Get-Partition -DiskNumber $disk | Where-Object Offset -eq $offset | Add-PartitionAccessPath -AccessPath "$folder\" -ErrorAction Stop
    $folder
}

function Get-Hashes([string] $folder) {
    Get-ChildItem $folder -Recurse -File | Where-Object { $_.FullName -notmatch 'System Volume Information' } | ForEach-Object {
        [pscustomobject]@{ Name = $_.FullName.Substring($folder.Length); Hash = (Get-FileHash $_.FullName).Hash }
    } | Sort-Object Name
}

function Write-TestFiles([string] $folder, [int] $count) {
    $random = [Random]::new(7)
    New-Item -ItemType Directory -Force (Join-Path $folder 'nested\deeper') | Out-Null
    for ($i = 0; $i -lt $count; $i++) {
        $bytes = [byte[]]::new($random.Next(1, 1.5MB))
        $random.NextBytes($bytes)
        $place = @('', 'nested', 'nested\deeper')[$i % 3]
        [IO.File]::WriteAllBytes((Join-Path $folder "$place\file-$i.bin"), $bytes)
    }
}

function Invoke-Copy([int] $srcDisk, [uint64] $srcOffset, [uint64] $size, [string] $fs, [int] $dstDisk, [uint64] $dstOffset, [bool] $gpt, [switch] $ExpectFailure) {
    $env:PARTITION_STUDIO_COPY_TEST = "$srcDisk,$srcOffset,$size,$fs,$dstDisk,$dstOffset,$($gpt.ToString().ToLower())"
    cargo test --release --locked --quiet copies_on_virtual_disks -- --ignored --exact copy_part::tests::copies_on_virtual_disks 2>&1 | ForEach-Object { Write-Host $_ }
    $code = $LASTEXITCODE
    Remove-Item Env:PARTITION_STUDIO_COPY_TEST
    if ($ExpectFailure) {
        if ($code -eq 0) { throw "the copy should have been refused ($fs, disk $srcDisk to disk $dstDisk)" }
        $global:LASTEXITCODE = 0
    } elseif ($code -ne 0) { throw "the copy failed ($fs, disk $srcDisk to disk $dstDisk)" }
}

function Assert-Copy([int] $disk, [uint64] $offset, [string] $name, $expected, [bool] $ntfs) {
    $folder = Mount-Folder $disk $offset $name
    $diff = Compare-Object $expected (Get-Hashes $folder) -Property Name, Hash
    Assert-That (-not $diff) "every file in $name matches the source"
    if ($ntfs) {
        $scan = Get-Partition -DiskNumber $disk | Where-Object Offset -eq $offset | Get-Volume | Repair-Volume -Scan
        Assert-That ($scan -eq 'NoErrorsFound') "chkdsk finds no errors in $name ($scan)"
    }
}

$sourcePath = Join-Path $WorkDir 'source.vhdx'
$targetPath = Join-Path $WorkDir 'target.vhdx'
if (Test-Path $WorkDir) { throw "$WorkDir already exists; remove it (and detach its VHDX files) first." }
New-Item -ItemType Directory $WorkDir | Out-Null
$heldOpen = $null
try {
    $source = New-TestDisk $sourcePath 512 'GPT'
    $target = New-TestDisk $targetPath 512 'MBR'

    $ntfsAt = Get-FreeOffset $source
    $ntfs = New-Partition -DiskNumber $source -Offset $ntfsAt -Size 128MB -AssignDriveLetter:$false -ErrorAction Stop
    $ntfs | Format-Volume -FileSystem NTFS -NewFileSystemLabel SRCNTFS -Confirm:$false -ErrorAction Stop | Out-Null
    $fatAt = Get-FreeOffset $source
    $fat = New-Partition -DiskNumber $source -Offset $fatAt -Size 64MB -AssignDriveLetter:$false -ErrorAction Stop
    $fat | Format-Volume -FileSystem FAT32 -NewFileSystemLabel SRCFAT -Confirm:$false -ErrorAction Stop | Out-Null
    $ntfsFolder = Mount-Folder $source $ntfsAt 'src-ntfs'
    $fatFolder = Mount-Folder $source $fatAt 'src-fat'
    Write-TestFiles $ntfsFolder 60
    Write-TestFiles $fatFolder 30
    $ntfsFiles = Get-Hashes $ntfsFolder
    $fatFiles = Get-Hashes $fatFolder
    Get-Partition -DiskNumber $source | Where-Object Offset -eq $fatAt | Remove-PartitionAccessPath -AccessPath "$fatFolder\"

    Write-Host '--- NTFS to free space on the same disk'
    $copyAt = Get-FreeOffset $source
    Invoke-Copy $source $ntfsAt 128MB 'NTFS' $source $copyAt $true
    Assert-Copy $source $copyAt 'copy-ntfs-same-disk' $ntfsFiles $true

    Write-Host '--- FAT32 to another disk (MBR)'
    $copyAt = Get-FreeOffset $target
    Invoke-Copy $source $fatAt 64MB 'FAT32' $target $copyAt $false
    Assert-Copy $target $copyAt 'copy-fat-other-disk' $fatFiles $false

    Write-Host '--- NTFS in use (a file held open) to another disk'
    $heldOpen = [IO.File]::Open((Join-Path $ntfsFolder 'file-0.bin'), 'Open', 'ReadWrite', 'None')
    $copyAt = Get-FreeOffset $target
    Invoke-Copy $source $ntfsAt 128MB 'NTFS' $target $copyAt $false
    $heldOpen.Dispose(); $heldOpen = $null
    Assert-Copy $target $copyAt 'copy-ntfs-in-use' $ntfsFiles $true

    Write-Host '--- A copy onto space that is in use is refused and leaves nothing behind'
    $before = @(Get-Partition -DiskNumber $target | ForEach-Object { "$($_.Offset)/$($_.Size)" })
    Invoke-Copy $source $ntfsAt 128MB 'NTFS' $target $copyAt $false -ExpectFailure
    $after = @(Get-Partition -DiskNumber $target | ForEach-Object { "$($_.Offset)/$($_.Size)" })
    Assert-That (-not (Compare-Object $before $after)) 'the refused copy left the target disk as it was'

    $sourceFiles = Get-Hashes $ntfsFolder
    Assert-That (-not (Compare-Object $ntfsFiles $sourceFiles -Property Name, Hash)) 'the source partition is unchanged'
    $snapshots = @(Get-CimInstance Win32_ShadowCopy | Where-Object { $_.VolumeName -eq ($ntfs | Get-Volume).Path })
    Assert-That ($snapshots.Count -eq 0) 'no snapshot is left behind'
    Write-Host 'Copy Partition works.'
}
finally {
    if ($heldOpen) { $heldOpen.Dispose() }
    foreach ($path in $sourcePath, $targetPath) {
        if (Test-Path $path) { Dismount-DiskImage -ImagePath $path -ErrorAction SilentlyContinue | Out-Null }
    }
    Remove-Item -Recurse -Force $WorkDir -ErrorAction SilentlyContinue
}
