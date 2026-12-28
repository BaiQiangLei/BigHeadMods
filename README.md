# BigHeadMods

基于 **Tauri 2（Rust 后端 + HTML/CSS 前端）** 的 MOD 安装/更新管理器。

## 功能特性

- **纯无边框一体渐变窗口**：无顶栏色块、无分隔线；系统原生拖动（最大化拖动还原、双击最大化、边缘吸附）与原生缩放
- **半透明毛玻璃卡片 + 真透明 Mod 列表**：列表行无底色块，直接透出背景紫粉渐变；自定义细圆角滚动条与矢量复选框
- **在线版本查询**：并发查询 GitHub Releases / Forgejo Releases 最新 tag、匹配资产与 SHA-256，15 分钟本地缓存，支持 socks5/http 代理（`socks5://` 自动按 `socks5h://` 远程 DNS 解析处理）
- **清单加载**：默认使用 jsDelivr CDN 直连清单（国内无梯子可拉取）；填 `raw.githubusercontent.com` 地址失败时自动回退 jsDelivr 镜像；也支持本地清单 json 路径
- **本地版本识别**：优先读取安装器状态记录 `.mod-pack-state.json`，其次按 `local_rules`（Windows 原生 PE 版本、JSON 字段、文本正则、二进制正则、TSV 翻译条数、SHA-256 映射表）识别；无规则匹配时按 `detect` 文件存在性判断
- **完整安装引擎**：兼容 `manifest.json` 全部规则（`strip_root`、`only`、`subpath`、`dest_dir`、`exclude`、`moves`、`preserve` 保护自定义配置且更新不误删、`ini` 合并写入、`ini_defaults` 只补齐缺失默认键不覆盖用户设置、`sha256` 校验、`type=installer` 静默调用 VISE 安装器）
- **勾选规则**：只有勾选决定安装范围（默认全部不勾选），点击行任意位置切换勾选并持久化到 localStorage；底部主按钮实时显示勾选数量，安装与本地包操作统一按勾选生效
- **流式下载与实时进度日志**：分块写 `.part` 临时文件，每 2 秒推送已下载 MB/百分比/速度，解压与每项完成均有日志；版本查询单次超时 30s、单次下载超时 600s 且最多重试 3 次
- **本地包覆盖**：可只勾选 1 个 Mod 指定本地 ZIP 或文件夹覆盖在线下载

## 工具自更新

- 版本号读取 `Cargo.toml`（`app_version` 命令），显示在左下角 `ver-badge`。
- 清单顶层可配置 `app_update` 字段：`version`、`url`、`sha256`、`notes`。
- 启动加载清单后自动静默检查一次，也可点击左下角「检查更新」手动检查。
- 检测到 `version` 高于当前版本时按钮变粉显示「升级到 vX.X.X」，点击后流式下载新 exe、SHA-256 校验、拉起 PowerShell 替换脚本并退出当前进程；脚本等旧进程退出后覆盖原路径 exe、重新启动并清理临时文件。

### 发布一个自更新新版本的标准流程

1. 修改 `src-tauri/Cargo.toml` 与 `package.json` 的 `version`（如 `0.3.1`）。
2. 执行 `npx tauri build --no-bundle`（**不要只跑 `cargo build`**，否则不会先跑 Vite，内嵌的是旧前端）。
3. 在源码仓库 **`BaiQiangLei/BigHeadMods`**（无连字符）新建正式 Release，tag 命名 `vX.Y.Z`（例如 `v0.3.3`），上传产物 `src-tauri/target/release/BigHeadMods.exe`（资产名保持 `BigHeadMods.exe`）。
4. 把 `BaiQiangLei/bighead-mods`（有连字符，托管 `manifest.json`）仓库根目录的 `manifest.json` 中 `app_update` 更新为新 `version`、上一步 Release 资产直链 `url`（形如 `https://github.com/BaiQiangLei/BigHeadMods/releases/download/v0.3.3/BigHeadMods.exe`）和该 exe 的 `sha256`。
5. 提交并推送 `manifest.json` 到 `main`。注意 jsDelivr 的 `purge.jsdelivr.net` 接口有频率限流，连续刷新会被 `throttled: true` 拒绝导致 `@main` 继续发旧缓存；给本机设置写 `manifest_src` 时建议直接用 commit 固定地址 `https://cdn.jsdelivr.net/gh/BaiQiangLei/bighead-mods@<新commitSha>/manifest.json`（带 `immutable` 标记，永远立即生效）。
6. 老版本用户启动或点「检查更新」即会自动提示升级。

## 实用功能（顶栏「实用功能」标签页）

- **F10 菜单中文汉化**：在当前原版核心目录下直接生成 `vodka-continued-zh.exe` 并让启动器改选它启动（原版 `vodka-continued.exe` 不动，DLL/mods/plugins 同目录原生共用，不建额外目录或链接）。编译时沿用原版完整 `VODKA-BUILD-ID` 构建号，启动器识别为完全配对核心。版本不一致则自动下载对应 commit 官方源码打中文补丁重编；同目录 `f10_zh.tsv` 支持外挂词表 2 秒热重载。需本机具备 Rust 与 VS C++ 生成工具。
- **Modmee 共存修复**：一键写入 `lock_leave_front=1` 解决与亲密框架同装提示「Modmee 未启动」
- **亲密框架（热咖啡）**：一键开启/关闭 `visf.dll`，一键把加减速改为 `W / S`
- **ExtendedShops 防崩溃**：一键关闭 `npc_outfits` 和 `face_tattoos`
- **快捷打开目录**：一键打开安装目录、`plugins` 与 `mods` 文件夹

## 构建

环境要求：Rust（MSVC toolchain）、Node.js、VS 2022 BuildTools。

直接双击或在终端运行：

```bat
build_tauri.cmd
```

脚本会自动调用 MSVC 环境、使用国内 rsproxy crates 镜像执行 `tauri build --no-bundle`，编译成功后自动把单文件 `BigHeadMods.exe` 复制到项目根目录（若目标 exe 正在运行，最后复制步骤会因占用失败，需先关闭窗口再复制）。

## 测试

沙盒真实下载安装测试已标为 `#[ignore]`（避免普通单元测试误联网下载）；单元测试（流式下载、ini_defaults 保护、commit 解析、自更新版本比较等）可直接运行：

```bash
cd src-tauri
cargo test semver_newer_compare
cargo test streaming_download
cargo test ini_defaults
# 需要跑联网沙盒测试时显式加 --ignored：
cargo test sandbox_install_modmee_zh_and_allgarages -- --ignored
```
