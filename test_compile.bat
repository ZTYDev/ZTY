@echo off
chcp 65001 >nul
echo ====================================
echo    Rust 代码编译检查
echo ====================================
echo.

REM 初始化 MSVC 编译环境 (cargo 需要 link.exe 与 Windows SDK)
call "%~dp0msvc-env.bat"

cd /d "%~dp0core"

echo [步骤 1/3] 检查 Rust 环境...
where cargo >nul 2>&1
if errorlevel 1 (
    echo ❌ 未找到 Cargo/Rust！
    echo.
    echo 请先安装 Rust：
    echo 访问: https://www.rust-lang.org/tools/install
    echo.
    pause
    exit /b 1
)

echo ✅ 找到 Cargo
echo.

echo [步骤 2/3] 检查代码语法...
cargo check --message-format short 2>&1
set CHECK_RESULT=%ERRORLEVEL%

echo.
echo [步骤 3/3] 编译结果检查...
echo.

if %CHECK_RESULT% neq 0 (
    echo ====================================
    echo ❌ 编译失败！请查看上面的错误
    echo ====================================
    echo.
    echo 常见问题：
    echo 1. 语法错误 - 检查引号、分号等
    echo 2. 缺少依赖 - 检查 Cargo.toml
    echo 3. 类型不匹配 - 检查函数参数类型
    echo.
) else (
    echo ====================================
    echo ✅ 编译成功！代码没有语法错误
    echo ====================================
)

echo.
pause
