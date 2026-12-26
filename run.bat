@echo off
rem Compila y abre el juego en Windows. Lo que se le pase va al juego: run.bat --sight 800
setlocal
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo No se encontro cargo. Instalar Rust con: winget install Rustlang.Rustup
    echo Despues, abrir una terminal nueva y volver a probar.
    pause
    exit /b 1
)

cargo run -p game --release -- %*
if errorlevel 1 (
    pause
    exit /b 1
)
