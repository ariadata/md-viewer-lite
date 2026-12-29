@echo off
REM Build script for MD Viewer Lite (Rust/Tauri) on Windows
REM Requires: cargo (MSVC), Node.js

cd /d "%~dp0"

echo [1/4] Checking Tauri CLI...
where tauri >nul 2>nul || cargo install tauri-cli --version "^2"

echo [2/4] Running tests...
cargo test || goto :err

echo [3/4] Building release binary...
cargo build --release || goto :err

echo [4/4] Building NSIS installer...
tauri build || goto :err

echo.
echo Output:
echo   Portable exe : target\release\md-viewer-lite.exe
echo   NSIS bundle  : target\release\bundle\nsis\
goto :eof

:err
echo BUILD FAILED
exit /b 1
