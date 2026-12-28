@echo off
rem Build helper: prepares the MSVC x64 + Windows SDK environment, then forwards
rem all arguments to cargo.
rem
rem Why this exists: inside Git Bash, /usr/bin/link.exe (coreutils) shadows MSVC's
rem link.exe, so plain `cargo build` fails or hangs while linking. This script
rem sets PATH/LIB/INCLUDE explicitly (vcvars64.bat relies on reg.exe, which some
rem sandboxes block) and never needs a Developer Command Prompt.
setlocal enabledelayedexpansion
chcp 65001 >nul 2>nul
set "VSLANG=1033"

set "VS_ROOT="
for %%y in (2022 2019 2017) do (
  if not defined VS_ROOT (
    for /d %%e in ("%ProgramFiles%\Microsoft Visual Studio\%%y\*" "%ProgramFiles(x86)%\Microsoft Visual Studio\%%y\*") do (
      if not defined VS_ROOT if exist "%%~e\VC\Tools\MSVC" set "VS_ROOT=%%~e"
    )
  )
)
if not defined VS_ROOT (
  echo [cargo.bat] error: Visual Studio with C++ Build Tools not found. 1>&2
  exit /b 1
)

set "VC_DIR="
for /f "delims=" %%d in ('dir /b /ad /o-n "%VS_ROOT%\VC\Tools\MSVC" 2^>nul') do (
  if not defined VC_DIR if exist "%VS_ROOT%\VC\Tools\MSVC\%%d\bin\Hostx64\x64\link.exe" set "VC_DIR=%VS_ROOT%\VC\Tools\MSVC\%%d"
)
if not defined VC_DIR (
  echo [cargo.bat] error: MSVC x64 tools not found under "%VS_ROOT%\VC\Tools\MSVC". 1>&2
  exit /b 1
)

set "SDK_ROOT=%ProgramFiles(x86)%\Windows Kits\10"
set "SDK_VER="
for /f "delims=" %%d in ('dir /b /ad /o-n "%SDK_ROOT%\Lib" 2^>nul') do (
  if not defined SDK_VER if exist "%SDK_ROOT%\Lib\%%d\um\x64\kernel32.lib" set "SDK_VER=%%d"
)
if not defined SDK_VER (
  echo [cargo.bat] error: Windows SDK x64 libraries not found under "%SDK_ROOT%\Lib". 1>&2
  exit /b 1
)

set "SDK_BIN="
for /f "delims=" %%d in ('dir /b /ad /o-n "%SDK_ROOT%\bin" 2^>nul') do (
  if not defined SDK_BIN if exist "%SDK_ROOT%\bin\%%d\x64\rc.exe" set "SDK_BIN=%SDK_ROOT%\bin\%%d\x64"
)

set "PATH=%VC_DIR%\bin\Hostx64\x64;%SDK_BIN%;%PATH%"
set "LIB=%VC_DIR%\lib\x64;%SDK_ROOT%\Lib\%SDK_VER%\ucrt\x64;%SDK_ROOT%\Lib\%SDK_VER%\um\x64;%LIB%"
set "INCLUDE=%VC_DIR%\include;%SDK_ROOT%\Include\%SDK_VER%\ucrt;%SDK_ROOT%\Include\%SDK_VER%\shared;%SDK_ROOT%\Include\%SDK_VER%\um;%SDK_ROOT%\Include\%SDK_VER%\winrt;%SDK_ROOT%\Include\%SDK_VER%\cppwinrt;%INCLUDE%"

cargo %*
exit /b %ERRORLEVEL%
