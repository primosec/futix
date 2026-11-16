use std::cmp::Ordering;

use rand::{Rng, RngExt, seq::IndexedRandom};

use super::{
    attributes::{AttributeKind, Attributes},
    player::{Player, PlayerError, Positions},
    position::Position,
    progression::Progress,
    rating::Rating,
};

pub const PROSPECT_MIN_OVERALL: u8 = 58;
pub const PROSPECT_MAX_OVERALL: u8 = 66;
pub const PROSPECT_MIN_HEADROOM: u8 = 10;
pub const PROSPECT_MAX_HEADROOM: u8 = 20;
pub const PROSPECT_MIN_AGE: u8 = 17;
pub const PROSPECT_MAX_AGE: u8 = 18;

const OUTFIELD_GOALKEEPING: u8 = 10;
const MAIN_WEIGHT: u16 = 15;
const MAIN_SPREAD: i16 = 5;
const MINOR_GAP: i16 = 12;
const MINOR_SPREAD: i16 = 6;
const OFF_GAP: i16 = 30;
const OFF_SPREAD: i16 = 10;
const LOWEST_ROLL: i16 = 10;
const MAX_ADJUSTMENTS: usize = 200;
const FALLBACK_POSITION: Position = Position::Mc;

const PROSPECT_POSITIONS: [(Position, u8); 12] = [
    (Position::Gol, 2),
    (Position::Zag, 4),
    (Position::Ld, 2),
    (Position::Le, 2),
    (Position::Vol, 2),
    (Position::Mc, 3),
    (Position::Md, 1),
    (Position::Me, 1),
    (Position::Mei, 2),
    (Position::Pd, 1),
    (Position::Pe, 1),
    (Position::Ata, 3),
];

const FIRST_NAMES: [&str; 48] = [
    "Adriano",
    "Alan",
    "Alex",
    "Anderson",
    "André",
    "Arthur",
    "Bruno",
    "Caio",
    "Carlos",
    "Cauã",
    "Daniel",
    "Davi",
    "Diego",
    "Douglas",
    "Eduardo",
    "Enzo",
    "Felipe",
    "Fernando",
    "Gabriel",
    "Guilherme",
    "Gustavo",
    "Heitor",
    "Henrique",
    "Igor",
    "Isaque",
    "João",
    "Jonas",
    "Kaique",
    "Leandro",
    "Leonardo",
    "Lucas",
    "Luiz",
    "Marcelo",
    "Marcos",
    "Mateus",
    "Murilo",
    "Nicolas",
    "Otávio",
    "Pedro",
    "Rafael",
    "Renan",
    "Ricardo",
    "Rodrigo",
    "Samuel",
    "Thiago",
    "Vinícius",
    "Vitor",
    "Wesley",
];

const SURNAMES: [&str; 48] = [
    "Almeida",
    "Alves",
    "Andrade",
    "Araújo",
    "Barbosa",
    "Barros",
    "Batista",
    "Borges",
    "Campos",
    "Cardoso",
    "Carvalho",
    "Castro",
    "Costa",
    "Cunha",
    "Dias",
    "Duarte",
    "Farias",
    "Fernandes",
    "Ferreira",
    "Freitas",
    "Gomes",
    "Lima",
    "Lopes",
    "Macedo",
    "Machado",
    "Martins",
    "Melo",
    "Mendes",
    "Miranda",
    "Monteiro",
    "Moraes",
    "Moreira",
    "Moura",
    "Nascimento",
    "Nunes",
    "Oliveira",
    "Pereira",
    "Pinto",
    "Ramos",
    "Reis",
    "Ribeiro",
    "Rocha",
    "Santos",
    "Silva",
    "Soares",
    "Souza",
    "Teixeira",
    "Vieira",
];

pub fn generate(
    position: Position,
    overall: Rating,
    age: u8,
    rng: &mut impl Rng,
) -> Result<Player, PlayerError> {
    let center = i16::from(overall.value());
    let mut roll = |kind: AttributeKind| roll_attribute(position, kind, center, rng);
    let attributes = Attributes {
        velocidade: roll(AttributeKind::Velocidade),
        finalizacao: roll(AttributeKind::Finalizacao),
        passe: roll(AttributeKind::Passe),
        drible: roll(AttributeKind::Drible),
        defesa: roll(AttributeKind::Defesa),
        fisico: roll(AttributeKind::Fisico),
        goleiro: roll(AttributeKind::Goleiro),
    };

    let name = random_name(rng);
    let mut player = Player::new(&name, Positions::new(position, []), attributes, age)?;
    for _ in 0..MAX_ADJUSTMENTS {
        let current = player.overall();
        let adjusted = match current.cmp(&overall) {
            Ordering::Less => player.improve(),
            Ordering::Greater => player.decline(),
            Ordering::Equal => break,
        };
        if !adjusted {
            break;
        }
    }
    Ok(player)
}

pub fn prospect(rng: &mut impl Rng) -> Result<(Player, Progress), PlayerError> {
    let position = PROSPECT_POSITIONS
        .choose_weighted(rng, |(_, weight)| *weight)
        .map_or(FALLBACK_POSITION, |(position, _)| *position);
    prospect_at(position, rng)
}

pub fn prospect_at(
    position: Position,
    rng: &mut impl Rng,
) -> Result<(Player, Progress), PlayerError> {
    let overall = Rating::saturating(u32::from(
        rng.random_range(PROSPECT_MIN_OVERALL..=PROSPECT_MAX_OVERALL),
    ));
    let age = rng.random_range(PROSPECT_MIN_AGE..=PROSPECT_MAX_AGE);
    let player = generate(position, overall, age, rng)?;
    let headroom = rng.random_range(PROSPECT_MIN_HEADROOM..=PROSPECT_MAX_HEADROOM);
    let ceiling = Rating::saturating(u32::from(player.overall().value()) + u32::from(headroom));
    Ok((player, Progress::academy(ceiling)))
}

fn roll_attribute(
    position: Position,
    kind: AttributeKind,
    center: i16,
    rng: &mut impl Rng,
) -> Rating {
    if kind == AttributeKind::Goleiro && position != Position::Gol {
        return Rating::saturating(u32::from(OUTFIELD_GOALKEEPING));
    }
    let weight = position.overall_weights().get(kind);
    let (gap, spread) = match weight {
        0 => (OFF_GAP, OFF_SPREAD),
        weight if weight < MAIN_WEIGHT => (MINOR_GAP, MINOR_SPREAD),
        _ => (0, MAIN_SPREAD),
    };
    let value = center - gap + rng.random_range(-spread..=spread);
    Rating::saturating(u32::try_from(value.max(LOWEST_ROLL)).unwrap_or(u32::from(Rating::MIN)))
}

pub fn random_name(rng: &mut impl Rng) -> String {
    let first = FIRST_NAMES.choose(rng).copied().unwrap_or("Jogador");
    let last = SURNAMES.choose(rng).copied().unwrap_or("da Base");
    format!("{first} {last}")
}

#[cfg(test)]
mod tests {
    use rand::{SeedableRng, rngs::ChaCha8Rng};

    use super::{
        OUTFIELD_GOALKEEPING, PROSPECT_MAX_AGE, PROSPECT_MAX_HEADROOM, PROSPECT_MAX_OVERALL,
        PROSPECT_MIN_AGE, PROSPECT_MIN_HEADROOM, PROSPECT_MIN_OVERALL, generate, prospect,
        prospect_at,
    };
    use crate::domain::{attributes::AttributeKind, position::Position, rating::Rating};

    #[test]
    fn generated_players_hit_the_requested_overall_in_every_position() {
        let mut rng = ChaCha8Rng::seed_from_u64(11);
        for position in Position::ALL {
            for target in [45, 58, 66, 72, 80, 88] {
                let overall = Rating::new(target).expect("valid rating");
                let player = generate(position, overall, 20, &mut rng).expect("valid player");
                assert_eq!(player.overall(), overall, "{position:?} at {target}");
                assert_eq!(player.positions().primary(), position);
            }
        }
    }

    #[test]
    fn outfield_players_keep_the_fixed_goalkeeping_and_keepers_lead_with_it() {
        let mut rng = ChaCha8Rng::seed_from_u64(12);
        let overall = Rating::new(70).expect("valid rating");
        for _ in 0..50 {
            let striker = generate(Position::Ata, overall, 20, &mut rng).expect("valid player");
            assert_eq!(striker.attributes().goleiro.value(), OUTFIELD_GOALKEEPING);

            let keeper = generate(Position::Gol, overall, 20, &mut rng).expect("valid player");
            let goleiro = keeper.attributes().goleiro.value();
            assert!(
                AttributeKind::ALL
                    .into_iter()
                    .all(|kind| keeper.attributes().get(kind).value() <= goleiro)
            );
        }
    }

    #[test]
    fn prospects_stay_inside_the_academy_ranges() {
        let mut rng = ChaCha8Rng::seed_from_u64(13);
        for _ in 0..300 {
            let (player, progress) = prospect(&mut rng).expect("valid prospect");
            let overall = player.overall().value();
            assert!((PROSPECT_MIN_OVERALL..=PROSPECT_MAX_OVERALL).contains(&overall));
            assert!((PROSPECT_MIN_AGE..=PROSPECT_MAX_AGE).contains(&player.age()));
            let headroom = progress.ceiling().value() - overall;
            assert!((PROSPECT_MIN_HEADROOM..=PROSPECT_MAX_HEADROOM).contains(&headroom));
            assert!(progress.is_academy());
            assert!(player.name().contains(' '));
        }
    }

    #[test]
    fn a_prospect_can_be_called_up_for_a_given_position() {
        let mut rng = ChaCha8Rng::seed_from_u64(15);
        let (keeper, progress) = prospect_at(Position::Gol, &mut rng).expect("valid prospect");
        assert_eq!(keeper.positions().primary(), Position::Gol);
        assert!(progress.is_academy());
    }

    #[test]
    fn the_same_seed_generates_the_same_prospect() {
        let first = prospect(&mut ChaCha8Rng::seed_from_u64(14)).expect("valid prospect");
        let second = prospect(&mut ChaCha8Rng::seed_from_u64(14)).expect("valid prospect");
        assert_eq!(first, second);
    }
}
