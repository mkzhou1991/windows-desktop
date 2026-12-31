# Windows Desktop（macOS 风格桌面壳）实现方案

- 版本：v2.0（2026-12-31）
- 取代：v1.0（普通窗口应用 / 文件哈希校验，方向作废）
- 仓库：<https://github.com/mkzhou1991/windows-desktop>

## 1. 产品定位

**Windows Desktop 是一个运行在 Windows 10/11 上的 macOS 风格桌面壳（Desktop Shell）**：
它接管 Windows 的桌面视觉与启动入口，提供类似 macOS 的桌面体验，而不是一个居中的普通窗口软件。

v1 交付范围（第一版可日常运行）：

1. **桌面层**：全屏抽象壁纸 + 桌面图标（此电脑 / 回收站，可开关）。
2. **顶部菜单栏**：Apple 风格菜单按钮、当前应用名、菜单标题，右侧状态区（Wi‑Fi、电量、搜索、控制中心）与实时时钟。
3. **Apple 菜单**：关于本机、系统设置、退出桌面壳。
4. **底部 Dock**：访达（资源管理器）、启动台、浏览器、终端、系统设置、废纸篓；悬停放大与名称气泡、运行指示点、真实启动 Windows 程序。
5. **启动台（Launchpad）**：全屏应用网格，扫描开始菜单快捷方式，支持搜索、Esc 关闭、点击真实启动应用。
6. **系统设置**：macOS 风格设置窗口，包含外观（壁纸）、桌面与 Dock、系统（自启动、隐藏任务栏、刷新应用）、关于本机。
7. **桌面壳集成**：隐藏 Windows 任务栏、通过 AppBar 保留顶部菜单栏与底部 Dock 工作区、单实例、开机自启动、安全退出并恢复原生任务栏。
8. **配置持久化**：`%APPDATA%\windows-desktop\shell.json`。

非目标（后续迭代）：接管其他进程窗口（交通灯/圆角/调度中心）、多显示器独立壁纸、真正替换 `explorer.exe` 作为系统 Shell、通知中心、Spotlight 全局搜索。

## 2. 技术选型（性能优先）

| 层 | 选型 | 说明 |
|---|---|---|
| 语言 | Rust 2021 | 无 GC、原生编译、单二进制发布 |
| UI | Slint 1.19（`backend-winit`） | 声明式 UI，编译期生成原生代码，无 WebView |
| 渲染 | 默认 Slint **software** 光栅渲染；`WINDOWS_DESKTOP_RENDERER=femtovg` 可选 GPU | 常驻桌面壳优先低内存、低首帧延迟 |
| 系统集成 | `windows-sys` 直接调用 Win32 | 不引入额外运行时与框架 |
| 日志 | `tracing` + 按天滚动文件 | `%LOCALAPPDATA%\windows-desktop\logs` |
| 配置 | `serde` + `serde_json` | 原子写入，带 schema 版本 |

排除方案：

- **Electron / Tauri / WebView2**：常驻内存数百 MB、启动慢、渲染进程不可控。
- **Qt / C++**：依赖重，构建链路复杂。
- **egui / iced**：偏应用窗口模型，无边框多窗口与系统壳集成需要补更多底层工作。
- **纯 Direct2D 自绘**：性能上限高但所有控件、文本、动画、可访问性都要手写，首版成本过高；Slint 渲染后端可替换，未来可平滑切换。

### 性能基线（参考上一阶段同机实测，Slint 1.19.1 release）

| 指标 | 软件光栅（默认） | FemtoVG/OpenGL | 结论 |
|---|---|---|---|
| 空闲工作集（WS） | ~44–46 MB | ~314–330 MB | 软件渲染低约 7 倍 |
| 私有内存（Private） | ~22 MB | ~290–306 MB | 常驻壳必须选软件渲染 |
| 首帧时间 | ~135–172 ms | ~859 ms | 软件渲染启动更快 |

### 本版性能策略

1. **多窗口拆分**：桌面层、菜单栏、Dock、启动台、设置、Apple 菜单各自是独立顶层小窗口，避免一个全屏窗口整体重绘。
2. **按需刷新**：
   - 菜单栏时钟每秒检查一次，仅当分钟字符串变化时才写 Slint 属性触发重绘。
   - 进程运行状态每 3 秒检查一次，仅变化时更新。
   - 启动台隐藏时不渲染、不轮询。
   - 空闲时 Slint 事件循环阻塞等待，无定时动画、CPU 接近 0%。
3. **Dock 动效仅重绘 Dock 小窗口**：悬停放大使用 Slint 属性动画（~120 ms），只影响 Dock 区域。
4. **启动台应用列表扫描一次并缓存**；搜索仅在输入变化时重建行模型。
5. **验收线**：空闲 Private < 60 MB，空闲 CPU < 0.5%，Dock 悬停流畅。

## 3. 总体架构

```
windows-desktop (workspace)
├─ apps/desktop              # Slint UI + 应用编排 + 事件循环
│  ├─ ui/
│  │  ├─ theme.slint         # 设计令牌（颜色/圆角/字号）
│  │  ├─ icons.slint         # Dock 图标、菜单栏矢量图标
│  │  ├─ menubar.slint       # 顶部菜单栏窗口（30px，置顶）
│  │  ├─ dock.slint          # 底部 Dock 窗口（置顶 + 色键透明）
│  │  ├─ desktop.slint       # 全屏壁纸与桌面图标窗口
│  │  ├─ launchpad.slint     # 全屏启动台窗口
│  │  ├─ settings.slint      # 系统设置窗口
│  │  ├─ popup.slint         # Apple 菜单弹出层
│  │  └─ shell.slint         # 汇总导出所有 Window 组件
│  ├─ build.rs
│  └─ src/
│     ├─ main.rs             # 启动流程、窗口显示与布局、事件循环、退出清理
│     └─ bridge.rs           # Slint 回调接线、模型、定时刷新
├─ crates/app-core           # 纯 Rust：配置、应用清单过滤、显示格式化（可单测）
└─ crates/app-platform       # Win32：窗口控制、AppBar、任务栏、启动、图标、自启、单实例
```

### 3.1 窗口拓扑

| 窗口 | Slint 标题（HWND 查找用） | 位置与尺寸（逻辑 px） | Z-order | 备注 |
|---|---|---|---|---|
| 桌面层 | `WD Desktop` | 全屏 `0,0,W,H` | 普通 | 壁纸 + 桌面图标；位于普通应用窗口之下 |
| 菜单栏 | `WD MenuBar` | 顶部 `0,0,W,30` | Topmost | 工具窗口，不占任务栏；AppBar 预留顶部 |
| Dock | `WD Dock` | 底部 `0,H-104,W,104` | Topmost | 色键透明（`#FF00FE`），点击空白穿透 |
| 启动台 | `WD Launchpad` | 全屏 `0,0,W,H` | Topmost | 默认隐藏；打开时聚焦搜索框 |
| 设置 | `WD Settings` | 居中 `780×560` | 普通 | 可拖动标题栏，隐藏恢复 |
| Apple 菜单 | `WD AppleMenu` | `8, 34, 236×124` | Topmost | 默认隐藏；色键透明 |

DPI：所有逻辑尺寸乘以当前缩放因子（`GetDpiForSystem()/96.0`，本机 200%）。

### 3.2 Win32 集成要点

- **HWND 定位**：每个 Slint Window 设置唯一 `title`，启动后按进程 + 窗口标题枚举 `EnumWindows` 找到 HWND。
- **工具窗口**：对菜单栏/Dock/桌面/启动台/弹层设置 `WS_EX_TOOLWINDOW`，不出现在任务栏和 Alt+Tab。
- **色键透明**：Dock 与 Apple 菜单窗口根背景使用键色 `#FF00FE`，显示后设置 `WS_EX_LAYERED` + `SetLayeredWindowAttributes(LWA_COLORKEY)`；透明区域自动点击穿透，无需自绘透明合成。
- **置顶**：Slint `always-on-top: true` + 兜底 `SetWindowPos(HWND_TOPMOST)`。
- **隐藏任务栏**：`FindWindowW("Shell_TrayWnd")` → `ShowWindow(SW_HIDE)`；退出时 `SW_SHOW` 恢复。
- **工作区保留（AppBar）**：菜单栏与 Dock 的 HWND 通过 `SHAppBarMessage(ABM_NEW / ABM_QUERYPOS / ABM_SETPOS)` 分别在屏幕顶/底预留 30 / 82 逻辑像素，最大化其他应用不会被菜单栏和 Dock 遮挡；退出时 `ABM_REMOVE`。
- **启动应用**：`ShellExecuteW("open", target)`；资源管理器用 `explorer.exe`，回收站用 `explorer.exe shell:RecycleBinFolder`，配置用 `ms-settings:`。
- **开始菜单扫描**：遍历 `%APPDATA%` 与 `%PROGRAMDATA%` 下 `Microsoft\Windows\Start Menu\Programs` 的 `.lnk`，过滤卸载/帮助/文档类快捷方式，按名称去重排序，上限 96 个。
- **应用图标**：`SHGetFileInfoW(SHGFI_ICON | SHGFI_LARGEICON)` → `GetIconInfo` + `GetDIBits(32bpp BGRA)` → RGBA → Slint `Image`；失败时回退到彩色首字母磁贴。
- **运行指示**：`CreateToolhelp32Snapshot` 枚举进程名，检测 explorer / 浏览器 / 终端是否运行。
- **单实例**：命名互斥体 + 广播注册消息；重复启动时主实例打开启动台，自身退出。
- **开机自启**：`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 写入/删除 `WindowsDesktop`。
- **安全退出**：Apple 菜单 / 设置里的“退出桌面壳”先 `ABM_REMOVE`、恢复任务栏、隐藏窗口，再 `quit_event_loop`。

### 3.3 数据流

```
Win32/系统 ──► app-platform ──► bridge.rs（Rust 状态 + Slint 属性/模型）──► Slint UI
                                     ▲
用户点击 Slint 回调 ─────────────────┘（切换窗口、启动应用、保存配置、退出清理）
```

- `AppContext` 持有：全部窗口、`Rc<RefCell<ShellConfig>>`、应用清单缓存、启动台行模型、HWND 表、退出标志。
- Slint 回调统一在 `bridge::wire_callbacks` 中接线，不直接做阻塞操作。
- 定时器 30ms tick：处理单实例激活请求、更新时钟、节流刷新进程运行状态。

## 4. UI 设计规范

- **风格**：macOS Sonoma 深色模式，圆角卡片、克制的毛玻璃质感（实色模拟）、SF 风格中文排版（Microsoft YaHei UI）。
- **配色**：背景 `#1C1C1E`，卡片 `#2C2C2E`，分隔线 `#3A3A3C`，主文字 `#F5F5F7`，次文字 `#98989D`，强调蓝 `#0A84FF`，关闭红 `#FF5F57`，最小化黄 `#FEBC2E`，最大化绿 `#28C840`。
- **壁纸**：三套内置渐变方案（索诺玛 / 蒙特雷 / 大苏尔），由桌面层与启动台共用同一 `wallpaper` 枚举。
- **顶部菜单栏**：Apple 菜单、当前前台应用名称与菜单（随前台窗口变化，例如 Chrome → “Google Chrome / 文件 编辑 查看 历史记录 收藏 窗口 帮助”，Code → “Visual Studio Code / 文件 编辑 选择 查看 转到 运行 终端 帮助”，桌面 → “访达”）、右侧状态区与实时时钟。所有行内元素统一 24px 行高、13px 字号、交叉轴居中；弹性占位将状态区推到右边缘。
- **Dock**：底部居中圆角卡片（宽 425px = 14px 内边距×2 + 6×58px 图标位 + 8px 间距×6 + 1px 分隔线），图标 48×48 逻辑像素，悬停放大至 58 并上浮，顶部显示名称气泡（位于 Dock 窗口内部，不被裁切）；图标下方居中 4px 运行指示点。图标全部用 Slint 矢量渐变重绘（Finder 玻璃高光与表情、Safari 双色罗盘指针与刻度、Terminal 独立矢量 `>_`、System Settings 金属滑杆、废纸篓金属桶身与竖筋）。
- **启动台**：全屏深色渐变背景；顶部搜索框；6 列应用网格，磁贴 72×72，名称单行省略；底部显示应用数量与操作提示。
- **设置窗口**：左侧固定宽度侧栏（交通灯、搜索框装饰、四个分区），右侧内容区；拖动标题栏移动窗口。

## 5. 配置（`shell.json`）

```json
{
  "schema_version": 1,
  "autostart": false,
  "hide_taskbar": true,
  "show_desktop_icons": true,
  "wallpaper": "sonoma"
}
```

- 首次启动使用默认值；配置损坏时回退默认值并记录日志。
- 保存采用“写临时文件 → rename”的原子替换。

## 6. 模块与接口

### 6.1 app-core

- `config.rs`：`ShellConfig`、`Wallpaper`、`load/save`（原子写入）。
- `app_menu.rs`：`profile_for_process(exe_stem, title) -> AppMenuProfile`，把前台进程映射为菜单栏显示名与菜单列表（访达、Edge/Chrome/Firefox、VS Code/Cursor/Visual Studio/JetBrains、终端、Office、微信/QQ/钉钉/飞书及默认回退）。
- `catalog.rs`：`AppEntry`、`filter_apps(apps, query)`、过滤规则、搜索匹配、`initials()`（中文取首字、英文取首字母）。
- `launchpad.rs`：把应用列表按 6 列切分成行（供 Slint `ListView` 使用），搜索过滤 + 行构建。
- 单元测试覆盖配置默认值/序列化、过滤与排序、分页边界。

### 6.2 app-platform

- `window.rs`：窗口按标题查找、工具窗口/置顶/色键透明、标题栏拖动子类化、单实例激活消息转发、显示器尺寸与 DPI、居中；`foreground_app_info()` 读取前台窗口进程名与标题（通过 `GetForegroundWindow` + `QueryFullProcessImageNameW`，忽略本壳自身进程窗口）。
- `appbar.rs`：AppBar 注册/移除与工作区保留。
- `taskbar.rs`：隐藏/恢复 Windows 任务栏。
- `launch.rs`：`ShellExecuteW` 封装与常用目标（资源管理器、回收站、终端、浏览器、设置）。
- `start_menu.rs`：扫描开始菜单 `.lnk`。
- `icons.rs`：Win32 图标提取为 RGBA。
- `processes.rs`：检测目标进程是否运行。
- `autostart.rs`、`single_instance.rs`：沿用已验证实现。
- `system.rs`：进程内存/线程数等系统信息（设置-关于页）。

### 6.3 apps/desktop

- 启动顺序：日志 → 单实例 → Slint 后端选择（默认 software）→ 加载配置与开始菜单目录 → 创建全部 Slint 组件（仅显示桌面层 / 菜单栏 / Dock）→ 后台线程预提取图标 → 定位三个常驻窗口并挂接 Win32 特性 → 隐藏任务栏 + 按需 AppBar 预留 → 启动 200 ms 定时器 → 事件循环。启动台 / 系统设置 / Apple 菜单在首次打开时 `show()` 并按标题定位套用 Win32 样式。
- 图标预加载：`IconPreloader` 在后台线程调用 `SHGetFileInfoW` 提取 RGBA，UI 线程在定时器中吸收为 `slint::Image` 并刷新打开中的启动台。
- 退出清理：移除 AppBar → 恢复任务栏 →（窗口随进程退出销毁）。

## 7. 迭代计划与提交记录

| 阶段 | 内容 | 提交信息 |
|---|---|---|
| M0 | 方案文档 v2.0 与 README 更新 | `docs: 重写实现方案为 macOS 风格 Windows 桌面壳 v2.0` |
| M1 | app-core：配置、应用过滤、启动台分页 | `feat(core): 实现桌面壳配置与启动台应用清单核心逻辑` |
| M2 | app-platform：Win32 桌面壳集成 | `feat(platform): 实现 Win32 桌面壳集成（AppBar/任务栏/启动/图标/窗口）` |
| M3 | 桌面层 + 菜单栏 + Dock 主界面 | `feat(shell): 实现桌面层、顶部菜单栏与 Dock` |
| M4 | 启动台 + 系统设置 + Apple 菜单 + 完整交互 | `feat(shell): 实现启动台、系统设置与 Apple 菜单` |
| M5 | 验证与性能报告 | `docs: 补充桌面壳性能与验证报告` |
| M6 | 菜单栏联动前台应用 + 排版对齐 + Dock 图标与布局重做 | `feat(menubar): ...` / `style(dock): ...` / `docs: ...` |

每个阶段独立提交并推送到 `origin/main`；提交前执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。

**当前实现状态（2026-12-31）**：M0–M4 已完成并推送——`5294dea`（M0 文档）、`8f3909a`（M1 core）、`54ae966`（M2 platform）、`f9210c5`（M3 桌面层/菜单栏/Dock）、`5159622`（M4 启动台/系统设置/Apple 菜单）。M5 性能与验证基线见 [`docs/reports/v2-shell-baseline.md`](reports/v2-shell-baseline.md)：release 进程 Working Set 72.7 MB、Private 40.5 MB、空闲 CPU 约 93.8 ms/5 s、启动 `ui_shown_ms=110 ms`。后续迭代围绕本方案继续。

### 实现备注（M3 / M4 实测记录）

- **Slint 八位颜色格式是 `#RRGGBBAA`，不是 `#AARRGGBB`**：透明度必须写在末尾（如 `#FFFFFF26` 表示 15% 白、`#0A84FF3D` 表示 24% 蓝）。按 ARGB 书写会被解析成不透明青色/亮色，菜单栏悬停、Dock 描边、启动台搜索框均受影响。
- **壁纸**：采用「多层线性渐变底色 + 若干超大子矩形内的 `@radial-gradient(circle, ...)` 光斑」，渐变在矩形边缘前衰减到 alpha=0，无需模糊滤镜即可得到 macOS 风格柔光渐变，软件光栅下无硬边。
- **弹窗窗口按需显示**：Launchpad / 系统设置 / Apple 菜单在启动时只创建 Slint 组件不 `show()`，首次打开后再显示，并由 25 ms 定时轮询按标题找到 HWND 后套用 Win32 样式（色键透明、置顶、圆角、可拖动标题区）。避免启动时弹窗抢焦或闪烁。
- **启动台图标性能**：`SHGetFileInfoW` 每个快捷方式约 10–25 ms，若在打开启动台时同步加载 96 个应用会卡 2.4 s。现改为启动后在后台线程预提取 RGBA，UI 线程定时吸收并转换为 `slint::Image`，图标未就绪时先显示彩色首字磁贴；实测预加载完成后打开启动台重建模型 `elapsed_ms=0`。
- **AppBar 工作区**：隐藏 `Shell_TrayWnd` 后其原 AppBar 预留不会释放（约 48 逻辑 px），Dock 的底部保留高度按 `当前工作区底边 - (屏幕高 - Dock 卡片上沿)` 动态计算（2880×1800@2x 实测仅需 72 物理 px），最大化窗口底边正好贴齐 Dock 卡片上沿。
- **渲染坐标**：Slint 软件渲染下全屏 Launchpad 采用不透明窗口；Dock 与 Apple 菜单采用色键 `#FF00FE` + `WS_EX_LAYERED`；系统设置窗口使用 Win32 子类化实现顶部 52 逻辑 px（左侧 84 px 交通灯除外）可拖动。

### 实现备注（M6 UI 反馈修复）

- **菜单栏跟随前台应用**：`bridge.rs` 的 200 ms 定时器调用 `window::foreground_app_info()`，仅在前台进程名或窗口标题变化时更新 Slint 的 `active-app` 与 `menu-titles` 模型。前台是本壳自身的菜单栏/Dock/设置/启动台时返回 `None`，保留上一次外部应用，不会因点击 Apple 菜单或打开设置而跳回“访达”；启动时若无外部前台窗口则回退“访达”。
- **菜单栏排版**：Apple 按钮、应用名、菜单项、状态图标、日期与时钟全部统一为 24px 行高并交叉轴居中；`MenuTitle` 宽度按文字 `preferred-width + 20px` 自适应，四字菜单（如“历史记录”）不再被 46px 固定宽度截断。外层 `HorizontalLayout` 不能写 `alignment: start`——在 Slint 中该属性会接管主轴余量分布，导致 `horizontal-stretch: 1` 的弹性占位失效、右侧状态区挤在菜单后面；移除后状态区正确贴右。
- **Dock 图标与居中**：图标全部改为按容器比例绘制的矢量渐变图形（48px 与悬停 58px 均保持清晰与圆角一致）；卡片宽度按 `内边距 + 图标项 + 间距 + 分隔线` 精确算出 425px，布局使用 `alignment: center; cross-axis-alignment: center`，图标、运行点与左右分隔线全部严格居中；悬停名称气泡上移到 Dock 窗口内部顶端（y=4 逻辑 px），不再压住放大后的图标。
- **验证**：Chrome 前台时菜单栏显示 “Google Chrome + 浏览器菜单” 且右侧状态区贴右；切换到 Windows 终端后 200 ms 内更新为 “终端 + 文件/编辑/查看/窗口/帮助”；新 Dock 截图确认 7 个图标位与分隔线居中对称、图标样式升级。

## 8. 风险与应对

| 风险 | 应对 |
|---|---|
| 隐藏任务栏后程序异常退出，任务栏未恢复 | 正常退出路径严格恢复；开发期提供脚本兜底 `ShowWindow(Shell_TrayWnd, SW_SHOW)`；首版不修改 `explorer.exe` Shell 注册表 |
| AppBar 导致工作区异常 | 失败时记录日志并继续运行（降级为普通置顶窗口），退出时 `ABM_REMOVE` |
| 色键透明出现边缘杂色 | 窗口内留足背景边距，圆角卡片采用实色 + 细描边；如异常可关闭色键退化为实色卡片 |
| 32px 系统图标在高分屏略糊 | 使用 32×32 原图 + 平滑缩放，后续可通过 `IImageList` 提取更大图标 |
| Slint 多窗口在 Windows 下位置被 winit 重置 | 全部窗口显示后按 HWND 统一 `SetWindowPos` 定位，并在一轮事件循环后再次校正 |
| 旧版哈希校验代码残留 | M1 起删除 `hash/service/task/throttle` 及旧 `app.slint/widgets.slint`，避免误导 |

## 9. 验收与验证方法

1. **构建与静态检查**：debug/release 构建通过，fmt/clippy/test 全绿。
2. **启动**：单进程常驻；桌面全屏壁纸可见；顶部菜单栏、底部 Dock 置顶显示；Windows 任务栏隐藏。
3. **Dock**：悬停放大 + 名称气泡；点击访达打开资源管理器、终端打开 Windows Terminal/PowerShell、浏览器打开默认浏览器、废纸篓打开回收站；设置打开设置窗口。
4. **启动台**：点击 Dock 启动台图标全屏打开，应用网格显示真实快捷方式与图标；搜索过滤生效；Esc 关闭；点击应用真实启动并关闭启动台。
5. **菜单栏**：Apple 菜单弹出，关于本机打开设置-关于页；退出桌面壳后进程结束且 Windows 任务栏恢复。
6. **设置**：壁纸切换实时生效；显示桌面图标、隐藏任务栏、开机自启开关生效并写入 `shell.json`/注册表；刷新应用生效。
7. **多应用遮挡**：打开资源管理器并最大化，窗口内容位于菜单栏与 Dock 之间，不被遮挡。
8. **性能**：关闭其他操作后采样 5 秒，记录 Private Working Set、Working Set、CPU、句柄数、首帧时间，写入 `docs/reports/v2-shell-baseline.md`。
