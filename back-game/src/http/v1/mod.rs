mod auction;
mod auth;
mod catalog;
mod clubs;
mod editor;
mod finances;
mod friendlies;
mod invites;
mod leagues;
mod lineups;
mod matches;
mod offers;
mod players;
mod titles;
mod types;

use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use crate::{error::AppError, state::AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(auth::register))
        .routes(routes!(auth::login))
        .routes(routes!(auth::logout))
        .routes(routes!(auth::logout_everywhere))
        .routes(routes!(auth::me))
        .routes(routes!(titles::trophies))
        .routes(routes!(invites::create))
        .routes(routes!(catalog::leagues))
        .routes(routes!(catalog::teams))
        .routes(routes!(editor::search, editor::create))
        .routes(routes!(editor::show, editor::update, editor::delete))
        .routes(routes!(leagues::list, leagues::create))
        .routes(routes!(leagues::join))
        .routes(routes!(leagues::show, leagues::close))
        .routes(routes!(
            leagues::preparation_preview,
            leagues::start_preparation
        ))
        .routes(routes!(matches::list))
        .routes(routes!(matches::standings))
        .routes(routes!(matches::show))
        .routes(routes!(matches::last))
        .routes(routes!(matches::scorers))
        .routes(routes!(titles::list))
        .routes(routes!(clubs::list, clubs::add))
        .routes(routes!(clubs::show, clubs::replace))
        .routes(routes!(clubs::claim))
        .routes(routes!(lineups::show, lineups::save))
        .routes(routes!(friendlies::list, friendlies::play))
        .routes(routes!(finances::show))
        .routes(routes!(auction::list))
        .routes(routes!(auction::bid))
        .routes(routes!(auction::put_on_sale))
        .routes(routes!(offers::list, offers::make))
        .routes(routes!(offers::accept))
        .routes(routes!(offers::reject))
        .routes(routes!(offers::cancel))
        .routes(routes!(players::list))
        .routes(routes!(players::show))
        .routes(routes!(players::release))
}

fn path_id(raw: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(raw).map_err(|_| AppError::NotFound)
}
