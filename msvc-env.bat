@echo off
REM ===========================================================================
REM  MSVC build environment bootstrap (vcvars64.bat + Windows SDK fallback)
REM
REM  MUST be invoked with CALL, otherwise PATH / INCLUDE / LIB are not
REM  propagated back to the caller. Returns 1 when vcvars64.bat is missing.
REM
REM  NOTE: this file is intentionally pure ASCII. cmd.exe re-reads a batch
REM  file from disk while chcp keeps changing (vcvars64.bat switches to 936),
REM  and multi-byte comments get re-tokenized as bogus commands. Keep it ASCII.
REM
REM  WHY THE SDK FALLBACK EXISTS
REM  vcvars64.bat locates the Windows SDK through the registry. On some
REM  machines (registry blocked, SDK on a non-system drive, SDK bundled with
REM  VS but unregistered) it sets the compiler paths but never adds
REM  um\x64 / ucrt\x64 to LIB. Compiling succeeds, linking then fails with:
REM      LNK1181: cannot open input file 'user32.lib'
REM  So we never trust WindowsSdkDir; we check whether LIB really contains a
REM  directory holding user32.lib.
REM
REM  WHY A SEPARATE PS1
REM  Splitting a space-containing semicolon list in cmd needs nested delayed
REM  expansion and is very easy to break. A single mismatched quote can
REM  mangle LIB itself and *create* the LNK1181 it was meant to fix, and
REM  `for %%P in (%LIB%)` is torn apart by the space in "Program Files (x86)".
REM  scripts\find-windows-sdk.ps1 does the detection; this file only reads
REM  its 1-2 output lines and appends them with plain set.
REM ===========================================================================

set "_MSVC_CALLER_DIR=%CD%"

set "VCVARS="
set "PF86=%ProgramFiles(x86)%"
set "PF=%ProgramFiles%"
if not defined PF86 set "PF86=C:\Program Files (x86)"
if not defined PF set "PF=C:\Program Files"

call :find_vcvars
if not defined VCVARS goto no_vcvars

call "%VCVARS%" >nul 2>&1
call :ensure_sdk

cd /d "%_MSVC_CALLER_DIR%" >nul 2>&1
set "_MSVC_CALLER_DIR="
exit /b 0

:no_vcvars
echo [ERROR] vcvars64.bat not found.
echo         Install Visual Studio Build Tools with "Desktop development with C++".
exit /b 1

:find_vcvars
for %%D in (
    "%PF86%\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    "%PF%\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    "%PF%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    "%PF%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
    "%PF%\Microsoft Visual Studio\2022\Professional\VC\Auxiliary\Build\vcvars64.bat"
    "%PF%\Microsoft Visual Studio\2022\Enterprise\VC\Auxiliary\Build\vcvars64.bat"
    "%PF86%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    "%PF86%\Microsoft Visual Studio\2019\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
    "%PF86%\Microsoft Visual Studio\2019\Community\VC\Auxiliary\Build\vcvars64.bat"
) do (
    if not defined VCVARS if exist %%D set "VCVARS=%%~D"
)
exit /b 0

REM ---------------------------------------------------------------------------
REM :ensure_sdk
REM   Return immediately when LIB already has a usable um\x64; otherwise find
REM   the SDK and append it to LIB / INCLUDE.
REM   Output contract of scripts\find-windows-sdk.ps1:
REM     OK                 -> LIB is already fine
REM     <root> + <version> -> needs to be appended
REM     FAIL               -> nothing usable found
REM ---------------------------------------------------------------------------
:ensure_sdk
set "_SDK_PS=%~dp0scripts\find-windows-sdk.ps1"
if not exist "%_SDK_PS%" goto sdk_give_up

set "_SDK_ROOT="
set "_SDK_VER="
for /f "usebackq delims=" %%R in (`powershell -NoProfile -ExecutionPolicy Bypass -File "%_SDK_PS%" 2^>nul`) do (
    if not defined _SDK_ROOT (
        set "_SDK_ROOT=%%R"
    ) else if not defined _SDK_VER (
        set "_SDK_VER=%%R"
    )
)

if /i "%_SDK_ROOT%"=="OK" goto sdk_done
if /i "%_SDK_ROOT%"=="FAIL" goto sdk_give_up
if not defined _SDK_ROOT goto sdk_give_up
if not defined _SDK_VER goto sdk_give_up

REM Secondary check: make sure the directories really work, so that stray
REM PowerShell error text can never be appended to LIB.
if not exist "%_SDK_ROOT%\Lib\%_SDK_VER%\um\x64\user32.lib" goto sdk_give_up

set "LIB=%LIB%;%_SDK_ROOT%\Lib\%_SDK_VER%\um\x64;%_SDK_ROOT%\Lib\%_SDK_VER%\ucrt\x64"
set "INCLUDE=%INCLUDE%;%_SDK_ROOT%\Include\%_SDK_VER%\ucrt;%_SDK_ROOT%\Include\%_SDK_VER%\shared;%_SDK_ROOT%\Include\%_SDK_VER%\um;%_SDK_ROOT%\Include\%_SDK_VER%\winrt"
set "WindowsSdkDir=%_SDK_ROOT%\"
set "WindowsSDKVersion=%_SDK_VER%\"
echo [INFO] Windows SDK appended: %_SDK_VER% ^(%_SDK_ROOT%^)
goto sdk_done

:sdk_give_up
echo [WARN] No usable Windows SDK found (LIB has no um\x64 entry).
echo [WARN] If the link step reports LNK1181 user32.lib, open
echo [WARN]   Visual Studio Installer -^> Modify -^> Individual components
echo [WARN]   and tick "Windows 10 SDK" or "Windows 11 SDK".

:sdk_done
set "_SDK_PS="
set "_SDK_ROOT="
set "_SDK_VER="
exit /b 0
