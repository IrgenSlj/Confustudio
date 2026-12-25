//! Sorts and maps of a few items. The library's bring a sort of their own,
//! 1.5 to 5 KB of the download, for each type they are given.

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;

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

/// Sorts any number of items, those that compare equal in any order. A
/// heapsort: never slow on an order somebody chose, and small.
pub fn sort<T: Ord>(items: &mut [T]) {
    sort_by(items, |a, b| a.cmp(b));
}

/// [`sort`], by an order of their own.
pub fn sort_by<T>(items: &mut [T], order: impl Fn(&T, &T) -> Ordering) {
    let n = items.len();
    // Builds the heap from its last parent up, then takes its top n times.
    for i in (0..n + n / 2).rev() {
        let (mut at, end) = if i >= n {
            (i - n, n)
        } else {
            items.swap(0, i);
            (0, i)
        };
        while let Some(mut child) = Some(2 * at + 1).filter(|&c| c < end) {
            if child + 1 < end && order(&items[child], &items[child + 1]).is_lt() {
                child += 1;
            }
            if order(&items[at], &items[child]).is_ge() {
                break;
            }
            items.swap(at, child);
            at = child;
        }
    }
}

/// The map of a few `items`, the last of a key's kept.
pub fn keyed<K: Ord, V>(items: impl Iterator<Item = (K, V)>) -> BTreeMap<K, V> {
    let mut map = BTreeMap::new();
    items.for_each(|(key, value)| drop(map.insert(key, value)));
    map
}

/// The set of a few `items`.
pub fn set_of<K: Ord>(items: impl Iterator<Item = K>) -> BTreeSet<K> {
    let mut set = BTreeSet::new();
    set.extend(items);
    set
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

    #[test]
    fn any_number_of_items_sort_as_the_library_sorts_them() {
        let mut seed = 7_u32;
        for n in (0..40).chain([500, 10_000]) {
            let mut ours = vec![0; n];
            for item in &mut ours {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *item = seed >> 20;
            }
            let mut theirs = ours.clone();
            theirs.sort_unstable();
            super::sort(&mut ours);
            assert_eq!(ours, theirs);
            super::sort_by(&mut ours, |a, b| b.cmp(a));
            theirs.reverse();
            assert_eq!(ours, theirs);
        }
    }
}
