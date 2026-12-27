# BigHeadMods

基于 Tauri 2（Rust 后端 + HTML/CSS 前端）的 MOD 安装/更新管理器。

## 界面与窗口特性
- 纯 `WS_POPUP` 无边框圆角窗口，整张紫粉渐变背景一体无分隔线
- 顶栏原生拖动（支持最大化拖动还原、双击最大化、边缘吸附）与原生边缘/右下角缩放
- 半透明毛玻璃卡片 + 完全透明浮在渐变上的列表（WebView2 原生渲染）
- 内嵌圆角紫粉 B 图标，编译产出单个 `BigHeadMods.exe`（约 8.6 MB）

## 开发构建

环境：Rust (MSVC) + Node.js + VS 2022 BuildTools。

直接运行一键构建脚本（自动使用 MSVC 环境、rsproxy 国内 crates 镜像，并在编译成功后把 exe 复制到根目录）：

```bat
build_tauri.cmd
```

产物位置：`BigHeadMods.exe`（项目根目录）。

## 当前状态
- UI 壳与窗口交互已完成（含勾选、多选、筛选、切页、空格切换、强制重装开关）。
- Rust 后端安装引擎、清单与 GitHub 版本查询逻辑在后续版本接入。
