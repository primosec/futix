use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    domain::{
        account::Role,
        economy::Competition,
        engine::Side,
        formation::Formation,
        league::{ClubMode, LeagueStatus},
        position::Position,
        tactic::Tactic,
        team::ScoreCondition,
    },
    services::finances::EntryKind,
};

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = ScoreCondition)]
pub(super) enum ScoreConditionCode {
    Any,
    Winning,
    Drawing,
    Losing,
}

impl From<ScoreCondition> for ScoreConditionCode {
    fn from(condition: ScoreCondition) -> Self {
        match condition {
            ScoreCondition::Any => Self::Any,
            ScoreCondition::Winning => Self::Winning,
            ScoreCondition::Drawing => Self::Drawing,
            ScoreCondition::Losing => Self::Losing,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = Role)]
pub(super) enum RoleName {
    Player,
    Admin,
}

impl From<Role> for RoleName {
    fn from(role: Role) -> Self {
        match role {
            Role::Player => Self::Player,
            Role::Admin => Self::Admin,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = ClubMode)]
pub(super) enum ClubModeName {
    Real,
    Base,
}

impl From<ClubMode> for ClubModeName {
    fn from(mode: ClubMode) -> Self {
        match mode {
            ClubMode::Real => Self::Real,
            ClubMode::Base => Self::Base,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = LeagueStatus)]
pub(super) enum LeagueStatusName {
    Setup,
    Preparation,
    Season,
}

impl From<LeagueStatus> for LeagueStatusName {
    fn from(status: LeagueStatus) -> Self {
        match status {
            LeagueStatus::Setup => Self::Setup,
            LeagueStatus::Preparation => Self::Preparation,
            LeagueStatus::Season => Self::Season,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = Competition)]
pub(super) enum CompetitionName {
    League,
    Cup,
}

impl From<Competition> for CompetitionName {
    fn from(competition: Competition) -> Self {
        match competition {
            Competition::League => Self::League,
            Competition::Cup => Self::Cup,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "UPPERCASE")]
#[schema(as = Position)]
pub(super) enum PositionCode {
    Gol,
    Ld,
    Le,
    Zag,
    Vol,
    Mc,
    Md,
    Me,
    Mei,
    Pd,
    Pe,
    Ata,
}

impl From<PositionCode> for Position {
    fn from(code: PositionCode) -> Self {
        match code {
            PositionCode::Gol => Self::Gol,
            PositionCode::Ld => Self::Ld,
            PositionCode::Le => Self::Le,
            PositionCode::Zag => Self::Zag,
            PositionCode::Vol => Self::Vol,
            PositionCode::Mc => Self::Mc,
            PositionCode::Md => Self::Md,
            PositionCode::Me => Self::Me,
            PositionCode::Mei => Self::Mei,
            PositionCode::Pd => Self::Pd,
            PositionCode::Pe => Self::Pe,
            PositionCode::Ata => Self::Ata,
        }
    }
}

impl From<Position> for PositionCode {
    fn from(position: Position) -> Self {
        match position {
            Position::Gol => Self::Gol,
            Position::Ld => Self::Ld,
            Position::Le => Self::Le,
            Position::Zag => Self::Zag,
            Position::Vol => Self::Vol,
            Position::Mc => Self::Mc,
            Position::Md => Self::Md,
            Position::Me => Self::Me,
            Position::Mei => Self::Mei,
            Position::Pd => Self::Pd,
            Position::Pe => Self::Pe,
            Position::Ata => Self::Ata,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[schema(as = Formation)]
pub(super) enum FormationCode {
    #[serde(rename = "4-4-2")]
    F442,
    #[serde(rename = "4-3-3")]
    F433,
    #[serde(rename = "4-2-3-1")]
    F4231,
    #[serde(rename = "4-1-4-1")]
    F4141,
    #[serde(rename = "4-3-1-2")]
    F4312,
    #[serde(rename = "3-5-2")]
    F352,
    #[serde(rename = "3-4-3")]
    F343,
    #[serde(rename = "5-3-2")]
    F532,
    #[serde(rename = "5-4-1")]
    F541,
}

impl From<Formation> for FormationCode {
    fn from(formation: Formation) -> Self {
        match formation {
            Formation::F442 => Self::F442,
            Formation::F433 => Self::F433,
            Formation::F4231 => Self::F4231,
            Formation::F4141 => Self::F4141,
            Formation::F4312 => Self::F4312,
            Formation::F352 => Self::F352,
            Formation::F343 => Self::F343,
            Formation::F532 => Self::F532,
            Formation::F541 => Self::F541,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
#[schema(as = Tactic)]
pub(super) enum TacticCode {
    Equilibrado,
    Retranca,
    ContraAtaque,
    PosseDeBola,
    PressaoAlta,
    AtaqueTotal,
}

impl From<Tactic> for TacticCode {
    fn from(tactic: Tactic) -> Self {
        match tactic {
            Tactic::Equilibrado => Self::Equilibrado,
            Tactic::Retranca => Self::Retranca,
            Tactic::ContraAtaque => Self::ContraAtaque,
            Tactic::PosseDeBola => Self::PosseDeBola,
            Tactic::PressaoAlta => Self::PressaoAlta,
            Tactic::AtaqueTotal => Self::AtaqueTotal,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = MatchSide)]
pub(super) enum SideName {
    Home,
    Away,
}

impl From<Side> for SideName {
    fn from(side: Side) -> Self {
        match side {
            Side::Home => Self::Home,
            Side::Away => Self::Away,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = LedgerEntryKind)]
pub(super) enum EntryKindName {
    FixedBudget,
    Tickets,
    Sponsorship,
    Expenses,
    Purchase,
    Sale,
    CarryOver,
    LeaguePrize,
    CupPrize,
}

impl From<EntryKind> for EntryKindName {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::FixedBudget => Self::FixedBudget,
            EntryKind::Tickets => Self::Tickets,
            EntryKind::Sponsorship => Self::Sponsorship,
            EntryKind::Expenses => Self::Expenses,
            EntryKind::Purchase => Self::Purchase,
            EntryKind::Sale => Self::Sale,
            EntryKind::CarryOver => Self::CarryOver,
            EntryKind::LeaguePrize => Self::LeaguePrize,
            EntryKind::CupPrize => Self::CupPrize,
        }
    }
}
