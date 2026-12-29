//! SKU value object and canonical validation rules.

use std::fmt;

/// Maximum encoded SKU size, measured in UTF-8 bytes.
pub const MAX_SKU_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkuError {
    Empty,
    TooLong { actual: usize, maximum: usize },
    InvalidCharacter(char),
}

impl fmt::Display for SkuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "SKU cannot be empty"),
            Self::TooLong { actual, maximum } => {
                write!(f, "SKU is {actual} UTF-8 bytes; maximum is {maximum}")
            }
            Self::InvalidCharacter(ch) => write!(f, "SKU contains invalid character {ch:?}"),
        }
    }
}

impl std::error::Error for SkuError {}

/// A validated, uppercase SKU. Length is constrained by UTF-8 byte count.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sku(String);

impl Sku {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, SkuError> {
        let normalized = value.as_ref().trim().to_uppercase();
        if normalized.is_empty() {
            return Err(SkuError::Empty);
        }
        let actual = normalized.len();
        if actual > MAX_SKU_BYTES {
            return Err(SkuError::TooLong {
                actual,
                maximum: MAX_SKU_BYTES,
            });
        }
        if let Some(ch) = normalized.chars().find(|ch| ch.is_control()) {
            return Err(SkuError::InvalidCharacter(ch));
        }
        Ok(Self(normalized))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Display for Sku {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sku_to_uppercase() {
        assert_eq!(Sku::parse(" ab-123 ").unwrap().as_str(), "AB-123");
    }

    #[test]
    fn enforces_utf8_byte_limit() {
        assert!(matches!(
            Sku::parse("123456789012345678901234567890123"),
            Err(SkuError::TooLong { .. })
        ));
    }

    #[test]
    fn normalization_is_idempotent_and_respects_the_byte_contract() {
        let candidates = [
            "sku-1",
            "Ab_123",
            "é",
            "ß",
            "mixed.case-42",
            "12345678901234567890123456789012",
        ];

        for candidate in candidates {
            if let Ok(normalized) = Sku::parse(candidate) {
                assert_eq!(
                    Sku::parse(normalized.as_str()).unwrap(),
                    normalized,
                    "normalization must be idempotent for {candidate:?}"
                );
                assert!(normalized.as_str().len() <= MAX_SKU_BYTES);
                assert_eq!(normalized.as_str(), normalized.as_str().to_uppercase());
            }
        }
    }

    #[test]
    fn unicode_uppercase_expansion_is_bounded_after_normalization() {
        assert_eq!(
            Sku::parse("ß".repeat(16)).unwrap().as_str(),
            "SS".repeat(16)
        );
        assert!(matches!(
            Sku::parse("ß".repeat(17)),
            Err(SkuError::TooLong {
                actual: 34,
                maximum: 32
            })
        ));
    }

    #[test]
    fn rejects_empty_and_control_characters() {
        assert_eq!(Sku::parse("  "), Err(SkuError::Empty));
        assert!(matches!(
            Sku::parse("A\nB"),
            Err(SkuError::InvalidCharacter(_))
        ));
    }
}
