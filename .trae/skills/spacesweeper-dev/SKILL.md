---
name: spacesweeper-dev
description: Guides SpaceSweeper development with file routing, safety rules, tests and release steps. Use for changes, debugging, packaging or review in this repo. Not for unrelated projects.
---

# SpaceSweeper 开发指南

## 使用方式

- 开始任务先读本文件，不要通读整个仓库。
- 按「任务路由」只读必要文件；先用 `git grep` / Grep 定位符号，再定向 Read。
- 大改动完成后按「Skill 更新协议」更新本文件。
- 本文件面向开发者与 AI 代理；用户文档看 `README.md`，安全报告看 `SECURITY.md`。

## 项目基线

- 产品：独立开发的 macOS 磁盘空间发现与安全回收工具。
- 技术栈：Tauri 2 + Rust + React 18 + TypeScript + Vite。
- 版本：`0.3.0`（本地构建；公开下载安装包仍为 `0.2.0`），P0 + P1/P2/P3 功能已完成；2026-12-24 完成设计审查修复（P0 安全边界、P1 磁盘闭环/覆盖/列表/空间分析、P2 CI/审计轮转/CSP）与卸载器升级（中文名、真实图标、排序筛选、仅清理残留），已重新构建本地 `.app` 并替换 `/Applications/SpaceSweeper.app`，尚未重新打包发布下载安装包。
- 分支：`dev` 日常开发；`main` 保持稳定/可发布。
- 远程：`git@github.com:ldyTomorrow/SpaceSweeper.git`。
- 许可证：Apache-2.0。
- P0 基线提交：`b8bfcc0`；0.2.0 已合并到 `main`（`d6e9f6a`），发布安装包提交以 `git log` 为准；审查修复基于 `5b8878c`，尚未提交。
- 非目标：病毒查杀、恶意软件检测、性能优化、启动项管理、隐私数据清理、自动清理、遥测、第三方清理软件对比。

## 架构速览

```text
React UI
  └─ Tauri IPC / Channel
       └─ Rust commands (main.rs)
            ├─ scanner/cache.rs        缓存/日志/开发者/包管理器/临时文件 + 需确认区域流式扫描
            ├─ scanner/large_files.rs  大文件/旧文件/旧安装包 Top N
            ├─ scanner/analyze.rs      空间分析目录树（顶层并行）
            ├─ scanner/duplicates.rs   重复文件三段式检测与删除复核
            ├─ scanner/uninstaller.rs  应用发现、残留匹配与卸载
            ├─ scanner/rules.rs        共享扫描过滤规则与 iCloud 根解析
            ├─ scan_manager.rs         扫描任务注册与取消（覆盖所有扫描）
            ├─ safety.rs               路径白名单、可再生缓存判定、应用包与残留守卫
            ├─ cleaner.rs              废纸篓、清空废纸篓、审计轮转、确认令牌
            ├─ disk.rs                 磁盘容量与废纸篓占用
            └─ permissions.rs          FDA 检测
```

关键行为：

- 缓存扫描：逐条 Channel 推送，前端实时渲染；支持 app/logs/developer/packages/temp 五组；需确认区域包含沙盒容器 `Caches`、Xcode Archives、HTTPStorages/WebKit 等。
- 大文件/重复文件/应用扫描：进度流式推送，结果在结束时返回；重复文件在结束时返回分组。
- 空间分析：顶层目录并行、进度流式推送，命令返回树；普通目录不可删除，可再生缓存目录可整删（白名单内），文件节点由白名单决定；支持搜索与树图缩放。
- 首页展示磁盘总览（可确认清空废纸篓）与最近清理记录（`recent_audit_entries`）。
- `SafetyPolicy` 是删除权限的最终裁决者，前端过滤不能替代后端校验。
- `App.tsx` 用 `.page-slot` 保持页面挂载，切换侧边栏时扫描状态不丢失；顶部全局扫描条轮询 `active_scan` 并调用 `cancel_all_scans`。

## 关键文件索引

| 路径 | 作用 | 何时读取 |
| --- | --- | --- |
| `src/App.tsx` | App Shell、侧边栏页面切换、FDA 状态 | 改导航、全局壳层、页面挂载方式 |
| `src/components/Sidebar.tsx` | 五个模块入口 | 改导航结构、模块入口 |
| `src/pages/SmartScanPage.tsx` | 缓存分组扫描、需确认面板、删除确认 | 改缓存扫描 UI/流程 |
| `src/pages/BigFilesPage.tsx` | 大文件/旧文件/旧安装包页面 | 改扫描选项、Tabs、删除流程 |
| `src/pages/SpaceAnalysisPage.tsx` | 空间分析树图、面包屑、自定义目录 | 改树图、下钻、文件删除 |
| `src/pages/DuplicatesPage.tsx` | 重复文件分组、保留项、删除 | 改重复文件 UI/删除 |
| `src/pages/UninstallerPage.tsx` | 应用列表、残留选择、卸载 | 改应用/残留 UI |
| `src/hooks/useLargeFilesScan.ts` | 大文件扫描 Channel、进度、取消、结果状态 | 改大文件前端状态 |
| `src/hooks/useSpaceAnalysis.ts` | 空间分析 Channel、树、授权、裁剪 | 改空间分析状态 |
| `src/hooks/useDuplicateScan.ts` | 重复文件扫描与删除后状态 | 改重复文件状态 |
| `src/hooks/useAppScan.ts` | 应用扫描 Channel 与取消 | 改应用扫描状态 |
| `src/components/ScanResultList.tsx` | 缓存/需确认结果列表 | 改缓存行、勾选、展开 |
| `src/components/AttentionPanel.tsx` | 需确认区域独立扫描与删除 | 改 ask 档流程 |
| `src/components/SpaceTreemap.tsx` | 空间树图 SVG 渲染与缩放 | 改树图交互/配色 |
| `src/components/LargeFileList.tsx` | 大文件结果列表与 Finder 定位入口 | 改文件行、详情、定位 |
| `src/components/DeleteConfirmDialog.tsx` | 统一删除确认、永久删除、风险确认 | 改删除文案或确认流程 |
| `src/components/FdaNotice.tsx` | FDA 未授权引导 | 改权限引导 |
| `src/components/DiskOverviewCard.tsx` | 磁盘总览、清空废纸篓 | 改磁盘信息/废纸篓流程 |
| `src/components/AuditLogPanel.tsx` | 最近清理记录查看 | 改审计日志展示 |
| `src/components/CustomRootPicker.tsx` | 大文件/重复文件自定义目录选择与授权 | 改自定义目录 UI |
| `src/types.ts` | 前后端事件与数据模型 | 新增扫描事件、字段 |
| `src/lib/format.ts` | 字节/日期/年龄/路径格式化 | 展示格式改动 |
| `src/lib/treemap.ts` | 二分树图布局 | 树图算法改动 |
| `src/lib/persist.ts` | 界面设置 localStorage 持久化（带校验回退） | 改设置持久化 |
| `src/lib/selection.ts` | 勾选、保留项切换、重复删除分组、列表筛选纯函数 | 改选择逻辑（需同步单测） |
| `src/lib/app-list.ts` | 应用列表搜索、可卸载/系统筛选、大小/名称/修改时间排序 | 改卸载器列表排序筛选 |
| `src/lib/__tests__/` | Vitest 前端单测（30 项） | 新增纯函数测试 |
| `src/styles.css` | 全部布局与组件样式 | UI/响应式改动 |
| `src-tauri/src/main.rs` | Tauri 命令注册、AppState、会话策略 | 新增命令、命令参数 |
| `src-tauri/src/safety.rs` | 白名单、路径规范化、Git/应用/残留守卫、可再生根、iCloud 根解析、测试 | 任何删除/路径规则改动 |
| `src-tauri/src/cleaner.rs` | 废纸篓、清空废纸篓、审计与轮转、运行中应用保护、各类确认令牌 | 删除执行、报告、审计 |
| `src-tauri/src/disk.rs` | 磁盘容量与废纸篓占用读取 | 磁盘总览 |
| `src-tauri/src/scan_manager.rs` | 扫描任务注册与取消令牌 | 新增长耗时扫描 |
| `src-tauri/src/fs_util.rs` | 磁盘占用计算（支持取消令牌） | 文件大小/宿主资源 |
| `src-tauri/src/scanner/cache.rs` | 缓存分组/需确认区域扫描与事件 | 缓存路径/流式协议 |
| `src-tauri/src/scanner/large_files.rs` | 大文件/旧文件/旧安装包扫描 | 文件发现算法、Top N、过滤 |
| `src-tauri/src/scanner/analyze.rs` | 空间分析递归聚合与树 | 目录聚合、深度/子项上限 |
| `src-tauri/src/scanner/duplicates.rs` | 重复检测、保留项与删除复核 | 哈希流水线、保留约束 |
| `src-tauri/src/scanner/uninstaller.rs` | 应用发现、Info.plist、中文名、图标、残留、卸载/仅清理残留 | 应用/残留规则、图标与卸载 |
| `src-tauri/src/scanner/rules.rs` | 共享跳过/包/构建目录规则 | 扫描过滤一致性 |
| `src-tauri/src/scanner/mod.rs` | 扫描器模块导出 | 新增扫描器 |
| `src-tauri/src/permissions.rs` | 完全磁盘访问检测 | 权限逻辑 |
| `src-tauri/src/main.rs` + `Cargo.toml` | Tauri 启动与依赖 | 新依赖、命令注册 |
| `src-tauri/tauri.conf.json` | 窗口、构建、签名配置 | 打包、窗口、应用标识 |
| `package.json` / `vite.config.ts` | 前端依赖与构建 | 前端依赖、构建配置 |
| `README.md` / `CONTRIBUTING.md` / `SECURITY.md` | 用户与贡献者文档 | 行为、安全、发布说明变化 |
| `downloads/` | 供人直接下载的 DMG/PKG 安装包 | 更新安装包、下载链接或校验值 |
| `LICENSE` | Apache-2.0 | 许可证相关 |

默认不要读取：

- `node_modules/`、`dist/`、`release/`
- `downloads/` 下的二进制安装包（只列出文件名/校验值，不读取内容）
- `src-tauri/target/`、`src-tauri/gen/`、`src-tauri/.cargo/`
- `package-lock.json`、`src-tauri/Cargo.lock`（除非排查依赖版本/锁定问题）
- `src-tauri/icons/` 下生成的各尺寸图标
- `.git/` 内部对象

## 任务路由

| 任务类型 | 优先读取 |
| --- | --- |
| 缓存扫描/安全档 | `scanner/cache.rs`、`SmartScanPage.tsx`、`AttentionPanel.tsx`、`ScanResultList.tsx`、`DiskOverviewCard.tsx`、`AuditLogPanel.tsx`、`types.ts`、`main.rs` |
| 大文件/旧文件/旧安装包 | `scanner/large_files.rs`、`BigFilesPage.tsx`、`LargeFileList.tsx`、`CustomRootPicker.tsx`、`useLargeFilesScan.ts`、`types.ts`、`scan_manager.rs`、`main.rs` |
| 空间分析/自定义目录 | `scanner/analyze.rs`、`SpaceAnalysisPage.tsx`、`SpaceTreemap.tsx`、`useSpaceAnalysis.ts`、`safety.rs`、`main.rs` |
| 重复文件 | `scanner/duplicates.rs`、`DuplicatesPage.tsx`、`CustomRootPicker.tsx`、`useDuplicateScan.ts`、`types.ts`、`cleaner.rs`、`main.rs` |
| 卸载器 | `scanner/uninstaller.rs`、`UninstallerPage.tsx`、`useAppScan.ts`、`safety.rs`、`cleaner.rs`、`main.rs` |
| 删除/路径安全 | `safety.rs`、`cleaner.rs`、`main.rs` 及同文件测试；必要时 `SECURITY.md` |
| 磁盘总览/废纸篓/审计日志 | `disk.rs`、`DiskOverviewCard.tsx`、`AuditLogPanel.tsx`、`cleaner.rs`、`main.rs` |
| 侧边栏/页面导航 | `App.tsx`、`Sidebar.tsx`、对应 `pages/*`、`styles.css` |
| FDA/权限引导 | `permissions.rs`、`FdaNotice.tsx`、`App.tsx` |
| 新增扫描器 | `scanner/mod.rs`、最接近的现有扫描器、`scan_manager.rs`、`main.rs`、`types.ts` |
| 前端测试 | `src/lib/selection.ts`、`src/lib/persist.ts`、`src/lib/__tests__/`、`vite.config.ts`、`package.json` |
| 打包/发布 | `.github/workflows/ci.yml`、`package.json`、`tauri.conf.json`、`Cargo.toml`、README「下载安装」、`downloads/` |
| 文档/许可证 | `README.md`、`CONTRIBUTING.md`、`SECURITY.md`、`LICENSE`、`PROJECT_BACKLOG.md`、`package.json`、`Cargo.toml` |

读取测试：Rust 单测在对应 `.rs` 文件的 `#[cfg(test)]` 模块；先用 `git grep "#[cfg(test)]"` 或符号名定位，不要整文件通读。

## 安全不变量

1. 所有删除路径必须经过 `SafetyPolicy` 二次校验；不能只靠前端勾选。
2. 默认移入废纸篓；永久删除必须显式勾选并输入「永久删除」，后端一次性令牌与路径清单绑定；需确认（ask）档与清空废纸篓也必须使用后端一次性令牌。
3. 拒绝白名单根目录本身、系统路径、`..`、符号链接目标和非白名单路径；唯一例外是 `~/Desktop`、`~/Documents` 指向 iCloud `com~apple~CloudDocs/{Desktop,Documents}` 的受控符号链接。
4. 发现阶段跳过版本库根、隐藏目录、应用包、照片库和常见构建目录；被跳过的根与原因通过 `skippedRoots` 返回。
5. 删除文件前从规范化路径向上检查祖先目录是否为 Git 工作树，且不越过命中的白名单根；删除目录前递归检查 `.git`；可再生缓存根（DerivedData、CoreSimulator/Caches、包管理器缓存、沙盒容器 Caches）豁免 `.git` 检查。
6. 需确认区域默认不勾选；删除时必须逐项选择并勾选风险确认。
7. 自定义目录授权只允许主目录非 Library 子目录或 `/Volumes` 子目录，且只存在当前进程。
8. 重复文件每组至少保留一份；删除前后端复核保留项存在、大小与完整哈希一致；可回收空间只统计当前展示可勾选的副本。
9. 卸载器只允许 `/Applications` 与 `~/Applications` 下的 `.app`；以 Info.plist 真实 Bundle ID 为准；系统应用拒绝；运行中的应用拒绝卸载。
10. 应用残留只允许固定 Library 子目录的直接子项，并匹配 Bundle ID 或应用名。
11. 清空废纸篓只处理 `~/.Trash` 顶层普通文件与目录，符号链接跳过并记录原因；审计日志超过 1 MB 轮转为 `audit.log.1`。
12. 不添加自动清理、后台常驻扫描、遥测、订阅弹窗或第三方工具对比文案。
13. 任何新增路径规则都必须补拒绝用例，并在临时目录测试，不使用真实用户数据。

## 常用命令

```bash
npm install
npm run tauri dev
npm run build
npm test
cd src-tauri && cargo test
cd src-tauri && cargo fmt --check
cd src-tauri && cargo clippy --all-targets -- -D warnings
npm run tauri build
```

- `cargo test` 当前基线为 83 项通过；`npm test` 为 30 项通过（Vitest，4 个测试文件）。
- `npm run tauri build` 生成 `.app` 与 DMG；当前仍为 ad-hoc 签名、仅 arm64，未公证。
- 本机无有效 Developer ID 签名身份，且 Homebrew Rust 未安装 `x86_64-apple-darwin` 标准库 target；通用构建与公证需外部证书/工具链补齐后执行。
- `downloads/` 中的 0.2.0 安装包尚未包含 2026-12-24 的安全与体验修复；重新打包后需更新文件名、大小与 SHA-256。
- `src-tauri/.cargo/config.toml` 是本地镜像配置，已被忽略；不要提交。
- `release/` 是本地产物目录，不进入 Git；直接下载的安装包只提交到 `downloads/`。

### 发布安装包

1. 在最新 `dev` 上运行 `npm run tauri build`；
2. 从已签名 `.app` 生成 PKG（`pkgbuild`）；
3. 把 DMG/PKG 以版本号命名复制到 `downloads/`；
4. 更新 README 顶部「下载安装」的文件名、大小、SHA-256；
5. 运行 `shasum -a 256 downloads/*` 并核对链接；
6. 提交到 `dev`，合并到 `main` 后推送。

## Git 与协作

- 开发在 `dev`：`git switch dev` → 修改 → 测试 → commit → `git push`。
- `main` 保持稳定；功能完成后通过 PR 从 `dev` 合并到 `main`。
- 不要强制推送 `main`，不要提交 `release/`、`target/`、`node_modules/`、`.cargo/` 或私钥；唯一例外是 `downloads/` 下的 DMG/PKG 发布件。
- 提交信息使用 Conventional Commits，例如 `feat(scanner): ...`、`fix(safety): ...`。
- 许可证为 Apache-2.0；新增源文件沿用现有版权与许可约定。
- 不重新引入任何第三方清理软件的名称、对比或“复刻”表述；产品定位是独立原创工具。

## Token 纪律

- 先用 `git status -sb`、`git diff --stat`、`git grep` 定位，再读文件。
- 只读任务路由中列出的文件；大文件用 `Read` 的 offset/limit 读取相关片段。
- 不读锁文件、构建产物、生成图标和第三方依赖源码。
- 修改前后对照测试与调用方，不要为了“确认”而全文读取所有模块。

## 后续模块入口

- 发布：Developer ID 签名、公证、`universal-apple-darwin` 通用构建（当前阻塞：无证书、无 x86_64 target）；重新打包并更新 `downloads/` 与 README 校验值。
- 体验：APFS 本地快照展示、系统级 `/Library/Caches` 只读浏览、清理历史趋势。
- 工程：GitHub Actions 已覆盖 fmt/clippy/test/npm test/build；签名与公证发布流程待在仓库 Secrets 配置证书后补充。
- A 类扩展：按分组继续接入更多缓存路径，复用 `scanner/cache.rs` 的流式协议。

## 已知陷阱

- Tauri 命令参数和事件字段都是 camelCase；Rust 端用 `#[serde(rename_all = "camelCase")]`，前后端类型必须同步。
- `LargeScanOptions.roots`、`DuplicateScanOptions.roots` 既接受固定目录名称（`Downloads`、`Desktop`、`Documents`、`Movies`），也接受主目录或 `/Volumes` 内的绝对路径；自定义路径必须先经 `authorize_scan_root` 做会话级授权，否则删除会被拒绝。
- 空间分析的 `root` 是绝对路径，只允许主目录或 `/Volumes` 子目录；自定义目录删除要先生成会话授权。
- 空间分析中只有 `policy.is_regenerable_child(path)` 且非分析根的目录才标记为 `deletable`；其余目录仍不可删除。不要放宽为任意目录。
- `ScanManager` 同时只允许一个扫描任务，现已覆盖缓存、需确认、空间分析、大文件、重复文件、应用扫描；`finish` 在命令 join 后调用，取消后要等扫描线程返回才清空。
- iCloud 根解析仅接受指向 `com~apple~CloudDocs/{Desktop,Documents}` 的受控符号链接；其他符号链接根进入 `skippedRoots`，不要静默忽略或放宽为任意目标。
- 可再生缓存根豁免 `.git` 检查，但非缓存白名单根（Downloads/Desktop/Documents/Movies 等）仍严格检查祖先与目录内 `.git`。
- Tauri CSP 已启用；新增前端资源若使用外部域名、内联脚本或额外 connect 源，必须同步更新 `tauri.conf.json` 的 `security.csp`，否则生产 WebView 会被拦截。
- 大文件/重复文件/应用扫描结果是扫描结束后的汇总；缓存扫描才是逐条推送。
- 页面不要改回条件渲染，否则切换侧边栏会丢失扫描状态。
- 修改 `safety.rs` 后必须跑路径逃逸、根目录、符号链接、祖先 `.git`、可再生根 `.git` 豁免、iCloud 根、应用包与残留匹配测试。
- 卸载器以 Info.plist 的真实 Bundle ID 为准，前端传入的 Bundle ID 只用于一致性校验，不能用于绕过系统应用保护；运行中的应用由后端 `bundle_is_running` 拒绝卸载。
- 卸载器中文名由 `InstalledApp.localizedName` 提供：优先读 `Contents/Resources/zh-Hans*.lproj/zh_CN*.lproj/InfoPlist.strings`，其次 `InfoPlist.loctable` 的 `zh_CN` 节点，最后回退到含中文的 `.app` 文件名；只接受包含 CJK 且不同于 `name` 的值。`name` 仍保留 bundle 原名用于残留匹配与卸载请求，不要把 `localizedName` 传给后端校验。
- `load_app_icons` 只接受 `/Applications`、`~/Applications`、`/System/Applications` 内的 `.app`，从 `Info.plist` 声明的 `.icns` 或 Resources 顶层回退读取，并用系统 `sips` 生成 64px PNG data URL；图标路径必须 canonicalize 后仍位于应用包 `Contents/Resources` 内，防止 Info.plist 相对路径/符号链接逃逸。图标只读不写应用包，临时 PNG 读完即删，前端失败时回退通用图标。
- `UninstallRequest.removeApp` 缺省为 `true`（兼容旧请求）；`false` 表示「仅清理残留」：仍然校验应用包真实 Bundle ID、拒绝运行中应用与不可卸载应用，残留必须命中 `find_app_residuals` 清单并通过 `SafetyPolicy::validate_app_residual`，但不会调用 `trash_one` 删除应用包；空残留清单直接报错。前端确认票据仍按 `[appPath, ...residualPaths]` 申请，与 `main.rs` 的 `ticket_paths` 保持一致。
- 重复文件删除会重新计算完整 BLAKE3；前端切换保留项只是覆盖展示，删除时后端仍按请求中的 `keepPath` 复核完整哈希；不要在 UI 层放宽“每组保留一份”的约束。
- 清空废纸篓只处理 `~/.Trash` 顶层普通文件/目录并跳过符号链接；不要改成递归跟随链接或清空其他卷的废纸篓。
- 审计日志写入 `~/Library/Logs/SpaceSweeper/audit.log`，超过 1 MB 轮转到 `audit.log.1`；`read_audit_entries_at` 只读取当前 `audit.log`。
- `glib 0.18.5` 的 `GHSA-wrw7-89jp-8q8g` 来自 Linux 专用 GTK 链，macOS 目标不编译；不要仅为消除告警强制升级 glib，当前 Tauri/tao/wry 固定 `gtk ^0.18`。验证命令：`cargo tree --target aarch64-apple-darwin -i glib@0.18.5`。
- `proc-macro-error 1.0.4` 是 `glib-macros` 带入的 Linux 专用未维护依赖，随 gtk 上游升级一并移除。
- macOS APFS 的 atime 不可靠；旧文件判断使用 mtime，不要静默改成 atime。
- 当前预构建产物是 arm64、ad-hoc 签名，未做 Developer ID 公证；`downloads/` 中的 0.2.0 安装包早于 2026-12-24 修复。
- 本地构建的 `src-tauri/target/release/bundle/macos/SpaceSweeper.app` 与 `release/` 下的旧版备份如果留在磁盘，会被 Spotlight/LaunchServices 识别成多个同名应用；`src-tauri/target` 与 `release` 已放置 `.metadata_never_index`，安装新版后应删除或移走多余 `.app`，必要时用 `lsregister -u <path>` 取消注册，只保留 `/Applications/SpaceSweeper.app`。
- 更新安装包时必须同步更新 README 下载区的文件名、大小和 SHA-256；不要只替换 `downloads/` 文件。

## Skill 更新协议

以下变更视为大变更，完成后必须更新本文件：

- 新增/删除扫描模块、Tauri 命令、事件字段或安全规则；
- 修改删除流程、权限策略、白名单或打包方式；
- 新增页面/导航、P1/P2/P3 模块或发布流程；
- 依赖、构建命令、分支/发布策略发生变化。

更新清单：

1. 更新「项目基线」的版本、状态和 P0 基线提交；
2. 更新「关键文件索引」和「任务路由」；
3. 更新「常用命令」「已知陷阱」和「后续模块入口」；
4. 若影响用户行为或安全，同步更新 `README.md`、`CONTRIBUTING.md`、`SECURITY.md`；
5. 运行 `cargo test`、`cargo fmt --check`、`npm run build`；
6. 将本文件与代码一起提交到 `dev` 并推送。

保持本文件低于 500 行；长文档放 `references/` 并按需链接，不要复制整份代码。

最后更新：2026-12-24（v0.3.0）

P0 基线：`b8bfcc0`

0.2.0 基线提交：`d6e9f6a`

v0.3.0 提交：`7612628`（基于 `5b8878c` 的审查修复与卸载器升级）
