//! Ordering for the empty-query home grid.

use crate::search::SearchItem;
use crate::usage::UsageStore;
use std::collections::HashSet;

/// Build the home grid entries for an empty query:
///
/// 1. Favorited items first, in the order the user favorited them.
/// 2. Every other item, most-used first; ties break on the most recent use,
///    then on the original (curated/index) order. Never-used items therefore
///    follow the used ones in the launcher's default order.
pub fn home_items(all: &[SearchItem], favorites: &[String], usage: &UsageStore) -> Vec<SearchItem> {
    let mut out: Vec<SearchItem> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();

    for id in favorites {
        if let Some(item) = all.iter().find(|item| &item.id == id) {
            if seen.insert(item.id.as_str()) {
                out.push(item.clone());
            }
        }
    }

    let mut others: Vec<(usize, &SearchItem, u32, u64)> = all
        .iter()
        .enumerate()
        .filter(|(_, item)| !seen.contains(item.id.as_str()))
        .map(|(index, item)| {
            let count = usage.uses(&item.id);
            (index, item, count, usage.last_used(&item.id))
        })
        .collect();
    others.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| a.0.cmp(&b.0))
    });
    out.extend(others.into_iter().map(|(_, item, _, _)| item.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Action, Category};

    fn item(id: &str) -> SearchItem {
        SearchItem::new(
            id,
            id,
            "",
            Category::App,
            "A",
            0x5B8CFF,
            Action::Hide,
            &[],
            &[],
        )
    }

    fn ids(items: &[SearchItem]) -> Vec<&str> {
        items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn without_favorites_or_history_keeps_index_order() {
        let all = vec![item("a"), item("b"), item("c")];
        let out = home_items(&all, &[], &UsageStore::default());
        assert_eq!(ids(&out), vec!["a", "b", "c"]);
    }

    #[test]
    fn unused_items_follow_used_items_in_index_order() {
        let all = vec![item("z"), item("a"), item("used"), item("b")];
        let mut usage = UsageStore::default();
        usage.record("used");
        let out = home_items(&all, &[], &usage);
        assert_eq!(ids(&out), vec!["used", "z", "a", "b"]);
    }

    #[test]
    fn favorites_come_first_in_order_and_deduplicated() {
        let all = vec![item("a"), item("b"), item("c")];
        let mut usage = UsageStore::default();
        usage.record("b");
        usage.record("b");
        let favorites = vec!["c".to_string(), "a".to_string(), "c".to_string(), "missing".to_string()];
        let out = home_items(&all, &favorites, &usage);
        assert_eq!(ids(&out), vec!["c", "a", "b"]);
    }

    #[test]
    fn other_items_sort_by_count_then_recency_then_index() {
        let all = vec![item("a"), item("b"), item("c"), item("d"), item("unused")];
        let mut usage = UsageStore::default();
        usage.insert_for_test("a", 1, 300);
        usage.insert_for_test("b", 2, 100);
        usage.insert_for_test("c", 2, 200);
        usage.insert_for_test("d", 2, 100);
        let favorites = vec!["c".to_string()];
        let out = home_items(&all, &favorites, &usage);
        // c is favorited; b/d tie on count 2 & last_used 100 -> index order b, d;
        // unused items come last in index order.
        assert_eq!(ids(&out), vec!["c", "b", "d", "a", "unused"]);
    }
}
