# BigHeadMods

> 一站式 GTA 6 模组安装、更新与实用工具箱 —— 基于 **Tauri 2（Rust + Web 前端）**，单文件免安装，一键拉齐 VISE、Modmee 与常用 Mod。

**下载最新版**：前往 [Releases](https://github.com/BaiQiangLei/BigHeadMods/releases) 下载最新 `vX.Y.Z` 下的 `BigHeadMods.exe`（单文件约 33 MB，直接运行即可，无需安装运行环境）。

## 项目简介

BigHeadMods（简称 BHM）是一个面向 Vodka / Vodka Continued 游戏环境的 Mod 管理工具，解决「手动找发布页、解压套错目录、VISE 安装繁琐、更新后配置被覆盖、大包下载像卡死」等问题。

它把模组的**版本查询、下载、解压、目录合并、依赖顺序、ini 配置保护与合并、版本回读校验**做成一个干净的列表界面：勾选谁，就装谁；并额外集成了玩家常用的**实用功能**与 **F10 菜单中文汉化**。

## 核心亮点

### 1. Mod 安装与更新
- **一键在线拉取**：直接对接 GitHub Releases 与 Forgejo Releases（如 `git.gtahub.st`）接口，自动查最新版本、按规则匹配 zip 资产、并发更新「上线版本」列。
- **准确的版本与状态列**：结合安装状态记录 `.mod-pack-state.json` 与多种 `local_rules`（PE 版本、JSON 字段、文本/二进制正则、TSV 翻译条数、SHA-256 映射等）识别本地版本，状态列直观区分 `已是最新 / 可更新 / 未安装`。
- **严格的依赖与目录规则**：按 `requires` 拓扑顺序安装（例如自动先装 **VISE** 脚手架，再装 Modmee）；支持 `strip_root`、`dest_dir`、`only`、`exclude`、`moves` 等精细布局，杜绝多套一层 `plugins` 的问题。
- **保护你的个人配置**：
  - `preserve` 保护已有配置文件不被覆盖，且二次更新不会被旧文件清理逻辑误删；
  - `ini` 字段合并指定键值，`ini_defaults` **只补齐缺失默认项、绝不覆盖你改过的参数**（如亲密框架 `mods.ini`）；
  - 自动保留自定义设置、按键与存档相关文件。
- **简单直观的勾选交互**：全界面只认「勾选（√）」，默认全部不勾选；点击整行任意位置即可勾选/取消，勾选中的行带淡粉高亮；勾选状态自动记忆到下次启动；底部唯一主按钮实时显示 `▶ 安装/更新勾选 (N)`。
- **中文介绍列**：列表在「Mod 名称」与「本地版本」之间显示「介绍」列（清单 `desc` 字段的中文用途说明，悬浮显示完整文本），方便客户一眼分清各 Mod 作用。
- **国内免 VPN 分发链路**：默认清单托管于国内阿里云 OSS（`Cache-Control: no-cache`），与 jsDelivr 互为自动回退；所有指向 `.aliyuncs.com` 的请求（清单、Mod 包、F10 预编译核心、工具自更新包）自动绕过代理直连（`no_proxy`），即使客户代理栏填了失效端口也不影响国内 OSS 下载；F10 预编译核心补拉清单同样优先走国内 OSS。
- **筛选与辅助操作**：`全部 / 已勾选 / 可更新` 快捷筛选；全选/全不选；只勾选 1 个 Mod 可「指定本地包…」用本地 ZIP 或解压文件夹覆盖在线下载；「清除覆盖」清理本地指定；「强制重装」开关忽略“已是最新”。
- **安全卸载功能**：工具栏「卸载勾选…」对勾选的 Mod 二次确认后卸载（游戏运行时禁止卸载）。普通 Mod 按安装记录精确删除文件、同步处理 `.disabled` 状态文件并清理空目录，`preserve` 配置文件与其他 Mod 共用的文件保留；VISE 调用官方非交互卸载器（`Install-VISE.cmd /uninstall`）恢复备份并清理；无安装记录的手动复制文件不盲删。按依赖倒序卸载，完成后自动刷新版本状态。
- **稳定透明的下载体验**：分块流式下载写入 `.part` 文件，**每 2 秒推送实时进度与速度**（MB / 百分比 / MB/s），解压大文件与每项完成均有日志；命中缓存直接复用；版本查询 30 秒超时、单次下载 10 分钟超时并自动重试 3 次，失败给出明确错误摘要。
- **官方安装器执行策略兼容**：调用 `.cmd` 安装脚本时若旁边存在同名 `.ps1`（如 VISE 1.2.1+ 拆分出的 `Install-VISE.ps1`），自动改用 PowerShell `-ExecutionPolicy Bypass` 配合 UTF-8 输出直接调用脚本（规避官方 `.cmd` 漏带 Bypass 导致的 `Execution_Policies / UnauthorizedAccess` 报错），安装与卸载一致生效，中文报错不再乱码，失败摘要截取末尾真实错误行。
- **网络友好**：默认清单通过 jsDelivr CDN 分发（国内可直连读取清单）；支持 `socks5://` 与 `http` 代理（`socks5://` 自动转换为 `socks5h://` 远程 DNS 解析），访问 GitHub / `git.gtahub.st` 更稳定；自定义本地清单路径也支持。

### 2. 实用功能工具箱（「实用功能」标签页）
- **F10 菜单中文汉化（随原版版本自动匹配）**
  - 直接在**当前原版核心目录内**生成 `vodka-continued-zh.exe`，与原版 `vodka-continued.exe` 并排，启动器改选它启动；原版 exe 完全不动，不另建独立目录、不做文件链接，DLL 与 mods/plugins 同目录原生共用。
  - 编译时沿用原版完整 `VODKA-BUILD-ID`，启动器识别为**完全配对核心**，不弹版本不一致提示。
  - 开启时自动识别原版核心的精确构建号 `VODKA-BUILD-ID`：**优先按构建号在线下载预编译好的成品中文核心（普通客户机无需安装 Rust / VS 编译环境）**，并校验 SHA-256；暂未收录预编译包的版本才回退本机源码编译（回退方式需本机具备 Rust 与 VS C++ 生成工具）。
  - 预编译核心与映射表维护方式：预编译核心上传到 `BaiQiangLei/BigHeadMods` 的 `f10-zh-core` Release（发版时设为非 Latest），并在清单 `manifest.json` 顶层 `f10_zh_cores` 中以精确构建号为键登记 `{ version, url, sha256 }`。
  - 内置中文字体与精确/模板词库渲染，核心同目录 `f10_zh.tsv` 支持外挂词表 **2 秒热重载**，补翻词条无需重编；一键切回英文原版。
- **Modmee 共存修复**：一键写入 `plugins\modmee.ini` 的 `lock_leave_front=1`，解决与亲密框架同装时提示「Modmee 未启动」。
- **亲密框架（热咖啡）控制**：一键开启/关闭 `mods\visf.dll`（改名 `.disabled` 安全停用），一键把加减速按键改为 `W / S`。
- **ExtendedShops 防崩溃**：一键关闭 `npc_outfits` 与 `face_tattoos`。
- **快捷目录**：一键打开安装目录、`plugins`、`mods` 文件夹。
- **模组市场卡片视图与侧边栏**：「模组管理」默认采用紧凑卡片网格（可一键切回表格视图），顶部搜索框、`浏览 / 已安装 / 版本更新` 切换、来源胶囊与分类/排序筛选；点击卡片滑出右侧 Mod 详情侧边栏（完整介绍与按键说明、版本状态、单个安装/更新、指定本地包、卸载、打开项目页面）；「管理来源」打开右侧来源侧边栏，可添加多个 JSON 清单源合并展示，支持 URL 测试、启用开关、重新读取、编辑与移除。另有独立顶部「运行日志」页（复制全部/选中、筛选、自动滚动、导出 txt）。
- **Tequila F10 汉化**：实用功能页内置 Tequila 专区——一键下载预编译中文核心 `tequila-zh.exe`（旁边放置不覆盖原版 `tequila.exe`，自动切启动器路径并恢复管线进度横幅，可一键切回原版，支持 `f10_zh.tsv` 热补词）。
- **通用运行环境一键安装（支持 Vodka / Vodka Continued / Tequila）**：实用功能页顶部独立运行库卡片，组件镜像在国内阿里云 OSS 直连下载并按官方 SHA-256 逐文件校验；自动识别目录属于 Tequila 还是 Vodka 系并套用各自官方标准（兼容 MFG-Unlocker 1.8.2/1.8.1 与 `LICENSE.txt`/`sdl3-license.txt` 差异），支持下拉选择已扫描目录、一键安装到单个目录或全部已检测启动器、单项安装与可选组件开关。

### 3. 工具自更新
- 安装目录支持「可输入 + 下拉选择」组合框，每次启动自动按 VISE 安装器思路扫描本机运行器目录（启动器配置、AppData、桌面/下载、各固定盘游戏目录），下拉项标注运行器 exe 与是否已装 VISE，也可点「扫描」重扫或「浏览…」手选；左下角有 **「检查更新」** 与 **QQ 群号（1132587908，点击复制）**；表格每行右侧 **「查看项目」** 打开该 Mod 主页；日志框支持拖动拉大。
- 检测到清单 `app_update` 中有更高版本时，按钮变粉提示 `升级到 vX.X.X`。
- 点击后自动流式下载新程序、校验 **SHA-256**、退出旧版并自动替换重启，全程无需手动覆盖文件。

## 快速上手

1. 从 [Releases](https://github.com/BaiQiangLei/BigHeadMods/releases) 下载 `BigHeadMods.exe`，双击运行。
2. **先完全退出游戏**（修改配置或替换核心时建议同时关闭游戏启动器，工具内功能按钮在需要时也会自动关闭启动器进程）。
3. 「安装目录」选择你的**核心/启动器所在目录**（包含 `vodka-continued.exe` 与 `mods`、`plugins` 的文件夹）。
4. 「代理(可选)」填你的本地代理端口，例如 `socks5://127.0.0.1:3067` 或 `http://127.0.0.1:7890`（拉取 GitHub 与 `git.gtahub.st` 资源推荐配置；只拉清单可不填）。
5. 勾选要安装的 Mod（或点「全选」）→ 点击右下角 **「▶ 安装/更新勾选 (N)」**，在日志面板查看实时下载与安装进度。
6. 需要 F10 中文菜单或修 Modmee 共存、改亲密框架按键等，切到顶部 **「实用功能」** 页按需点击。

### 无梯子与备用资源（手动备用）
- 模组网盘合集（备用）：
  - 夸克：<https://pan.quark.cn/s/6b325a82ff07>
  - 百度：<https://pan.baidu.com/s/15DcWQXdgQz46r7gYwByDjQ>（提取码 `mv8k`）
- 手动安装原则参考：
  - **VISE**：解压后在**独立空文件夹**运行官方 `Install` 程序（不要把安装包解压进启动器的 `mods\` 目录内运行），选 `1` 安装，再选对应启动器序号；成功后启动器目录会有 `payload\editor\plugins` 等结构。
  - **Modmee**：仅将包内 `payload\editor\plugins` 内容合并进对应目录的 `plugins`，不要整体替换文件夹，装完检查 `plugins\modmee.asi` 与 `vise-menu.asi` 并排存在，且 `plugins\modmee_core\modmee_core.dll` 存在。

## 隐私与安全
- 仅写入你指定的安装目录、自身配置目录 `%APPDATA%\BigHeadMods` 以及临时下载缓存目录。
- 修改配置与 ini 文件前自动保留备份（如 `.bak` / `.bak-bhm` / 启动器配置备份）。
- 除用户勾选的安装项与用户主动点击的工具功能外，不静默改动游戏文件。

## 开发与构建

技术栈：**Tauri 2 + Rust（tokio / reqwest(rustls) / zip / regex / sha2 / walkdir）+ TypeScript + Vite**。

环境要求：Node.js、Rust（MSVC toolchain）、VS 2022 BuildTools（含 C++ 桌面开发组件）。

```bash
npm install
npm run tauri dev        # 开发调试
```

发布单文件：

```bat
build_tauri.cmd
```

或手动执行：

```bash
npx tauri build --no-bundle
```

编译产物在 `src-tauri/target/release/BigHeadMods.exe`（注意：不要只跑 `cargo build`，否则不会先构建前端 `dist`，可能嵌入旧页面）。

## 发布命名规范（统一带版本号）

- **工具自更新包**：Release 标签 `vX.Y.Z`（如 `v0.3.7`），上传文件名 **`BigHeadMods-vX.Y.Z.exe`**（如 `BigHeadMods-v0.3.7.exe`），不再原地覆盖同名旧资产。
- **F10 预编译中文核心包**：Release 标签 **`f10-zh-vA.B.C`**（`A.B.C` 为汉化包版本号，如 `f10-zh-v1.0.1`），Release 设为**非 Latest**（不影响工具版本的 Latest 排序）；附件文件名同时带游戏核心版本与汉化包版本，格式 **`vodka-continued-zh-<游戏版本>-v<A.B.C>.exe`**（如 `vodka-continued-zh-1.1.3-v1.0.1.exe`）。每次更新编译核心都递增 `A.B.C` 发新 Release，不覆盖旧 Release。

## 自更新发布流程

1. 修改 `src-tauri/Cargo.toml` 与 `package.json` 的 `version`（如 `0.3.7`）。
2. 执行 `npx tauri build --no-bundle`。
3. 在本仓库 **`BaiQiangLei/BigHeadMods`** 新建正式 Release，tag 命名 `vX.Y.Z`（例如 `v0.3.7`），上传产物并命名为 **`BigHeadMods-vX.Y.Z.exe`**（把 `src-tauri/target/release/BigHeadMods.exe` 改名后上传）。
4. 到清单托管仓库 `BaiQiangLei/bighead-mods`（有连字符）更新 `manifest.json` 中的 `app_update` 字段（同时保留 `f10_zh_cores` 不变）：
   - `version`：新版本号（不带 `v`）
   - `url`：本仓库刚上传的版本化资产直链 `https://github.com/BaiQiangLei/BigHeadMods/releases/download/vX.Y.Z/BigHeadMods-vX.Y.Z.exe`
   - `sha256`：该 `BigHeadMods-vX.Y.Z.exe` 文件的 SHA-256（小写十六进制）
   - `notes`：更新说明
5. 提交并推送清单仓库 `main`。jsDelivr 的 `purge` 接口有限流，连续刷新可能被拒绝（`throttled: true`）导致 `@main` 继续返回旧缓存；本机或推荐给用户的 `manifest_src` 使用 commit 固定地址可立即生效且永久不变：
   `https://cdn.jsdelivr.net/gh/BaiQiangLei/bighead-mods@<commitSha>/manifest.json`

## F10 预编译核心包发布流程

1. 编译出带精确原版 `VODKA-BUILD-ID` 的中文核心 `vodka.exe`（编译产物自带 `VODKA-BUILD-ID:<stamp>;`）。
2. 确定汉化包版本 `A.B.C`（本次 `f10-zh-vA.B.C` 下所有预编译包共用该包版本，新发布递增版本号）。
3. 在 `BaiQiangLei/BigHeadMods` 新建标签 `f10-zh-vA.B.C` 的 Release（非 Latest），上传各版本中文核心并按 `vodka-continued-zh-<游戏版本>-vA.B.C.exe` 命名。
4. 在清单仓库 `manifest.json` 的 `f10_zh_cores` 中，以每个原版核心的精确构建号 `<12hex>-20<12digits>` 为键登记：
   `{ "version": "<游戏版本>", "pack_version": "<A.B.C>", "url": "<版本化附件URL>", "sha256": "<该文件SHA-256>" }`
5. 提交推送清单 `main` 即可，客户端「开启中文 F10」会自动按新 URL 与 SHA-256 拉取新版（无需重发工具安装包）。

## 代理输入说明

代理栏支持直接填端口号（如 `3067`、`7890`，自动按 `socks5h://127.0.0.1:<端口>` 处理并做远程 DNS），也兼容完整地址（`socks5://...`、`http://...`）及 `IP:端口` 写法。

## 测试

普通单元测试直接运行（离线安全）：

```bash
cd src-tauri
cargo test semver_newer_compare
cargo test streaming_download
cargo test ini_defaults
cargo test orig_core_for_zh_sibling
```

需要真实下载/本地大包的沙盒端到端测试已标为 `#[ignore]`，按需显式运行：

```bash
cargo test sandbox_install_modmee_zh_and_allgarages -- --ignored
cargo test sandbox_visf_vise_port_install_and_preserve_ini -- --ignored
```
