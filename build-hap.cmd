@echo off
setlocal
cd /d "%~dp0"
if not exist ".venv\Scripts\python.exe" (
    python -m venv .venv || exit /b 1
)
".venv\Scripts\python.exe" -c "import cryptography" >nul 2>&1
if errorlevel 1 (
    ".venv\Scripts\python.exe" -m pip install -r requirements-dev.txt || exit /b 1
)
".venv\Scripts\python.exe" -X utf8 tools\package_ohos.py %*
if errorlevel 1 (
    echo HAP build failed.
    exit /b 1
)
