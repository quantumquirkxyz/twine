//! twine: a custom filtering utility built without closures.
//!
//! This program demonstrates how to filter a collection by encapsulating the
//! matching rule in a `FilterCondition` struct instead of a closure. A
//! closure hides its logic behind `|...|` syntax; here the logic lives in a
//! plain method (`is_match`) on an ordinary value, which is easier to read,
//! to name, and to test for a beginner.
//!
//! The pattern is shown twice in `main`, once over `i32` numbers and once
//! over `String` values, to prove that the same generic filter works
//! across element types.

/// A reusable matching rule: "keep the items equal to `value`".
///
/// Design choice: `FilterCondition<T>` is generic over the element type,
/// with a single field of that type. This keeps one implementation for all
/// element types (numbers, strings, ...) instead of one struct per type,
/// while remaining simple: the only requirement on `T` is that its values
/// can be compared for equality (`T: PartialEq`).
struct FilterCondition<T> {
    /// The value items are compared against.
    value: T,
}

impl<T: PartialEq> FilterCondition<T> {
    /// Builds a condition from the value to match.
    fn new(value: T) -> Self {
        Self { value }
    }

    /// Returns `true` when `item` satisfies this condition.
    ///
    /// `item` is taken by shared reference (`&T`) so the check never
    /// takes ownership of the element: the collection keeps its data, and
    /// no copies are made just to test a match.
    fn is_match(&self, item: &T) -> bool {
        item == &self.value
    }
}

/// Returns a new `Vec` holding only the items that satisfy `condition`.
///
/// Ownership and borrowing decisions:
/// * The collection is borrowed (`&[T]`), so the caller keeps it intact
///   after the call; nothing is moved or consumed.
/// * A new `Vec` is built and returned, holding clones of the matching
///   elements. This requires `T: Clone`, which keeps the original and the
///   result independent.
/// * A plain `for` loop drives the filtering: no closures, no
///   `Iterator::filter`. Order is preserved because we visit elements
///   front to back and push matches as we find them.
fn custom_filter<T: PartialEq + Clone>(collection: &[T], condition: &FilterCondition<T>) -> Vec<T> {
    let mut filtered = Vec::new();
    for item in collection.iter() {
        if condition.is_match(item) {
            filtered.push(item.clone());
        }
    }
    filtered
}

fn main() {
    // Demonstration 1: filtering numbers.
    println!("=== Filtering numbers (i32) ===");
    let numbers = vec![1, 7, 3, 7, 9, 7, 2];
    let number_filter = FilterCondition::new(7);
    let filtered_numbers = custom_filter(&numbers, &number_filter);
    println!("Original collection: {:?}", numbers);
    println!("Filtered result:     {:?}", filtered_numbers);

    // Demonstration 2: filtering strings, same generic filter.
    println!();
    println!("=== Filtering strings (String) ===");
    let names = vec![
        String::from("Ada"),
        String::from("Alan"),
        String::from("Ada"),
        String::from("Grace"),
    ];
    let name_filter = FilterCondition::new(String::from("Ada"));
    let filtered_names = custom_filter(&names, &name_filter);
    println!("Original collection: {:?}", names);
    println!("Filtered result:     {:?}", filtered_names);
}


#[cfg(test)]
mod tests {
    use super::{custom_filter, FilterCondition};

    #[test]
    fn is_match_returns_true_for_matching_item_only() {
        let condition = FilterCondition::new(7);
        assert!(condition.is_match(&7));
        assert!(!condition.is_match(&3));
    }

    #[test]
    fn custom_filter_keeps_only_matches_in_order() {
        let numbers = vec![1, 7, 3, 7, 9, 7, 2];
        let condition = FilterCondition::new(7);
        let filtered = custom_filter(&numbers, &condition);
        assert_eq!(filtered, vec![7, 7, 7]);
    }

    #[test]
    fn custom_filter_returns_empty_when_nothing_matches() {
        let numbers = vec![1, 2, 3];
        let condition = FilterCondition::new(99);
        assert!(custom_filter(&numbers, &condition).is_empty());
    }

    #[test]
    fn custom_filter_handles_empty_input() {
        let numbers: Vec<i32> = Vec::new();
        let condition = FilterCondition::new(1);
        assert!(custom_filter(&numbers, &condition).is_empty());
    }

    #[test]
    fn filter_works_for_strings_too() {
        let names = vec![String::from("Ada"), String::from("Alan"), String::from("Ada")];
        let condition = FilterCondition::new(String::from("Ada"));
        let filtered = custom_filter(&names, &condition);
        assert_eq!(filtered, vec![String::from("Ada"), String::from("Ada")]);
        // The original collection is untouched: it was only borrowed.
        assert_eq!(names.len(), 3);
    }
}