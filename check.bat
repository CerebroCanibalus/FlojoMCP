@echo off
chcp 65001 > nul
set VSCMD_START_DIR=%CD%
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat" -arch=x64 > nul
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
