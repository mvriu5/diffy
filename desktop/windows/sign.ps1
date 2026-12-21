# Run only on a fresh GitHub-hosted Windows runner.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Signing requires a GitHub-hosted runner.'
}
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
if (!$tool) { throw 'SignTool is unavailable.' }
$release = $env:GITHUB_REF_TYPE -eq 'tag'
$store = $null
$cert = $null
try {
    if ($release) {
        if (!$env:WINDOWS_PFX_BASE64 -or !$env:WINDOWS_PFX_PASSWORD) { throw 'Windows signing credentials are required for releases.' }
        $bytes = [Convert]::FromBase64String($env:WINDOWS_PFX_BASE64)
        $pfx = Join-Path $env:RUNNER_TEMP 'diffy-sign.pfx'
        try {
            [IO.File]::WriteAllBytes($pfx, $bytes)
            $password = ConvertTo-SecureString $env:WINDOWS_PFX_PASSWORD -AsPlainText -Force
            $cert = Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password |
                Where-Object HasPrivateKey | Select-Object -First 1
        } finally {
            Remove-Item -LiteralPath $pfx -ErrorAction SilentlyContinue
        }
        if (!$cert -or $cert.Issuer -eq $cert.Subject) { throw 'Expected a CA-issued code-signing certificate.' }
        $timestamp = @('/tr', 'http://timestamp.digicert.com', '/td', 'SHA256')
    } else {
        $cert = New-SelfSignedCertificate -Subject "CN=Diffy CI $env:GITHUB_RUN_ID" -Type CodeSigningCert -CertStoreLocation Cert:\CurrentUser\My -NotAfter (Get-Date).AddHours(2)
        # Trust the test leaf only on this disposable runner during verification.
        $store = [Security.Cryptography.X509Certificates.X509Store]::new('Root','LocalMachine')
        $store.Open('ReadWrite')
        $store.Add($cert)
        $timestamp = @()
    }
    & $tool.FullName sign /fd SHA256 /sha1 $cert.Thumbprint @timestamp $File
    if ($LASTEXITCODE) { throw "Signing failed for $File" }
    & $tool.FullName verify /pa /v $File
    if ($LASTEXITCODE) { throw "Verification failed for $File" }
    $signature = Get-AuthenticodeSignature -FilePath $File
    if ($signature.SignerCertificate.Thumbprint -ne $cert.Thumbprint -or ($release -and !$signature.TimeStamperCertificate)) {
        throw 'Unexpected signer or missing timestamp.'
    }
} finally {
    if ($store) { $store.Remove($cert); $store.Close() }
    if ($cert) { Remove-Item -LiteralPath "Cert:\CurrentUser\My\$($cert.Thumbprint)" -DeleteKey }
}
