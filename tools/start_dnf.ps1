# VS Code 联合启动：等待本次服务端真正监听，再启动客户端；退出时只清理自己创建的进程。
param(
    [string]$Listen,
    [string]$Database,
    [switch]$WindowSmoke
)
$ErrorActionPreference = 'Stop'
$workspacePath = Split-Path -Parent $PSScriptRoot

# 按 Windows 原生命令行规则编码单个参数，不经过字符串拼接的 shell 二次执行。
function ConvertTo-NativeArgument([string]$Value) {
    $quotedValue = $Value -replace '(\\*)"', '$1$1\"'
    $quotedValue = $quotedValue -replace '(\\+)$', '$1$1'
    return '"' + $quotedValue + '"'
}

# 启动已构建的 Rust 程序，后台服务端不创建额外控制台窗口。
function Start-DnfProcess([string]$Name, [string[]]$ArgumentValues, [bool]$CaptureOutput) {
    $startInfo = New-Object System.Diagnostics.ProcessStartInfo
    $startInfo.FileName = Join-Path $workspacePath "target/debug/$Name.exe"
    $startInfo.WorkingDirectory = $workspacePath
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $CaptureOutput
    $startInfo.RedirectStandardOutput = $CaptureOutput
    $startInfo.RedirectStandardError = $CaptureOutput
    $startInfo.Arguments = ($ArgumentValues | ForEach-Object { ConvertTo-NativeArgument $_ }) -join ' '
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $startInfo
    if (-not $process.Start()) { throw "Unable to start $Name" }
    return $process
}

$serverProcess = $null
$clientProcess = $null
$serverErrors = $null
$resultCode = 1
try {
    $serverArguments = @()
    if ($Listen) { $serverArguments += @('--listen', $Listen) }
    if ($Database) { $serverArguments += @('--database', $Database) }
    $serverProcess = Start-DnfProcess 'dnf-server' $serverArguments $true
    $serverErrors = $serverProcess.StandardError.ReadToEndAsync()
    $pendingLine = $serverProcess.StandardOutput.ReadLineAsync()
    $startupClock = [System.Diagnostics.Stopwatch]::StartNew()
    $endpoint = $null
    while (-not $endpoint) {
        if ($pendingLine.Wait(50)) {
            $line = $pendingLine.GetAwaiter().GetResult()
            if ($null -eq $line) { throw 'Server exited before listening' }
            [Console]::Out.WriteLine($line)
            try { $record = ConvertFrom-Json $line } catch { $record = $null }
            if ($record -and $record.PSObject.Properties['listening']) {
                $endpoint = [string]$record.listening
            }
            $pendingLine = $serverProcess.StandardOutput.ReadLineAsync()
        }
        if ($startupClock.Elapsed.TotalSeconds -gt 30) { throw 'Server startup timed out' }
    }
    if ($serverProcess.HasExited) { throw 'Server exited after listening' }
    $clientArguments = @('--characters', '--server', $endpoint)
    if ($WindowSmoke) { $clientArguments += '--window-smoke' }
    $clientProcess = Start-DnfProcess 'dnf-client' $clientArguments $false
    [Console]::Out.WriteLine((@{ server_pid = $serverProcess.Id; client_pid = $clientProcess.Id } | ConvertTo-Json -Compress))
    while (-not $clientProcess.WaitForExit(100)) {
        if ($serverProcess.HasExited) { throw 'Server exited while client was running' }
        if ($pendingLine.IsCompleted) {
            $line = $pendingLine.GetAwaiter().GetResult()
            if ($null -ne $line) {
                [Console]::Out.WriteLine($line)
                $pendingLine = $serverProcess.StandardOutput.ReadLineAsync()
            }
        }
    }
    $resultCode = $clientProcess.ExitCode
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
} finally {
    foreach ($ownedProcess in @($clientProcess, $serverProcess)) {
        if ($null -ne $ownedProcess) {
            if (-not $ownedProcess.HasExited) { $ownedProcess.Kill(); $ownedProcess.WaitForExit() }
            $ownedProcess.Dispose()
        }
    }
    if ($null -ne $serverErrors) {
        $errorText = $serverErrors.GetAwaiter().GetResult()
        if ($errorText) { [Console]::Error.WriteLine($errorText) }
    }
}
exit $resultCode
