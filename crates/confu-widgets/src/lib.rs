//! The device's widgets (D4) and the design tokens they draw with (D5).

#![forbid(unsafe_code)]

pub mod board;
pub mod dots;
pub mod paint;
pub mod print;
pub mod stretch;
pub mod strings;
pub mod style;
pub mod tokens;
pub mod vector;
pub mod wave;

/// Sorts a few items: the library's sort adds 3 KB to the download for
/// each type it sorts.
pub fn sort_few<T: Ord>(items: &mut [T]) {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && items[j - 1] > items[j] {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_few_items_sort_as_the_library_sorts_them() {
        for items in [vec![], vec![4], vec![3, 1, 2, 1, 0], vec![5, 4, 4, 3, 9]] {
            let (mut ours, mut theirs) = (items.clone(), items);
            super::sort_few(&mut ours);
            theirs.sort_unstable();
            assert_eq!(ours, theirs);
        }
    }
}
