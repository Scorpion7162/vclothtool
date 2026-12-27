[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [string]$Compiler,
    [ValidatePattern('^[a-fA-F0-9]{40}$')][string]$SigningThumbprint,
    [string]$SignTool,
    [string]$Payload = (Join-Path $PSScriptRoot '../dist/vClothTool.exe'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '../dist/studio'),
    [ValidatePattern('^vcloth-smoke-[0-9a-f-]{36}$')][string]$SmokeId
)
$ErrorActionPreference = 'Stop'
if ($SignTool -and !$SigningThumbprint) { throw 'Specify -SigningThumbprint with -SignTool.' }
if ($SigningThumbprint) {
    if (!$SignTool) { throw 'Supply the trusted Windows SDK signtool.exe path with -SignTool.' }
    $SignTool = (Get-Item -LiteralPath $SignTool).FullName
}

function Set-ReleaseSignature([string]$Path) {
    # Current user's Personal certificate store. No PFX, password or timestamp server.
    & $SignTool sign /fd SHA256 /sha1 $SigningThumbprint $Path | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Signing failed for $Path." }
    & $SignTool verify /pa /all $Path | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $Path." }
    $certificate = [Security.Cryptography.X509Certificates.X509Certificate]::CreateFromSignedFile($Path)
    if ($certificate.GetCertHashString() -ne $SigningThumbprint) { throw "Wrong signer for $Path." }
}

if (!$Compiler) {
    $command = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($command) {
        $Compiler = $command.Source
    } else {
        foreach ($folder in @(
            "$env:ProgramFiles\Inno Setup 7",
            "${env:ProgramFiles(x86)}\Inno Setup 7",
            "${env:ProgramFiles(x86)}\Inno Setup 6"
        )) {
            $candidate = Join-Path $folder 'ISCC.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) {
                $Compiler = $candidate
                break
            }
        }
    }
}
if (!$Compiler) { throw 'Pass -Compiler with the path to Inno Setup ISCC.exe.' }
$Compiler = (Get-Item -LiteralPath $Compiler).FullName
$Payload = (Get-Item -LiteralPath $Payload).FullName
if ([IO.Path]::GetExtension($Payload) -ne '.exe') { throw 'The payload must be a Windows executable.' }
if (!$PSBoundParameters.ContainsKey('Payload')) {
    $release = Join-Path $PSScriptRoot '../target/release/vclothtool.exe'
    if (!(Test-Path -LiteralPath $release -PathType Leaf)) {
        throw 'Cannot verify the portable build without the release executable. Run test_release.py --package or pass -Payload with the exact executable to package.'
    }
    if ((Get-FileHash -LiteralPath $release).Hash -ne (Get-FileHash -LiteralPath $Payload).Hash) {
        throw 'The approved portable build differs from the current release build. Run test_release.py --package or pass -Payload with the exact executable to package.'
    }
}
# Smoke tests may install an older baseline with different bundled files.
if (!$SmokeId) {
    & py -B (Join-Path $PSScriptRoot 'release_assets.py') $Payload
    if ($LASTEXITCODE -ne 0) { throw 'The portable executable failed the bundled asset check.' }
}
$output = (New-Item -ItemType Directory -Path $OutputDirectory -Force).FullName
$base = "vclothtool-v$Version-windows-x64"
$source = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '../installer/vClothTool.iss')).FullName
# Never let ISCC or the signer overwrite an already published version.
$work = (New-Item -ItemType Directory -Path (Join-Path $output ([guid]::NewGuid().ToString()))).FullName
try {
    $portable = Join-Path $work "$base.exe"
    Copy-Item -LiteralPath $Payload -Destination $portable
    if ($SigningThumbprint) {
        Set-ReleaseSignature $portable
    }
    $options = @('/Q', "/DVersion=$Version", "/DPayload=$portable", "/O$work")
    if ($SmokeId) { $options += "/DSmoke=$SmokeId" }
    & $Compiler @options $source
    if ($LASTEXITCODE -ne 0) { throw "Installer build failed with exit code $LASTEXITCODE." }
    $setup = Join-Path $work "$base-setup.exe"
    if ($SigningThumbprint) { Set-ReleaseSignature $setup }
    & py -B (Join-Path $PSScriptRoot 'release_manifest.py') $output $portable $setup
    if ($LASTEXITCODE -ne 0) { throw 'Failed to publish the release and checksums.' }
    Write-Output (Join-Path $output "$base-setup.exe")
} finally {
    if ($work -and [IO.Path]::GetDirectoryName($work) -eq $output.TrimEnd('\')) {
        Remove-Item -LiteralPath $work -Force -Recurse
    }
}
