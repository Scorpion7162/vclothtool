# Run from PowerShell 7. No remote builds or scheduled jobs.
[CmdletBinding()]
param([switch]$Publish, [string]$Compiler, [string]$NotesFile)
$ErrorActionPreference = 'Stop'
$repo = 'Scorpion7162/vclothtool'
function Invoke-Checked {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program exited with $LASTEXITCODE" }
}
function Confirm-ReleaseSource {
    if (Invoke-Checked git @('status','--porcelain')) { throw 'Commit all release changes first.' }
    if ((Invoke-Checked git @('rev-parse','HEAD')) -ne $commit) { throw 'HEAD changed during build.' }
}
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $metadata = (Invoke-Checked cargo @('metadata','--locked','--no-deps','--format-version','1')) | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'vclothtool').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Expected a numeric release version.' }
    $tag = "v$version"
    if ($Publish) {
        $notes = @('--notes', 'Windows x64. Choose the setup installer or the portable executable. Both are unsigned. SHA256SUMS.txt contains checksums.')
        if ($NotesFile) {
            $file = Get-Item -LiteralPath $NotesFile -ErrorAction Stop
            if ($file.PSIsContainer -or !(Get-Content -LiteralPath $file.FullName -Raw).Trim()) { throw 'Expected nonempty release notes.' }
            $notes = @('--notes-file', $file.FullName)
        }
        $commit = Invoke-Checked git @('rev-parse','HEAD')
        Confirm-ReleaseSource
        if ((Invoke-Checked git @('branch','--show-current')) -ne 'master') { throw 'Publish from master.' }
        $remote = Invoke-Checked git @('remote','get-url','--push','origin')
        if ($remote -notin @("https://github.com/$repo","https://github.com/$repo.git","git@github.com:$repo.git")) { throw 'Unexpected origin.' }
        if (Invoke-Checked git @('ls-remote','--tags','origin',"refs/tags/$tag")) { throw "Already published $tag. Bump Cargo.toml and refresh Cargo.lock." }
        Invoke-Checked gh @('auth','status','--hostname','github.com','--active')
    }
    if (!$Compiler) {
        $local = Join-Path $env:TEMP 'vcloth-inno-7.1.1/compiler/ISCC.exe'
        if ((Test-Path -LiteralPath $local) -and (Get-AuthenticodeSignature -LiteralPath $local).Status -eq 'Valid') {
            $Compiler = $local
        }
    }
    Invoke-Checked cargo @('build','--locked','--release','--bin','vclothtool')
    $payload = Join-Path $metadata.target_directory 'release/vclothtool.exe'
    $out = Join-Path (Get-Location).Path "dist/releases/$tag"
    if (Test-Path -LiteralPath $out) {
        $out = Join-Path $out ([guid]::NewGuid().ToString())
    }
    $base = Join-Path $out "vclothtool-$tag-windows-x64"
    & "$PSScriptRoot/package.ps1" -Version $version -Compiler $Compiler -Payload $payload -OutputDirectory $out
    if ((Get-FileHash $payload).Hash -ne (Get-FileHash "$base.exe").Hash) { throw 'Portable build mismatch.' }
    $sums = Join-Path $out 'SHA256SUMS.txt'
    foreach ($file in @("$base.exe","$base-setup.exe")) {
        $line = (Get-FileHash $file).Hash.ToLowerInvariant() + '  ' + [IO.Path]::GetFileName($file)
        if ((Get-Content $sums) -notcontains $line) { throw "Checksum mismatch for $file" }
    }
    if ($Compiler -like '*vcloth-inno-7.1.1*') {
        Invoke-Checked py @('-B', "$PSScriptRoot/test_installer_payload.py", "$base-setup.exe", "$base.exe")
    }
    Write-Host "Local release ready in $out"
    if ($Publish) {
        Confirm-ReleaseSource
        Invoke-Checked git @('push','origin',"${commit}:refs/heads/master")
        $arguments = @('release','create',$tag,'--repo',$repo,'--target',$commit,'--title',"vClothTool $tag",'--latest')
        Invoke-Checked gh ($arguments + $notes + @("$base.exe","$base-setup.exe",$sums))
    }
} finally {
    Pop-Location
}
