//! twine: a calculator demonstrating Rust's enums and pattern matching.
//!
//! Each arithmetic operation is modeled as a variant of the `Operation`
//! enum carrying its two `f64` operands. Dispatch happens in a single
//! `match` inside `calculate`, so the compiler guarantees every variant
//! is handled.

/// A binary arithmetic operation with its two `f64` operands.
///
/// Storing the operands inside the variants keeps the operation and its
/// data together as one value, which `calculate` can destructure directly.
enum Operation {
    Add(f64, f64),
    Subtract(f64, f64),
    Multiply(f64, f64),
    Divide(f64, f64),
}

/// Evaluates an `Operation` and returns the `f64` result.
///
/// Division by zero is handled gracefully: rather than panicking, the
/// function returns `f64::NAN` for 0/0 and `f64::INFINITY` (or its
/// negation) otherwise, following IEEE 754 semantics for float division.
fn calculate(op: Operation) -> f64 {
    match op {
        Operation::Add(a, b) => a + b,
        Operation::Subtract(a, b) => a - b,
        Operation::Multiply(a, b) => a * b,
        Operation::Divide(a, b) => {
            if b == 0.0 {
                // IEEE 754-consistent, non-panicking behaviour.
                if a == 0.0 { f64::NAN } else if a < 0.0 { f64::NEG_INFINITY } else { f64::INFINITY }
            } else {
                a / b
            }
        }
    }
}

fn main() {
    // Temporary demonstration of the core until the interactive loop lands.
    let demo = Operation::Divide(10.0, 4.0);
    println!("{}", calculate(demo));
}

#[cfg(test)]
mod tests {
    use super::{calculate, Operation};

    #[test]
    fn evaluates_all_operations() {
        assert_eq!(calculate(Operation::Add(2.0, 3.0)), 5.0);
        assert_eq!(calculate(Operation::Subtract(7.0, 4.0)), 3.0);
        assert_eq!(calculate(Operation::Multiply(6.0, 2.5)), 15.0);
        assert_eq!(calculate(Operation::Divide(10.0, 4.0)), 2.5);
    }

    #[test]
    fn division_by_zero_is_not_a_panic() {
        assert!(calculate(Operation::Divide(1.0, 0.0)).is_infinite());
        assert!(calculate(Operation::Divide(0.0, 0.0)).is_nan());
        assert!(calculate(Operation::Divide(-1.0, 0.0)).is_infinite());
    }
}
