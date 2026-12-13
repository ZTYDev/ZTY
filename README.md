# Zest To You

**一个用 Rust + Vue 写的 Windows Minecraft 启动器**

[![Release](https://img.shields.io/github/v/release/ZTYDev/ZTY?label=release&color=3b82f6)](https://github.com/ZTYDev/ZTY/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-22c55e)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4)](#从源码构建)
[![Tauri](https://img.shields.io/badge/Tauri-2-24c8db)](https://tauri.app)
[![Vue](https://img.shields.io/badge/Vue-3-42b883)](https://vuejs.org)
[![Stars](https://img.shields.io/github/stars/ZTYDev/ZTY?color=f59e0b)](https://github.com/ZTYDev/ZTY/stargazers)

<p align="center">
  官网 <a href="https://ztymc.de5.net">ztymc.de5.net</a> ·
  <a href="https://github.com/ZTYDev/ZTY/releases/latest">下载最新版</a> ·
  <a href="https://github.com/ZTYDev/ZTY/issues">问题反馈</a> ·
  QQ 群 1085213249
</p>

<p align="center">
  <img src="docs/screenshots/01-home.png" width="49%">
  <img src="docs/screenshots/02-versions.png" width="49%">
  <img src="docs/screenshots/03-mods.png" width="49%">
  <img src="docs/screenshots/03-accounts.png" width="49%">
  <img src="docs/screenshots/04-multiplayer.png" width="49%">
  <img src="docs/screenshots/04-toolbox.png" width="49%">
</p>

## 目录

- [这是什么](#这是什么)
- [功能](#功能)
- [下载安装](#下载安装)
- [从源码构建](#从源码构建)
- [技术栈](#技术栈)
- [目录结构](#目录结构)
- [常见问题](#常见问题)
- [参与贡献](#参与贡献)
- [安全与合规](#安全与合规)
- [致谢](#致谢)
- [许可证](#许可证)

## 这是什么

Zest To You（简称 ZTY）是一款面向 Windows 的 Minecraft 启动器。界面用 Vue 3 写，内核是 Rust，靠 Tauri 2 打包成单个原生程序——没有 Electron，没有内嵌 Chromium，安装包和内存占用都比同类方案小一圈。

除了装版本、登账号、开游戏这条主线，它还塞了一些平时要另开软件才能做的事：模组与整合包管理、皮肤 3D 预览、存档备份、悬浮工具箱、内置 AI 助手，以及一个自己写的 P2P 联机模块。

- **当前版本**：3.9.0
- **应用标识**：`com.zty.launcher`
- **许可**：[MIT](LICENSE)

## 功能

### 版本与启动

- 从 Mojang 官方清单拉取版本列表，支持原版下载、本地版本扫描与删除
- 安装 Forge / NeoForge / Fabric / Quilt / OptiFine；Forge 与 NeoForge 走启动器自带的 processors 流程，不需要调官方 installer
- 版本复制、导出 / 导入、收藏与置顶、自定义显示名与备注
- 版本隔离：开启后该版本拥有独立的存档、模组与配置目录
- 逐版本设置 Java 路径、内存、窗口尺寸 / 全屏、自动进服地址、启动前命令
- 启动前完整性校验（可关）、启动前自动备份存档、分阶段进度显示与中途取消
- 自动扫描系统 Java 并推荐合适的版本，缺失时可一键下载（含 JRE 镜像源切换）
- 进程资源监控、崩溃报告、启动历史

### 账号与皮肤

- 微软账号登录：设备码流程与浏览器流程都支持，令牌到期自动刷新
- 离线账号：按 MC 规范生成 v3 UUID（`MD5("OfflinePlayer:" + 用户名)`），不是随机数
- 外置登录：任意 Yggdrasil 服务端（LittleSkin 等），通过 authlib-injector 注入
- 多账号保存、切换、删除；正版与皮肤站账号有可配置的登录有效期
- 离线皮肤导入与分配、头像、3D 皮肤预览

### 模组与游戏资源

- 本地模组启用 / 禁用 / 删除，依赖校验与冲突提示
- 模组预设：把一套模组组合存下来，换版本时一键应用
- 模组更新检测与批量更新
- Modrinth 在线搜索、详情、下载并自动装依赖；填入 CurseForge API Key 后可用 CurseForge 源
- 中文关键词搜索自动转英文
- 整合包导入 / 导出（zip / mrpack），支持直接拖进窗口
- 资源包、光影包、数据包管理
- 存档管理：收藏、游玩次数、导入导出、备份与还原（可设置启动前自动备份和保留份数）
- 服务器列表（`servers.dat`）编辑

### 联机

- ZTY-Link：创建 / 加入房间、P2P 打洞、内置信令与中继、局域网 IP 展示、NAT 类型检测、TCP 隧道加密（房间码派生 AES-256-GCM）
- **仍在迭代**：打洞成功率受 NAT 类型与网络环境影响，暂不建议当生产级方案用
- 仓库自带两个可自建的服务：`relay-server`（UDP 信令 + TCP 中继）与 `zty-relay`（WebSocket 中继）

### 界面与工具

- 明暗主题、跟随系统、自定义背景图或背景视频
- 背景音乐播放器：MP3，随机 / 单曲 / 列表三种模式
- 悬浮工具箱：全局快捷键唤起，显示 FPS 与游玩计时，一键截图
- 下载悬浮窗：切到别的页面也能看到下载与安装进度
- 日志页：级别过滤、自动刷新、导出、清空
- 截图管理、内置 Minecraft Wiki 页面、离线帮助文档
- 回声洞：本地留言板，数据只存在本机
- AI 助手与崩溃日志分析：自带 OpenAI 兼容接口的客户端，地址 / Key / 模型名自己填，也可以完全不开
- 启动器自更新检查：填 `owner/repo` 后检查 GitHub Release
- 配置预设（均衡 / 高性能 / 省电）、导入导出、自动备份、一键重置

## 下载安装

到 [Releases](https://github.com/ZTYDev/ZTY/releases/latest) 下载：

| 包 | 说明 |
| --- | --- |
| `Zest.To.You_x.x.x_x64-setup.exe` | NSIS 安装包，装完能用系统级文件关联和卸载项 |
| `Zest.To.You_x.x.x_x64-portable.exe` | 便携版，解压即用，配置写在同级的 `ZTY` 目录 |

系统要求：Windows 10 / 11（64 位为主，32 位也可运行），WebView2 运行时（Win10 1803 之后一般已内置）。

程序产生的配置、版本、模组、日志、数据库都在可执行文件同级的 `ZTY` 目录，卸载启动器不会顺手删掉你的游戏数据。目录里每个子文件夹放什么、能不能删，见 [ZTY目录说明.md](ZTY目录说明.md)。

## 从源码构建

### 系统要求

| 依赖 | 版本 |
| --- | --- |
| Windows | 10 / 11（64 位） |
| Node.js | 18+，建议 20 LTS |
| Rust | stable，建议 1.75+ |
| Visual Studio Build Tools | 勾选「使用 C++ 的桌面开发」+ Windows SDK |
| WebView2 Runtime | Win10/11 通常已内置 |

### 步骤

```bash
git clone https://github.com/ZTYDev/ZTY.git
cd ZTY

# 根目录是聚合脚本层，ui/ 才是前端本体，两处都要装
npm install
npm install --prefix ui

# 开发模式（拉起完整 Tauri 应用）
npm run tauri:dev

# 只跑前端页面，不启 Tauri 外壳，浏览器开 http://localhost:5173
npm run dev

# 打包
npm run tauri:build
```

`npm run tauri:dev` 和 `tauri:build` 会先 `call msvc-env.bat` 初始化 MSVC 环境（查找 `vcvars64.bat`，必要时补 Windows SDK 的 LIB 路径），再进 `core` 执行 Tauri CLI。如果你在别的终端里已经配好 VC 环境，也可以直接：

```bash
cd core
cargo check        # 只做编译检查
cargo tauri dev
```

### 根目录脚本

Windows 上直接双击更省事：

| 脚本 | 作用 |
| --- | --- |
| `启动.bat` | 检查 Node / Rust / MSVC 环境后拉起 `tauri:dev` |
| `dev-ui.bat` | 只启前端开发服务器 |
| `test_compile.bat` | `cargo check`，失败时给出常见原因 |
| `build.bat` | 清 `ui/dist` → 构建前端 → `cargo tauri build` |
| `打包.ps1` | 交互式打包器：选编译线程数、正式 / 调试 / NSIS 便携模式、是否改版本号；需管理员权限 |
| `msvc-env.bat` | 被上面几个脚本 call，负责初始化 VC 环境与 SDK |

构建产物：

| 产物 | 路径 |
| --- | --- |
| 可执行文件 | `core/target/release/zest-to-you.exe` |
| 安装包 | `core/target/release/bundle/` |
| 前端静态文件 | `ui/dist/` |

## 技术栈

| 层次 | 用了什么 |
| --- | --- |
| 外壳 | Tauri 2（单可执行文件、系统 WebView、原生窗口与托盘） |
| 后端 | Rust 2021、tokio、reqwest、rusqlite（bundled）、serde、tracing、parking_lot、arc-swap |
| 前端 | Vue 3、TypeScript、Vite 5、Pinia、Vue Router（hash 模式） |
| UI | PrimeVue 3、PrimeFlex、PrimeIcons、Tailwind CSS 3、lucide-vue-next、motion-v |
| 3D 与图像 | skinview3d、three.js、deepslate（皮肤与结构预览） |
| 网络 | tokio-tungstenite、kcp、igd-next（UPnP）、aes-gcm / hmac / pbkdf2 / ed25519-dalek |
| 压缩 | zip、tar、flate2、zstd、fflate |

几个实现上的取舍，写在代码注释里了，看源码时能对上：

- 下载器带源冷却、限速、Range 探测与分片状态机，卡死的源会被踢进冷却期，不会拖死整条队列
- `windows` 系 crate 编译内存占用大，4 GB 机器上打包需要单线程 + 加大 rustc 栈（`打包.ps1` 已处理）
- 凭据用本机随机生成的主密钥加密（`master.key`），不依赖会变的机器指纹；旧指纹派生的老数据仍能解开
- 联机隧道复用已建立的 P2P 连接，MC 断开重连时不必重新打洞

## 目录结构

```
Zest To You/
├── core/                       # Rust + Tauri 后端
│   ├── src/
│   │   ├── auth/               # 微软设备码 / 浏览器登录、Yggdrasil、authlib-injector
│   │   ├── commands/           # 前端 invoke 的命令入口
│   │   ├── managers/           # 业务核心
│   │   │   ├── version_download/   # 版本与资源下载（源规划、分片、冷却）
│   │   │   ├── forge_installer/    # Forge / NeoForge processors 安装
│   │   │   ├── mod_platform/       # Modrinth / CurseForge
│   │   │   ├── netplay/            # ZTY-Link：打洞、信令、隧道、中继
│   │   │   ├── minecraft_launcher/ # 拼命令行、JVM 参数、进程管理
│   │   │   ├── process/            # 进程监控与资源采样
│   │   │   ├── blueprint/          # 蓝图（.litematic 等）解析
│   │   │   ├── mcp/                # 内置 AI 助手的 MCP 工具
│   │   │   └── database/           # 数据库与迁移
│   │   ├── models/             # 配置与数据模型
│   │   ├── seed_map/           # 种子地图与结构定位
│   │   └── utils/              # 日志、路径、加密、安全校验
│   ├── tauri.conf.json
│   └── tauri.conf.dev.json
├── ui/                         # Vue 3 前端
│   └── src/
│       ├── api/                # invoke 封装（含事件监听的安全封装）
│       ├── components/         # 主布局、启动器、悬浮窗、设置项
│       ├── composables/        # 主题、事件、重登、确认框等
│       ├── lab/                # 实验功能：旗帜设计、命令 / 合成表生成、种子地图、结构预览、皮肤编辑
│       ├── layouts/            # 三套界面外壳
│       ├── stores/             # Pinia
│       ├── views/              # 各页面
│       └── zty/                # ZTY 风格的一整套页面（与 views 并存）
├── relay-server/               # 可自建的 UDP 信令 + TCP 中继
├── zty-relay/                  # 可自建的 WebSocket 中继
├── scripts/                    # 构建辅助脚本
├── docs/screenshots/           # README 用截图
├── 打包.ps1                    # 交互式打包器
└── msvc-env.bat                # MSVC 环境初始化
```

## 常见问题

**`linker 'link.exe' not found`**

MSVC 环境没起来。装 Visual Studio Build Tools 并勾上「使用 C++ 的桌面开发」和 Windows SDK，然后用 `启动.bat` / `test_compile.bat` / `打包.ps1` 启动——它们会自动 call `msvc-env.bat` 去找 `vcvars64.bat`。

**链接阶段报 `LNK1181: cannot open input file 'user32.lib'`**

SDK 装了但没注册进 `LIB`。`msvc-env.bat` 会检查 `LIB` 里是否真有 `um\x64\user32.lib`，没有就用 `scripts\find-windows-sdk.ps1` 把 SDK 路径补进去；还是不行就去 VS Installer 里补装 Windows 10/11 SDK。

**5173 端口被占用**

`ui/vite.config.ts` 开了 `strictPort`，端口占了直接失败而不是换端口。先关掉占用它的进程；要改端口就得同时改 `ui/vite.config.ts` 的 `server.port` 和 `core/tauri.conf.json` 的 `build.devUrl`。

**4 GB 内存机器打包中断**

编译 `windows` 相关 crate 时峰值很高。用 `打包.ps1` 选 1 线程，它会设 `CARGO_BUILD_JOBS=1`、`RUST_MIN_STACK=16777216`。

**改完 `tauri.conf.json` 打包失败**

这文件必须是**无 BOM 的 UTF-8**。有些编辑器和 PowerShell 默认写法会带 BOM，Tauri 解析直接失败。`打包.ps1` 改版本号时已按无 BOM 写入。

**联机连不上**

打洞成功率看 NAT 类型。可以先试同一局域网直连，或用内置信令 / 中继；自建看 `relay-server` 和 `zty-relay` 里的说明。

**AI 助手用不了**

需要在设置里填 OpenAI 兼容接口的地址、Key 和模型名。不填就不影响其他功能。

## 参与贡献

欢迎 issue 和 PR。提之前请：

1. 先搜一遍现有 issue，避免重复；
2. Bug 报告带上启动器版本、系统版本、复现步骤，能附日志最好（日志页可以直接导出）；
3. PR 尽量小而聚焦，一个 PR 解决一件事，说明改了什么、为什么这么改。

代码风格跟着现有文件走：Rust 用 `cargo fmt`，前端保持现有的组合式写法与注释密度（注释解释「为什么」，不复述「做了什么」）。

## 安全与合规

- 启动器只读写自己的 `ZTY` 数据目录和用户指定的游戏目录，账号凭据本地加密存储，不上传任何服务器
- 不内置、不分发 Minecraft 本体与任何 Mojang 版权资源，所有游戏文件均由用户账号合法下载
- 内置 AI 助手是可选功能，请求发往你自己配置的接口，作者不经手数据
- 发现安全问题请不要开公开 issue，走 GitHub Security Advisory 或私下联系作者

本项目与 Mojang Studios、Microsoft 无任何隶属关系。Minecraft 是 Mojang Studios 的商标。

## 致谢

- [Tauri](https://tauri.app)、[Vue](https://vuejs.org)、[Tokio](https://tokio.rs) 及其生态
- [skinview3d](https://github.com/bs-community/skinview3d)、[deepslate](https://github.com/misode/deepslate) 提供皮肤与结构渲染
- [Modrinth](https://modrinth.com) 提供模组元数据接口
- BMCLAPI 等镜像源提供下载加速
- 以及所有提 issue、报 bug、帮忙测试联机的朋友

## 许可证

本项目采用 [MIT 许可证](LICENSE)。

你可以自由使用、修改、分发本项目的代码，包括商业用途，只需保留原始版权声明和许可证声明。软件按「现状」提供，不附带任何明示或暗示的担保。

```
Copyright (c) 2026 ZTY
```