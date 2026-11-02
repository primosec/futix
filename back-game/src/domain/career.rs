use rand::{Rng, RngExt};

pub const FIRST_RETIREMENT_AGE: u8 = 39;
pub const FORCED_RETIREMENT_AGE: u8 = 42;

#[must_use]
pub const fn chance_to_keep_playing(age: u8) -> u8 {
    match age {
        ..FIRST_RETIREMENT_AGE => 100,
        39 => 70,
        40 => 50,
        41 => 30,
        _ => 0,
    }
}

pub fn retires(age: u8, rng: &mut impl Rng) -> bool {
    match chance_to_keep_playing(age) {
        100 => false,
        0 => true,
        keep => rng.random_range(0..100) >= keep,
    }
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{FORCED_RETIREMENT_AGE, chance_to_keep_playing, retires};

    #[test]
    fn retirement_starts_at_thirty_nine_and_is_certain_at_forty_two() {
        assert_eq!(chance_to_keep_playing(38), 100);
        assert_eq!(chance_to_keep_playing(39), 70);
        assert_eq!(chance_to_keep_playing(40), 50);
        assert_eq!(chance_to_keep_playing(41), 30);
        assert_eq!(chance_to_keep_playing(FORCED_RETIREMENT_AGE), 0);
        assert_eq!(chance_to_keep_playing(45), 0);
    }

    #[test]
    fn the_draw_follows_the_chances() {
        let mut rng = ChaCha8Rng::seed_from_u64(21);
        let retired_at =
            |age, rng: &mut ChaCha8Rng| (0..10_000).filter(|_| retires(age, rng)).count();
        assert_eq!(retired_at(30, &mut rng), 0);
        assert!((2_700..=3_300).contains(&retired_at(39, &mut rng)));
        assert!((4_700..=5_300).contains(&retired_at(40, &mut rng)));
        assert!((6_700..=7_300).contains(&retired_at(41, &mut rng)));
        assert_eq!(retired_at(42, &mut rng), 10_000);
    }
}
