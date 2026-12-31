# windows-desktop

使用 Rust 编写、macOS 视觉风格、性能优先的 Windows 桌面工具。

- 技术路线：纯 Rust + [Slint](https://slint.dev/) 原生渲染（不依赖 WebView）
- 设计文档：[docs/implementation-plan.md](docs/implementation-plan.md)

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
- 提交信息遵循 Conventional Commits。
- 合并前通过 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`。

## 许可证

[Apache-2.0](LICENSE)
