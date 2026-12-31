//! Layout model for the Launchpad grid: slices filtered apps into rows of
//! [`COLUMNS`] cells so that Slint can render each row with a horizontal
//! `for` loop inside a vertical `ListView`.

use crate::catalog::{accent_index, filter_apps, initials, AppEntry};

/// Number of app tiles per Launchpad row.
pub const COLUMNS: usize = 6;

/// A single cell in a Launchpad row. Missing trailing cells have
/// `present == false` and render as empty space.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppTile {
    pub present: bool,
    pub name: String,
    pub path: String,
    pub initials: String,
    pub accent: u8,
}

impl AppTile {
    fn from_entry(entry: &AppEntry) -> Self {
        Self {
            present: true,
            name: entry.name.clone(),
            path: entry.path.clone(),
            initials: initials(&entry.name),
            accent: accent_index(&entry.name) as u8,
        }
    }
}

/// One Launchpad row with a fixed number of cells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppRow {
    pub cells: [AppTile; COLUMNS],
}

/// Build grid rows from an already-filtered slice of apps.
pub fn build_rows<'a>(apps: impl IntoIterator<Item = &'a AppEntry>) -> Vec<AppRow> {
    let mut rows = Vec::new();
    let mut iter = apps.into_iter();
    loop {
        let mut cells: [AppTile; COLUMNS] = std::array::from_fn(|_| AppTile::default());
        let mut any = false;
        for cell in &mut cells {
            match iter.next() {
                Some(entry) => {
                    *cell = AppTile::from_entry(entry);
                    any = true;
                }
                None => break,
            }
        }
        if !any {
            break;
        }
        rows.push(AppRow { cells });
    }
    rows
}

/// Filter apps by query and build rows for the Launchpad grid.
pub fn search_rows(apps: &[AppEntry], query: &str) -> Vec<AppRow> {
    let filtered = filter_apps(apps, query);
    build_rows(filtered)
}

/// Number of apps in a row (tiles that are present).
pub fn row_len(row: &AppRow) -> usize {
    row.cells.iter().filter(|cell| cell.present).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(n: usize) -> Vec<AppEntry> {
        (0..n)
            .map(|i| AppEntry::new(format!("App {i:02}"), format!("C:\\Start\\App{i:02}.lnk")))
            .collect()
    }

    #[test]
    fn empty_catalog_yields_no_rows() {
        assert!(build_rows(std::iter::empty()).is_empty());
    }

    #[test]
    fn exact_multiple_of_columns_has_no_padding_row() {
        let entries = apps(12);
        let rows = build_rows(&entries);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row_len(row) == COLUMNS));
        assert_eq!(rows[0].cells[0].name, "App 00");
        assert_eq!(rows[1].cells[5].name, "App 11");
    }

    #[test]
    fn partial_last_row_is_padded() {
        let entries = apps(8);
        let rows = build_rows(&entries);
        assert_eq!(rows.len(), 2);
        assert_eq!(row_len(&rows[0]), 6);
        assert_eq!(row_len(&rows[1]), 2);
        assert!(!rows[1].cells[2].present);
        assert_eq!(rows[1].cells[1].name, "App 07");
    }

    #[test]
    fn tiles_carry_initials_and_accent() {
        let entries = vec![AppEntry::new("微信", "C:\\Start\\WeChat.lnk")];
        let rows = build_rows(&entries);
        let tile = &rows[0].cells[0];
        assert!(tile.present);
        assert_eq!(tile.initials, "微");
        assert!(tile.accent < 8);
        assert_eq!(tile.path, "C:\\Start\\WeChat.lnk");
    }

    #[test]
    fn search_rows_filters_before_paging() {
        let entries = vec![
            AppEntry::new("Microsoft Edge", "e.lnk"),
            AppEntry::new("Visual Studio Code", "c.lnk"),
            AppEntry::new("微信", "w.lnk"),
        ];
        let rows = search_rows(&entries, "code");
        assert_eq!(rows.len(), 1);
        assert_eq!(row_len(&rows[0]), 1);
        assert_eq!(rows[0].cells[0].name, "Visual Studio Code");
        assert!(search_rows(&entries, "zzz").is_empty());
        assert_eq!(search_rows(&entries, "").len(), 1);
    }
}
