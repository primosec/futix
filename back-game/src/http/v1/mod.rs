mod auth;
mod catalog;
mod clubs;
mod invites;
mod leagues;

use axum::{
    Router,
    routing::{get, post},
};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(auth::register))
        .route("/auth/login", post(auth::login))
        .route("/auth/logout", post(auth::logout))
        .route("/me", get(auth::me))
        .route("/invites", post(invites::create))
        .route("/catalog/leagues", get(catalog::leagues))
        .route("/catalog/leagues/{league}/teams", get(catalog::teams))
        .route("/leagues", get(leagues::list).post(leagues::create))
        .route("/leagues/join", post(leagues::join))
        .route("/leagues/{id}", get(leagues::show))
        .route("/leagues/{id}/clubs", get(clubs::list).post(clubs::add))
        .route(
            "/leagues/{id}/clubs/{club_id}",
            get(clubs::show).put(clubs::replace),
        )
        .route("/leagues/{id}/clubs/{club_id}/claim", post(clubs::claim))
}
