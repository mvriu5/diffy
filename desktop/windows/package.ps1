#Requires -Version 7
[CmdletBinding()]
param(
    [string]$Executable = "$PSScriptRoot/../target/release/gitboard.exe",
    [string]$MakeAppx,
    [string]$Version = '1.0.0.0',
    [string]$StoreName = $env:MSIX_NAME,
    [string]$Publisher = $env:MSIX_PUBLISHER,
    [string]$PublisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME,
    [string]$DisplayName = $env:MSIX_DISPLAY_NAME,
    [switch]$Store
)

$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^[1-9]\d{0,4}\.\d{1,5}\.\d{1,5}\.0$' -or
    ($Version.Split('.') | Where-Object { [int]$_ -gt 65535 })) {
    throw 'Expected a Store version like 1.0.42.0 with components up to 65535.'
}
if ($Store -and (!$StoreName -or !$Publisher -or !$PublisherDisplayName -or !$DisplayName)) {
    throw 'Store packaging requires all four Partner Center identity values. See windows/README.md.'
}
if (!$MakeAppx) {
    $bin = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits/10/bin'
    $MakeAppx = Get-ChildItem "$bin/10.*/x64/makeappx.exe" |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (!$MakeAppx) { throw 'Install Windows SDK or supply -MakeAppx.' }

$target = Join-Path $PSScriptRoot '../target/msix'
$kind = if ($Store) { 'Store' } else { 'Preview' }
$output = Join-Path $target "Gitboard-$kind-$Version-x64.msix"
$null = New-Item -ItemType Directory -Path $target -Force
$target = (Resolve-Path -LiteralPath $target).Path
$workName = [guid]::NewGuid().ToString()
$work = New-Item -ItemType Directory -Path (Join-Path $target $workName) -ErrorAction Stop
try {
    $stage = New-Item -ItemType Directory -Path (Join-Path $work.FullName 'package')
    $tools = New-Item -ItemType Directory -Path (Join-Path $stage.FullName 'tools')
    Copy-Item -LiteralPath $Executable -Destination "$stage/gitboard.exe"
    Copy-Item -LiteralPath "$PSScriptRoot/../src/native/Geist-LICENSE", "$PSScriptRoot/../src/native/GeistMono-LICENSE" -Destination $stage.FullName
    Copy-Item -LiteralPath "$PSScriptRoot/Assets" -Destination $stage.FullName -Recurse

    # Pin the official binary together with its license and verify it before extraction.
    $archive = Join-Path $target 'gh_2.107.0_windows_amd64.zip'
    if (!(Test-Path -LiteralPath $archive)) {
        Invoke-WebRequest 'https://github.com/cli/cli/releases/download/v2.107.0/gh_2.107.0_windows_amd64.zip' -OutFile $archive
    }
    if ((Get-FileHash $archive).Hash -ne 'c3614688f33174151507c695fecdcf6cb66455106a6c6bcd765d6b1ef71c2135') {
        throw "Invalid GitHub CLI archive. Remove $archive and retry."
    }
    Expand-Archive -LiteralPath $archive -DestinationPath "$work/gh"
    Copy-Item -LiteralPath "$work/gh/bin/gh.exe", "$work/gh/LICENSE" -Destination $tools.FullName

    & tar.exe -a -cf "$target/Gitboard-Windows.zip" -C $stage.FullName gitboard.exe Geist-LICENSE GeistMono-LICENSE tools
    if ($LASTEXITCODE) { throw 'Portable packaging failed.' }

    [xml]$manifest = Get-Content -LiteralPath "$PSScriptRoot/AppxManifest.xml" -Raw
    $package = $manifest.Package
    $package.Identity.Version = $Version
    if ($Store) {
        $package.Identity.Name = $StoreName
        $package.Identity.Publisher = $Publisher
        $package.Properties.PublisherDisplayName = $PublisherDisplayName
        $package.Properties.DisplayName = $DisplayName
        $package.Applications.Application.VisualElements.DisplayName = $DisplayName
    }
    $manifest.Save("$stage/AppxManifest.xml")
    & $MakeAppx pack /o /d $stage.FullName /p $output
    if ($LASTEXITCODE) { throw 'MakeAppx pack failed.' }
    & $MakeAppx unpack /o /p $output /d "$work/verified"
    if ($LASTEXITCODE) { throw 'MakeAppx unpack failed.' }
    foreach ($file in Get-ChildItem -LiteralPath $stage.FullName -File -Recurse) {
        $relative = [IO.Path]::GetRelativePath($stage.FullName, $file.FullName)
        if ((Get-FileHash $file.FullName).Hash -ne (Get-FileHash "$work/verified/$relative").Hash) {
            throw "Package verification failed for $relative"
        }
    }
} finally {
    # Only remove the temporary directory created by this invocation.
    $resolved = (Resolve-Path -LiteralPath $work.FullName).Path
    if ($resolved -eq (Join-Path $target $workName) -and
        !((Get-Item -LiteralPath $resolved).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
Write-Host "Verified unsigned package: $output"
