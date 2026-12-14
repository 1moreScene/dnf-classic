# 旧 PowerShell 入口仅转交 Python；受签名策略限制时请直接运行 tools/start_dnf.py。
param(
    [string]$Listen,
    [string]$Database,
    [switch]$RestartServer,
    [switch]$ServerOnly,
    [switch]$WindowSmoke
)
$ErrorActionPreference = 'Stop'
$workspacePath = Split-Path -Parent $PSScriptRoot
$pythonPath = Join-Path $workspacePath '.venv/Scripts/python.exe'
if (-not (Test-Path -LiteralPath $pythonPath)) { $pythonPath = 'python.exe' }
$launchArguments = @('-X', 'utf8', (Join-Path $PSScriptRoot 'start_dnf.py'))
if ($Listen) { $launchArguments += @('--listen', $Listen) }
if ($Database) { $launchArguments += @('--database', $Database) }
if ($RestartServer) { $launchArguments += '--restart-server' }
if ($ServerOnly) { $launchArguments += '--server-only' }
if ($WindowSmoke) { $launchArguments += '--window-smoke' }
& $pythonPath @launchArguments
exit $LASTEXITCODE
