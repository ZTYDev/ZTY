# Zest To You 启动器打包器 (PowerShell 版), 路径含空格/中文/括号也能处理

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Host.UI.RawUI.WindowTitle = 'Zest To You 启动器智能打包器'

# ---------- 定位脚本目录（规范化完整路径） ----------
$Root = Split-Path -Parent $MyInvocation.MyCommand.Definition
$Root = [System.IO.Path]::GetFullPath($Root)
Set-Location -LiteralPath $Root

# ---------- 校验位置 ----------
$ConfPath = Join-Path $Root 'core\tauri.conf.json'
$ConfPath = [System.IO.Path]::GetFullPath($ConfPath)
if (-not (Test-Path -LiteralPath $ConfPath)) {
    Write-Host ''
    Write-Host '目录路径错误！' -ForegroundColor Red
    Write-Host ("当前根目录：{0}" -f $Root)
    Write-Host ("期望配置：  {0}" -f $ConfPath)
    Write-Host '请将此脚本放置到 Zest-To-You 源码根目录'
    Write-Host '与 core 文件夹并排存放后再运行'
    Write-Host ''
    Read-Host '按回车退出'
    exit 1
}

# ---------- 管理员检测（非强制） ----------
$isAdmin = ([Security.Principal.WindowsPrincipal] `
    [Security.Principal.WindowsIdentity]::GetCurrent()
).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin) {
    Write-Host ''
    Write-Host ' [WARN] 当前不是管理员权限。' -ForegroundColor Yellow
    Write-Host ' 大多数情况下普通权限即可完成打包；'
    Write-Host ' 若源码位于 Program Files 等受保护目录，构建可能失败。'
    Write-Host ''
    $go = Read-Host '是否继续？(Y/N)'
    if ($go -notmatch '^[Yy]$') {
        Write-Host '已取消。'
        Read-Host '按回车退出'
        exit 1
    }
}

# ---------- 开场动画 ----------
Clear-Host
Write-Host @'
  ####### ####### #######
  ##      ##         ##
  ####### #####      ##
       ## ##         ##
  ####### #######    ##

         Zest To You Launcher Builder
      我的世界启动器打包构建工具

  正在加载环境配置...
'@ -ForegroundColor Cyan

$steps = @(
    @{ Bar = '##########'; Pct = '10%'  },
    @{ Bar = '##############'; Pct = '35%'  },
    @{ Bar = '####################'; Pct = '60%'  },
    @{ Bar = '##########################'; Pct = '85%'  },
    @{ Bar = '##############################'; Pct = '100%' }
)
foreach ($s in $steps) {
    Write-Host ("  {0} {1}" -f $s.Bar, $s.Pct)
    Start-Sleep -Milliseconds 400
}

# ---------- 选择编译线程 ----------
function Select-Thread {
    while ($true) {
        Clear-Host
        Write-Host ' =========================================='
        Write-Host '           编译线程选择【防蓝屏】'
        Write-Host ' =========================================='
        Write-Host ' 【1】1 线程：4GB 内存机器，最稳定推荐'
        Write-Host ' 【2】2 线程：8GB 内存，均衡'
        Write-Host ' 【3】4 线程：16GB 及以上内存，最快'
        Write-Host ' =========================================='
        $t = Read-Host '请输入序号'
        switch ($t) {
            '1' { return 1 }
            '2' { return 2 }
            '3' { return 4 }
        }
    }
}

# ---------- 选择打包模式 ----------
function Select-Mode {
    while ($true) {
        Clear-Host
        Write-Host ' =========================================='
        Write-Host '           打包模式选择'
        Write-Host ' =========================================='
        Write-Host ' 【1】正式安装包：生成 MSI 安装程序'
        Write-Host ' 【2】调试打包：打包后附带控制台窗口'
        Write-Host ' 【3】便携绿色版：仅生成 exe，免安装'
        Write-Host ' 【4】便携压缩包：exe 与 portable.flag 打成 zip'
        Write-Host ' =========================================='
        $m = Read-Host '请输入序号'
        switch ($m) {
            '1' { return @{ Bundle = 'msi';      Cmd = @('run','tauri','build') } }
            '2' { return @{ Bundle = 'debug';    Cmd = @('run','tauri','build','--','--debug') } }
            '3' { return @{ Bundle = 'portable'; Cmd = @('run','tauri','build','--','--no-bundle') } }
            '4' { return @{ Bundle = 'zip';      Cmd = @('run','tauri','build','--','--no-bundle') } }
        }
    }
}

# ---------- 版本号设置 ----------
function Select-Version {
    while ($true) {
        Clear-Host
        Write-Host ' =========================================='
        Write-Host '           版本号修改设置'
        Write-Host ' =========================================='
        Write-Host ' 【Y】修改新版本号'
        Write-Host ' 【N】沿用现有版本号打包'
        Write-Host ' =========================================='
        $v = Read-Host '请输入选择(Y/N)'
        if ($v -match '^[Yy]$') {
            while ($true) {
                $nv = Read-Host '输入新版本号（示例 0.1.0）'
                if ($nv -match '^\d+\.\d+\.\d+$') {
                    return @{ Change = $true; Version = $nv }
                }
                Write-Host ' [ERROR] 格式不正确，请使用 x.y.z' -ForegroundColor Red
            }
        }
        if ($v -match '^[Nn]$') {
            return @{ Change = $false; Version = $null }
        }
    }
}

# ---------- 是否清理缓存 ----------
function Select-Clean {
    while ($true) {
        Clear-Host
        Write-Host ' =========================================='
        Write-Host '           编译缓存清理设置'
        Write-Host ' =========================================='
        Write-Host ' 【Y】清理缓存并全量重编，耗时较长，最干净'
        Write-Host ' 【N】保留增量缓存，推荐，速度快'
        Write-Host ' =========================================='
        $c = Read-Host '请输入选择(Y/N)'
        if ($c -match '^[Yy]$') { return $true }
        if ($c -match '^[Nn]$') { return $false }
    }
}

# ---------- 主流程 ----------
$thread  = Select-Thread
$mode    = Select-Mode
$ver     = Select-Version
$doClean = Select-Clean

Clear-Host
Write-Host ' =========================================='
Write-Host '              配置确认清单'
Write-Host (" 根目录：  {0}" -f $Root)
Write-Host (" 编译线程：{0} 线程" -f $thread)
Write-Host (" 打包模式：{0}" -f $mode.Bundle)
Write-Host (" 版本修改：{0}" -f $(if ($ver.Change) { '是，新版本 ' + $ver.Version } else { '否' }))
Write-Host (" 清理缓存：{0}" -f $(if ($doClean) { '是' } else { '否' }))
Write-Host ' =========================================='
Write-Host ' 3 秒后自动开始打包...'
Start-Sleep -Seconds 3

# ---------- 版本号替换 ----------
if ($ver.Change) {
    Write-Host ''
    Write-Host (" [INFO] 正在更新 tauri.conf.json 版本号，新版本 {0}" -f $ver.Version)

    $uvScript = Join-Path $Root 'update-version.ps1'
    $uvScript = [System.IO.Path]::GetFullPath($uvScript)
    if (-not (Test-Path -LiteralPath $uvScript)) {
        Write-Host (" [ERROR] 找不到 update-version.ps1：{0}" -f $uvScript) -ForegroundColor Red
        Read-Host '按回车退出'
        exit 1
    }

    Write-Host ("   脚本：{0}" -f $uvScript)
    Write-Host ("   配置：{0}" -f $ConfPath)
    Write-Host ("   版本：{0}" -f $ver.Version)

    try {
        $output = & $uvScript -ConfigPath "$ConfPath" -NewVersion "$($ver.Version)" 2>&1
        $rc = $LASTEXITCODE
        if ($output) { $output | ForEach-Object { Write-Host ("   " + $_) } }
        if ($rc -ne 0) { throw ("update-version.ps1 返回码 {0}" -f $rc) }
    } catch {
        Write-Host ''
        Write-Host ' [ERROR] 版本号更新失败，tauri.conf.json 保持原样' -ForegroundColor Red
        Write-Host (" 详细错误：{0}" -f $_.Exception.Message) -ForegroundColor Red
        Read-Host '按回车退出'
        exit 1
    }
}

# ---------- 可选清理 ----------
if ($doClean) {
    Write-Host ''
    Write-Host ' [INFO] 正在清理编译缓存文件...'
    $targetDir = Join-Path $Root 'core\target'
    if (Test-Path -LiteralPath $targetDir) {
        Remove-Item -LiteralPath $targetDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    $cacheDir = Join-Path $Root 'node_modules\.cache'
    if (Test-Path -LiteralPath $cacheDir) {
        Remove-Item -LiteralPath $cacheDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    Push-Location -LiteralPath (Join-Path $Root 'core')
    try { & cargo clean } finally { Pop-Location }
} else {
    Write-Host ''
    Write-Host ' [INFO] 保留增量缓存，跳过清理'
}

# ---------- 防蓝屏环境变量 ----------
$env:CARGO_BUILD_JOBS  = "$thread"
$env:RUST_BACKTRACE    = 'full'
$env:CARGO_INCREMENTAL = '1'
$env:RUST_MIN_STACK    = '16777216'

Write-Host ''
Write-Host ' =========================================='
Write-Host '           开始编译打包启动器'
Write-Host '     请勿操作电脑，避免 CPU 满载蓝屏'
Write-Host ' =========================================='
Write-Host ''

# ---------- 执行打包（含空格路径下用 & 调用 npm） ----------
$npmCmd = (Get-Command npm -ErrorAction SilentlyContinue)
if (-not $npmCmd) {
    Write-Host ' [ERROR] 找不到 npm，请确认已安装 Node.js 并加入 PATH' -ForegroundColor Red
    Read-Host '按回车退出'
    exit 1
}

$npmArgs = $mode.Cmd
& $npmCmd.Source @npmArgs
$buildRc = $LASTEXITCODE

Write-Host ''
Write-Host ' =========================================='
if ($buildRc -ne 0) {
    Write-Host (" [ERROR] 打包失败，退出码：{0}" -f $buildRc) -ForegroundColor Red
    Write-Host ' 请检查上方日志定位问题'
    Write-Host ' =========================================='
    Read-Host '按回车退出'
    exit $buildRc
}

$Rel = Join-Path $Root 'core\target\release'
$Exe = Join-Path $Rel 'zest-to-you.exe'
$Zip = Join-Path $Rel 'bundle\zest-to-you-portable.zip'

# ---------- 便携版后处理 ----------
if ($mode.Bundle -eq 'portable') {
    Write-Host ''
    Write-Host ' [INFO] 便携版：产物为单个 exe，可直接复制分发'
    if (Test-Path -LiteralPath $Exe) {
        Write-Host (" [OK] 主程序：{0}" -f $Exe)
    } else {
        Write-Host ' [ERROR] 未找到便携 exe，请检查构建日志' -ForegroundColor Red
        Read-Host '按回车退出'
        exit 1
    }
}

if ($mode.Bundle -eq 'zip') {
    Write-Host ''
    Write-Host ' [INFO] 正在生成便携压缩包...'
    $bundleDir = Join-Path $Rel 'bundle'
    if (-not (Test-Path -LiteralPath $bundleDir)) {
        New-Item -ItemType Directory -Path $bundleDir -Force | Out-Null
    }

    $flag = Join-Path $Rel 'portable.flag'
    New-Item -ItemType File -Path $flag -Force | Out-Null

    if (Test-Path -LiteralPath $Zip) { Remove-Item -LiteralPath $Zip -Force }

    $items = @($Exe, $flag)
    $wv2 = Join-Path $Rel 'WebView2Loader.dll'
    if (Test-Path -LiteralPath $wv2) { $items += $wv2 }

    Compress-Archive -Path $items -DestinationPath $Zip -Force
    Remove-Item -LiteralPath $flag -Force -ErrorAction SilentlyContinue

    if (Test-Path -LiteralPath $Zip) {
        Write-Host (" [OK] 便携压缩包：{0}" -f $Zip)
    } else {
        Write-Host ' [ERROR] 压缩包生成失败' -ForegroundColor Red
        Read-Host '按回车退出'
        exit 1
    }
}

# ---------- 结果提示 ----------
Write-Host ' =========================================='
switch ($mode.Bundle) {
    'portable' {
        Write-Host ' 便携版主程序：core\target\release\zest-to-you.exe'
        Write-Host ' 提示：直接复制该 exe 即可分发，无需安装'
    }
    'zip' {
        Write-Host ' 便携压缩包：core\target\release\bundle\zest-to-you-portable.zip'
    }
    default {
        Write-Host ' 安装包目录：core\target\release\bundle'
        Write-Host ' 启动器主程序：core\target\release\zest-to-you.exe'
    }
}
Write-Host ' =========================================='

# ---------- 打开产物目录（路径含空格用 -ArgumentList 数组） ----------
$openDir = $null
if (Test-Path -LiteralPath (Join-Path $Rel 'bundle')) {
    $openDir = Join-Path $Rel 'bundle'
} elseif (Test-Path -LiteralPath $Exe) {
    $openDir = $Rel
}
if ($openDir) {
    Write-Host ' [OK] 正在打开产物目录...'
    Start-Process -FilePath 'explorer.exe' -ArgumentList @("`"$openDir`"")
}

Read-Host '按回车退出'
exit 0