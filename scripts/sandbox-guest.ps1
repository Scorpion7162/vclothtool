# Guest entry point for test-sandbox.ps1. Never install on the development host.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$SetupHash,
    [Parameter(Mandatory)][string]$PortableHash
)
$ErrorActionPreference = 'Stop'
if ($PSScriptRoot -ne 'C:\ClothInput' -or !(Test-Path -LiteralPath 'C:\ClothResult' -PathType Container)) {
    throw 'Only run this entry point through test-sandbox.ps1 in Windows Sandbox.'
}
$report = [ordered]@{
    version = $Version
    setupHash = $SetupHash
    portableHash = $PortableHash
    passed = $false
    checks = @()
    error = $null
}

function Invoke-Setup([string]$Path, [string]$Options) {
    $process = Start-Process -FilePath $Path -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART $Options" -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(60000)) { throw "Timeout running $Path." }
    if ($process.ExitCode -ne 0) { throw "$Path failed with exit code $($process.ExitCode)." }
}

function Test-Mcp([string]$Path) {
    $info = [Diagnostics.ProcessStartInfo]::new($Path, '--mcp')
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $process = [Diagnostics.Process]::Start($info)
    $reply = $process.StandardOutput.ReadToEndAsync()
    $process.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sandbox","version":"1"}}}')
    $process.StandardInput.Close()
    if (!$process.WaitForExit(30000) -or $process.ExitCode -ne 0) { throw 'MCP startup failed.' }
    $message = $reply.GetAwaiter().GetResult() | ConvertFrom-Json
    if ($message.id -ne 1 -or !$message.result.serverInfo.name) { throw 'Invalid MCP reply.' }
}

function Test-Desktop([string]$Path) {
    $app = [Diagnostics.Process]::Start($Path)
    $deadline = [datetime]::UtcNow.AddSeconds(30)
    do {
        Start-Sleep -Milliseconds 250
        $app.Refresh()
        if ($app.HasExited -or [datetime]::UtcNow -gt $deadline) { throw 'No responsive desktop window.' }
    } until ($app.MainWindowTitle -eq 'vClothTool' -and $app.Responding)
    if (!$app.CloseMainWindow() -or !$app.WaitForExit(15000) -or $app.ExitCode -ne 0) {
        throw 'Desktop did not close cleanly.'
    }
}

try {
    if ([Environment]::UserName -ne 'WDAGUtilityAccount') {
        throw 'Unexpected guest account. No application or installer was launched.'
    }
    $install = Join-Path $env:LOCALAPPDATA 'Programs\vClothTool'
    $binary = Join-Path $install 'vClothTool.exe'
    $uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\vClothTool_is1'
    $classes = 'HKCU:\Software\Classes'
    $prog = "$classes\vClothTool.Project"
    $action = "$classes\SystemFileAssociations\.vcloth\shell\vClothTool"
    $openWith = "$classes\.vcloth\OpenWithProgids"
    $links = @(
        (Join-Path ([Environment]::GetFolderPath('Programs')) 'vClothTool\vClothTool.lnk')
        (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'vClothTool.lnk')
    )
    foreach ($path in @($install,$uninstall,$prog,$action) + $links) {
        if (Test-Path -LiteralPath $path) { throw "Expected a clean guest. Found $path." }
    }
    $setup = 'C:\ClothInput\setup.exe'
    if ((Get-FileHash -LiteralPath $setup).Hash -ne $SetupHash) { throw 'Wrong setup hash.' }
    $report.checks += 'Clean guest and setup hash'
    # Launch an actual one-file copy before setup can supply any prerequisites.
    $folder = New-Item -ItemType Directory -Path (Join-Path $env:TEMP "Clothing preview")
    $portable = Join-Path $folder.FullName 'vClothTool.exe'
    Copy-Item -LiteralPath 'C:\ClothInput\portable.exe' -Destination $portable
    if ((Get-FileHash -LiteralPath $portable).Hash -ne $PortableHash) { throw 'Wrong portable hash.' }
    Test-Mcp $portable
    Test-Desktop $portable
    if (Test-Path -LiteralPath $install) { throw 'Portable launch created the installation folder.' }
    $report.checks += 'Portable hash, MCP handshake and desktop before setup'
    Invoke-Setup $setup '/TASKS="desktop,associate"'
    if ((Get-FileHash -LiteralPath $binary).Hash -ne $PortableHash) { throw 'Wrong installed executable hash.' }
    $entry = Get-ItemProperty -LiteralPath $uninstall
    $uninstaller = Join-Path $install 'unins000.exe'
    if ($entry.DisplayVersion -ne $Version -or $entry.UninstallString.Trim('"') -ne $uninstaller) {
        throw 'Installed Apps entry mismatch.'
    }
    $report.checks += 'Installed payload and Installed Apps registration'
    $shell = New-Object -ComObject WScript.Shell
    $files = New-Object -ComObject Scripting.FileSystemObject
    foreach ($link in $links) {
        if (!(Test-Path -LiteralPath $link)) { throw "Missing shortcut at $link." }
        $target = $shell.CreateShortcut($link).TargetPath
        if (!$target -or $files.GetFile($target).ShortPath -ne $files.GetFile($binary).ShortPath) {
            throw "Shortcut mismatch at $link."
        }
    }
    foreach ($key in @("$prog\shell\open\command","$action\command")) {
        if ((Get-Item -LiteralPath $key).GetValue('') -ne ('"{0}" "%1"' -f $binary)) {
            throw "Invalid project command at $key."
        }
    }
    if ((Get-Item -LiteralPath $openWith).GetValueNames() -notcontains 'vClothTool.Project') {
        throw 'Missing Open with registration.'
    }
    $report.checks += 'Start menu, desktop and project associations'
    Test-Mcp $binary
    $report.checks += 'MCP handshake'
    Test-Desktop $binary
    $report.checks += 'Desktop launch and exit'
    $sentinel = Join-Path $install 'unrelated.txt'
    Set-Content -LiteralPath $sentinel -Value 'preserve'
    Invoke-Setup $uninstaller ''
    foreach ($path in @($binary,$uninstall,$prog,$action) + $links) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall left $path." }
    }
    if ((Test-Path -LiteralPath $openWith) -and (Get-Item -LiteralPath $openWith).GetValueNames() -contains 'vClothTool.Project') {
        throw 'Open with registration remained after uninstall.'
    }
    if ((Get-Content -LiteralPath $sentinel -Raw).Trim() -ne 'preserve') { throw 'Unrelated file changed.' }
    $report.checks += 'Uninstall and unrelated file retention'
    $report.passed = $true
} catch {
    $report.error = $_.Exception.Message
}
$report | ConvertTo-Json | Set-Content -LiteralPath 'C:\ClothResult\pending.json' -Encoding UTF8
Rename-Item -LiteralPath 'C:\ClothResult\pending.json' -NewName 'result.json'
