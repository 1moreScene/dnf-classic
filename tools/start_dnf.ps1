# VS Code 联合启动：等待本次服务端真正监听，再启动客户端；退出时只清理自己创建的进程。
param(
    [string]$Listen,
    [string]$Database,
    [switch]$RestartServer,
    [switch]$ServerOnly,
    [switch]$WindowSmoke
)
$ErrorActionPreference = 'Stop'
$workspacePath = Split-Path -Parent $PSScriptRoot
$serverPath = (Resolve-Path -LiteralPath (Join-Path $workspacePath 'target/debug/dnf-server.exe')).ProviderPath

# 只重启本工作区占用指定回环端口的调试服务，不按进程名批量终止，也不干预随机端口。
function Stop-DnfDebugListener([string]$Endpoint) {
    if ($Endpoint -notmatch '^127\.0\.0\.1:([0-9]+)$') { return }
    $port = [uint16]$Matches[1]
    if ($port -eq 0) { return }
    $listeners = @(Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -LocalPort $port -ErrorAction SilentlyContinue)
    if ($listeners.Count -eq 0) { return }
    if ($listeners.Count -ne 1) { throw "Multiple listeners on $Endpoint; refusing to restart" }
    $ownerId = $listeners[0].OwningProcess
    $owner = Get-Process -Id $ownerId -ErrorAction SilentlyContinue
    if ($null -eq $owner) { return }
    try {
        # 持有进程句柄并复核当前监听者，避免旧进程退出后误操作被复用的 PID。
        $null = $owner.Handle
        if ($owner.Path -ne $serverPath) {
            throw "$Endpoint is occupied by PID $ownerId outside this workspace. No process was stopped."
        }
        $current = Get-NetTCPConnection -State Listen -LocalAddress 127.0.0.1 -LocalPort $port -OwningProcess $ownerId -ErrorAction SilentlyContinue
        if ($null -eq $current -or $owner.HasExited) { return }
        [Console]::Error.WriteLine("Restarting dnf-server on $Endpoint (old PID $ownerId)")
        $owner.Kill()
        if (-not $owner.WaitForExit(5000)) { throw "Timed out stopping dnf-server PID $ownerId" }
    } finally {
        $owner.Dispose()
    }
}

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
    if ($RestartServer) {
        $target = $Listen
        if (-not $target) {
            $target = & $serverPath --print-default-listen
            if ($LASTEXITCODE -ne 0 -or -not $target) { throw 'Unable to determine the default server address' }
        }
        Stop-DnfDebugListener $target
    }
    if ($ServerOnly) {
        # 服务端独立调试继承终端输出和中断，保持原有实时日志。
        $serverProcess = Start-DnfProcess 'dnf-server' $serverArguments $false
        while (-not $serverProcess.WaitForExit(100)) { }
        exit $serverProcess.ExitCode
    }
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
