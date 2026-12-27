<#
.SYNOPSIS
Test the shipped installer in a fresh, offline Windows Sandbox.
.DESCRIPTION
Run with -GenerateOnly to prepare a .wsb file without starting anything.
Otherwise close other Sandbox sessions first. The test leaves the guest open
for inspection. Close it to discard the installation and guest profile.
The staging folder is retained for the result and installer audit.
#>
[CmdletBinding()]
param(
    [string]$ReleaseDirectory,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version = '0.1.124',
    [switch]$GenerateOnly
)
$ErrorActionPreference = 'Stop'
if (!$ReleaseDirectory) {
    $ReleaseDirectory = if (Test-Path -LiteralPath "$PSScriptRoot\SHA256SUMS.txt" -PathType Leaf) {
        $PSScriptRoot
    } else {
        Join-Path $PSScriptRoot '../dist/studio'
    }
}
$release = (Get-Item -LiteralPath $ReleaseDirectory).FullName
$sums = @(Get-Content -LiteralPath (Join-Path $release 'SHA256SUMS.txt'))
$base = "vclothtool-v$Version-windows-x64"

function Get-CheckedHash([string]$Name) {
    $pattern = '^[a-f0-9]{64}  ' + [regex]::Escape($Name) + '$'
    $lines = @($sums -match $pattern)
    if ($lines.Count -ne 1) { throw "Expected exactly one checksum for $Name." }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $release $Name)).Hash
    if ($hash -ne $lines[0].Substring(0,64)) { throw "Checksum mismatch for $Name." }
    return $hash
}

$portableHash = Get-CheckedHash "$base.exe"
$setupHash = Get-CheckedHash "$base-setup.exe"
$root = Join-Path ([IO.Path]::GetTempPath()) "vcloth-sandbox-$([guid]::NewGuid())"
$inputDir = (New-Item -Type Directory -Path "$root\input" -Force).FullName
$outputDir = (New-Item -Type Directory -Path "$root\result").FullName
Copy-Item -LiteralPath (Join-Path $release "$base-setup.exe") -Destination "$inputDir\setup.exe"
Copy-Item -LiteralPath (Join-Path $release "$base.exe") -Destination "$inputDir\portable.exe"
Copy-Item -LiteralPath "$PSScriptRoot\sandbox-guest.ps1" -Destination $inputDir
$config = Join-Path $root 'test.wsb'
$result = Join-Path $outputDir 'result.json'
@"
<Configuration>
  <Networking>Disable</Networking>
  <AudioInput>Disable</AudioInput>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$([Security.SecurityElement]::Escape($inputDir))</HostFolder>
      <SandboxFolder>C:\ClothInput</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
    <MappedFolder>
      <HostFolder>$([Security.SecurityElement]::Escape($outputDir))</HostFolder>
      <SandboxFolder>C:\ClothResult</SandboxFolder>
      <ReadOnly>false</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File C:\ClothInput\sandbox-guest.ps1 -Version $Version -SetupHash $setupHash -PortableHash $portableHash</Command>
  </LogonCommand>
</Configuration>
"@ | Set-Content -LiteralPath $config -Encoding UTF8
Write-Host "Guest result file $result"
if ($GenerateOnly) { return $config }
if (!(Test-Path -LiteralPath "$env:SystemRoot\System32\WindowsSandbox.exe" -PathType Leaf)) {
    throw "Windows Sandbox is unavailable. Prepared $config without launching the guest."
}
if (!(Get-CimInstance Win32_ComputerSystem).HypervisorPresent) {
    throw "No active hypervisor. Prepared $config without launching the guest."
}
Start-Process -FilePath "$env:SystemRoot\System32\WindowsSandbox.exe" -ArgumentList ('"{0}"' -f $config) -WindowStyle Hidden
$deadline = [datetime]::UtcNow.AddMinutes(5)
while (!(Test-Path -LiteralPath $result)) {
    if ([datetime]::UtcNow -ge $deadline) { throw "No Sandbox result received for $config." }
    Start-Sleep -Seconds 1
}
$report = Get-Content -LiteralPath $result -Raw | ConvertFrom-Json
if ($report.passed -isnot [bool] -or !$report.passed -or $report.version -ne $Version -or
    $report.setupHash -ne $setupHash -or $report.portableHash -ne $portableHash) {
    throw "Sandbox verification failed. $($report.error) See $result."
}
$report
