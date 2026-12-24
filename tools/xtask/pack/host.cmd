@echo off
rem Starts the node in a window of its own, then joins it. More options for civbb-node: set CIVBB_NODE_OPTIONS.
setlocal
cd /d "%~dp0"
if not exist shared mkdir shared
start "CIVBB node" cmd /k .\civbb-node.exe serve --flight --cert shared\node.der %CIVBB_NODE_OPTIONS%
rem The first start makes the certificate; the client needs it.
ping -n 3 127.0.0.1 >nul
call .\join.cmd localhost
