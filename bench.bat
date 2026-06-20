@echo off
chcp 65001 > nul
echo ==========================================
echo FlojoMCP - Benchmarks
echo ==========================================
echo.

set VSCMD_START_DIR=%CD%
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=x64 > nul

if not exist "Cargo.toml" (
    echo [ERROR] Ejecuta desde la raíz del proyecto
    exit /b 1
)

echo [1/3] Compilando bench server (release)...
cargo build --release -p flojo-bench
if errorlevel 1 (
    echo [ERROR] Falló compilación
    exit /b 1
)

echo [2/3] Ejecutando benchmarks Criterion (FlojoMCP internos)...
cargo bench -p flojo-bench --bench flojo
if errorlevel 1 (
    echo [ERROR] Fallaron benchmarks Criterion
    exit /b 1
)

echo [3/3] Ejecutando comparativa FlojoMCP vs FastMCP...
python benches/compare.py --flojo-path target/release/flojo-bench-server.exe
if errorlevel 1 (
    echo [WARN] Comparativa falló (¿FastMCP instalado?)
)

echo.
echo ==========================================
echo Benchmarks completados
echo ==========================================
