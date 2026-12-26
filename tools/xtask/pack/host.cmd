@echo off
rem Starts the node in a window of its own, then joins it. More options for civbb-node: set CIVBB_NODE_OPTIONS.
setlocal
cd /d "%~dp0"
if not exist shared mkdir shared
rem The toy box. For the node of #297, which knows --items, take the "rem" off the second line:
set "ITEMS="
rem if exist shared\items set "ITEMS=--items shared\items"
start "CIVBB node" cmd /k .\civbb-node.exe serve --flight --cert shared\node.der %ITEMS% %CIVBB_NODE_OPTIONS%
rem The first start makes the certificate; the client needs it.
ping -n 3 127.0.0.1 >nul
call .\join.cmd localhost
