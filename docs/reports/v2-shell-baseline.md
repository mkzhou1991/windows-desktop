# v2 桌面壳性能与验证基线

采样日期：2026-12-31  
构建：`cargo build --release -p windows-desktop`（Slint 1.19.1，默认 `software` 软件光栅渲染，LTO 开启）  
测试环境：Windows 桌面壳，2880×1800 @ 200% DPI（逻辑 1440×900），Rust 1.99.1

## 1. 性能采样（release，空闲 5 秒）

| 指标 | 数值 |
|---|---|
| 可执行文件大小 | 12.12 MB |
| 进程 Working Set（稳定后） | 72.7 MB |
| 进程 Private Bytes | 40.5 MB |
| 句柄数（稳定 5 秒后） | 422 → 422（无泄漏） |
| 线程数 | 16 |
| 空闲 CPU（5 秒采样） | 93.8 ms CPU 时间 ≈ 单核 1.9%，占整机约 0.12% |
| 启动到 3 个常驻窗口 `show()` 完成（`ui_shown_ms`） | 110 ms |
| 启动到全部 Win32 Chrome 就绪（`ui_to_chrome_ms`） | 1.45 s（含 winit 建窗与 AppBar 注册） |
| 启动台首次打开模型重建（预加载完成后） | < 1 ms（日志 `elapsed_ms=0`） |
| 启动台图标预加载 | 后台线程提取 96 个快捷方式 RGBA，不阻塞 UI |

采样命令要点：启动 release 可执行文件，等待 8 秒稳定后读取 `WorkingSet64 / PrivateMemorySize64 / HandleCount / Threads.Count / TotalProcessorTime`，间隔 5 秒再读一次计算空闲 CPU 与句柄增量。

## 2. 功能验证记录

| 项目 | 结果 | 说明 |
|---|---|---|
| 桌面层壁纸 | 通过 | 3 套渐变壁纸（索诺玛 / 蒙特雷 / 大苏尔），径向光斑无硬边；桌面图标（Macintosh HD、回收站）位于右侧 |
| 顶部菜单栏 | 通过 | 左侧 Apple 菜单 + 访达 + 文件/编辑/显示/前往/窗口/帮助；右侧 Wi‑Fi/电池/搜索/控制中心/日期时钟；高 30 逻辑 px，置顶并注册顶部 AppBar |
| Dock | 通过 | 启动台、访达、浏览器、终端、系统设置、废纸篓；悬停放大与名称气泡、运行指示点；色键透明 + 底部 AppBar 72 物理 px |
| 启动台 | 通过 | 全屏展示、96 个开始菜单应用真实图标、搜索 `edge` 实时过滤出 Microsoft Edge（0 ms 重建）、Esc/点击空白关闭、点击快捷方式 `ShellExecuteW` 启动并关闭 |
| Apple 菜单 | 通过 | 色键透明圆角弹层，位于 Apple 图标下方；关于本机 / 系统设置 / 退出桌面壳；失焦自动收起 |
| 系统设置 | 通过 | 无边框深色窗口、左侧导航 + 交通灯；外观壁纸切换立即生效并保存 `shell.json`；桌面与 Dock、通用（自启/退出）、关于本机（版本、内存占用、仓库链接）页面正常 |
| 工作区与最大化 | 通过 | 隐藏任务栏后动态计算 Dock 底部预留；资源管理器类最大化窗口底边贴齐 Dock 卡片上沿 |
| 优雅退出 | 通过 | `退出桌面壳` 后移除 AppBar、恢复 `Shell_TrayWnd` 与工作区（实测工作区恢复为 0,0–1440,852 逻辑），进程退出且任务栏重新可见 |
| 静态检查与测试 | 通过 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`：app-core 16 通过 + app-platform 5 通过 |

## 3. 已知限制

- 启动台 / 设置 / Apple 菜单首次由 Slint `show()` 创建原生窗口时，winit 建窗到 Win32 定位套用约有 0.3–1.3 秒延迟（可见窗口从默认位置跳到目标位置的短暂过渡），后续再次打开直接复用 HWND 无延迟。
- Launchpad 图标为 32×32 系统大图标经平滑缩放显示，高 DPI 下略软，后续可通过 `IImageList` 提取 48/64 px 图标。
- 菜单栏“文件/编辑/显示/前往/窗口/帮助”为常驻导航占位，点击记录日志，不执行具体命令。
