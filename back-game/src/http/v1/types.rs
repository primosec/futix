use serde::Serialize;
use utoipa::ToSchema;

use crate::domain::{
    account::Role,
    economy::Competition,
    league::{ClubMode, LeagueStatus},
    position::Position,
};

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

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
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
