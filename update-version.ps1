param(
    [Parameter(Mandatory = $true, Position = 0)]
    [ValidateNotNullOrEmpty()]
    [string]$ConfigPath,

    [Parameter(Mandatory = $true, Position = 1)]
    [ValidatePattern('^\d+\.\d+\.\d+$')]
    [string]$NewVersion
)

$ErrorActionPreference = 'Stop'

# 规范化路径，消除空格/相对路径歧义
$ConfigPath = [System.IO.Path]::GetFullPath($ConfigPath)
Write-Host ("[DEBUG] ConfigPath = [{0}]" -f $ConfigPath)
Write-Host ("[DEBUG] NewVersion = [{0}]" -f $NewVersion)

if (-not (Test-Path -LiteralPath $ConfigPath)) {
    Write-Host ("[ERROR] 找不到配置文件：{0}" -f $ConfigPath) -ForegroundColor Red
    exit 1
}

$p = $ConfigPath

# 1) 备份
Copy-Item -LiteralPath $p -Destination ($p + '.bak') -Force

# 2) 解析校验
$raw = Get-Content -LiteralPath $p -Raw -Encoding UTF8
try { $cfg = $raw | ConvertFrom-Json } catch {
    Write-Host ('[ERROR] JSON 解析失败：' + $_.Exception.Message) -ForegroundColor Red
    exit 1
}
if ($null -eq $cfg) {
    Write-Host '[ERROR] tauri.conf.json 内容为空' -ForegroundColor Red
    exit 1
}

# 3) 自动定位 version 字段（兼容 Tauri v1/v2）
if ($cfg.PSObject.Properties.Name -contains 'version') {
    $cfg.version = $NewVersion
} elseif (($cfg.PSObject.Properties.Name -contains 'package') -and $cfg.package.version) {
    $cfg.package.version = $NewVersion
} else {
    Write-Host '[ERROR] 找不到 version 字段（顶层或 package.version）' -ForegroundColor Red
    exit 1
}

# 4) 写临时文件
$json = $cfg | ConvertTo-Json -Depth 20
if ([string]::IsNullOrWhiteSpace($json)) {
    Write-Host '[ERROR] 生成 JSON 失败，未修改任何内容' -ForegroundColor Red
    exit 1
}
$tmp = $p + '.tmp'
[System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))

# 5) 回读校验
try { $check = Get-Content -LiteralPath $tmp -Raw -Encoding UTF8 | ConvertFrom-Json } catch { $check = $null }
$hasTop = ($check.PSObject.Properties.Name -contains 'version') -and $check.version
$hasPkg = (($check.PSObject.Properties.Name -contains 'package') -and $check.package.version)
if (-not ($hasTop -or $hasPkg)) {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Write-Host '[ERROR] 写入校验失败，已保留原文件' -ForegroundColor Red
    exit 1
}

# 6) 覆盖原文件
Move-Item -LiteralPath $tmp -Destination $p -Force
$final = if ($hasTop) { $check.version } else { $check.package.version }

$cargoToml = Join-Path (Split-Path -Parent $p) 'Cargo.toml'
if (Test-Path -LiteralPath $cargoToml) {
    $cargoRaw = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
    $cargoNew = [regex]::Replace($cargoRaw, '(?m)^version\s*=\s*"[^"]*"', ('version = "' + $NewVersion + '"'), 1)
    if ($cargoNew -ne $cargoRaw) {
        [System.IO.File]::WriteAllText($cargoToml, $cargoNew, (New-Object System.Text.UTF8Encoding($false)))
    }
}

Write-Host ('[OK] 版本号已更新为 ' + $final) -ForegroundColor Green
exit 0