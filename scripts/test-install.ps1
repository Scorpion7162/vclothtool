[CmdletBinding()]
param(
    [string]$Compiler,
    [string]$Payload,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version = '0.1.124',
    [string]$BaselinePayload,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$BaselineVersion = '0.0.0'
)
$ErrorActionPreference = 'Stop'
if ([version]$BaselineVersion -ge [version]$Version) { throw 'The baseline version must precede the test version.' }
if (!$Payload) { $Payload = Join-Path $PSScriptRoot "../dist/studio/vclothtool-v$Version-windows-x64.exe" }
$Payload = (Get-Item -LiteralPath $Payload).FullName
$baseline = if ($BaselinePayload) { (Get-Item -LiteralPath $BaselinePayload).FullName } else { $Payload }
$temp = [IO.Path]::TrimEndingDirectorySeparator((Get-Item -LiteralPath ([IO.Path]::GetTempPath())).FullName)
$id = "vcloth-smoke-$([guid]::NewGuid())"
$root = Join-Path $temp $id
$install = Join-Path $root 'Cloth test'
$binary = Join-Path $install 'vClothTool.exe'
$uninstaller = Join-Path $install 'unins000.exe'
$sentinel = Join-Path $install 'project-data.txt'
$classes = "HKCU:\Software\$id"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\${id}_is1"

function Invoke-SmokeProcess([string]$Executable, [string]$Arguments) {
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    try {
        if (!$process.WaitForExit(60000)) {
            $process.Kill()
            throw "Timed out running $Executable."
        }
        if ($process.ExitCode -ne 0) { throw "$Executable failed with exit code $($process.ExitCode)." }
    } finally { $process.Dispose() }
}

function Test-Startup([string]$Executable) {
    $info = [Diagnostics.ProcessStartInfo]::new($Executable, '--mcp')
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.EnvironmentVariables['LOCALAPPDATA'] = Join-Path $root 'profile'
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"installer smoke","version":"1"}}}')
        $process.StandardInput.Close()
        if (!$process.WaitForExit(30000)) {
            $process.Kill()
            throw 'Installed binary timed out during MCP initialization.'
        }
        if ($process.ExitCode -ne 0) { throw "Installed binary failed to start. $($stderr.GetAwaiter().GetResult())" }
        $reply = $stdout.GetAwaiter().GetResult() | ConvertFrom-Json
        if ($reply.id -ne 1 -or !$reply.result.serverInfo.name) { throw 'Installed binary did not initialize MCP.' }
    } finally { $process.Dispose() }
}

New-Item -ItemType Directory -Path $root | Out-Null
$uninstalled = $false
try {
    foreach ($testVersion in @($BaselineVersion, $Version)) {
        $testPayload = if ($testVersion -eq $BaselineVersion) { $baseline } else { $Payload }
        $artifacts = Join-Path $root $testVersion
        $setup = & (Join-Path $PSScriptRoot 'package.ps1') -Version $testVersion -Compiler $Compiler -Payload $testPayload -OutputDirectory $artifacts -SmokeId $id | Select-Object -Last 1
        Invoke-SmokeProcess $setup ('/DIR="{0}" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS="associate,desktop"' -f $install)
        if ((Get-FileHash -LiteralPath $binary).Hash -ne (Get-FileHash -LiteralPath $testPayload).Hash) { throw 'Installed executable digest does not match its portable payload.' }
        Test-Startup $binary
        if ($testVersion -eq $Version) {
            py (Join-Path $PSScriptRoot 'test_windows_dialog.py') $binary --gpu
            if ($LASTEXITCODE -ne 0) { throw 'Installed desktop workflow failed.' }
        }
        foreach ($key in @('vClothTool.Project\shell\open\command', 'SystemFileAssociations\.vcloth\shell\vClothTool\command')) {
            $value = (Get-Item -LiteralPath (Join-Path $classes $key)).GetValue('')
            if ($value -ne ('"{0}" "%1"' -f $binary)) { throw "Invalid project command $value." }
        }
        if ((Get-Item -LiteralPath "$classes\.vcloth\OpenWithProgids").GetValueNames() -notcontains 'vClothTool.Project') { throw 'Missing Open with project registration.' }
        $shell = New-Object -ComObject WScript.Shell
        $files = New-Object -ComObject Scripting.FileSystemObject
        foreach ($location in 'test-menu','test-desktop') {
            $shortcut = Join-Path $install "$location/vClothTool.lnk"
            if (!(Test-Path -LiteralPath $shortcut -PathType Leaf)) { throw "Missing shortcut $shortcut." }
            $destination = $shell.CreateShortcut($shortcut).TargetPath
            if (!$destination -or $files.GetFile($destination).ShortPath -ne $files.GetFile($binary).ShortPath) { throw "Invalid shortcut destination $destination." }
        }
        if (Test-Path -LiteralPath $uninstallKey) { throw 'Smoke installer registered itself in Windows Installed Apps.' }
        if ($testVersion -eq $BaselineVersion) {
            Set-Content -LiteralPath $sentinel 'keep'
            if (!$BaselinePayload) { Set-Content -LiteralPath $binary 'stale payload for the upgrade test' }
        }
        if ((Get-Content -LiteralPath $sentinel) -ne 'keep') { throw 'Upgrade changed the user data.' }
    }
    Invoke-SmokeProcess $uninstaller '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
    $uninstalled = $true
    if ((Test-Path -LiteralPath $classes) -or (Test-Path -LiteralPath $binary) -or !(Test-Path -LiteralPath $sentinel) -or
        (Test-Path -LiteralPath (Join-Path $install 'test-menu/vClothTool.lnk')) -or
        (Test-Path -LiteralPath (Join-Path $install 'test-desktop/vClothTool.lnk'))) {
        throw 'Uninstallation did not remove just the installed files and test registrations.'
    }
} finally {
    try {
        if (!$uninstalled -and (Test-Path -LiteralPath $uninstaller)) {
            Invoke-SmokeProcess $uninstaller '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        }
    } finally {
        if (Test-Path -LiteralPath $classes) { Remove-Item -LiteralPath $classes -Recurse -Force }
        $resolved = (Get-Item -LiteralPath $root).FullName
        if ([IO.Path]::GetDirectoryName($resolved) -eq $temp -and [IO.Path]::GetFileName($resolved) -eq $id) {
            for ($attempt = 0; $attempt -lt 30 -and (Test-Path -LiteralPath $uninstaller); $attempt++) {
                Start-Sleep -Milliseconds 100
            }
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
Write-Output 'Install, shortcuts, project association, executable startup, upgrade, uninstall and data retention passed.'
