<p align="center">
  <img src="src-tauri/icons/icon.png" width="112" alt="SpaceSweeper app icon" />
</p>

<h1 align="center">SpaceSweeper</h1>

<p align="center">macOS 磁盘空间发现与安全回收工具</p>

<p align="center">
  <a href="#中文">中文</a> · <a href="#english">English</a>
</p>

> 先看清，再决定。  
> 一个独立的 macOS 文件发现与安全回收工具。

> **最近更新：2026-12-24 · 当前版本：v0.3.0（本地构建）**

SpaceSweeper 是一个独立开发的原创 macOS 桌面工具，基于 **Tauri 2 + Rust + React/TypeScript**，核心目标：

1. 找到用户可能不再需要的文件；
2. 用透明、可逆的方式删除它们。
3. 用户需要能操作自己的电脑，删除合理的无用文件，拒绝收费捆绑提高门槛管理自己的电脑
4. 免费

它不做病毒查杀、恶意软件检测、性能优化、启动项管理，也不读取浏览器历史等隐私数据。

## 下载安装

最新本地构建：**v0.3.0**（Apple Silicon / arm64，仅本地构建，尚未重新发布安装包）

当前下载版本：**v0.2.0**（Apple Silicon / arm64）

| 安装包 | 说明 | 大小 |
| --- | --- | --- |
| [DMG 安装包](https://github.com/ldyTomorrow/SpaceSweeper/raw/main/downloads/SpaceSweeper_0.2.0_aarch64.dmg) | 打开后把 SpaceSweeper 拖入 Applications | 4.6 MB |
| [PKG 安装包](https://github.com/ldyTomorrow/SpaceSweeper/raw/main/downloads/SpaceSweeper_0.2.0_installer.pkg) | 双击安装到 Applications | 3.8 MB |

- 系统要求：macOS 12+，当前预构建包仅支持 Apple Silicon（arm64）；Intel Mac 请从源码构建。
- 当前为 ad-hoc 签名，未做 Developer ID 公证。首次打开若被 macOS 拦截，请右键选择「打开」。
- **注意**：`downloads/` 中的 0.2.0 安装包是安全修复前的构建；本次安全与体验改进尚未重新打包发布，需重新构建并更新下方校验值。
- 安装前请退出旧版本，并替换 Applications 中的 SpaceSweeper。
- 如果直链不可用，可进入 [`downloads/`](downloads/) 目录下载。
- 校验值：

<details>
<summary>SHA-256</summary>

```text
9df257c356c271286ce4257a4faf69cb247a3ba3bf7cfbd02e6b43958fda94b3  SpaceSweeper_0.2.0_aarch64.dmg
719de6a62a8c21e639199f0603336ad6be90e7e04069126bb70c768a909e7310  SpaceSweeper_0.2.0_installer.pkg
```

</details>

## 中文

### 项目定位

SpaceSweeper 的差异化不在“清理得多”，而在 **发现透明、删除可逆**：

- 每条结果都能展开查看完整路径、大小、修改时间与判定理由；
- 所有删除默认移入废纸篓，可在 Finder 中「放回原处」恢复；
- 不存在“一键静默清理全部结果”的入口；
- 需要用户确认的内容不会默认勾选。

### 当前功能

当前版本为 `0.3.0`（本地构建；公开下载安装包仍为 `0.2.0`），已完成 P0 闭环与 P1/P2/P3 功能：

| 模块 | 能力 |
| --- | --- |
| 磁盘总览 | 展示主目录所在卷容量、可用/已用空间、废纸篓占用与项数；低空间提示；可在确认后清空当前用户废纸篓 |
| 智能扫描 | 扫描应用缓存、日志、开发者缓存、包管理器缓存与临时文件（`$TMPDIR`）；流式推送、可取消；结果支持搜索与分类筛选，记住分组选择；手动调整勾选后新结果不再自动勾选 |
| 大文件 | 扫描 `~/Downloads`、`~/Desktop`、`~/Documents`、`~/Movies` 及会话级自定义目录；默认 ≥100 MB，Top N 可选 50/100/200 |
| 旧文件 | ≥100 MB 且 ≥365 天未修改，按“大小 × 陈旧天数”排序，Top N 可选 50/100/200 |
| 旧安装包 | `.dmg` / `.pkg` / `.zip`，≥50 MB 且 ≥180 天，Top N 可选 50/100/200 |
| 需确认区域 | 设备符号、Docker 数据、模拟器设备、模型缓存、iOS 备份以及沙盒容器（Containers / Group Containers）内的 `Caches` 目录；默认不勾选，逐项确认 |
| 空间分析 | 目录大小树图（可缩放）、逐层下钻、当前目录搜索；普通目录仅定位，可再生缓存目录可整体移入废纸篓，文件节点经白名单校验后可删除 |
| 自定义目录 | 原生目录选择器；主目录子目录与外接卷可做会话级删除授权，重启失效；大文件与重复文件页支持添加并记住自定义目录 |
| 重复文件 | 大小分组 → 4 KB 哈希 → 完整 BLAKE3；每组至少保留一份，可切换保留哪一份，可调最多展示分组；删除前后端复核 |
| 卸载器 | `/Applications`、`~/Applications` 应用发现；显示真实应用图标与中文应用名（英文名作为次要信息）；支持按大小/名称/修改时间排序与全部/可卸载/系统筛选；支持「仅清理残留」；Bundle ID 残留匹配；个人数据残留默认不勾选；运行中的应用拒绝卸载 |
| 安全删除 | 默认移入废纸篓；永久删除必须显式勾选并输入确认词；需确认档使用后端一次性票据；删除前再次执行白名单与版本库校验 |
| 清理记录 | 首页查看最近删除/清空审计记录（仅本地 `audit.log`，超过 1 MB 自动轮转） |
| 定位 | 在 Finder 中显示所选文件或目录 |
| 扫描控制 | 全局“正在扫描”提示与停止入口；缓存/需确认/大文件/空间分析/重复/应用扫描均可取消，取消后可查看已发现的部分结果 |
| 权限引导 | 未授予完全磁盘访问权限时展示引导，不静默失败 |

### 安全设计

删除安全是本项目的第一优先级，核心守卫位于 [`safety.rs`](src-tauri/src/safety.rs)：

- **白名单根目录**：只允许删除固定用户目录、缓存/日志白名单与会话级授权目录内的内容；
- **规范化路径**：先 `canonicalize` 再比较，防止父级符号链接逃逸；Git 工作树检查同样基于规范化后的路径；
- **拒绝危险路径**：`..`、符号链接、白名单根目录本身、`/System`、`/usr`、`/bin` 等系统路径全部拒绝；
- **版本库保护**：扫描阶段跳过包含 `.git` 的仓库根目录；删除阶段从命中根目录向上检查祖先 `.git`（不会越过白名单根源误伤全盘），仓库内文件即使被前端传入也会被拒绝；`DerivedData`、SwiftPM、Cargo 等可再生缓存根不把依赖自带的 `.git` 视为用户仓库；
- **iCloud 桌面与文稿**：识别指向 `~/Library/Mobile Documents/com~apple~CloudDocs/{Desktop,Documents}` 的符号链接并按真实目标纳入扫描与授权；其他符号链接仍拒绝；被跳过的根目录与原因会显示在扫描摘要中；
- **运行中应用保护**：直接以 Bundle ID 命名的缓存目录在对应 App 运行时跳过；卸载器同样拒绝卸载运行中的应用；
- **默认废纸篓**：`cleaner.rs` 在 macOS 上通过 `NSFileManager` 移入废纸篓；
- **永久删除 opt-in**：必须显式勾选并输入「永久删除」，后端使用 5 分钟有效、一次性、与路径清单绑定的令牌；
- **需确认区域**：默认不勾选，必须逐项选择并勾选风险确认；删除时后端签发与路径清单绑定的一次性确认票据；运行中的 Docker、Xcode、模拟器会被跳过；
- **清空废纸篓**：后端一次性票据 + 明确确认；只处理 `~/.Trash` 顶层普通文件与目录，符号链接跳过并列出原因；
- **会话级授权**：自定义目录/外接卷只允许主目录非 Library 子目录或 `/Volumes` 子目录，授权只存在当前进程，重启失效；
- **重复文件保留约束**：每组至少保留一份，删除前后端复核保留项存在、大小与完整哈希一致；可回收空间只统计当前展示且可勾选的副本；
- **卸载器边界**：只允许 `/Applications` 或 `~/Applications` 下的 `.app`；以 Info.plist 的真实 Bundle ID 为准，系统应用不提供删除入口；残留必须来自固定 Library 子目录并匹配 Bundle ID/应用名；「仅清理残留」只移入勾选的残留，不删除应用包；
- **WebView 加固**：`tauri.conf.json` 启用严格 CSP；capabilities 仅保留 `core:default`；
- **审计日志**：删除结果逐项写入 `~/Library/Logs/SpaceSweeper/audit.log`，超过 1 MB 自动轮转为 `audit.log.1`；首页可查看最近 50 条记录；
- **无遥测、无自动清理、无后台常驻扫描**。

「需确认」档路径（Xcode DeviceSupport、CoreSimulator Devices、Docker 数据、Ollama/HuggingFace 模型缓存、iOS 备份、Xcode Archives、HTTPStorages/WebKit 以及沙盒容器 `Caches` 目录）已通过智能扫描页的「需确认区域」开放。

### 架构

```mermaid
flowchart LR
  UI["React + TypeScript UI"] -->|"Tauri IPC / Channel"| CMD["Rust commands"]
  CMD --> SCAN["scanner/<br/>cache · large_files · analyze<br/>duplicates · uninstaller"]
  CMD --> SAFETY["safety.rs<br/>whitelist · git guard · app guard"]
  CMD --> CLEANER["cleaner.rs<br/>trash · audit · permanent token"]
  SCAN --> FS["macOS filesystem metadata"]
  CLEANER --> TRASH["Trash（可恢复）"]
  CLEANER --> LOG["audit.log"]
```

技术栈：

- Tauri 2、Rust、Rayon、WalkDir、Trash
- React 18、TypeScript、Vite
- Tauri Channel 流式扫描进度
- 原生 macOS 废纸篓 API、TCC/FDA 检测

### 项目结构

```text
.
├── src/                       # React 界面
│   ├── components/            # 侧边栏、结果列表、确认框、需确认面板、树图、磁盘总览、清理记录、图标
│   ├── pages/                 # 智能扫描、空间分析、大文件、重复文件、卸载器
│   ├── hooks/                 # 空间分析、重复文件、应用扫描 hook
│   ├── lib/                   # 格式化、树图布局、选择逻辑、设置持久化与前端单测
│   ├── types.ts               # 前后端共享类型
│   └── App.tsx                # App Shell 与页面切换
├── src-tauri/
│   ├── src/
│   │   ├── safety.rs          # 路径白名单、版本库、应用包与残留守卫
│   │   ├── cleaner.rs         # 废纸篓、清空废纸篓、审计日志与轮转、确认令牌
│   │   ├── disk.rs            # 磁盘容量与废纸篓占用读取
│   │   ├── scan_manager.rs    # 扫描任务注册与取消
│   │   ├── permissions.rs     # 完全磁盘访问权限检测
│   │   ├── fs_util.rs         # 磁盘占用计算（支持取消）
│   │   ├── scanner/
│   │   │   ├── cache.rs       # 缓存/日志/开发者/包管理器缓存/临时文件
│   │   │   ├── large_files.rs # 大文件/旧文件/旧安装包
│   │   │   ├── analyze.rs     # 空间分析树
│   │   │   ├── duplicates.rs  # 重复文件检测与删除复核
│   │   │   ├── uninstaller.rs # 应用发现、残留匹配与卸载
│   │   │   └── rules.rs       # 共享扫描过滤规则
│   │   └── main.rs            # Tauri 命令入口
│   ├── capabilities/          # Tauri 权限能力
│   ├── icons/                 # 应用图标
│   ├── Cargo.toml
│   └── tauri.conf.json
├── .github/workflows/ci.yml   # GitHub Actions：前端测试/构建 + Rust 格式/Clippy/测试
├── PROJECT_BACKLOG.md         # 长任务节点与验收标准
├── package.json
└── vite.config.ts
```

### 快速开始

环境要求：

- macOS 12+
- Node.js 20+
- Rust stable
- Xcode Command Line Tools（本项目已在仅安装 CLT 的环境完成构建和打包）

```bash
# 安装前端依赖
npm install

# 开发模式
npm run tauri dev

# 前端类型检查与构建
npm run build

# 前端单元测试（Vitest）
npm test

# Rust 单元测试、格式与 Clippy
cd src-tauri && cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings

# 构建 macOS App 与 DMG
npm run tauri build
```

构建产物：

```text
src-tauri/target/release/bundle/macos/SpaceSweeper.app
src-tauri/target/release/bundle/dmg/SpaceSweeper_0.3.0_aarch64.dmg
```

如果所在网络访问 crates.io 较慢，可以自行配置 Cargo 镜像。项目中的 `src-tauri/.cargo/` 已被 `.gitignore` 忽略，不会把个人镜像配置提交到仓库。

### 使用方式

1. 打开 SpaceSweeper，首页磁盘总览可查看容量、可用空间与废纸篓占用；
2. 在侧边栏选择智能扫描、空间分析、大文件、重复文件或卸载器；
3. 查看完整路径、大小和判定理由，取消勾选不想删除的条目；
4. 点击「移入废纸篓」并确认；需要不可恢复删除时，在确认框中显式勾选并输入「永久删除」；
5. 确认无误后，在首页磁盘总览点击「清空废纸篓」真正释放空间（永久删除，需再次确认）；
6. 首页「清理记录」可查看最近 50 条本地审计记录。

自定义目录或外接卷只在当前会话内授权删除；关闭并重新打开应用后需要重新选择。

完全磁盘访问权限不是默认用户目录扫描的必需项；授予后可以扫描更多受 TCC 保护的目录。授权后建议重启 App。

### 已知限制

- 当前预构建产物为 Apple Silicon `arm64`，源码可在 Intel Mac 上重新构建；`downloads/` 中的 0.2.0 安装包尚未包含本次安全修复与体验改进；
- 大文件/旧文件/旧安装包 Top N 可选 50/100/200；重复文件最多展示 50/200/500 组，每组展示前 50 个；
- 空间分析默认展开 4 层、每层 18 个子项；更深的目录需要单独重新分析；
- 仅可再生缓存目录（白名单内的缓存子树）在空间分析中可整体移入废纸篓，其余目录仍只能定位或进入后选择文件；
- 未覆盖 APFS 本地快照、系统级 `/Library/Caches`、iOS Device Logs 等区域；
- 开启 iCloud「桌面与文稿」时，桌面/文稿通过受控符号链接扫描；其他被跳过的根目录会在扫描摘要中列出原因；
- 旧文件年龄基于修改时间；macOS APFS 的访问时间不可靠，因此不依赖 atime；
- 卸载器只处理 `.app` 应用包，不处理 PKG 安装脚本、系统扩展、守护进程与系统应用；
- 会话级授权目录在重启应用后失效；
- 当前构建为 ad-hoc 签名，未做 Developer ID 公证；分发给其他用户前需要正式签名和公证。

### 版本记录

| 版本 | 日期 | 主要更新 |
| --- | --- | --- |
| **v0.3.0** | 2026-12-24 | 安全审查修复（删除边界、确认票据、Git 守卫、审计轮转、CSP）；磁盘总览与清空废纸篓、清理记录；扫描治理与覆盖扩展；卸载器支持中文名、真实图标、排序筛选与仅清理残留 |
| v0.2.0 | 2026-11-13 | P0 闭环与 P1/P2/P3 功能，发布 DMG / PKG 安装包 |
| v0.1.0 | 2026-11-12 | 首个可用版本 |

### Roadmap

- **发布**：Developer ID 签名、`notarytool` 公证、通用二进制（`x86_64-apple-darwin`）构建，并重新生成安装包与校验值；
- **体验**：清理历史趋势、APFS 本地快照展示、系统级缓存只读浏览；
- **工程**：在 GitHub Actions 中增加签名/公证的发布流程（需要仓库 Secrets 与 Apple 开发者证书）。

### 参与贡献

请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。所有涉及删除、路径校验、权限处理的改动都必须补充测试，并遵守现有的安全不变量。

### 安全

请阅读 [SECURITY.md](SECURITY.md)。不要在公开 Issue 中披露可被利用的路径逃逸、越权删除或权限绕过问题。

### 许可证

[Apache License 2.0](LICENSE) © 2026 Dingyuan Liu

### 免责声明

本工具会移动文件到废纸篓。尽管内置了多层安全守卫，仍建议先在测试目录验证，再处理真实数据。作者不对使用本工具造成的数据丢失承担责任。

---

## English

SpaceSweeper is a macOS disk space discovery and safe reclamation tool built with **Tauri 2, Rust and React**. It focuses on transparency and reversibility rather than aggressive one-click cleaning:

- Every result exposes its full path, size and rationale.
- Deletions go to the macOS Trash by default and can be restored with “Put Back”.
- Git worktrees, symlinks, system paths and the scan roots themselves are rejected by the backend.
- No malware scanning, performance tuning, startup-item management, telemetry or background scanning.

**Latest update: 2026-12-24 · v0.3.0 (local build).** The current build includes a disk overview with in-app Trash emptying, grouped cache/log/developer/package-manager/temp scanning with search and category filters, large/old file discovery with session-scoped custom roots, a zoomable and searchable space treemap where regenerable cache directories can be removed, three-stage duplicate detection with a switchable retained copy, and an uninstaller with Chinese app names, real app icons, sorting/filtering, residual-only cleanup, Bundle ID residual matching and running-app protection. Permanent deletion is opt-in and requires typed confirmation. A local audit log (with 1 MB rotation) can be viewed from the home page.

Prebuilt Apple Silicon installers in the download section above and in [`downloads/`](downloads/) are still **v0.2.0** (ad-hoc signed, not notarized, built before the latest safety and UX fixes) and have not yet been repackaged for v0.3.0.

Licensed under the [Apache License 2.0](LICENSE).
