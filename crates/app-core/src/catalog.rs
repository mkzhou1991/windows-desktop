//! Application catalog rules used by the Launchpad: shortcut filtering,
//! deduplication, ordering and search.

use std::collections::HashSet;

/// One launchable Start Menu entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Display name (shortcut file stem).
    pub name: String,
    /// Absolute path to the `.lnk` shortcut.
    pub path: String,
}

impl AppEntry {
    pub fn new(name: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
        }
    }
}

/// Shortcut names that are not useful as launchpad apps (uninstallers, docs,
/// help pages, websites...). Matching is case-insensitive on the stem.
const NOISE_KEYWORDS: &[&str] = &[
    "uninstall",
    "卸载",
    "remove",
    "repair",
    "修复",
    "readme",
    "read me",
    "help",
    "帮助",
    "documentation",
    "文档",
    "manual",
    "用户指南",
    "用户手册",
    "release notes",
    "发行说明",
    "what's new",
    "website",
    "官网",
    "support",
    "支持",
    "license",
    "许可",
    "update",
    "更新程序",
    "updater",
    "crash",
    "诊断",
    "command prompt",
    "命令提示符",
];

/// Whether a shortcut stem should be hidden from the Launchpad.
pub fn is_noise_name(stem: &str) -> bool {
    let lower = stem.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    NOISE_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// Sort by display name (case-insensitive), preferring non-Chinese names
/// first, and remove duplicate names keeping the first occurrence.
pub fn normalize_catalog(entries: Vec<AppEntry>) -> Vec<AppEntry> {
    let mut entries = entries;
    entries.sort_by(|a, b| {
        let a_key = a.name.to_lowercase();
        let b_key = b.name.to_lowercase();
        a_key.cmp(&b_key).then_with(|| a.path.cmp(&b.path))
    });
    let mut seen = HashSet::new();
    entries.retain(|entry| {
        let key = entry.name.trim().to_lowercase();
        !key.is_empty() && seen.insert(key)
    });
    entries
}

/// Case-insensitive substring search over app names. An empty/whitespace query
/// returns all apps in their catalog order.
pub fn filter_apps<'a>(apps: &'a [AppEntry], query: &str) -> Vec<&'a AppEntry> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return apps.iter().collect();
    }
    apps.iter()
        .filter(|app| app.name.to_lowercase().contains(&needle))
        .collect()
}

/// One-character fallback glyph for apps without an extractable icon.
/// Latin names use the uppercased first alphanumeric character; Chinese names
/// use their first character.
pub fn initials(name: &str) -> String {
    let first = name
        .trim()
        .chars()
        .find(|c| c.is_alphanumeric())
        .unwrap_or('?');
    let mut out = String::new();
    for upper in first.to_uppercase() {
        out.push(upper);
    }
    out
}

/// Stable fallback color slot (0..8) derived from the app name.
pub fn accent_index(name: &str) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    (hash % 8) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(names: &[&str]) -> Vec<AppEntry> {
        names
            .iter()
            .map(|name| AppEntry::new(*name, format!("C:\\Start\\{name}.lnk")))
            .collect()
    }

    #[test]
    fn noise_names_are_detected() {
        assert!(is_noise_name("卸载 Foo"));
        assert!(is_noise_name("Uninstall Bar"));
        assert!(is_noise_name("Release Notes"));
        assert!(is_noise_name("   "));
        assert!(!is_noise_name("Visual Studio Code"));
        assert!(!is_noise_name("微信"));
        assert!(!is_noise_name("Windows Terminal"));
    }

    #[test]
    fn catalog_sorts_and_deduplicates() {
        let entries = apps(&["微信", "edge", "Chrome", "EDGE"]);
        let normalized = normalize_catalog(entries);
        let names: Vec<_> = normalized.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Chrome", "EDGE", "微信"]);
    }

    #[test]
    fn filter_is_case_insensitive_and_empty_returns_all() {
        let entries = apps(&["Microsoft Edge", "Visual Studio Code", "微信"]);
        assert_eq!(filter_apps(&entries, "").len(), 3);
        assert_eq!(filter_apps(&entries, "  ").len(), 3);
        let found = filter_apps(&entries, "code");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Visual Studio Code");
        let found = filter_apps(&entries, "EDGE");
        assert_eq!(found.len(), 1);
        assert!(filter_apps(&entries, "不存在").is_empty());
    }

    #[test]
    fn initials_handles_latin_and_cjk() {
        assert_eq!(initials("visual studio"), "V");
        assert_eq!(initials("微信"), "微");
        assert_eq!(initials("  7-Zip"), "7");
        assert_eq!(initials("   "), "?");
    }

    #[test]
    fn accent_index_is_stable_and_in_range() {
        let a = accent_index("Visual Studio Code");
        assert_eq!(a, accent_index("Visual Studio Code"));
        assert!(a < 8);
    }
}
