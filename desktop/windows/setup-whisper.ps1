param([string]$AppDirectory = (Join-Path $PSScriptRoot '..\target\release'))
$ErrorActionPreference = 'Stop'
$root = Join-Path $AppDirectory 'whisper'
$model = Join-Path $root 'ggml-small.bin'
$runtime = Join-Path $root 'runtime'
$sha256 = '1BE3A9B2063867B937E64E2EC7483364A79917E157FA98C5D94B5C1FFFEA987B'
New-Item -ItemType Directory -Force -Path $root | Out-Null
if (!(Test-Path -LiteralPath $runtime)) {
    python.exe -m pip install --only-binary=:all: --target $runtime pywhispercpp==1.5.1 sounddevice==0.5.6 numpy==2.5.5
    if ($LASTEXITCODE -ne 0) { throw 'Installing the Whisper dependencies failed.' }
}
python.exe -I -c "import sys; sys.path.insert(0,sys.argv[1]); import sounddevice, numpy; from pywhispercpp.model import Model" $runtime
if ($LASTEXITCODE -ne 0) { throw 'Check the Whisper runtime and Python version.' }
if (!(Test-Path -LiteralPath $model)) {
    $download = "$model.partial"
    curl.exe -fsSL --retry 2 https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin -o $download
    if ($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $download).Hash -ne $sha256) {
        throw 'Model download failed verification.'
    }
    Move-Item -LiteralPath $download -Destination $model
} elseif ((Get-FileHash -LiteralPath $model).Hash -ne $sha256) {
    throw 'The existing model failed verification.'
}
Write-Output "Whisper is ready in $root"
