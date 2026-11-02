#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rating(u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("rating must be between {min} and {max}, got {value}", min = Rating::MIN, max = Rating::MAX)]
pub struct RatingError {
    value: u8,
}

impl Rating {
    pub const MIN: u8 = 1;
    pub const MAX: u8 = 99;

    pub fn new(value: u8) -> Result<Self, RatingError> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Self(value))
        } else {
            Err(RatingError { value })
        }
    }

    #[must_use]
    pub fn saturating(value: u32) -> Self {
        let clamped = value.clamp(u32::from(Self::MIN), u32::from(Self::MAX));
        u8::try_from(clamped).map_or(Self(Self::MAX), Self)
    }

    #[must_use]
    pub const fn value(self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::Rating;

    #[test]
    fn accepts_values_inside_the_range() {
        assert_eq!(Rating::new(1).map(Rating::value), Ok(1));
        assert_eq!(Rating::new(99).map(Rating::value), Ok(99));
    }

    #[test]
    fn rejects_values_outside_the_range() {
        assert!(Rating::new(0).is_err());
        assert!(Rating::new(100).is_err());
    }

    #[test]
    fn saturating_clamps_to_the_range() {
        assert_eq!(Rating::saturating(0).value(), 1);
        assert_eq!(Rating::saturating(150).value(), 99);
        assert_eq!(Rating::saturating(73).value(), 73);
    }
}
