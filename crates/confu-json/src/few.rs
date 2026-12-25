//! Sorts and maps of a few items. The library's bring a sort of their own,
//! 1.5 to 5 KB of the download, for each type they are given.

use alloc::collections::BTreeMap;

/// Sorts a few items.
pub fn sort_few<T: Ord>(items: &mut [T]) {
    sort_few_by(items, |a, b| a > b);
}

/// Sorts a few items by whether one goes `after` another; those that do
/// neither way keep their order. Items nearly in order cost least.
pub fn sort_few_by<T>(items: &mut [T], after: impl Fn(&T, &T) -> bool) {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && after(&items[j - 1], &items[j]) {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// The map of a few `items`, the last of a key's kept.
pub fn keyed<K: Ord, V>(items: impl Iterator<Item = (K, V)>) -> BTreeMap<K, V> {
    let mut map = BTreeMap::new();
    items.for_each(|(key, value)| drop(map.insert(key, value)));
    map
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    #[test]
    fn a_few_items_sort_as_the_library_sorts_them() {
        for items in [vec![], vec![4], vec![3, 1, 2, 1, 0], vec![5, 4, 4, 3, 9]] {
            let (mut ours, mut theirs) = (items.clone(), items);
            super::sort_few(&mut ours);
            theirs.sort_unstable();
            assert_eq!(ours, theirs);
        }
        let mut pairs = [(2, 'a'), (1, 'b'), (2, 'c'), (1, 'd')];
        super::sort_few_by(&mut pairs, |a, b| a.0 > b.0);
        assert_eq!(pairs, [(1, 'b'), (1, 'd'), (2, 'a'), (2, 'c')]);
    }
}
