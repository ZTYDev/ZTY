@echo off
chcp 65001 >nul
echo ====================================
echo    Zest To You - 构建脚本
echo ====================================
echo.

cd /d "%~dp0"

REM 初始化 MSVC 编译环境 (cargo 需要 link.exe 与 Windows SDK)
call "%~dp0msvc-env.bat"

REM 清理旧的构建
echo [1/3] 清理旧的构建...
if exist "ui\dist" (
    rmdir /s /q "ui\dist"
)
if exist "core\target" (
    echo 注意: 不清理 Rust target 目录以加速增量构建
)
echo.

REM 构建前端
echo [2/3] 构建前端...
cd ui
call npm run build
if errorlevel 1 (
    echo 错误: 前端构建失败！
    pause
    exit /b 1
)
cd ..
echo.

REM 构建 Tauri 应用
echo [3/3] 构建 Tauri 应用...
cd core
cargo tauri build
if errorlevel 1 (
    echo 错误: Tauri 构建失败！
    pause
    exit /b 1
)
cd ..
echo.

echo ====================================
echo    构建完成！
echo ====================================
echo.
echo 构建产物位于:
echo   core\target\release\bundle\
echo.
pause
