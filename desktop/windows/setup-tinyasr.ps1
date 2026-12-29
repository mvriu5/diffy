param([string]$AppDirectory = (Join-Path $PSScriptRoot '..\target\release'))
$ErrorActionPreference = 'Stop'
$root = Join-Path $AppDirectory 'tinyasr'
$base = 'https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84'
New-Item -ItemType Directory -Force -Path $root | Out-Null
$files = @{
    'models/fr-de.tzf.gz' = 'BAD824503AE2250ABAB9004E36E863746E540209E01200A2294314E185A6B226'
    'models/silero_vad.onnx.gz' = '4F4FD094F7D05A852D037C5C190C91FD2C0B87047F4F788DA63AD7322E7FBC13'
    'LICENSE' = 'CFC7749B96F63BD31C3C42B5C471BF756814053E847C10F3EB003417BC523D30'
}
foreach ($file in $files.Keys) {
    $path = Join-Path $root (Split-Path $file -Leaf)
    if ((Test-Path -LiteralPath $path) -and (Get-FileHash -LiteralPath $path).Hash -eq $files[$file]) { continue }
    $download = "$path.partial"
    curl.exe -fsSL --retry 2 "$base/$file" -o $download
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $download).Hash -ne $files[$file]) {
        throw "Failed to verify $file"
    }
    Move-Item -LiteralPath $download -Destination $path -Force
}
Write-Output "TinyASR is ready in $root"
