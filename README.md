# windows-desktop

使用 Rust 编写、macOS 风格的 Windows 桌面壳（Desktop Shell），性能优先。

- 不是普通窗口应用：它提供全屏桌面壁纸、顶部菜单栏、底部 Dock、全屏启动台与系统设置，并隐藏 Windows 原生任务栏。
- 技术路线：纯 Rust + [Slint](https://slint.dev/) 原生软件渲染 + Win32 原生集成（不依赖 WebView）
- 设计文档：[docs/implementation-plan.md](docs/implementation-plan.md)

## 功能概览

- 桌面层：三套 macOS 风格渐变壁纸、菜单栏/Dock 背后的玻璃着色纱层、桌面图标（此电脑 / 回收站）
- 顶部菜单栏：Apple 菜单、随前台窗口动态切换的应用名与菜单、右侧状态区与实时时钟；纯黑键透明 + DWM 模糊背景 + 桌面着色纱层呈现深色毛玻璃
- Dock：访达、启动台、浏览器、终端、系统设置、废纸篓；6 枚 256×256 写实 PNG 图标、26px 圆角玻璃卡片、悬停放大与名称气泡、运行指示点
- Apple 菜单：与卡片同尺寸的 DWM 亚克力深色磨砂面板（8px 圆角）
- 启动台：壁纸暗角渐变背景 + 毛玻璃搜索胶囊，扫描开始菜单应用，支持搜索与真实启动
- 系统设置：石墨渐变侧栏 + 深色详情面板，外观、桌面与 Dock、开机自启、关于本机
- 集成：隐藏任务栏、AppBar 工作区保留、单实例、开机自启、安全退出恢复任务栏

## 运行

```powershell
cargo run --release -p windows-desktop
```

- 默认使用 Slint 软件光栅渲染；可用环境变量 `WINDOWS_DESKTOP_RENDERER=femtovg` 切换到 GPU 渲染。
- 退出方式：点击菜单栏 Apple 图标 → “退出桌面壳”，或在“系统设置 → 通用”中退出。
- 配置路径：`%APPDATA%\windows-desktop\shell.json`；日志：`%LOCALAPPDATA%\windows-desktop\logs\`。

## 开发环境

- Windows 10/11（x64）
- Rust 稳定版工具链（`rustup`）
- 通过本地代理 `http://127.0.0.1:7897` 访问 GitHub（仅配置在本仓库 `.git/config`，不随仓库提交）

```powershell
git config --local http.proxy http://127.0.0.1:7897
git config --local https.proxy http://127.0.0.1:7897
```

## 开发约定

- 迭代前先阅读实现方案文档，重大变更同步更新文档并登记变更记录。
- 提交信息遵循 Conventional Commits，每完成一项功能独立提交并推送。
- 合并前通过 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。

## 许可证

[Apache-2.0](LICENSE)
