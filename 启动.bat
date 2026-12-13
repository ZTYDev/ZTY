@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

echo ====================================
echo    Zest To You - 开发模式
echo ====================================
echo.

where node >nul 2>&1
if errorlevel 1 (
    echo [错误] 未找到 Node.js, 请先安装 Node.js 18 或更高版本
    pause
    exit /b 1
)

where cargo >nul 2>&1
if errorlevel 1 (
    echo [错误] 未找到 Rust / Cargo, 请先安装 Rust 工具链
    pause
    exit /b 1
)

if not exist "ui\node_modules" (
    echo [1/3] 首次运行, 安装前端依赖...
    call npm --prefix ui install
    if errorlevel 1 (
        echo [错误] 前端依赖安装失败, 请检查网络或代理设置
        pause
        exit /b 1
    )
)

echo [2/3] 初始化 MSVC 编译环境...
call "%~dp0msvc-env.bat"
if errorlevel 1 (
    echo [错误] MSVC 环境未初始化, 无法编译 Rust 部分。
    echo        请安装 Visual Studio Build Tools 的"使用 C++ 的桌面开发"。
    pause
    exit /b 1
)

echo [3/3] 启动 Tauri 开发模式...
echo.
call npm run tauri:dev
set "CODE=%ERRORLEVEL%"

if not "%CODE%"=="0" (
    echo.
    echo ====================================
    echo [错误] 启动失败, 退出码 %CODE%
    echo ====================================
    echo   LNK1181 user32.lib  说明缺少 Windows SDK, 检查 msvc-env.bat 的 SDK 兜底
    echo   端口 5173 被占用     说明还有别的 vite 进程, 先关掉它
    echo   rustc 报错           看上方编译输出定位文件和行号
)
pause
endlocal
