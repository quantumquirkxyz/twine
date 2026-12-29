//! twine: a small, deliberate demonstration of Rust's ownership model.
//!
//! The program joins two owned `String` values into one without ever moving
//! the originals. The key idea: `concatenate_strings` only *borrows* its
//! inputs as `&str` slices, so `string1` and `string2` remain fully usable
//! in `main` after the call. Ownership of the new, joined string flows back
//! to the caller as the function's return value.

/// Joins two string slices into a newly allocated, owned `String`.
///
/// # Ownership and borrowing
///
/// The parameters are `&str` (borrowed, read-only views) rather than
/// `String` (owned). This means:
///
/// * Nothing is moved into the function: the caller keeps its strings.
/// * The function accepts both `&str` literals and `&String` values
///   (via deref coercion), making it maximally reusable.
/// * The only allocation happens here, in `result`, whose ownership is
///   transferred to the caller on return.
fn concatenate_strings(first: &str, second: &str) -> String {
    // Create an empty, growable buffer on the heap that this function owns.
    let mut result = String::new();

    // Copy the bytes of each borrowed slice into the buffer.
    // `push_str` borrows `first` and `second`; it does not consume them.
    result.push_str(first);
    result.push_str(second);

    // Move the owned `result` out to the caller. The borrowed slices are
    // dropped harmlessly; the original strings in `main` are untouched.
    result
}

fn main() {
    // Two owned `String` values living in `main`'s stack frame, each with
    // its own heap allocation. `main` is their sole owner.
    let string1 = String::from("Rust makes ownership ");
    let string2 = String::from("explicit and safe.");

    // Borrow, do not move: the `&` operator produces a reference, which
    // deref-coerces to a `&str` slice. After this call, `string1` and
    // `string2` still own their data and remain fully usable below.
    let concatenated_string = concatenate_strings(&string1, &string2);

    // The new string is owned exclusively by `concatenated_string`.
    println!("{concatenated_string}");

    // Proof that the originals were only borrowed, never moved: they are
    // still valid here. Uncomment to verify.
    // println!("Originals intact: {string1}{string2}");
}

#[cfg(test)]
mod tests {
    use super::concatenate_strings;

    #[test]
    fn concatenates_borrowed_slices() {
        let a = String::from("Hello, ");
        let b = String::from("world!");
        let joined = concatenate_strings(&a, &b);
        assert_eq!(joined, "Hello, world!");
        // The inputs must not have been moved: both are still usable.
        assert_eq!(a, "Hello, ");
        assert_eq!(b, "world!");
    }

    #[test]
    fn accepts_str_literals_directly() {
        // Because the function takes `&str`, literals work with no
        // allocation or conversion at the call site.
        assert_eq!(concatenate_strings("twi", "ne"), "twine");
    }
}
