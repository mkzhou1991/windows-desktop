# Windows Desktop 实现方案

> 文档状态：已定稿（v1.0）
> 适用范围：`windows-desktop` 仓库全部开发与迭代工作
> 维护约定：本文档是本项目的技术实现基准。后续每个迭代开始前先对照本文档；涉及技术路线、架构分层、性能指标、目录结构、发布方式的变更，必须同步更新本文档并在「变更记录」中登记。

---

## 1. 项目定位与目标

用 **Rust** 编写一款运行在 Windows 上的桌面工具，界面采用 **macOS 视觉风格**，并且 **性能优先**。

### 1.1 核心目标

| 目标 | 说明 |
|---|---|
| 性能优先 | 低内存、快冷启动、空闲低 CPU、高帧率；所有性能指标可量化、可回归 |
| 纯 Rust 实现 | 界面、业务、平台集成全部使用 Rust，不引入 WebView、不依赖浏览器运行时 |
| macOS 视觉语言 | 自绘标题栏与红黄绿三灯、圆角窗口、半透明侧边栏、卡片式布局、精致控件、深浅色主题 |
| 原生 Windows 体验 | 保留 Windows 的窗口吸附、DPI 缩放、托盘、系统通知等原生行为，不为「像 Mac」牺牲可用性 |
| 可迭代 | UI 与核心逻辑解耦，功能可持续叠加，核心逻辑可独立测试与基准测试 |
| 小体积分发 | 单个可执行文件即可运行，安装包体积可控 |

### 1.2 非目标（当前阶段不做）

- 不做跨平台（macOS / Linux）适配，但核心 crate 保持平台无关，为将来留余地。
- 不做插件系统、脚本引擎等重扩展能力（确有需求时再单独立项）。
- 不照搬 Apple 商标、受限制字体（如 SF Pro）和专有图标资源，只还原其视觉语言。

---

## 2. 技术选型

### 2.1 方案对比

| 方案 | 渲染方式 | 性能表现 | macOS 风格还原度 | 结论 |
|---|---|---|---|---|
| **Slint** | Rust 原生渲染（Skia / FemtoVG / 软件后端） | 低内存、快启动、无 IPC 序列化开销 | 高：自带 Cupertino 风格组件，可深度定制 | **采用** |
| iced | 纯 Rust + wgpu | 好 | 中：控件朴素，打磨成本高 | 备选 |
| egui | 即时模式 GPU 绘制 | 轻量但持续重绘功耗不占优 | 中低 | 不采用 |
| Tauri 2 | WebView2（Chromium） | 内存与启动开销大，跨 JS/Rust 边界有序列化成本 | 最高 | 不采用（性能优先） |

**选型结论：Slint（首选）。** 纯 Rust 声明式 UI（`.slint` 文件 + Rust 逻辑），原生渲染、单 exe 分发、不依赖 WebView2。

### 2.2 渲染后端策略

Slint 支持多种渲染后端，本项目按以下优先级选择和验证：

| 后端 | 特点 | 用途 |
|---|---|---|
| **Skia**（首选） | GPU 加速，模糊、阴影、抗锯齿质量最好 | Windows 10/11 默认后端 |
| FemtoVG | 基于 OpenGL，依赖显卡驱动 | Skia 不可用时的备选 |
| Software | CPU 软件渲染，无 GPU 依赖 | 远程桌面、虚拟机、老旧显卡兜底 |

最终后端在 M0 阶段通过基准测试确定，要求同时满足第 4 章性能指标；需在 `Cargo.toml` 中显式声明所选渲染后端特性，避免打包多余后端。

### 2.3 许可证约束（重要）

- 仓库当前协议为 **Apache-2.0**。
- Slint 采用多许可模式（GPLv3、商业授权等，具体以 Slint 官方最新 License 条款为准）。**若项目以闭源方式分发，必须在引入依赖前确认适用的授权路径，或调整仓库协议。** 此项列为 M0 开工前必须确认的阻塞项（见第 11 章）。

### 2.4 依赖清单（最小化原则）

仅引入必要依赖，优先标准库；新增依赖需在 PR 中说明理由并评估体积、维护状态与许可证。

| 类别 | 依赖 | 用途 |
|---|---|---|
| UI | `slint` | 界面声明与渲染 |
| Windows 平台 | `windows-sys`（或 `windows`） | Win32 / DWM 接口调用 |
| 序列化 | `serde`、`serde_json` | 配置读写 |
| 日志 | `tracing`、`tracing-subscriber`、`tracing-appender` | 结构化日志与滚动文件 |
| 错误 | `thiserror`（库层）、`anyhow`（应用层） | 统一错误类型 |
| 并发 | `std::sync::mpsc::sync_channel`（标准库）；按需 `rayon` / `tokio` | 线程通信、并行计算、异步 IO |
| 平台能力 | `raw-window-handle`、`tray-icon`（待 M1 验证） | 获取 HWND、系统托盘 |
| 开发期 | `criterion`、`samply` / `cargo-flamegraph` | 基准测试与性能剖析 |

> 说明：CPU 密集并行计算用 `rayon`；仅当出现网络或大量异步 IO 时引入 `tokio`，不预先引入。

---

## 3. 总体架构

### 3.1 分层设计

```text
┌─────────────────────────────────────────────────────────────┐
│  apps/desktop（UI 层，运行在 UI 主线程）                      │
│  .slint 界面 · MacTitleBar/Sidebar 等定制组件 · 主题 Token     │
│  轻量视图状态 · 自定义 Model · 事件 → command 转发            │
└───────────────────────────┬─────────────────────────────────┘
                            │ 命令调用（直接函数调用）
                            │ 结果回传（限频回调 + 有界通道）
┌───────────────────────────▼─────────────────────────────────┐
│  crates/app-core（应用核心，纯 Rust，无 UI 依赖）              │
│  业务用例 · 任务调度与取消 · 状态管理 · 配置 · 错误 · 日志      │
└───────────────┬─────────────────────────────┬───────────────┘
                │                             │
┌───────────────▼──────────────┐  ┌───────────▼───────────────┐
│  crates/app-platform         │  │  工作线程池                │
│  Windows 专用平台能力封装     │  │  rayon / tokio / 专用线程  │
│  DWM · 命中测试 · 托盘 · 通知 │  │  热点逻辑 · 文件 · 解码    │
│  单实例 · 开机自启 · DPI      │  └───────────────────────────┘
└──────────────────────────────┘
```

**核心原则：UI 线程只负责绘制和轻量交互，绝不执行重计算、磁盘扫描、编解码等耗时操作。**

### 3.2 线程模型与数据流

1. **UI 主线程**：驱动 Slint 事件循环，处理输入事件与属性绑定，只做轻量状态更新。
2. **工作线程**：业务任务提交到线程池执行，通过 `CancellationToken`（原子标志）支持取消。
3. **结果回传**：
   - 工作线程 → UI 线程统一使用 `slint::invoke_from_event_loop` 或 `Weak::upgrade_in_event_loop`。
   - 高频数据（进度、日志、监控指标）在 Rust 侧 **合并 / 节流到 10–30 Hz** 后批量推送，禁止逐条刷新界面。
   - 生产端与消费端之间使用**有界通道**（`sync_channel`），防止后台生产过快撑爆内存。
4. **背压策略**：通道满时高频进度类消息丢弃旧值只保留最新值（latest-wins）；关键结果消息阻塞等待或降速。
5. **错误处理**：核心层返回 `Result<T, AppError>`；UI 层对用户展示可读提示（Toast / 内联错误），完整错误链写入日志。

### 3.3 目录结构

```text
windows-desktop/
├─ Cargo.toml                      # workspace 根
├─ rust-toolchain.toml             # 固定 Rust 工具链版本
├─ rustfmt.toml / clippy 配置
├─ LICENSE                         # Apache-2.0
├─ README.md
├─ docs/
│  ├─ implementation-plan.md       # 本文档
│  └─ reports/                     # 性能基线、基准测试报告
├─ .github/workflows/ci.yml        # CI：fmt / clippy / test / build
├─ crates/
│  ├─ app-core/                    # 纯 Rust 业务核心（零 UI 依赖）
│  │  └─ src/
│  │     ├─ lib.rs
│  │     ├─ config.rs              # 配置模型、加载、保存、迁移
│  │     ├─ error.rs               # thiserror 错误定义
│  │     ├─ task.rs                # 任务调度、进度、取消
│  │     ├─ throttle.rs            # 限频/合并工具
│  │     └─ ...                    # 具体业务模块（待业务确定后补充）
│  └─ app-platform/                # Windows 平台能力封装
│     └─ src/
│        ├─ lib.rs
│        ├─ window.rs              # DWM 圆角、材质、暗色标题栏、命中测试
│        ├─ tray.rs                # 系统托盘
│        ├─ single_instance.rs     # 单实例
│        ├─ autostart.rs           # 开机自启
│        └─ notification.rs        # 系统通知
└─ apps/
   └─ desktop/                     # 应用入口与 UI
      ├─ build.rs                  # slint-build 编译入口
      ├─ Cargo.toml
      ├─ app.manifest              # PerMonitorV2 DPI、通用控件版本
      └─ src/
         ├─ main.rs                # 启动、日志、单实例、窗口初始化
         ├─ bridge.rs              # UI ↔ core 桥接
         ├─ models.rs              # Slint Model 适配（大列表虚拟模型）
         └─ ui/
            ├─ theme.slint         # 设计 Token：颜色、圆角、间距、字体
            ├─ widgets/            # MacTitleBar、TrafficLights、MacSidebar、MacCard 等
            └─ pages/              # 各功能页面与设置页
```

**依赖方向约束**：`apps/desktop` → `app-core`、`app-platform`；`app-platform` 不依赖 UI 和业务；`app-core` 不依赖任何 UI / Win32 接口。禁止反向依赖。

---

## 4. 性能指标与验收方法

### 4.1 性能预算（M0 实测基线后冻结）

| 指标 | 目标值 | 测量方法 |
|---|---|---|
| 冷启动（进程启动 → 首帧可交互） | 中位数 ≤ 400 ms | 应用内 `Instant` 埋点（`app.start` → `ui.first_frame`），连续 20 次取中位数与 P95；NVMe 环境、Release 构建 |
| 空载内存（专用工作集） | ≤ 80 MB | 任务管理器「内存(专用工作集)」或 `Get-Counter`，启动稳定后静置 1 分钟读取 |
| 空闲 CPU | 60 秒平均 < 1% | 任务管理器 / `Get-Counter`，无动画、无任务状态 |
| 交互帧耗时 | P95 ≤ 16.7 ms（稳定 60 FPS） | 拖动窗口、缩放、侧边栏开合、列表滚动时用 PresentMon 采集帧时间 |
| 大列表滚动 | 10 万行无明显掉帧 | 压测数据 + PresentMon；确认仅渲染可见项、增量通知生效 |
| 安装包体积 | ≤ 20 MB（参考目标） | 实际产物测量，M0 确定后端后修正 |
| 空闲功耗 | 无持续重绘、无空转 Timer | 代码审查 + 性能剖析验证 |

> 所有指标以 **Release 构建** 在真实目标机器上测量；开发机数据仅作参考。基准脚本与结果存入 `docs/reports/`，每次发布前回归一次并记录差异。

### 4.2 测量工具

- **启动/CPU/内存**：应用内 `tracing` 埋点、任务管理器、`Get-Counter`。
- **帧与呈现**：PresentMon（帧时间、丢帧）。
- **系统级剖析**：Windows Performance Recorder / Analyzer（WPR/WPA）定位启动与卡顿。
- **Rust 热点**：`samply` 或 `cargo flamegraph`，采样 release 构建（保留符号的独立构建）。
- **核心算法**：`criterion` 基准测试。

---

## 5. UI 设计规范（macOS 风格）

### 5.1 窗口与标题栏

- **无边框窗口**：Slint `Window { no-frame: true; }` 自绘全部窗口装饰。
- **红黄绿三灯**：直径 12 px、间距 8 px，位于标题栏左侧；悬停时显示 × / − / ⤢ 符号；非焦点窗口三灯置灰。
- **标题栏高度**：38–44 px，与工具栏融合，居中显示标题或页面标题。
- **窗口圆角**：未最大化时圆角 10–12 px；最大化时取消圆角并铺满工作区。
- **Windows 原生行为必须保留**：
  - 标题栏/工具栏空白区可拖动窗口，双击最大化/还原。
  - 通过 `WM_NCHITTEST` 返回 `HTCAPTION` 实现拖动；四边与四角返回对应缩放命中值。
  - 最大化按钮区域返回 `HTMAXBUTTON`，以触发 Windows 11 的 Snap Layouts（窗口吸附布局）。
  - 正确处理 `WM_NCCALCSIZE`、窗口非客户区绘制（DWM 阴影、边框边缘拖拽）。
  - 最小化、最大化、关闭走系统原生语义（`ShowWindow` / `PostMessage(WM_CLOSE)`）。
- **降级方案**：如果自绘无边框在特定系统版本出现兼容问题，退回「系统标题栏 + `DwmExtendFrameIntoClientArea` 扩展暗色标题栏」，保证可用性优先。

### 5.2 布局

- 经典 macOS 布局：顶部标题栏/工具栏 + 左侧半透明侧边栏（默认 220–250 px，可折叠、状态持久化）+ 右侧卡片式内容区 + 底部细状态栏。
- 内容区使用圆角卡片、留白充足、边框为 1 px 半透明细线、阴影轻柔。
- 自适应：最小窗口尺寸约束；窄窗口自动折叠侧边栏；多显示器不同 DPI 正常缩放。

### 5.3 设计 Token（统一在 `theme.slint` 定义）

| Token | 浅色 | 深色 |
|---|---|---|
| 窗口背景 | `#F5F5F7` | `#1E1E1E` |
| 卡片/面板背景 | `#FFFFFF` | `#2D2D2D` |
| 主文字 | `#1D1D1F` | `#F5F5F7` |
| 次文字 | `#6E6E73` | `#A1A1A6` |
| 强调色 | `#007AFF` | `#0A84FF` |
| 分割线 | `rgba(0,0,0,0.08)` | `rgba(255,255,255,0.10)` |
| 圆角（控件/卡片/窗口） | 6–8 px / 12–16 px / 10–12 px | 同左 |
| 间距体系 | 4 / 8 / 12 / 16 / 24 px | 同左 |
| 动效时长 | 120–200 ms，缓动曲线统一 | 同左 |

- **字体**：界面字体优先开源/免费商用字体（如 Inter / MiSans），中文回退 `Microsoft YaHei UI`；**不打包 SF Pro / 苹方**。使用系统字体回退链，减少安装包体积。
- **图标**：内置 SVG 线性图标集（Lucide 风格，1.5 px 线宽），编译进二进制，禁止运行时加载远程资源。
- **主题**：跟随 Windows 深浅色自动切换，支持手动覆盖并写入配置；切换时无闪烁。

### 5.4 材质与毛玻璃（性能与观感平衡）

- **Windows 11 22H2+**：通过 `dwmapi` 的 `DWMWA_SYSTEMBACKDROP_TYPE` 设置 Mica（主窗口）或 Acrylic（侧边栏区域受限使用）。
- **Windows 11 早期版本**：`DWMWA_MICA_EFFECT`（1029）兼容路径；失败则静默降级。
- **Windows 10**：DWM 不支持 Mica/Acrylic 系统背景材质，降级为纯色或半透明纯色，不自行叠加每帧实时模糊。
- **性能约束**：
  - 只对窗口主背景或侧边栏局部使用材质，**不对多个层叠区域开启实时模糊**。
  - 提供「降低透明度 / 关闭透明效果」设置项，默认尊重系统「透明效果」开关与「减少动画」设置。
  - 阴影使用预渲染九宫格贴图或轻量绘制，禁止大面积实时模糊。

### 5.5 控件规范

| 控件 | 实现方式 |
|---|---|
| 按钮 | 在 Slint Cupertino 风格基础上定制圆角、悬停/按下/禁用态 |
| Switch / CheckBox | 定制 Cupertino 风格开关 |
| Slider | 定制细轨道与圆滑块 |
| LineEdit / TextEdit | 圆角输入框、焦点环、占位符颜色统一 |
| 分段选择器 Segmented Control | Slint 原生组件 + 主题定制 |
| 下拉选择 ComboBox | 定制浮层圆角与阴影 |
| 滚动条 | 默认隐藏、滚动时显示（macOS 风格），支持悬停常显设置 |
| 对话框 / Toast | 应用内自绘轻量浮层，系统级提示才用原生 MessageBox/Toast |
| 列表 ListView | 配合自定义 `Model` 实现虚拟滚动（见 6.4） |

---

## 6. 核心模块设计

### 6.1 apps/desktop（UI 边界层）

- `main.rs`：初始化日志 → 解析命令行/单实例检测 → 加载配置 → 创建窗口并应用 DWM 效果 → 注册托盘/快捷键 → 启动 Slint 事件循环 → 首帧埋点。
- `bridge.rs`：把用户操作转成对 `app-core` 的调用；接收核心结果并更新 Slint 属性/模型。禁止在 UI 回调里写业务逻辑。
- `models.rs`：
  - 小规模列表直接用 `VecModel`。
  - 大规模列表实现自定义 `slint::Model`（按行索引返回轻量展示数据），只发送增量变更通知（`row_changed` / `row_added` / `row_removed`），不全量重建。
- UI 状态与业务状态分离：Slint 属性仅保存展示所需字段（显示文本、进度数值、状态枚举）。

### 6.2 app-core（业务核心）

| 模块 | 职责 | 关键设计 |
|---|---|---|
| `config` | 用户配置读写 | 路径 `%APPDATA%\windows-desktop\config.json`；带 `schema_version` 字段；预留迁移函数；**原子写入**（临时文件 + 重命名）；损坏时回退默认值并备份原文件 |
| `error` | 统一错误 | `thiserror` 定义分类（配置、IO、业务、平台）；实现用户可读文案 |
| `task` | 任务调度 | 任务状态机（排队/运行/完成/失败/取消）；原子取消标志；并发上限可配置；统一进度上报接口（Rust 内部回调，由 UI 层决定节流） |
| `throttle` | 高频消息合并 | 时间窗口合并、latest-wins，保证 UI 刷新频率 ≤ 30 Hz |
| 业务模块 | 具体工具功能 | 待业务需求确定后细化，独立子模块，配套单元测试与 benchmark |

**日志**：`tracing` 输出到 `%LOCALAPPDATA%\windows-desktop\logs\`，按天滚动、限制保留天数与总大小；默认 `info` 级别，支持环境变量临时开启 `debug`/`trace`。

### 6.3 app-platform（Windows 平台封装）

所有 `unsafe` Win32 调用集中在本 crate，并附 `// SAFETY:` 注释说明前提。

| 模块 | 实现要点 |
|---|---|
| `window.rs` | 获取 HWND（`raw-window-handle`）→ 子类化 WndProc 处理 `WM_NCHITTEST`（标题栏拖动/四角缩放/最大化按钮 Snap 命中）、`WM_NCCALCSIZE`、双击最大化；DWM 圆角 `DWMWA_WINDOW_CORNER_PREFERENCE`、系统背景材质 `DWMWA_SYSTEMBACKDROP_TYPE`、暗色模式 `DWMWA_USE_IMMERSIVE_DARK_MODE`；全部失败时静默降级 |
| `tray.rs` | 托盘图标 + 右键菜单（最小化到托盘、退出）；关闭行为可配置（关闭到托盘 / 直接退出），需在设置页显式说明 |
| `single_instance.rs` | 命名互斥量检测已有实例；通过窗口消息/命名管道唤起已有窗口到前台 |
| `autostart.rs` | 读写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，用户级权限，不需要管理员 |
| `notification.rs` | 系统 Toast 通知，失败时退回应用内通知 |

### 6.4 性能关键设计

1. **UI 线程零重活**：所有 IO、解析、编解码、压缩、网络全部在工作线程；UI 回调函数内不允许出现 `std::fs`、阻塞等待或大循环。
2. **高频数据限流**：进度、日志、监控类数据在核心层合并后以 10–30 Hz 推送到 UI。
3. **大数据列表虚拟化**：`ListView` 只实例化可见项 + 自定义 `Model` 按需取数 + 增量通知，内存与行数基本无关。
4. **图像处理**：解码、缩放、缩略图生成在 worker 线程完成，转成 `slint::Image`（`SharedPixelBuffer`）后再交给 UI；缩略图使用 LRU 缓存。
5. **绑定表达式轻量化**：Slint 属性绑定内只做简单计算与格式化，不调用重函数；避免循环依赖绑定导致的重复求值。
6. **动画与定时器**：只对 `transform` / `opacity` 等轻量属性做动画；无动画、无任务时不允许存在空转 `Timer`，确保事件循环可休眠。
7. **资源编译进二进制**：图标、内置配置随程序编译，启动时不扫描磁盘资源目录。
8. **启动延迟初始化**：非首屏模块（设置、诊断、后台索引等）在首帧渲染后异步初始化。
9. **Release 优化配置**（workspace profile）：

```toml
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

   > 需要采样剖析时使用单独的 `[profile.profiling]`（继承 release，保留 symbols），不降低正式包优化等级。

10. **诊断页**：内置隐藏/设置页可见的性能诊断面板，显示启动耗时、当前帧率、内存占用、任务队列长度，便于日常回归。

---

## 7. 工程规范

### 7.1 代码规范

- 使用 `rustfmt` 统一格式；CI 强制 `cargo fmt --all -- --check`。
- CI 强制 `cargo clippy --workspace --all-targets -- -D warnings`。
- `unsafe` 仅允许出现在 `app-platform` 及有明确理由的模块，必须写 `// SAFETY:` 注释。
- 公共 API 必须有文档注释；模块职责单一。
- 禁止在仓库中提交密钥、Token、个人路径、代理配置、构建产物。

### 7.2 分支与提交规范

- 主分支：`main`，保持随时可构建、可发布。
- 开发分支：短生命周期分支 `feat/<主题>`、`fix/<主题>`、`docs/<主题>`、`perf/<主题>`、`chore/<主题>`，完成后合入 `main`。
- 提交信息遵循 **Conventional Commits**：`feat: ...`、`fix: ...`、`docs: ...`、`perf: ...`、`refactor: ...`、`test: ...`、`build: ...`、`ci: ...`、`chore: ...`。
- 提交粒度：一次提交只做一件事；功能变更附带测试；性能相关变更附带前后数据。
- 合并前检查清单：fmt / clippy / test 通过；涉及 UI 的改动附截图或录屏；涉及性能的改动附测量结果；文档同步更新。

### 7.3 测试策略

| 层级 | 内容 | 工具 |
|---|---|---|
| 单元测试 | `app-core` 配置读写迁移、任务状态机、限频合并、核心算法 | `cargo test` |
| 集成测试 | 核心业务流程端到端（不依赖 UI） | `cargo test` |
| 基准测试 | 核心热点路径 | `criterion` |
| 冒烟测试 | 窗口拖动缩放、三灯、DPI、深浅色、托盘、单实例、异常路径（断网/权限不足/文件占用） | 实机清单，写入 `docs/` 随版本执行 |
| 性能回归 | 第 4 章指标 | 发布前执行，结果归档 `docs/reports/` |

### 7.4 CI（GitHub Actions）

- 运行环境：`windows-latest`，使用 `actions-rust-lang/setup-rust-toolchain` 或等价方式并启用 Cargo 缓存。
- 步骤：`cargo fmt --check` → `cargo clippy -D warnings` → `cargo test --workspace` → `cargo build --release` → 上传可执行文件为构建产物（Release 标签触发时创建 GitHub Release）。
- 要求：`main` 分支 CI 必须通过。

---

## 8. Git 与网络代理约定

本项目在国内网络环境下访问 GitHub，统一使用本机代理 **`http://127.0.0.1:7897`**。

### 8.1 仓库级配置（已设置，不随仓库提交）

代理仅写入本仓库的 `.git/config`（该文件不进入版本控制，不污染全局配置）：

```powershell
git config --local http.proxy http://127.0.0.1:7897
git config --local https.proxy http://127.0.0.1:7897
```

确认配置：

```powershell
git config --local --get http.proxy
git config --local --get https.proxy
```

取消配置：

```powershell
git config --local --unset http.proxy
git config --local --unset https.proxy
```

### 8.2 使用约定

- 所有 `clone` / `fetch` / `pull` / `push` 均通过上述本地代理访问 `https://github.com/mkzhou1991/windows-desktop.git`。
- 临时单次命令可显式指定：`git -c http.proxy=http://127.0.0.1:7897 <command>`。
- 代理端口变更时，同步更新本节文档与本地 `.git/config`。
- 凭据由 Git Credential Manager 管理；禁止将任何 Token/密码写入仓库文件。
- 若代理不可用导致命令失败，先确认本机 7897 端口代理进程运行正常，再重试；不要盲目改写远端地址为 HTTP。

### 8.3 远端仓库绑定

- `origin`：`https://github.com/mkzhou1991/windows-desktop.git`
- 默认分支：`main`

---

## 9. 迭代路线图

每个里程碑结束需满足对应退出条件，并更新本文档相关章节与 `docs/reports/`。

### M0：工程骨架与性能基线

- 内容：初始化 Cargo workspace（`app-core`、`app-platform`、`apps/desktop`）；固定工具链、fmt/clippy 配置、Release profile；Slint 空窗口与主题 Token 雏形；应用启动埋点与基准测试方法；GitHub Actions CI。
- 退出条件：工程可构建、CI 全绿；输出首份性能基线报告（空壳启动耗时、内存、空闲 CPU）；确认 Slint 渲染后端与许可证路径。

### M1：macOS 窗口壳与桌面集成

- 内容：无边框圆角窗口、自绘标题栏与红黄绿三灯、拖动/缩放/双击最大化/Snap 布局命中测试；Mica/Acrylic 与 Win10 降级；可折叠侧边栏与卡片布局；深浅色跟随系统；Windows 托盘、单实例、开机自启、窗口状态记忆（位置/大小）。
- 退出条件：真实机器上拖动/缩放流畅、帧耗时达标；Win10 与 Win11 均可正常显示与操作；无崩溃与明显视觉瑕疵。

### M2：核心功能 MVP

- 内容：依据确定后的业务需求实现首个完整功能，业务逻辑全部落在 `app-core`；完成任务队列、进度与取消、错误提示、Toast、日志与设置页骨架；配套单元测试。
- 退出条件：核心功能在真实场景可用；核心层单测覆盖主要分支；性能仍满足第 4 章指标。

### M3：体验完善

- 内容：快捷键、设置项完善、诊断页、i18n（如需要）、通知完善、可访问性（键盘焦点与操作）、异常场景健壮性。
- 退出条件：冒烟清单全部通过；无遗留高优先级缺陷。

### M4：发布

- 内容：MSI / NSIS 安装包与卸载；版本号管理（SemVer）；可选代码签名；GitHub Release 产物与更新说明；发布前性能回归报告。
- 退出条件：干净虚拟机中安装、升级、卸载正常；SmartScreen 行为符合预期；发布包通过性能基线比对。

---

## 10. 风险与对策

| 风险 | 影响 | 对策 |
|---|---|---|
| Slint 许可证与 Apache-2.0 不兼容 | 闭源分发存在法律风险 | M0 开工前确认授权路径；必要时购买商业授权或调整项目协议 |
| 无边框窗口命中测试在部分系统版本异常 | 拖动/缩放/Snap 失效 | M1 优先做原型验证；失败时退回系统标题栏 + DWM 扩展暗色标题栏方案 |
| Skia 后端增大二进制体积 | 包体变大 | M0 对比 Skia/FemtoVG 体积与帧耗时，选中后显式关闭未用后端 |
| Mica 仅 Windows 11 支持 | Win10 视觉不一致 | 明确降级为纯色/半透明纯色；功能不受影响 |
| 高 DPI 多显示器缩放错位 | 界面模糊或错位 | manifest 声明 PerMonitorV2；真机覆盖 100%/125%/150%/200% 与多屏拖拽测试 |
| GPU 驱动/远程桌面兼容性 | 启动黑屏或卡顿 | 提供软件渲染回退或启动参数切换后端，并记录日志 |
| 第三方 crate 质量与供应链风险 | 稳定性与安全问题 | 最小化依赖、审查许可证与维护状态、锁定 `Cargo.lock` |
| 功能范围蔓延导致性能劣化 | 偏离「性能优先」定位 | 每个里程碑做性能回归；性能指标写入 CI 报告并对照基线 |

---

## 11. 待确认事项（Open Questions）

以下事项不阻塞本文档定稿，但需要在对应里程碑开始前确认：

1. **核心业务功能定义**：工具具体做什么、输入输出是什么、典型数据规模（文件数量、列表行数、刷新频率）——M2 开始前必须明确，并补充到 6.2 节。
2. **项目分发方式**：开源（Apache-2.0 + Slint GPLv3 合规）还是闭源商用（需 Slint 商业/适用授权）——M0 开工前确认。
3. **最低支持 Windows 版本**：建议 Windows 10 22H2 / Windows 11；是否接受仅支持 Windows 11（可全面使用 Mica）——M1 前确认。
4. **桌面集成范围**：托盘常驻、开机自启、全局快捷键、自动更新是否全部需要——M1 前确认。
5. **发布渠道**：仅 GitHub Release，还是同时上架 Microsoft Store / 其他渠道——M4 前确认。

---

## 12. 参考文档

- Slint 官方文档：<https://docs.slint.dev/latest/docs/slint/>
- Slint 仓库：<https://github.com/slint-ui/slint>
- DWM 窗口属性（圆角、系统背景材质）：<https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute>
- Windows 11 Mica 设计规范：<https://learn.microsoft.com/en-us/windows/apps/design/style/mica>
- Windows 高 DPI 适配：<https://learn.microsoft.com/en-us/windows/win32/hidpi/high-dpi-desktop-application-development-on-windows>

---

## 13. 变更记录

| 版本 | 日期 | 变更内容 | 作者 |
|---|---|---|---|
| v1.0 | 2026-12-31 | 初版：确定 Slint 技术路线、性能指标、架构分层、UI 规范、工程规范、代理约定与路线图 | zhouwj |
