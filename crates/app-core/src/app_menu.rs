//! Maps the foreground application (executable name + window title) to the
//! application name and menu titles shown in the top menu bar.
//!
//! The mapping is pure data so it can be unit-tested without Win32.

/// Display name and top-level menu titles for the active application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMenuProfile {
    pub name: String,
    pub menus: Vec<&'static str>,
}

const FINDER_MENUS: &[&str] = &["文件", "编辑", "显示", "前往", "窗口", "帮助"];
const BROWSER_MENUS: &[&str] = &["文件", "编辑", "查看", "历史记录", "收藏", "窗口", "帮助"];
const EDITOR_MENUS: &[&str] = &[
    "文件", "编辑", "选择", "查看", "转到", "运行", "终端", "帮助",
];
const TERMINAL_MENUS: &[&str] = &["文件", "编辑", "查看", "窗口", "帮助"];
const OFFICE_MENUS: &[&str] = &[
    "文件", "编辑", "查看", "插入", "格式", "工具", "窗口", "帮助",
];
const CHAT_MENUS: &[&str] = &["文件", "编辑", "查看", "窗口", "帮助"];
const JETBRAINS_MENUS: &[&str] = &[
    "文件", "编辑", "视图", "导航", "代码", "重构", "运行", "工具", "窗口", "帮助",
];
const DEFAULT_MENUS: &[&str] = &["文件", "编辑", "查看", "窗口", "帮助"];

fn profile(name: &str, menus: &[&'static str]) -> AppMenuProfile {
    AppMenuProfile {
        name: name.to_string(),
        menus: menus.to_vec(),
    }
}

/// Resolve the menu-bar profile for a foreground process. `exe_stem` is the
/// lower-case executable name without `.exe` (e.g. `msedge`, `code`).
pub fn profile_for_process(exe_stem: &str, window_title: &str) -> AppMenuProfile {
    let stem = exe_stem.trim().to_lowercase();
    let stem = stem.strip_suffix(".exe").unwrap_or(&stem);
    match stem {
        // Windows shell / desktop behaves as Finder in the macOS metaphor.
        "explorer" | "" => profile("访达", FINDER_MENUS),

        // Browsers
        "msedge" | "msedgewebview2" => profile("Microsoft Edge", BROWSER_MENUS),
        "chrome" => profile("Google Chrome", BROWSER_MENUS),
        "firefox" => profile("Firefox", BROWSER_MENUS),
        "brave" => profile("Brave", BROWSER_MENUS),
        "opera" => profile("Opera", BROWSER_MENUS),
        "360se" | "360chrome" => profile("360 浏览器", BROWSER_MENUS),
        "qqbrowser" => profile("QQ 浏览器", BROWSER_MENUS),
        "iexplore" => profile("Internet Explorer", BROWSER_MENUS),

        // Code editors and IDEs
        "code" => profile("Visual Studio Code", EDITOR_MENUS),
        "cursor" => profile("Cursor", EDITOR_MENUS),
        "devenv" => profile("Visual Studio", EDITOR_MENUS),
        "idea64" | "idea" => profile("IntelliJ IDEA", JETBRAINS_MENUS),
        "pycharm64" | "pycharm" => profile("PyCharm", JETBRAINS_MENUS),
        "clion64" | "clion" => profile("CLion", JETBRAINS_MENUS),
        "goland64" | "goland" => profile("GoLand", JETBRAINS_MENUS),
        "webstorm64" | "webstorm" => profile("WebStorm", JETBRAINS_MENUS),
        "rustrover64" | "rustrover" => profile("RustRover", JETBRAINS_MENUS),
        "notepad++" => profile("Notepad++", EDITOR_MENUS),

        // Terminals and shells
        "windowsterminal" | "wt" => profile("终端", TERMINAL_MENUS),
        "cmd" => profile("命令提示符", TERMINAL_MENUS),
        "powershell" | "pwsh" => profile("PowerShell", TERMINAL_MENUS),
        "mobaxterm" => profile("MobaXterm", TERMINAL_MENUS),
        "putty" => profile("PuTTY", TERMINAL_MENUS),

        // Notes & office
        "notepad" => profile("记事本", EDITOR_MENUS),
        "winword" | "word" => profile("Microsoft Word", OFFICE_MENUS),
        "excel" => profile("Microsoft Excel", OFFICE_MENUS),
        "powerpnt" | "powerpoint" => profile("Microsoft PowerPoint", OFFICE_MENUS),
        "outlook" => profile("Microsoft Outlook", OFFICE_MENUS),
        "wps" => profile("WPS Office", OFFICE_MENUS),

        // Messaging
        "wechat" | "weixin" => profile("微信", CHAT_MENUS),
        "qq" | "tim" => profile("QQ", CHAT_MENUS),
        "dingtalk" => profile("钉钉", CHAT_MENUS),
        "feishu" | "lark" => profile("飞书", CHAT_MENUS),

        // Unknown application: fall back to a prettified executable stem or
        // the first segment of the window title.
        _ => {
            let fallback = if stem.is_empty() {
                window_title
                    .split(['-', '—', '|'])
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("访达")
                    .to_string()
            } else {
                prettify(stem)
            };
            profile(&fallback, DEFAULT_MENUS)
        }
    }
}

fn prettify(stem: &str) -> String {
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "访达".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_maps_to_finder() {
        let p = profile_for_process("explorer", "Program Manager");
        assert_eq!(p.name, "访达");
        assert_eq!(p.menus, FINDER_MENUS);
    }

    #[test]
    fn edge_maps_to_browser_profile() {
        let p = profile_for_process("msedge", "DeepSeek - Microsoft Edge");
        assert_eq!(p.name, "Microsoft Edge");
        assert!(p.menus.contains(&"历史记录"));
        assert!(p.menus.contains(&"收藏"));
    }

    #[test]
    fn code_maps_to_editor_profile() {
        let p = profile_for_process("Code.EXE", "main.rs - Visual Studio Code");
        assert_eq!(p.name, "Visual Studio Code");
        assert!(p.menus.contains(&"终端"));
        assert!(p.menus.contains(&"转到"));
    }

    #[test]
    fn terminal_and_office_mapping() {
        assert_eq!(profile_for_process("WindowsTerminal", "").name, "终端");
        assert_eq!(profile_for_process("WINWORD", "").name, "Microsoft Word");
        assert_eq!(profile_for_process("wechat", "").name, "微信");
    }

    #[test]
    fn unknown_process_uses_prettified_stem_and_default_menus() {
        let p = profile_for_process("mytool", "My Tool Window");
        assert_eq!(p.name, "Mytool");
        assert_eq!(p.menus, DEFAULT_MENUS);
        assert!(!p.menus.is_empty());
    }
}
