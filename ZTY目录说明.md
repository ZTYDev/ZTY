# ZTY 文件夹说明

`ZTY` 是 Zest To You 启动器的**数据目录**，位置与启动器可执行文件同级（即 `启动器.exe` 所在目录下的 `ZTY`）。
启动器产生的配置、版本、模组、日志、数据库、Java 运行时等全部保存在这里，删除整个 `ZTY` 相当于把启动器恢复出厂设置。

> 如果你的启动器装在 `D:\ZTY启动器\Zest To You.exe`，那么本文中的 `ZTY\...` 就对应 `D:\ZTY启动器\ZTY\...`。

---

## 一、总览目录树

```
ZTY/
├─ config/                    启动器配置
│  ├─ config.toml             主配置文件（设置页所有选项最终写在这里）
│  ├─ config-stats.json       配置统计信息
│  └─ backups/                自动配置备份（最多保留 10 份）
├─ .minecraft/                默认游戏目录（配置中的 gameDirectory）
│  ├─ versions/               已安装的游戏版本
│  │  └─ <版本ID>/
│  │     ├─ <版本ID>.json     版本清单（启动器/游戏据此构建 classpath）
│  │     ├─ <版本ID>.jar      客户端主程序
│  │     ├─ .zty-complete     下载完成标记（缺失说明是下载中断的残留）
│  │     └─ natives/          解压出来的本地库（DLL/SO）
│  ├─ libraries/              依赖库（Mojang/Forge/NeoForge/Fabric 等）
│  ├─ assets/                 游戏资源（皮肤、音效、语言包等）
│  │  ├─ indexes/             资源索引
│  │  └─ objects/             按 SHA1 存放的资源对象
│  ├─ mods/                   全局模组（未开启版本隔离的版本读取这里）
│  ├─ saves/                  游戏存档
│  ├─ resourcepacks/          资源包
│  ├─ screenshots/            游戏内截图
│  └─ options.txt             游戏本体设置（语言、按键等）
├─ instances/                 版本隔离数据目录（每个版本一个独立子文件夹）
│  └─ <版本ID>/               仅开启“版本隔离”的版本使用
│     ├─ mods/                该版本独立的模组
│     ├─ saves/               该版本独立的存档
│     └─ ...                  该版本独立的配置/资源包/日志等
├─ versions/                  旧版隔离数据目录（启动时自动迁移到 instances/）
├─ java/                      启动器自动下载的 Java 运行时
├─ downloads/                 下载过程中的临时安装包
├─ cache/                     各类缓存（可安全删除）
│  ├─ installers/             Forge/NeoForge 安装器与补丁产物记录
│  ├─ mod_icons/              模组图标缓存
│  └─ resourcepack_icons/     资源包图标缓存
├─ logs/                      日志
│  ├─ zest-to-you.log.*       启动器运行日志（按日期滚动）
│  └─ game_*.log              每次启动游戏的完整日志
├─ temp/                      临时文件（可安全删除）
├─ screenshots/               悬浮工具箱截图
├─ offline_skins/             离线皮肤文件
├─ migration_backups/         数据库升级前的自动备份
├─ zty_launcher.db            SQLite 数据库（核心数据）
├─ zty_launcher.db-wal        SQLite 预写日志（自动生成）
├─ zty_launcher.db-shm        SQLite 共享内存文件（自动生成）
├─ master.salt                数据库敏感字段加密用的主盐值
├─ master.key                 本地主密钥（加密账号令牌、FRP 配置、API Key 等）
├─ accounts.json              本地账号列表（令牌字段为加密存储）
├─ yggdrasil_accounts.json    第三方皮肤站账号
├─ yggdrasil_accounts.lock    第三方皮肤站账号文件的进程锁
└─ mods/                      旧版全局模组目录（启动时会自动迁移到 .minecraft/mods）
```

---

## 二、每个文件/文件夹对应启动器的哪个功能

| 路径 | 含义 | 启动器中的对应功能 |
| --- | --- | --- |
| `config/config.toml` | 启动器全部配置 | 「设置」页的所有选项 |
| `config/backups/` | 配置自动备份 | 设置页的配置备份/恢复 |
| `.minecraft/` | 游戏根目录（`gameDirectory`） | 启动游戏时作为 `--gameDir` |
| `.minecraft/versions/<ID>/` | 单个已安装版本 | 「版本」页的版本卡片 |
| `<ID>.json` | 版本清单（含 `inheritsFrom`、libraries、启动参数） | 下载、启动、加载器继承 |
| `<ID>.jar` | 客户端主程序 | 启动游戏、完整性校验 |
| `.zty-complete` | 下载/安装完整结束的标记 | 启动时扫描判断“是否真的装好了” |
| `versions/<ID>/natives/` | 解压后的本地库 | 启动时 `-Djava.library.path` |
| `.minecraft/libraries/` | 全部依赖库 | 启动 classpath、加载器补丁 |
| `.minecraft/assets/` | 游戏资源 | 启动 `--assetsDir` / `--assetIndex` |
| `.minecraft/mods/` | **全局**模组目录 | 「模组」页（未隔离版本共用） |
| `instances/<ID>/mods/` | **隔离版本**的模组目录 | 该版本「版本设置」中的已安装模组 |
| `.minecraft/saves/` | 全局存档 | 「模组」页的世界存档管理 |
| `.minecraft/resourcepacks/` | 资源包 | 资源包管理 |
| `.minecraft/screenshots/` | 游戏截图 | 游戏内截图目录 |
| `java/` | 启动器下载的 Java | 启动游戏时按版本自动匹配 Java |
| `downloads/` | 下载临时文件 | Java / 版本下载过程 |
| `cache/installers/` | 加载器安装器缓存 | Forge/NeoForge 补丁安装、`client.jar` 复用 |
| `cache/mod_icons/` | 模组图标缓存 | 模组列表图标 |
| `logs/` | 启动器与游戏日志 | 崩溃分析、AI 崩溃排查、日志页 |
| `screenshots/` | 悬浮工具箱截图 | `Ctrl+Shift+S` 截图 |
| `offline_skins/` | 离线皮肤 | 「账号」页离线皮肤 |
| `migration_backups/` | 数据库升级备份 | 数据库版本迁移 |
| `zty_launcher.db` | 数据库 | 版本、账号、模组、设置、启动历史 |
| `master.salt` | 加密主盐值 | 加密保存微软/皮肤站令牌 |
| `master.key` | 本地主密钥 | 加解密账号令牌、FRP token、CurseForge/GitHub API Key |
| `accounts.json` / `yggdrasil_accounts.json` | 账号数据 | 管理页账号登录状态 |
| `mods/`（旧版） | 旧版全局模组 | 启动时自动迁移到 `.minecraft/mods`，之后可删除 |

---

## 三、版本隔离与模组目录规则

启动器有两种版本数据模式：

1. **未开启版本隔离（默认）**
   - 游戏目录固定为 `.minecraft/`。
   - 存档、模组、配置所有版本共享。
   - 模组统一放在 `.minecraft/mods/`，数据库里实例 ID 记为 `global`。

2. **开启版本隔离（新下载版本默认开启）**
   - 该版本以 `ZTY/instances/<版本ID>/` 作为游戏数据目录。
   - 存档、模组、配置等与其他版本完全隔离，互不影响。
   - 该版本的模组放在 `ZTY/instances/<版本ID>/mods/`。
   - 旧版本的 `ZTY/versions/<版本ID>/` 会在启动器启动或访问该实例时自动迁移过来。

因此：
- 在「模组」页安装模组时，如果当前选中的版本**没有开启隔离**，文件会写入 `.minecraft/mods/`；如果开启了隔离，则写入 `instances/<版本ID>/mods/`。
- 删除一个版本时，启动器会同时删除 `.minecraft/versions/<ID>/`、`ZTY/instances/<ID>/`（隔离数据）以及数据库里该实例的模组记录，避免重装同一版本后“继承旧模组”。

---

## 四、可以安全删除的内容

| 路径 | 说明 |
| --- | --- |
| `cache/` | 缓存，删除后会自动重建（首次加载会稍慢） |
| `temp/` | 临时文件 |
| `downloads/` | 下载临时包 |
| `logs/` | 历史日志（删除不影响功能） |
| `mods/`（根目录旧版目录） | 迁移后为空，可删 |
| `.minecraft/versions/<ID>/.zty-complete` | 不建议单独删除（会被判定为未安装完整） |

**不要删除：**
- `zty_launcher.db`：删了会丢失版本记录、账号、模组与设置。
- `master.salt`：删了会导致已保存的账号令牌无法解密，需要重新登录。
- `master.key`：删了会导致已保存的账号令牌、FRP token、CurseForge/GitHub API Key 全部无法解密，需要重新登录并重新填写这些密钥。
- `config/config.toml`：删了会恢复默认设置。

---

## 五、常见问题

- **启动器里的版本和文件夹对不上？** 启动器每次启动、刷新版本页/模组页时都会重新扫描磁盘：
  - 磁盘上存在且完整的版本会被显示；
  - 数据库里有记录但磁盘上已不存在（或下载不完整）的版本会被自动清理；
  - 模组文件夹里的 JAR 会被自动登记到模组列表，文件被删除的记录会自动清理。
- **下载中断后想重新下载？** 直接重新下载即可；残留的不完整目录不会出现在版本列表里。
- **移动了启动器文件夹？** 只要整个 `ZTY` 文件夹跟着 `exe` 一起移动即可，数据库和账号会自动兼容。
