@echo off
setlocal
pushd "%~dp0" || exit /b 1
cargo run --locked
set "result=%errorlevel%"
popd
exit /b %result%
