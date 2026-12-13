@echo off
chcp 65001 >nul
echo ====================================
echo    Zest To You - UI 开发模式
echo ====================================
echo.
echo 注意: 此模式仅启动前端 UI，不启动完整 Tauri 应用
echo       如需完整应用，请运行 启动.bat
echo.

cd /d "%~dp0"

REM 检查是否已安装依赖
if not exist "ui\node_modules" (
    echo [1/2] 正在安装前端依赖...
    cd ui
    call npm install
    cd ..
    echo.
)

REM 启动前端开发服务器
echo [2/2] 启动前端开发服务器...
echo.
cd ui
call npm run dev

pause
