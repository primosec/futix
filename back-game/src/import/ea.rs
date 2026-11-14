use std::io::Read;

use csv::{ReaderBuilder, StringRecord};
use serde::Deserialize;

use crate::domain::{
    attributes::Attributes,
    card::{Card, DETAILED, Foot, GOALKEEPING},
    player::{Player, PlayerError, Positions},
    position::Position,
    rating::Rating,
};

const OUTFIELD_GOALKEEPING: f64 = 10.0;
const MIN_STARS: u8 = 1;
const MAX_STARS: u8 = 5;

pub const REQUIRED_COLUMNS: [&str; 55] = [
    "Name",
    "OVR",
    "PAC",
    "SHO",
    "PAS",
    "DRI",
    "DEF",
    "PHY",
    "Acceleration",
    "Sprint Speed",
    "Positioning",
    "Finishing",
    "Shot Power",
    "Long Shots",
    "Volleys",
    "Penalties",
    "Vision",
    "Crossing",
    "Free Kick Accuracy",
    "Short Passing",
    "Long Passing",
    "Curve",
    "Dribbling",
    "Agility",
    "Balance",
    "Reactions",
    "Ball Control",
    "Composure",
    "Interceptions",
    "Heading Accuracy",
    "Def Awareness",
    "Standing Tackle",
    "Sliding Tackle",
    "Jumping",
    "Stamina",
    "Strength",
    "Aggression",
    "Position",
    "Weak foot",
    "Skill moves",
    "Preferred foot",
    "Height",
    "Weight",
    "Alternative positions",
    "Age",
    "Nation",
    "League",
    "Team",
    "play style",
    "url",
    "GK Diving",
    "GK Handling",
    "GK Kicking",
    "GK Positioning",
    "GK Reflexes",
];

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("failed to read the CSV file")]
    Csv(#[from] csv::Error),
    #[error("required column {0:?} is missing")]
    MissingColumn(&'static str),
}

#[derive(Debug, thiserror::Error)]
pub enum RowError {
    #[error("malformed row: {0}")]
    Malformed(#[from] csv::Error),
    #[error("unknown position code {0:?}")]
    UnknownPosition(String),
    #[error("{field} is out of range: {value}")]
    OutOfRange { field: &'static str, value: f64 },
    #[error("goalkeeper is missing {0}")]
    MissingGoalkeeping(&'static str),
    #[error("player id not found in the url")]
    MissingId,
    #[error("{0} is not valid")]
    InvalidCard(&'static str),
    #[error(transparent)]
    Player(#[from] PlayerError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPlayer {
    pub ea_id: u32,
    pub ea_overall: Rating,
    pub player: Player,
    pub card: Card,
    pub nation: String,
    pub league: String,
    pub team: String,
}

#[derive(Debug)]
pub struct RejectedRow {
    pub line: u64,
    pub error: RowError,
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub players: Vec<ImportedPlayer>,
    pub rejected: Vec<RejectedRow>,
}

#[derive(Debug, Deserialize)]
struct Row {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "OVR")]
    overall: f64,
    #[serde(rename = "PAC")]
    face_pace: f64,
    #[serde(rename = "SHO")]
    face_shooting: f64,
    #[serde(rename = "PAS")]
    face_passing: f64,
    #[serde(rename = "DRI")]
    face_dribbling: f64,
    #[serde(rename = "DEF")]
    face_defending: f64,
    #[serde(rename = "PHY")]
    face_physical: f64,
    #[serde(rename = "Acceleration")]
    acceleration: f64,
    #[serde(rename = "Sprint Speed")]
    sprint_speed: f64,
    #[serde(rename = "Positioning")]
    positioning: f64,
    #[serde(rename = "Finishing")]
    finishing: f64,
    #[serde(rename = "Shot Power")]
    shot_power: f64,
    #[serde(rename = "Long Shots")]
    long_shots: f64,
    #[serde(rename = "Volleys")]
    volleys: f64,
    #[serde(rename = "Penalties")]
    penalties: f64,
    #[serde(rename = "Vision")]
    vision: f64,
    #[serde(rename = "Crossing")]
    crossing: f64,
    #[serde(rename = "Free Kick Accuracy")]
    free_kick_accuracy: f64,
    #[serde(rename = "Short Passing")]
    short_passing: f64,
    #[serde(rename = "Long Passing")]
    long_passing: f64,
    #[serde(rename = "Curve")]
    curve: f64,
    #[serde(rename = "Dribbling")]
    dribbling: f64,
    #[serde(rename = "Agility")]
    agility: f64,
    #[serde(rename = "Balance")]
    balance: f64,
    #[serde(rename = "Reactions")]
    reactions: f64,
    #[serde(rename = "Ball Control")]
    ball_control: f64,
    #[serde(rename = "Composure")]
    composure: f64,
    #[serde(rename = "Interceptions")]
    interceptions: f64,
    #[serde(rename = "Heading Accuracy")]
    heading_accuracy: f64,
    #[serde(rename = "Def Awareness")]
    defensive_awareness: f64,
    #[serde(rename = "Standing Tackle")]
    standing_tackle: f64,
    #[serde(rename = "Sliding Tackle")]
    sliding_tackle: f64,
    #[serde(rename = "Jumping")]
    jumping: f64,
    #[serde(rename = "Stamina")]
    stamina: f64,
    #[serde(rename = "Strength")]
    strength: f64,
    #[serde(rename = "Aggression")]
    aggression: f64,
    #[serde(rename = "Position")]
    position: String,
    #[serde(rename = "Weak foot")]
    weak_foot: u8,
    #[serde(rename = "Skill moves")]
    skill_moves: u8,
    #[serde(rename = "Preferred foot")]
    preferred_foot: String,
    #[serde(rename = "Height")]
    height: String,
    #[serde(rename = "Weight")]
    weight: String,
    #[serde(rename = "Alternative positions")]
    alternative_positions: String,
    #[serde(rename = "Age")]
    age: u8,
    #[serde(rename = "Nation")]
    nation: String,
    #[serde(rename = "League")]
    league: String,
    #[serde(rename = "Team")]
    team: String,
    #[serde(rename = "play style")]
    play_style: String,
    #[serde(rename = "url")]
    url: String,
    #[serde(rename = "GK Diving")]
    gk_diving: Option<f64>,
    #[serde(rename = "GK Handling")]
    gk_handling: Option<f64>,
    #[serde(rename = "GK Kicking")]
    gk_kicking: Option<f64>,
    #[serde(rename = "GK Positioning")]
    gk_positioning: Option<f64>,
    #[serde(rename = "GK Reflexes")]
    gk_reflexes: Option<f64>,
}

impl Row {
    fn derived_pace(&self) -> f64 {
        0.45 * self.acceleration + 0.55 * self.sprint_speed
    }

    fn derived_shooting(&self) -> f64 {
        0.05 * self.positioning
            + 0.45 * self.finishing
            + 0.20 * self.shot_power
            + 0.20 * self.long_shots
            + 0.05 * self.volleys
            + 0.05 * self.penalties
    }

    fn derived_dribbling(&self) -> f64 {
        0.10 * self.agility
            + 0.05 * self.balance
            + 0.05 * self.reactions
            + 0.35 * self.ball_control
            + 0.45 * self.dribbling
    }

    fn derived_defending(&self) -> f64 {
        0.20 * self.interceptions
            + 0.10 * self.heading_accuracy
            + 0.30 * self.defensive_awareness
            + 0.30 * self.standing_tackle
            + 0.10 * self.sliding_tackle
    }

    fn derived_physical(&self) -> f64 {
        0.05 * self.jumping + 0.25 * self.stamina + 0.50 * self.strength + 0.20 * self.aggression
    }
}

pub fn read_players(reader: impl Read) -> Result<ImportReport, ImportError> {
    let mut csv = ReaderBuilder::new().from_reader(reader);
    let headers = csv.headers()?.clone();

    if let Some(missing) = REQUIRED_COLUMNS
        .iter()
        .find(|column| !headers.iter().any(|header| header == **column))
    {
        return Err(ImportError::MissingColumn(missing));
    }

    let mut report = ImportReport::default();
    for result in csv.records() {
        match result {
            Ok(record) => {
                let line = record.position().map_or(0, csv::Position::line);
                match convert_record(&record, &headers) {
                    Ok(player) => report.players.push(player),
                    Err(error) => report.rejected.push(RejectedRow { line, error }),
                }
            }
            Err(error) => {
                let line = error.position().map_or(0, csv::Position::line);
                report.rejected.push(RejectedRow {
                    line,
                    error: RowError::Malformed(error),
                });
            }
        }
    }
    Ok(report)
}

fn convert_record(
    record: &StringRecord,
    headers: &StringRecord,
) -> Result<ImportedPlayer, RowError> {
    let row: Row = record.deserialize(Some(headers))?;
    convert(row)
}

fn convert(row: Row) -> Result<ImportedPlayer, RowError> {
    let primary = ea_position(&row.position)?;
    let alternatives = row
        .alternative_positions
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .map(ea_position)
        .collect::<Result<Vec<_>, _>>()?;
    let attributes = if primary == Position::Gol {
        goalkeeper_attributes(&row)?
    } else {
        outfield_attributes(&row)?
    };
    let player = Player::new(
        &row.name,
        Positions::new(primary, alternatives),
        attributes,
        row.age,
    )?;

    Ok(ImportedPlayer {
        ea_id: ea_id(&row.url)?,
        ea_overall: rating("OVR", row.overall)?,
        card: card(&row)?,
        player,
        nation: row.nation,
        league: row.league,
        team: row.team,
    })
}

fn outfield_attributes(row: &Row) -> Result<Attributes, RowError> {
    Ok(Attributes {
        velocidade: rating("PAC", row.face_pace)?,
        finalizacao: rating("SHO", row.face_shooting)?,
        passe: rating("PAS", row.face_passing)?,
        drible: rating("DRI", row.face_dribbling)?,
        defesa: rating("DEF", row.face_defending)?,
        fisico: rating("PHY", row.face_physical)?,
        goleiro: rating("goleiro", OUTFIELD_GOALKEEPING)?,
    })
}

fn goalkeeper_attributes(row: &Row) -> Result<Attributes, RowError> {
    let diving = required("GK Diving", row.gk_diving)?;
    let handling = required("GK Handling", row.gk_handling)?;
    let kicking = required("GK Kicking", row.gk_kicking)?;
    let positioning = required("GK Positioning", row.gk_positioning)?;
    let reflexes = required("GK Reflexes", row.gk_reflexes)?;

    Ok(Attributes {
        velocidade: rating("velocidade", row.derived_pace())?,
        finalizacao: rating("finalizacao", row.derived_shooting())?,
        passe: rating("GK Kicking", kicking)?,
        drible: rating("drible", row.derived_dribbling())?,
        defesa: rating("defesa", row.derived_defending())?,
        fisico: rating("fisico", row.derived_physical())?,
        goleiro: rating(
            "goleiro",
            (diving + handling + positioning + reflexes) / 4.0,
        )?,
    })
}

fn card(row: &Row) -> Result<Card, RowError> {
    let detailed = [
        row.acceleration,
        row.sprint_speed,
        row.positioning,
        row.finishing,
        row.shot_power,
        row.long_shots,
        row.volleys,
        row.penalties,
        row.vision,
        row.crossing,
        row.free_kick_accuracy,
        row.short_passing,
        row.long_passing,
        row.curve,
        row.dribbling,
        row.agility,
        row.balance,
        row.reactions,
        row.ball_control,
        row.composure,
        row.interceptions,
        row.heading_accuracy,
        row.defensive_awareness,
        row.standing_tackle,
        row.sliding_tackle,
        row.jumping,
        row.stamina,
        row.strength,
        row.aggression,
    ]
    .into_iter()
    .zip(DETAILED)
    .map(|(value, field)| rating(field, value).map(Rating::value))
    .collect::<Result<Vec<_>, _>>()?;
    let goalkeeping = match (
        row.gk_diving,
        row.gk_handling,
        row.gk_kicking,
        row.gk_positioning,
        row.gk_reflexes,
    ) {
        (Some(diving), Some(handling), Some(kicking), Some(positioning), Some(reflexes)) => Some(
            [diving, handling, kicking, positioning, reflexes]
                .into_iter()
                .zip(GOALKEEPING)
                .map(|(value, field)| rating(field, value).map(Rating::value))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        _ => None,
    };
    let preferred_foot = match row.preferred_foot.trim() {
        "Right" => Foot::Right,
        "Left" => Foot::Left,
        _ => return Err(RowError::InvalidCard("Preferred foot")),
    };
    let star = |field: &'static str, value: u8| {
        if (MIN_STARS..=MAX_STARS).contains(&value) {
            Ok(value)
        } else {
            Err(RowError::InvalidCard(field))
        }
    };
    Ok(Card {
        detailed,
        goalkeeping,
        weak_foot: star("Weak foot", row.weak_foot)?,
        skill_moves: star("Skill moves", row.skill_moves)?,
        preferred_foot,
        height_cm: measure("Height", &row.height, "cm")?,
        weight_kg: measure("Weight", &row.weight, "kg")?,
        play_styles: row
            .play_style
            .split(',')
            .map(str::trim)
            .filter(|style| !style.is_empty())
            .map(str::to_owned)
            .collect(),
    })
}

fn measure(field: &'static str, raw: &str, unit: &str) -> Result<u16, RowError> {
    raw.split_once(unit)
        .and_then(|(value, _)| value.trim().parse().ok())
        .ok_or(RowError::InvalidCard(field))
}

fn required(field: &'static str, value: Option<f64>) -> Result<f64, RowError> {
    value.ok_or(RowError::MissingGoalkeeping(field))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is checked to be inside the rating range before the cast"
)]
fn rating(field: &'static str, value: f64) -> Result<Rating, RowError> {
    let rounded = value.round();
    if !(f64::from(Rating::MIN)..=f64::from(Rating::MAX)).contains(&rounded) {
        return Err(RowError::OutOfRange { field, value });
    }
    Rating::new(rounded as u8).map_err(|_| RowError::OutOfRange { field, value })
}

fn ea_position(code: &str) -> Result<Position, RowError> {
    match code.trim() {
        "GK" => Ok(Position::Gol),
        "RB" => Ok(Position::Ld),
        "LB" => Ok(Position::Le),
        "CB" => Ok(Position::Zag),
        "CDM" => Ok(Position::Vol),
        "CM" => Ok(Position::Mc),
        "RM" => Ok(Position::Md),
        "LM" => Ok(Position::Me),
        "CAM" => Ok(Position::Mei),
        "RW" => Ok(Position::Pd),
        "LW" => Ok(Position::Pe),
        "ST" => Ok(Position::Ata),
        other => Err(RowError::UnknownPosition(other.to_owned())),
    }
}

fn ea_id(url: &str) -> Result<u32, RowError> {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .and_then(|segment| segment.parse().ok())
        .ok_or(RowError::MissingId)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{ImportError, REQUIRED_COLUMNS, RowError, read_players};
    use crate::domain::{card::Foot, position::Position};

    type Row = BTreeMap<&'static str, String>;

    fn base_row() -> Row {
        let mut row: Row = REQUIRED_COLUMNS
            .iter()
            .map(|column| (*column, "60".to_owned()))
            .collect();
        for (column, value) in [
            ("Name", "Jogador Teste"),
            ("Position", "ST"),
            ("Alternative positions", "LW"),
            ("Age", "24"),
            ("Nation", "Brazil"),
            ("League", "Liga Teste"),
            ("Team", "Clube Teste"),
            ("Weak foot", "3"),
            ("Skill moves", "4"),
            ("Preferred foot", "Left"),
            ("Height", "182cm / 6'0"),
            ("Weight", "75kg / 165lb"),
            ("play style", "Quick Step+, Finesse Shot"),
            (
                "url",
                "https://www.ea.com/games/ea-sports-fc/ratings/player-ratings/jogador-teste/123456",
            ),
            ("GK Diving", ""),
            ("GK Handling", ""),
            ("GK Kicking", ""),
            ("GK Positioning", ""),
            ("GK Reflexes", ""),
        ] {
            row.insert(column, value.to_owned());
        }
        row
    }

    fn goalkeeper_row() -> Row {
        let mut row = base_row();
        for (column, value) in [
            ("Position", "GK"),
            ("Alternative positions", ""),
            ("Acceleration", "50"),
            ("Sprint Speed", "60"),
            ("GK Diving", "80.0"),
            ("GK Handling", "82.0"),
            ("GK Kicking", "70.0"),
            ("GK Positioning", "84.0"),
            ("GK Reflexes", "86.0"),
        ] {
            row.insert(column, value.to_owned());
        }
        row
    }

    fn csv_of(rows: &[Row]) -> String {
        let header = format!("Unnamed: 0,{}", REQUIRED_COLUMNS.join(","));
        let lines = rows.iter().map(|row| {
            let values: Vec<String> = REQUIRED_COLUMNS
                .iter()
                .map(|column| format!("\"{}\"", row[column]))
                .collect();
            format!("0,{}", values.join(","))
        });
        let mut csv: Vec<String> = std::iter::once(header).chain(lines).collect();
        csv.push(String::new());
        csv.join("\n")
    }

    #[test]
    fn imports_an_outfield_player_from_the_main_attributes() {
        let mut row = base_row();
        for (column, value) in [
            ("PAC", "90"),
            ("SHO", "88"),
            ("PAS", "75"),
            ("DRI", "86"),
            ("DEF", "35"),
            ("PHY", "78"),
            ("OVR", "87"),
        ] {
            row.insert(column, value.to_owned());
        }

        let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
        assert!(report.rejected.is_empty());
        let imported = &report.players[0];
        let attributes = imported.player.attributes();

        assert_eq!(imported.ea_id, 123_456);
        assert_eq!(imported.ea_overall.value(), 87);
        assert_eq!(imported.player.positions().primary(), Position::Ata);
        assert_eq!(imported.player.positions().alternatives(), &[Position::Pe]);
        assert_eq!(attributes.velocidade.value(), 90);
        assert_eq!(attributes.finalizacao.value(), 88);
        assert_eq!(attributes.passe.value(), 75);
        assert_eq!(attributes.drible.value(), 86);
        assert_eq!(attributes.defesa.value(), 35);
        assert_eq!(attributes.fisico.value(), 78);
        assert_eq!(attributes.goleiro.value(), 10);
        assert_eq!(imported.team, "Clube Teste");
    }

    #[test]
    fn keeps_the_detailed_attributes_for_the_player_card() {
        let mut row = base_row();
        row.insert("Acceleration", "91".to_owned());
        row.insert("Aggression", "44".to_owned());
        let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
        let card = &report.players[0].card;
        assert_eq!(card.detailed.len(), 29);
        assert_eq!(card.detailed.first(), Some(&91));
        assert_eq!(card.detailed.last(), Some(&44));
        assert_eq!(card.goalkeeping, None);
        assert_eq!((card.weak_foot, card.skill_moves), (3, 4));
        assert_eq!(card.preferred_foot, Foot::Left);
        assert_eq!((card.height_cm, card.weight_kg), (182, 75));
        assert_eq!(card.play_styles, ["Quick Step+", "Finesse Shot"]);

        let keeper = read_players(csv_of(&[goalkeeper_row()]).as_bytes()).expect("readable csv");
        assert_eq!(
            keeper.players[0].card.goalkeeping,
            Some(vec![80, 82, 70, 84, 86])
        );
    }

    #[test]
    fn rejects_a_card_that_does_not_parse() {
        for (column, value) in [
            ("Preferred foot", "Both"),
            ("Weak foot", "6"),
            ("Height", "tall"),
        ] {
            let mut row = base_row();
            row.insert(column, value.to_owned());
            let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
            assert!(report.players.is_empty(), "{column}");
            assert!(
                matches!(report.rejected[0].error, RowError::InvalidCard(_)),
                "{column}"
            );
        }
    }

    #[test]
    fn imports_a_goalkeeper_from_the_detailed_attributes() {
        let report = read_players(csv_of(&[goalkeeper_row()]).as_bytes()).expect("readable csv");
        assert!(report.rejected.is_empty());
        let attributes = report.players[0].player.attributes();

        assert_eq!(
            report.players[0].player.positions().primary(),
            Position::Gol
        );
        assert_eq!(attributes.goleiro.value(), 83);
        assert_eq!(attributes.passe.value(), 70);
        assert_eq!(attributes.velocidade.value(), 56);
        assert_eq!(attributes.finalizacao.value(), 60);
    }

    #[test]
    fn parses_several_alternative_positions() {
        let mut row = base_row();
        row.insert("Position", "CM".to_owned());
        row.insert("Alternative positions", "CDM, CAM".to_owned());

        let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
        assert_eq!(
            report.players[0].player.positions().alternatives(),
            &[Position::Vol, Position::Mei]
        );
    }

    #[test]
    fn rejects_unknown_positions_with_the_line_number() {
        let mut bad = base_row();
        bad.insert("Position", "LWB".to_owned());

        let report = read_players(csv_of(&[base_row(), bad]).as_bytes()).expect("readable csv");
        assert_eq!(report.players.len(), 1);
        assert_eq!(report.rejected.len(), 1);
        assert_eq!(report.rejected[0].line, 3);
        assert!(matches!(
            &report.rejected[0].error,
            RowError::UnknownPosition(code) if code == "LWB"
        ));
    }

    #[test]
    fn rejects_goalkeepers_without_goalkeeping_attributes() {
        let mut row = goalkeeper_row();
        row.insert("GK Reflexes", String::new());

        let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
        assert!(matches!(
            report.rejected[0].error,
            RowError::MissingGoalkeeping("GK Reflexes")
        ));
    }

    #[test]
    fn rejects_attributes_outside_the_rating_range() {
        let mut row = base_row();
        row.insert("PAC", "0".to_owned());

        let report = read_players(csv_of(&[row]).as_bytes()).expect("readable csv");
        assert!(matches!(
            report.rejected[0].error,
            RowError::OutOfRange { field: "PAC", .. }
        ));
    }

    #[test]
    fn fails_fast_when_a_required_column_is_missing() {
        let csv = "Name,OVR\nJogador,80\n";
        assert!(matches!(
            read_players(csv.as_bytes()),
            Err(ImportError::MissingColumn("PAC"))
        ));
    }
}
