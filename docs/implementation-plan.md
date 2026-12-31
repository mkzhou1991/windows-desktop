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
| 桌面层 | `WD Desktop` | 全屏 `0,0,W,H` | 普通（置于普通窗口 Z 序底部） | 壁纸 + 桌面图标；每次激活本进程的其他窗口（设置/Apple 菜单/启动台）后都会重新 `send_to_bottom`，避免同线程窗口一起被提升而盖住其他应用 |
| 玻璃着色层 | `WD Menu Veil` / `WD Dock Veil` | 菜单栏 `0,0,W,30`；Dock 卡片 `(x, y, 457×86, r26)`（物理 px 换算后） | Topmost（插在对应 `WD MenuBar` / `WD Dock` 正下方，仍高于普通窗口） | 原生 `WS_EX_LAYERED` 分层窗口（`WS_POPUP`、`WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`），`UpdateLayeredWindow` 提交预乘 BGRA 的 per-pixel-alpha 冷调深色渐变，圆角 SDF 抗锯齿；点击穿透、不抢焦点，普通窗口拖到下方时着色不消失 |
| 菜单栏 | `WD MenuBar` | 顶部 `0,0,W,30` | Topmost | 工具窗口，黑键透明 + `DwmEnableBlurBehindWindow` 玻璃；`WD Menu Veil` 位于其正下方提供磨砂着色；AppBar 预留顶部 30 逻辑 px |
| Dock | `WD Dock` | 底部居中 `(W-493)/2, H-142, 493×142` | Topmost | 黑键透明 + `DwmEnableBlurBehindWindow` + 动态 `SetWindowRgn`：静置为卡片 `(18,50,457,86,r26)`，悬停时为「卡片 ∪ 当前图标 84px 放大/气泡 lobe」，离开 180 ms 后恢复卡片；`WS_POPUP` 无标题栏样式 + 拦截 NC 绘制；`WD Dock Veil` 位于其正下方提供深色玻璃着色 |
| 启动台 | `WD Launchpad` | 全屏 `0,0,W,H` | Topmost | 默认隐藏；不透明窗口；壁纸 + 暗角渐变 + 毛玻璃搜索胶囊 |
| 设置 | `WD Settings` | 居中 `720×500` | 普通 | 不透明深色窗口（DWM 圆角）；石墨渐变侧栏 + 不透明详情面板；可拖动标题栏 |
| Apple 菜单 | `WD AppleMenu` | `10, 30, 224×138` | Topmost | 默认隐藏；窗口与卡片同尺寸，黑键 + DWM 亚克力（`0xE8202028`）+ DWM 圆角 |

DPI：所有逻辑尺寸乘以当前缩放因子（`GetDpiForSystem()/96.0`，本机 200%）。

### 3.2 Win32 集成要点

- **HWND 定位**：每个 Slint Window 设置唯一 `title`，启动后按进程 + 窗口标题枚举 `EnumWindows` 找到 HWND。
- **工具窗口与原生非客户区（NC）绘制陷阱（Dock 底部白线根因）**：
  - 对菜单栏/Dock/桌面/启动台/弹层设置 `WS_EX_TOOLWINDOW`，不出现在任务栏和 Alt+Tab。
  - winit 对 `no-frame` 窗口**仍保留 `WS_CAPTION | WS_THICKFRAME` 等原生边框样式**，平时靠 `WM_NCCALCSIZE` 把客户区撑满来隐藏边框。但本壳的 Dock/菜单栏使用 `WS_EX_LAYERED` + 纯黑键 + 自定义 `SetWindowRgn` 区域，当点击 Dock 图标打开设置/资源管理器等其他窗口、焦点/激活状态变化时，`DefWindowProc` 会接手 `WM_NCACTIVATE`/`WM_NCPAINT` 按系统主题重绘非客户区：白色标题栏背景填满气泡凸出区域（6 个白色圆角块）、沿卡片底边直段画出 1 物理像素纯白线（`RGB(255,255,255)`），窗口标题 `WD Dock` 被区域裁剪后只剩 “Dock” 出现在第一个气泡位置。
  - 该现象与 DWM 边框色、圆角偏好或 `DwmEnableBlurBehindWindow` 无关：实测调整 `DWMWA_BORDER_COLOR`（NONE/默认/深色/黑色）、关闭/开启 blur behind、改 `DWMWA_WINDOW_CORNER_PREFERENCE` 均无法消除。
  - **修复**：`make_tool_window` 主动剥离 `WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_DLGFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX` 并补上 `WS_POPUP`，用 `SetWindowPos(..., SWP_FRAMECHANGED)` 生效；同时在 `shell_wndproc` 子类钩子中拦截 `WM_NCACTIVATE`（先再次剥离样式——winit 在激活切换时可能把旧样式写回——然后直接返回 `1`）与 `WM_NCPAINT`（直接返回 `0`），彻底禁止非客户区绘制。实测点击设置打开/关闭、悬停各图标后 Dock 区域底边纯白像素为 0、气泡保持深色 `#1C1C24`、窗口样式稳定为 `0x96000000`（`WS_POPUP`）。
- **色键透明与毛玻璃**：需要透出桌面/背后窗口的玻璃窗口统一使用纯黑键 `enable_glass_key`（`WS_EX_LAYERED` + `SetLayeredWindowAttributes(LWA_COLORKEY = 0x000000)`），抗锯齿文字边缘与黑底混合形成不可见暗边；透明区域自动点击穿透。常规弹窗仍保留 `enable_color_key`（品红 `#FF00FE`）作为备选。
- **DWM 背景与圆角裁剪（M7 关键结论）**：
  - `SetWindowCompositionAttribute(ACCENT_ENABLE_ACRYLICBLURBEHIND=4)` 的亚克力层填满整个窗口矩形并**无视 `SetWindowRgn`**，在 Dock 的 26px 圆角卡片外会留下矩形玻璃底板伪影；`DwmEnableBlurBehindWindow` 与 DWM 圆角偏好则遵循窗口区域。
  - **菜单栏 / Dock**：先 `SetWindowCompositionAttribute(AccentState=0)` 关闭亚克力，再 `DwmEnableBlurBehindWindow(DWM_BB_ENABLE)`，配合 `SetWindowRgn` 圆角卡片区域 → 圆角干净、桌面透出。Slint 软件光栅在纯黑键上无法绘制真正半透明 tint（alpha 会被压成不透明暗色），早期把深色渐变纱层画在桌面层 `desktop.slint` 中；一旦普通窗口被拖到菜单栏/Dock 下方就会盖住桌面层纱层，卡片背景随之“消失”。现改为两个独立的原生 topmost per-pixel-alpha 分层窗口 `WD Menu Veil` / `WD Dock Veil`（`crates/app-platform/src/veil.rs`），由 `UpdateLayeredWindow` 直接提交预乘 BGRA 像素（菜单栏 `rgb(10,12,26)` alpha `0x94→0xAD`；Dock 三段 `rgb(12,13,26)` alpha `0x8C→0xA0→0xB8`），圆角用有符号距离场抗锯齿；通过 `veil::place_below(veil, anchor)` 插在对应 `WD MenuBar` / `WD Dock` 正下方、仍高于普通窗口，因此任何普通窗口经过下方时着色始终可见。`desktop.slint` 中的旧纱层已删除，避免双层叠加。
  - **Apple 菜单**：窗口尺寸精确收缩为卡片尺寸 `224×138`，使用亚克力 `0xE8202028` + `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE=ROUND)`，亚克力填满整窗并被 DWM 裁成 8px 圆角 → 真正的背景模糊 + 深色着色，白色菜单文字在任意窗口上都清晰。
  - **Dock 悬停放大与动态区域**：Dock 窗口加高 20px 透明顶部净空（`493×142`），卡片仍为 `(18,50,457,86)`（屏幕位置不变，AppBar 预留仍按底边向上 92 逻辑 px）。DockItem 常态图标 52px（item `y=14`），悬停 84px（约 1.6×，item `y=-18`，底边与中心锚定），150 ms ease-out；名称气泡高 24px，悬停位于 item `y=-50`（窗口 `y=4..28`）。放大图标顶部浮出卡片 14px，因此 `DockWindow` 暴露 `hover-changed(int,bool)`：`bridge.rs` 的 `update_dock_region` 在悬停时把窗口区域设为「卡片 ∪ 当前图标 84px 宽 hover lobe（窗口逻辑 `(center-42, 3, 84, 47, r9)`）」，离开后经 `slint::Timer::single_shot(180 ms)` 并用 generation 计数防竞态恢复卡片区域；动画在删区域前完成，tooltip 与放大图标不会被裁剪。
- **置顶**：Slint `always-on-top: true` + 兜底 `SetWindowPos(HWND_TOPMOST)`。
- **隐藏任务栏**：`FindWindowW("Shell_TrayWnd")` → `ShowWindow(SW_HIDE)`；退出时 `SW_SHOW` 恢复。
- **工作区保留（AppBar）**：菜单栏与 Dock 的 HWND 通过 `SHAppBarMessage(ABM_NEW / ABM_QUERYPOS / ABM_SETPOS)` 分别在屏幕顶/底预留；菜单栏固定 30 逻辑 px，Dock 以卡片上沿（屏幕底向上 92 逻辑 px）为目标动态计算需补充的底边高度，最大化其他应用不会被菜单栏和 Dock 遮挡；退出时 `ABM_REMOVE`。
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

- **风格**：macOS Sonoma 深色模式——悬浮圆角卡片、真实透出桌面并带冷调着色的毛玻璃、高光描边、精致写实图标与 SF 风格中文排版（Microsoft YaHei UI）。
- **配色**：不透明面板 `#1C1C1E`，卡片 `#2C2C2E`，分隔线 `#3A3A3C`，主文字 `#F5F5F7`，次文字 `#98989D`，强调蓝 `#0A84FF`，关闭红 `#FF5F57`，最小化黄 `#FEBC2E`，最大化绿 `#28C840`。
- **壁纸与毛玻璃着色**：三套内置渐变方案（索诺玛 / 蒙特雷 / 大苏尔），由桌面层、启动台与设置预览共用同一 `wallpaper` 枚举。菜单栏与 Dock 的深色磨砂着色由原生 topmost 分层 veil 窗口（`WD Menu Veil` / `WD Dock Veil`，预乘 BGRA + SDF 圆角）提供，普通窗口拖到菜单栏或 Dock 下方时依然保持深色玻璃背景。
- **顶部菜单栏**：高 30 逻辑 px，纯黑键 + DWM 模糊背景，下方叠 `WD Menu Veil` 着色层，底部 1px 分隔线。Apple 图标为单轮廓矢量路径（右侧内凹形成咬口，不再使用不透明遮挡圆）；当前前台应用名称与菜单随窗口变化，右侧状态区（Wi‑Fi、电池、搜索、控制中心）与实时时钟贴右。所有行内元素 24px 行高、13px 字号、交叉轴居中，菜单项宽度按文字宽度 + 20px 自适应。
- **Dock**：窗口 `493×142` 逻辑 px，卡片 `(18,50,457,86)`、圆角 `26px`；卡片内部不画硬描边、高光或分隔横线（1px 描边在深色玻璃上会形成突兀的上下两条亮线），轮廓由正下方圆角 26px 的 `WD Dock Veil` 深色磨砂层自然形成；`WS_POPUP` 无标题栏样式并拦截 `WM_NCACTIVATE`/`WM_NCPAINT`，确保打开其他窗口后不会出现底部白线或白色气泡块；窗口区域静置仅卡片，悬停时动态并上当前图标的放大/气泡 lobe，离开 180 ms 后恢复；6 个图标位等距排布（`launchpad / finder / browser / terminal / settings / trash`），图标资源为 256×256 透明 PNG（`@image-url("assets/*.png")` 编译期内嵌），常态 52px、悬停放大至 84px（约 1.6×，顶部浮出卡片 14px）；悬停时在放大图标上方弹出不透明深色名称气泡（`#1C1C24`、圆角 8px/逻辑高 24px），运行指示点为 4px 白色圆点。
- **Apple 菜单**：`224×138` 浮动菜单，亚克力深色磨砂 + 8px 圆角 + 1px 浅色描边 + 顶部高光；菜单行高 30px，悬停整行 `#0A84FF` 蓝底白字，危险项“退出桌面壳”为 `#FF6961`，分隔线 `#4A4A58`。
- **启动台**：全屏壁纸背景 + 上浅下深的暗角渐变，使原有色彩更通透；顶部居中毛玻璃搜索胶囊（360×40，圆角 20，半透明白底 + 白色描边 + 矢量放大镜），下方为应用计数提示；6 列网格、磁贴 128×132、应用图标 68px、名称 12px 单行省略、悬停显示半透明高亮底。
- **设置窗口**：左侧 190px 石墨渐变侧栏（`#2C2C36 → #1E1E26`，右侧 1px 分隔线、交通灯、标题、四个分区与选中蓝底 `#2C5590`），右侧不透明 `#1C1C1E` 详情面板（外观壁纸卡片、桌面与 Dock 开关、通用、关于本机含设置图标）；拖动标题栏移动窗口。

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

- `window.rs`：窗口按标题查找、工具窗口/置顶/色键透明、标题栏拖动子类化、单实例激活消息转发、显示器尺寸与 DPI、居中；`enable_glass_key`（纯黑键）、`enable_color_key`（品红键）、`enable_acrylic`（DWM 亚克力，动态加载 `SetWindowCompositionAttribute`）、`enable_blur_behind`（关闭亚克力后启用 `DwmEnableBlurBehindWindow`）、`set_rounded_region`（圆角卡片与可选圆角矩形合并区域，Dock 用动态单 lobe 区域）、`send_to_bottom`（把桌面层压回普通窗口 Z 序底部）、`apply_dark_rounded`（暗色标题 + DWM 8px 圆角）；`foreground_app_info()` 读取前台窗口进程名与标题（通过 `GetForegroundWindow` + `QueryFullProcessImageNameW`，忽略本壳自身进程窗口）。
- `veil.rs`：原生 topmost per-pixel-alpha 玻璃着色分层窗口（`WD Menu Veil` / `WD Dock Veil`），`create_menu_veil` / `create_dock_veil` / `place_below(veil, anchor)` / `destroy`；`UpdateLayeredWindow` 提交预乘 BGRA，圆角 SDF 覆盖抗锯齿，含端点/中点色值、圆角覆盖与预乘像素单元测试。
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
| M7 | 毛玻璃视觉重构 + 6 枚写实 PNG 图标 + Apple 菜单亚克力 / 设置 / 启动台质感升级 | `style(ui): 重做 macOS 毛玻璃界面与写实图标` / `docs: ...` |
| M8 | Dock 玻璃背景在窗口下方保持可见（原生 veil 窗口）+ 悬停放大 52→84px 浮出卡片 + 桌面层 Z 序修复 | `fix(ui): ...` / `docs: ...` |

每个阶段独立提交并推送到 `origin/main`；提交前执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。

**当前实现状态（2026-12-31）**：M0–M4 已完成并推送——`5294dea`（M0 文档）、`8f3909a`（M1 core）、`54ae966`（M2 platform）、`f9210c5`（M3 桌面层/菜单栏/Dock）、`5159622`（M4 启动台/系统设置/Apple 菜单）。M5 性能与验证基线见 [`docs/reports/v2-shell-baseline.md`](reports/v2-shell-baseline.md)：release 进程 Working Set 72.7 MB、Private 40.5 MB、空闲 CPU 约 93.8 ms/5 s、启动 `ui_shown_ms=110 ms`。M6/M7 的 UI 反馈修复与毛玻璃重构已推送；M8 完成 Dock 玻璃着色 veil 窗口、悬停放大 52→84px 与桌面层 Z 序修复（详见下方 M8 备注）。后续迭代围绕本方案继续。

### 实现备注（M3 / M4 实测记录）

- **Slint 八位颜色格式是 `#RRGGBBAA`，不是 `#AARRGGBB`**：透明度必须写在末尾（如 `#FFFFFF26` 表示 15% 白、`#0A84FF3D` 表示 24% 蓝）。按 ARGB 书写会被解析成不透明青色/亮色，菜单栏悬停、Dock 描边、启动台搜索框均受影响。
- **壁纸**：采用「多层线性渐变底色 + 若干超大子矩形内的 `@radial-gradient(circle, ...)` 光斑」，渐变在矩形边缘前衰减到 alpha=0，无需模糊滤镜即可得到 macOS 风格柔光渐变，软件光栅下无硬边。
- **弹窗窗口按需显示**：Launchpad / 系统设置 / Apple 菜单在启动时只创建 Slint 组件不 `show()`，首次打开后再显示，并由 25 ms 定时轮询按标题找到 HWND 后套用 Win32 样式（色键透明、置顶、圆角、可拖动标题区）。避免启动时弹窗抢焦或闪烁。
- **启动台图标性能**：`SHGetFileInfoW` 每个快捷方式约 10–25 ms，若在打开启动台时同步加载 96 个应用会卡 2.4 s。现改为启动后在后台线程预提取 RGBA，UI 线程定时吸收并转换为 `slint::Image`，图标未就绪时先显示彩色首字磁贴；实测预加载完成后打开启动台重建模型 `elapsed_ms=0`。
- **AppBar 工作区**：隐藏 `Shell_TrayWnd` 后其原 AppBar 预留不会释放（约 48 逻辑 px），Dock 的底部保留高度按 `当前工作区底边 - (屏幕高 - Dock 卡片上沿)` 动态计算（2880×1800@2x 实测仅需 72 物理 px），最大化窗口底边正好贴齐 Dock 卡片上沿。
- **渲染坐标**：Slint 软件渲染下全屏 Launchpad 采用不透明窗口；Dock / 菜单栏 / Apple 菜单在 M7 起改为纯黑键 + DWM 背景（详见 M7 备注）；系统设置窗口使用 Win32 子类化实现顶部 52 逻辑 px（左侧 84 px 交通灯除外）可拖动。

### 实现备注（M6 UI 反馈修复）

- **菜单栏跟随前台应用**：`bridge.rs` 的 200 ms 定时器调用 `window::foreground_app_info()`，仅在前台进程名或窗口标题变化时更新 Slint 的 `active-app` 与 `menu-titles` 模型。前台是本壳自身的菜单栏/Dock/设置/启动台时返回 `None`，保留上一次外部应用，不会因点击 Apple 菜单或打开设置而跳回“访达”；启动时若无外部前台窗口则回退“访达”。
- **菜单栏排版**：Apple 按钮、应用名、菜单项、状态图标、日期与时钟全部统一为 24px 行高并交叉轴居中；`MenuTitle` 宽度按文字 `preferred-width + 20px` 自适应，四字菜单（如“历史记录”）不再被 46px 固定宽度截断。外层 `HorizontalLayout` 不能写 `alignment: start`——在 Slint 中该属性会接管主轴余量分布，导致 `horizontal-stretch: 1` 的弹性占位失效、右侧状态区挤在菜单后面；移除后状态区正确贴右。
- **Dock 图标与居中**：图标全部改为按容器比例绘制的矢量渐变图形（48px 与悬停 58px 均保持清晰与圆角一致）；卡片宽度按 `内边距 + 图标项 + 间距 + 分隔线` 精确算出 425px，布局使用 `alignment: center; cross-axis-alignment: center`，图标、运行点与左右分隔线全部严格居中；悬停名称气泡上移到 Dock 窗口内部顶端（y=4 逻辑 px），不再压住放大后的图标。
- **验证**：Chrome 前台时菜单栏显示 “Google Chrome + 浏览器菜单” 且右侧状态区贴右；切换到 Windows 终端后 200 ms 内更新为 “终端 + 文件/编辑/查看/窗口/帮助”；新 Dock 截图确认 7 个图标位与分隔线居中对称、图标样式升级。

### 实现备注（M7 毛玻璃视觉重构）

- **写实 PNG 图标**：Dock 六枚图标改为 AI 生成 / 挑选的 macOS Big Sur–Sonoma 风格 256×256 透明 PNG（`apps/desktop/ui/assets/{launchpad,finder,browser,terminal,settings,trash}.png`，共约 460 KB），在 `dock.slint` 中通过 `@image-url("assets/xxx.png")` 编译期内嵌，零运行时 IO；常态 52px（M8 起悬停 84px），配合 `image-fit: contain`。Apple 图标改为单条矢量轮廓 path（右侧内凹咬口），修复旧版用 `Theme.menubar-bg` 实色圆做“咬口”在玻璃底上露出黑色圆斑的问题。
- **Dock 圆角卡片与悬停气泡**：M7 时 Dock 窗口 `493×122`、卡片 `(18,30,457,86,r=26)`，静态并集区域「卡片 ∪ 6 个气泡」；M8 已升级为 `493×142`、卡片 `(18,50,457,86)` 与「卡片 ∪ 当前悬停图标 lobe」动态区域（详见 M8 备注）。卡片无描边设计保留（去掉早期 `#6C6C7C` 1px 外框与顶部 `#8E8EA0` 镜面线，避免在深色玻璃上出现上下两条生硬的亮线）。<br>**白线/白块根因与修复**：用户反馈“点开菜单工具后下方仍有白色横线”。像素级排查确认白线位于卡片底边直段（`y=1787`，814 个连续纯白 `RGB(255,255,255)` 像素），点击设置后 6 个气泡凸出区域也会被填成白色并出现标题残字 “Dock”。根因是 winit `no-frame` 窗口仍带 `WS_CAPTION | WS_THICKFRAME` 样式，焦点切换时 `DefWindowProc` 的 `WM_NCACTIVATE`/`WM_NCPAINT` 非客户区绘制把白色标题栏背景与标题文字画进了自定义区域；现已在 `make_tool_window` 中剥离全部原生边框样式并改为 `WS_POPUP`，且在 `shell_wndproc` 中拦截 `WM_NCACTIVATE`（重新剥离样式并返回 1）与 `WM_NCPAINT`（返回 0）。
- **亚克力陷阱**：`ACCENT_ENABLE_ACRYLICBLURBEHIND` 会无视 `SetWindowRgn` 在 Dock 窗口外圈绘制矩形玻璃底板（实测截图可见 493×122 矩形伪影，移除 region + DWM 圆角仍只是整窗 8px 圆角）。因此：
  - **菜单栏 / Dock** 改为 `enable_glass_key` + `enable_blur_behind`（先 `AccentState=0`，再 `DwmEnableBlurBehindWindow`，返回 HRESULT `0=S_OK` 已修正判定为 `== 0`）+ `SetWindowRgn`。Win11 上该组合主要提供窗口级透明且遵循区域裁剪，本身几乎不产生模糊；所需的“磨砂深色”在 M7 由桌面层纱层提供，M8 起改由常驻 topmost 的 `WD Menu Veil` / `WD Dock Veil` per-pixel-alpha 原生分层窗口提供（详见 M8 备注）。
  - **Slint 黑键上的 alpha 限制**：软件光栅在纯黑键背景上做 alpha 混合会预乘为不透明暗色（无法再用 Slint 半透明色给玻璃加 tint，否则会遮住桌面透出），所以玻璃着色由独立原生 veil 窗口负责，而不是画在 Slint 黑键窗口内部。
  - **Apple 菜单**：窗口收缩为与卡片同尺寸的 `224×138`，使用 `enable_glass_key` + `enable_acrylic(0xE8202028)` + `apply_dark_rounded`（`DWMWA_WINDOW_CORNER_PREFERENCE=ROUND`）——亚克力整窗填充被 DWM 裁成 8px 圆角，实现真正背景模糊 + 深色着色，任意浅色窗口上文字都清晰可读。
- **系统设置**：放弃透明侧栏方案（黑键+亚克力会让整个窗口散成两块浮层，浅色桌面下轮廓丢失），改为不透明深色窗口 + DWM 圆角；侧栏使用石墨竖向渐变 + 1px 分隔线，详情面板 `#1C1C1E` 保持 macOS 设置的两栏层次。
- **启动台**：壁纸背景保留，叠加由浅到深的暗角渐变提升色彩通透感；搜索框改为 360×40 圆角 20 的毛玻璃胶囊 + 矢量放大镜；磁贴放大为 128×132、应用图标 68px、行高 144、6 列总宽 830px 居中，标签保持 12px 单行省略。
- **验证**：debug 实机 2880×1800@200% 截图逐项确认：菜单栏玻璃与 Apple 标志无黑斑、Dock 圆角卡片无矩形底板且悬停“访达”气泡与放大正常、Apple 菜单为深色亚克力圆角面板、系统设置两栏完整、启动台 96 个应用图标与毛玻璃搜索框显示正常。`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（26 项测试）全部通过；渲染仍为软件光栅，未增加额外常驻定时器，玻璃与圆角由 DWM 合成。白线修复后在纯色测试背景与真实桌面上逐项复测：静置、依次悬停 6 个图标、点击设置打开/关闭设置、再悬停访达与移开鼠标，卡片底边 `y=1787` 纯白像素始终为 0、气泡背景区域无纯白块、tooltip 内部采样为 `RGB(28,28,36)`（`#1C1C24`），窗口样式稳定为 `WS_POPUP`（`0x96000000`）。

### 实现备注（M8 Dock 玻璃背景与悬停放大修复）

- **问题 1：窗口移到 Dock 下方后卡片背景消失**。根因是菜单栏/Dock 只是黑键透明 + DWM 透明，真正的深色磨砂着色来自桌面层 `desktop.slint` 的纱层；普通应用窗口被拖到菜单栏/Dock 下方时会盖住整屏桌面层，Dock/菜单栏窗口内只剩纯黑键透明，卡片背景看起来“没了”。修复：
  - 新增 `crates/app-platform/src/veil.rs`：创建 `WD Menu Veil`（全宽×30 逻辑 px）与 `WD Dock Veil`（卡片精确位置 457×86 逻辑 px），类名 `WDGlassVeilWindow`；用 `UpdateLayeredWindow` 提交预乘 BGRA 的 per-pixel-alpha 冷调深色渐变，圆角用有符号距离场抗锯齿；样式 `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST` + `WS_POPUP`，`WM_NCHITTEST` 返回 `HTTRANSPARENT`，点击穿透、不抢焦点。
  - `bridge.rs::apply_chrome` 在首轮定位后创建两个 veil，并调用 `veil::place_below(veil, anchor)` 插到对应 `WD MenuBar` / `WD Dock` 正下方（仍高于普通窗口）；`shutdown` 销毁 veil；`desktop.slint` 删除旧纱层 Rectangle。
  - 着色强度：菜单栏 `top rgb(10,12,26) alpha 0x94 → bottom 0xAD`；Dock `top rgb(12,13,26) 0x8C → 0.55 rgb(12,13,26) 0xA0 → bottom rgb(6,7,16) 0xB8`。在接近白色的测试窗口（`RGB(245,245,247)`）上方实测：菜单栏采样 `RGB(96,98,107)`、Dock 卡片顶部 `RGB(115,115,123)`，卡片外仍为测试窗原色，轮廓清晰、文字可读。
- **问题 2：悬停放大太小**。Dock 窗口 `493×122 → 493×142`，卡片仍在窗口 `(18,50,457,86)`（屏幕位置/尺寸不变，AppBar 预留仍按屏幕底向上 92 逻辑 px）；新增 20px 透明顶部净空。`DockItem` 64×78 位于卡片内居中：常态图标 52px（item `y=14`），悬停 84px（约 1.6×，item `y=-18`，底边与中心锚定），150 ms ease-out；名称气泡高 24px，悬停位于 item `y=-50`（窗口 `y=4..28`），120 ms 过渡。恢复 `DockWindow.hover-changed(int,bool)` 回调：悬停时窗口区域 = 卡片 ∪ 当前图标 84px 宽 hover lobe（窗口逻辑 `(center-42, 3, 84, 47, r=9)`，`center=[62,134,206,278,359,431]` 对应各 item 中心），离开后经 `slint::Timer::single_shot(180 ms)` 且带 generation 计数恢复卡片区域；动画在删区域前完成，因此放大图标顶部浮出卡片 14px 与上方 tooltip 均不会被裁剪。
- **顺带修复：打开设置后桌面层盖住普通窗口**。`WD Desktop` 与 `WD Settings` 同属 Slint 主线程，Windows 激活设置窗口时会把同线程的顶层全屏桌面层一起提到普通窗口 Z 序顶部，导致其他应用被壁纸遮挡。新增 `bridge.rs::keep_desktop_below_windows`：在配置/唤起设置、Apple 菜单、启动台并 `bring_to_front` 后立即对 `WD Desktop` 调用 `send_to_bottom`（`HWND_BOTTOM`）。实测打开设置后浅色测试窗口及其他应用仍在壁纸与设置窗口之间可见。
- **验证**：debug 版实机 2880×1800@200% 受控测试（浅色测试窗铺在下方）：静置卡片 `RGB(115,115,123)`、菜单栏 `RGB(96,98,107)`；悬停设置图标放大至 84px 且气泡完整、无裁剪、卡片底边 `y=1787` 纯白像素为 0；移开鼠标后区域恢复卡片、无气泡/着色残留；点击打开设置后浅色窗口仍可见、Dock 与菜单栏着色保持。`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（29 项测试，含 veil 新增 3 项）全部通过。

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
