use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    ops::RangeInclusive,
};

use rand::{SeedableRng, rngs::ChaCha8Rng};
use serde::Deserialize;

use super::ea::ImportedPlayer;
use crate::domain::{
    academy,
    card::{Card, DETAILED, Foot, GOALKEEPING},
    player::{Player, PlayerError, Positions},
    position::Position,
    rating::Rating,
};

pub const PLAYER_LEVELS: RangeInclusive<u8> = 1..=2;

#[derive(Debug, thiserror::Error)]
pub enum SquadError {
    #[error("failed to read the division file")]
    Io(#[from] std::io::Error),
    #[error("the division file is not valid json")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SquadRowError {
    #[error("unknown position {0:?}")]
    UnknownPosition(String),
    #[error("the player has no position")]
    NoPosition,
    #[error("{0} is out of the rating range")]
    OutOfRange(&'static str),
    #[error("missing attribute {0}")]
    MissingAttribute(&'static str),
    #[error("unknown foot {0:?}")]
    UnknownFoot(String),
    #[error("the player has no nationality")]
    MissingNation,
    #[error("{0} is not valid")]
    InvalidCard(&'static str),
    #[error("the player is listed more than once")]
    Duplicate,
    #[error(transparent)]
    Player(#[from] PlayerError),
}

#[derive(Debug, Clone, Deserialize)]
pub struct DivisionFile {
    liga: String,
    nivel: u8,
    times: Vec<TeamFile>,
}

#[derive(Debug, Clone, Deserialize)]
struct TeamFile {
    nome: String,
    jogadores: Vec<PlayerFile>,
}

#[derive(Debug, Clone, Deserialize)]
struct PlayerFile {
    id: u32,
    nome: Option<String>,
    idade: u8,
    ger: u8,
    potencial: u8,
    posicoes: Vec<String>,
    nacionalidade: Option<String>,
    altura_cm: u16,
    peso_kg: u16,
    pe: String,
    pe_ruim: u8,
    dribles: u8,
    atributos: BTreeMap<String, u8>,
    goleiro: Option<BTreeMap<String, u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadPlayer {
    pub imported: ImportedPlayer,
    pub ceiling: Rating,
    pub generated_name: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadRejected {
    pub id: u32,
    pub team: String,
    pub error: SquadRowError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquadTeam {
    pub league: String,
    pub team: String,
    pub players: bool,
}

#[derive(Debug, Default)]
pub struct SquadReport {
    pub players: Vec<SquadPlayer>,
    pub teams: Vec<SquadTeam>,
    pub rejected: Vec<SquadRejected>,
    seen: BTreeSet<u32>,
}

impl DivisionFile {
    #[must_use]
    pub fn league(&self) -> &str {
        &self.liga
    }

    #[must_use]
    pub const fn level(&self) -> u8 {
        self.nivel
    }
}

pub fn read_division(reader: impl Read) -> Result<DivisionFile, SquadError> {
    Ok(serde_json::from_reader(reader)?)
}

impl SquadReport {
    pub fn add(&mut self, division: DivisionFile) {
        let with_players = PLAYER_LEVELS.contains(&division.nivel);
        for team in division.times {
            self.teams.push(SquadTeam {
                league: division.liga.clone(),
                team: team.nome.clone(),
                players: with_players,
            });
            if !with_players {
                continue;
            }
            for row in team.jogadores {
                let id = row.id;
                let converted = if self.seen.insert(id) {
                    convert(row, &division.liga, &team.nome)
                } else {
                    Err(SquadRowError::Duplicate)
                };
                match converted {
                    Ok(player) => self.players.push(player),
                    Err(error) => self.rejected.push(SquadRejected {
                        id,
                        team: team.nome.clone(),
                        error,
                    }),
                }
            }
        }
    }
}

fn convert(row: PlayerFile, league: &str, team: &str) -> Result<SquadPlayer, SquadRowError> {
    let positions = row
        .posicoes
        .iter()
        .map(|code| {
            Position::from_code(code).ok_or_else(|| SquadRowError::UnknownPosition(code.clone()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (&primary, alternatives) = positions.split_first().ok_or(SquadRowError::NoPosition)?;
    let keeper = primary == Position::Gol;
    let card = Card {
        detailed: named(&DETAILED, &row.atributos)?,
        goalkeeping: row
            .goleiro
            .as_ref()
            .map(|values| named(&GOALKEEPING, values))
            .transpose()?,
        weak_foot: row.pe_ruim,
        skill_moves: row.dribles,
        preferred_foot: Foot::from_code(&row.pe)
            .ok_or_else(|| SquadRowError::UnknownFoot(row.pe.clone()))?,
        height_cm: row.altura_cm,
        weight_kg: row.peso_kg,
        play_styles: Vec::new(),
    };
    let attributes = card
        .game_attributes(keeper)
        .map_err(|error| SquadRowError::InvalidCard(error.field()))?;
    let (name, generated_name) = match row.nome.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => (name.to_owned(), false),
        _ => (
            academy::random_name(&mut ChaCha8Rng::seed_from_u64(u64::from(row.id))),
            true,
        ),
    };
    let player = Player::new(
        &name,
        Positions::new(primary, alternatives.iter().copied()),
        attributes,
        row.idade,
    )?;
    let ger = Rating::new(row.ger).map_err(|_| SquadRowError::OutOfRange("ger"))?;
    let potential =
        Rating::new(row.potencial).map_err(|_| SquadRowError::OutOfRange("potencial"))?;
    let headroom = potential.value().saturating_sub(ger.value());
    let ceiling = Rating::saturating(u32::from(player.overall().value()) + u32::from(headroom));
    let nation = row
        .nacionalidade
        .map(|nation| nation.trim().to_owned())
        .filter(|nation| !nation.is_empty())
        .ok_or(SquadRowError::MissingNation)?;
    Ok(SquadPlayer {
        imported: ImportedPlayer {
            ea_id: row.id,
            ea_overall: ger,
            player,
            card,
            nation,
            league: league.to_owned(),
            team: team.to_owned(),
        },
        ceiling,
        generated_name,
    })
}

fn named(names: &[&'static str], values: &BTreeMap<String, u8>) -> Result<Vec<u8>, SquadRowError> {
    names
        .iter()
        .map(|name| {
            values
                .get(*name)
                .copied()
                .ok_or(SquadRowError::MissingAttribute(name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{SquadReport, SquadRowError, read_division};
    use crate::domain::{
        card::{DETAILED, GOALKEEPING},
        position::Position,
    };

    fn player(id: u32, name: Option<&str>, positions: &[&str]) -> Value {
        let attributes: serde_json::Map<String, Value> = DETAILED
            .iter()
            .map(|attribute| ((*attribute).to_owned(), json!(70)))
            .collect();
        let keeper = positions.first() == Some(&"GOL");
        json!({
            "id": id,
            "nome": name,
            "nome_completo": "ignorado",
            "idade": 24,
            "ger": 74,
            "potencial": 80,
            "posicoes": positions,
            "nacionalidade": "Brazil",
            "altura_cm": 181,
            "peso_kg": 77,
            "pe": "left",
            "pe_ruim": 3,
            "dribles": 4,
            "atributos": attributes,
            "goleiro": keeper.then(|| GOALKEEPING.iter().map(|name| ((*name).to_owned(), json!(78))).collect::<serde_json::Map<_, _>>()),
        })
    }

    fn division(level: u8, players: &[Value]) -> SquadReport {
        let file = json!({
            "liga": "Brasileirão Série A",
            "nivel": level,
            "times": [{"id": 1, "nome": "Clube Teste", "jogadores": players}],
        });
        let mut report = SquadReport::default();
        report.add(read_division(file.to_string().as_bytes()).expect("valid division"));
        report
    }

    #[test]
    fn converts_a_player_with_the_ea_formulas_and_the_potential() {
        let report = division(1, &[player(10, Some("Atacante Teste"), &["ATA", "PE"])]);
        assert_eq!(report.rejected, Vec::new());
        let converted = &report.players[0];
        let attributes = converted.imported.player.attributes();
        assert_eq!(converted.imported.ea_id, 10);
        assert_eq!(converted.imported.ea_overall.value(), 74);
        assert_eq!(converted.imported.player.name(), "Atacante Teste");
        assert_eq!(
            converted.imported.player.positions().alternatives(),
            &[Position::Pe]
        );
        assert_eq!(attributes.velocidade.value(), 70);
        assert_eq!(attributes.goleiro.value(), 10);
        assert_eq!(converted.imported.player.overall().value(), 70);
        assert_eq!(converted.ceiling.value(), 76);
        assert!(!converted.generated_name);
        assert_eq!(converted.imported.team, "Clube Teste");
        assert_eq!(report.teams.len(), 1);
    }

    #[test]
    fn a_player_without_a_name_gets_the_same_generated_name_every_time() {
        let first = division(1, &[player(20, None, &["GOL"])]);
        let second = division(1, &[player(20, Some("  "), &["GOL"])]);
        let keeper = &first.players[0];
        assert!(keeper.generated_name);
        assert_eq!(
            keeper.imported.player.name(),
            second.players[0].imported.player.name()
        );
        assert_eq!(keeper.imported.player.attributes().goleiro.value(), 78);
        assert_eq!(keeper.imported.card.goalkeeping, Some(vec![78; 5]));
    }

    #[test]
    fn lower_divisions_bring_only_the_clubs() {
        let report = division(3, &[player(30, Some("Ignorado"), &["ZAG"])]);
        assert_eq!(report.players, Vec::new());
        assert_eq!(report.teams.len(), 1);
        assert!(!report.teams[0].players);
    }

    #[test]
    fn invalid_rows_are_rejected_with_their_reason() {
        let mut no_nation = player(41, Some("Sem Nacao"), &["MC"]);
        no_nation["nacionalidade"] = Value::Null;
        let mut short = player(42, Some("Baixo"), &["MC"]);
        short["altura_cm"] = json!(120);
        let mut missing = player(43, Some("Incompleto"), &["MC"]);
        missing["atributos"]
            .as_object_mut()
            .expect("attributes")
            .remove("composure");
        let report = division(
            1,
            &[
                no_nation,
                short,
                missing,
                player(44, Some("Posicao"), &["LWB"]),
                player(45, Some("Repetido"), &["MC"]),
                player(45, Some("Repetido"), &["MC"]),
            ],
        );
        let errors: Vec<SquadRowError> = report
            .rejected
            .iter()
            .map(|row| row.error.clone())
            .collect();
        assert_eq!(
            errors,
            vec![
                SquadRowError::MissingNation,
                SquadRowError::InvalidCard("height_cm"),
                SquadRowError::MissingAttribute("composure"),
                SquadRowError::UnknownPosition("LWB".to_owned()),
                SquadRowError::Duplicate,
            ]
        );
        assert_eq!(report.players.len(), 1);
    }
}
