//! twine: an interactive calculator demonstrating Rust's enums and
//! pattern matching.
//!
//! The program's flow reads top to bottom in `main`:
//! input -> parse -> build the `Operation` enum -> `calculate` -> print.
//!
//! Each arithmetic operation is modeled as a variant of the `Operation`
//! enum carrying its two `f64` operands. Dispatch happens in a single
//! `match` inside `calculate`, so the compiler guarantees every variant
//! is handled. Invalid user input is reported with a clear message and a
//! graceful exit; the program never panics and never calls `unwrap()` on
//! untrusted input.

use std::io::{self, Write};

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

/// Prints a prompt and reads one trimmed line from stdin.
///
/// Returns `None` when stdin is closed (for example on Ctrl+D), which
/// callers treat as "no more input" rather than an error.
fn read_line(prompt: &str) -> Option<String> {
    print!("{prompt}");
    // Flush so the prompt is visible before the user types.
    io::stdout().flush().ok()?;

    let mut buf = String::new();
    match io::stdin().read_line(&mut buf) {
        // EOF or I/O error: signal the caller without panicking.
        Ok(0) | Err(_) => None,
        Ok(_) => Some(buf.trim().to_string()),
    }
}

/// Prompts for and parses an `f64` from the user.
///
/// Invalid input is reported with a clear message and returned as an error
/// string; no `unwrap()` is ever applied to user input.
fn read_number(label: &str) -> Result<f64, String> {
    let raw = read_line(&format!("Enter the {label} number: ")).ok_or_else(|| {
        "No input received (stdin closed). Exiting.".to_string()
    })?;

    raw.parse::<f64>().map_err(|_| {
        format!("Invalid number: {raw:?}. Please enter a value such as 3.5 or -10.")
    })
}

/// Prompts for and parses an operation symbol into the matching
/// `Operation` variant constructor.
///
/// Unknown symbols produce an informative error instead of a panic. The
/// returned closure receives the parsed operands, so the variant is built
/// in one place with all data in hand.
fn read_operation() -> Result<Box<dyn FnOnce(f64, f64) -> Operation>, String> {
    let raw = read_line("Enter the operation (+, -, *, /): ").ok_or_else(|| {
        "No input received (stdin closed). Exiting.".to_string()
    })?;

    match raw.as_str() {
        "+" => Ok(Box::new(Operation::Add)),
        "-" => Ok(Box::new(Operation::Subtract)),
        "*" => Ok(Box::new(Operation::Multiply)),
        "/" => Ok(Box::new(Operation::Divide)),
        other => Err(format!(
            "Unrecognized operation: {other:?}. Valid symbols are +, -, *, /."
        )),
    }
}

fn main() {
    println!("=== twine: an enum-based calculator ===");

    // 1. Input and parse the first number.
    let a = match read_number("first") {
        Ok(value) => value,
        Err(message) => {
            eprintln!("Error: {message}");
            return;
        }
    };

    // 2. Input and parse the operation symbol.
    let build = match read_operation() {
        Ok(build) => build,
        Err(message) => {
            eprintln!("Error: {message}");
            return;
        }
    };

    // 3. Input and parse the second number.
    let b = match read_number("second") {
        Ok(value) => value,
        Err(message) => {
            eprintln!("Error: {message}");
            return;
        }
    };

    // 4. Build the enum instance from the parsed values.
    let operation = build(a, b);

    // 5. Evaluate via pattern matching and print the result.
    let result = calculate(operation);
    println!("Result: {result}");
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
