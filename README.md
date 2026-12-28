# BigHeadMods

基于 **Tauri 2（Rust 后端 + HTML/CSS 前端）** 的 MOD 安装/更新管理器。

## 功能特性

- **纯无边框一体渐变窗口**：无顶栏色块、无分隔线；系统原生拖动（最大化拖动还原、双击最大化、边缘吸附）与原生缩放
- **半透明毛玻璃卡片 + 真透明 Mod 列表**：列表行无底色块，直接透出背景紫粉渐变；自定义细圆角滚动条与矢量复选框
- **在线版本查询**：并发查询 GitHub Releases / Forgejo Releases 最新 tag、匹配资产与 SHA-256，15 分钟本地缓存，支持 socks5/http 代理（`socks5://` 自动按 `socks5h://` 远程 DNS 解析处理）
- **清单加载**：默认使用 jsDelivr CDN 直连清单（国内无梯子可拉取）；填 `raw.githubusercontent.com` 地址失败时自动回退 jsDelivr 镜像；也支持本地清单 json 路径
- **本地版本识别**：优先读取安装器状态记录 `.mod-pack-state.json`，其次按 `local_rules`（Windows 原生 PE 版本、JSON 字段、文本正则、二进制正则、TSV 翻译条数、SHA-256 映射表）识别；无规则匹配时按 `detect` 文件存在性判断
- **完整安装引擎**：兼容 `manifest.json` 全部规则（`strip_root`、`only`、`subpath`、`dest_dir`、`exclude`、`moves`、`preserve` 保护自定义配置、`ini` 合并写入、`sha256` 校验、`type=installer` 静默调用 VISE 安装器）
- **本地包覆盖**：可为选中 Mod 指定本地 ZIP 或文件夹覆盖在线下载
- **实时日志与事件**：安装进度和日志通过 Tauri 事件实时推送前端，不卡 UI

## 实用功能（顶栏「实用功能」标签页）
- **F10 菜单中文汉化一键开关**：内置汉化核心，一键开启（独立核心目录 + 启动器改选核心路径，原版文件不动）或切回英文原版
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

脚本会自动调用 MSVC 环境、使用国内 rsproxy crates 镜像执行 `tauri build --no-bundle`，编译成功后自动把单文件 `BigHeadMods.exe` 复制到项目根目录。

## 测试

`src-tauri/src/engine.rs` 内置沙盒端到端安装测试（在临时隔离目录真实下载安装 Modmee、中文语言包、AllGarages99 并校验文件合并、ini 写入和版本回读，测试后自动清理）：

```bash
cd src-tauri
cargo test --release sandbox_install
```
