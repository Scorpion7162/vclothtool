# Private offline test fixture only. Convey the printed pin over a separate trusted channel.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Payload,
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$')][string]$Version,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
foreach ($part in $Version.Split('.')) { [void][uint32]::Parse($part) }
function Get-LocalPath([string]$Name) {
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Name)
    if ($full -notmatch '^[A-Za-z]:\\' -or [IO.DriveInfo]::new($full).DriveType -notin 'Fixed','Removable','Ram') {
        throw 'Expected a local drive.'
    }
    $part = [IO.Path]::GetPathRoot($full)
    foreach ($item in $full.Substring($part.Length).Split('\')) {
        $part = [IO.Path]::Combine($part, $item)
        if ((Test-Path -LiteralPath $part) -and ((Get-Item -LiteralPath $part -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Reparse points are disabled.'
        }
    }
    return $full
}
$source = Get-LocalPath $Payload
$target = Get-LocalPath $Directory
$file = Get-Item -LiteralPath $source
if ($file.PSIsContainer -or $file.Extension -ne '.exe' -or $file.Length -lt 1 -or $file.Length -gt 2GB) {
    throw 'Expected a non-empty portable executable of at most 2 GiB.'
}
$folder = (New-Item -ItemType Directory -Path $target).FullName
$copy = Join-Path $folder 'vClothTool.exe'
[IO.File]::Copy($source, $copy, $false)
$manifest = Join-Path $folder 'update.json'
$data = [ordered]@{
    channel = 'vclothtool-private-windows-x64-v1'
    version = $Version
    sha256 = (Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash.ToLowerInvariant()
}
[IO.File]::WriteAllText($manifest, ($data | ConvertTo-Json -Compress), [Text.Encoding]::ASCII)
Write-Output (Get-FileHash -LiteralPath $manifest -Algorithm SHA256).Hash.ToLowerInvariant()
