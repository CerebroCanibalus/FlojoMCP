@echo off
chcp 65001 > nul
echo ==========================================
echo FlojoMCP - Compilador
echo ==========================================
echo.

REM Configurar entorno de Visual Studio para el linker
set VSCMD_START_DIR=%CD%
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=x64 > nul

REM Verificar que estamos en el directorio correcto
if not exist "Cargo.toml" (
    echo [ERROR] No se encontrÃ³ Cargo.toml
    echo [INFO] Ejecuta este script desde la raÃ­z del proyecto
    exit /b 1
)

echo [1/3] Compilando workspace FlojoMCP...
cargo build --release --workspace --all-features
cargo build --release -p flojo-mcp --features http

if errorlevel 1 (
    echo [ERROR] Falló la compilación del workspace
    exit /b 1
)

echo [2/3] Ejecutando tests...
cargo test --workspace --all-features

if errorlevel 1 (
    echo [ERROR] Fallaron los tests
    exit /b 1
)

echo [3/3] Verificando ejemplo calculator compila...
cargo build --release -p calculator

if errorlevel 1 (
    echo [ERROR] FallÃ³ la compilaciÃ³n del ejemplo
    exit /b 1
)

echo.
echo ==========================================
echo Â¡CompilaciÃ³n exitosa!
echo ==========================================
