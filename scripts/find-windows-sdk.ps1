# 检测并输出可用的 Windows SDK 路径
# 输出格式（两行）:
#   OK               —— LIB 里已有可用的 user32.lib，无需处理
#   <SDK根目录>       —— 需要补入的 Windows Kits\10 路径
#   <SDK版本号>       —— Lib 下的版本目录名
# 找不到任何可用 SDK 时输出 FAIL

$lib = $env:LIB
if (-not [string]::IsNullOrEmpty($lib)) {
    $ok = ($lib -split ';') | Where-Object {
        $_ -and (Test-Path (Join-Path $_ 'user32.lib'))
    }
    if ($ok) {
        'OK'
        exit 0
    }
}

$roots = @()

# 常规位置
$pf86 = ${env:ProgramFiles(x86)}
$pf   = $env:ProgramFiles
if ($pf86) { $roots += (Join-Path $pf86 'Windows Kits\10') }
if ($pf)   { $roots += (Join-Path $pf   'Windows Kits\10') }

# 所有本地固定盘 (SDK 装在 D:/E: 很常见)
try {
    $drives = Get-PSDrive -PSProvider FileSystem -ErrorAction Stop |
              Where-Object { $_.Root -match '^[A-Za-z]:\\$' }
    foreach ($d in $drives) {
        $roots += (Join-Path $d.Root 'Windows Kits\10')
    }
} catch {
    foreach ($letter in 'C','D','E','F','G','H') {
        $roots += "${letter}:\Windows Kits\10"
    }
}

foreach ($root in $roots) {
    $root = $root.TrimEnd('\')
    $libDir = Join-Path $root 'Lib'
    if (-not (Test-Path $libDir)) { continue }

    $ver = Get-ChildItem -Path $libDir -Directory -ErrorAction SilentlyContinue |
           Sort-Object Name -Descending |
           Where-Object {
               Test-Path (Join-Path $_.FullName 'um\x64\user32.lib')
           } |
           Select-Object -First 1

    if ($ver) {
        $root
        $ver.Name
        exit 0
    }
}

'FAIL'
exit 0
