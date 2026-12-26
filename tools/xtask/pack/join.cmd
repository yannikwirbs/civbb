@echo off
rem join.cmd [address]: joins the node there, or asks for the address. More options for civbb-client: set CIVBB_OPTIONS.
setlocal EnableExtensions DisableDelayedExpansion
chcp 65001 >nul <nul
title CIVBB
cd /d "%~dp0"
set "DATA=%LOCALAPPDATA%\CIVBB"
if not exist "%DATA%" mkdir "%DATA%"

if not exist shared\node.der (
  echo The file node.der is missing in the folder "shared". Your host has it: see README.txt.
  goto end
)

set "ADDRESS=%~1"
if defined ADDRESS goto address_known
if exist "%DATA%\address.txt" set /p ADDRESS=<"%DATA%\address.txt"
set /p "ADDRESS=Address of the host [%ADDRESS%]: "
if not defined ADDRESS goto end
set "ADDRESS=%ADDRESS: =%"
>"%DATA%\address.txt" echo %ADDRESS%
:address_known
if "%ADDRESS::=%"=="%ADDRESS%" set "ADDRESS=%ADDRESS%:7777"

rem One file with everybody's public keys, and those of the things in the toy box.
type nul >"%DATA%\keys.txt"
set "KEY="
for %%F in (shared\*.pub shared\items\*.pub) do (
  type "%%F" >>"%DATA%\keys.txt"
  echo.>>"%DATA%\keys.txt"
  set "KEY=1"
)

set "AVATAR="
if not defined KEY goto no_avatar
if not exist shared\*.civpkg goto no_avatar
if exist "%DATA%\avatar.txt" set /p AVATAR=<"%DATA%\avatar.txt"
if defined AVATAR if not exist "shared\%AVATAR%" set "AVATAR="
echo.
echo Avatars:
echo   0  a plain figure
set "N=0"
for %%F in (shared\*.civpkg) do (
  set /a N+=1
  setlocal EnableDelayedExpansion
  for %%N in (!N!) do (
    endlocal
    echo   %%N  %%~nF
  )
)
set "PICK="
if defined AVATAR (
  set /p "PICK=Which one is yours? [the same as last time]: "
) else (
  set /p "PICK=Which one is yours? [0]: "
)
if not defined PICK goto picked
set "AVATAR="
set "N=0"
for %%F in (shared\*.civpkg) do (
  set /a N+=1
  setlocal EnableDelayedExpansion
  for %%N in (!N!) do (
    endlocal
    if "%%N"=="%PICK%" (
      set "AVATAR=%%~nxF"
      >"%DATA%\avatar.txt" echo %%~nxF
    )
  )
)
:picked
if not defined AVATAR del "%DATA%\avatar.txt" 2>nul
:no_avatar
set "KEYS="
if defined KEY set KEYS=--key "%DATA%\keys.txt" --cache shared

rem The toy box. For the client of #298, which knows --items, take the "rem" off the second line:
set "ITEMS="
rem if defined KEY if exist shared\items set "ITEMS=--items shared\items"

set "VR="
if not exist openxr_loader.dll goto start
set /p "VR=In the headset? y or n [n]: "
if /i "%VR%"=="y" (set "VR=--xr") else (set "VR=")

:start
echo.
echo Joining %ADDRESS% ...
set WITH=--world --voice push --connect "%ADDRESS%" --cert shared\node.der %KEYS% %ITEMS% %VR% %CIVBB_OPTIONS%
if defined AVATAR (
  .\civbb-client.exe view "shared\%AVATAR%" %WITH%
) else (
  .\civbb-client.exe view --avatar lean %WITH%
)
:end
echo.
pause
