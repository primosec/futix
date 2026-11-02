mod auth;
mod catalog;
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
        .route("/leagues", get(leagues::list).post(leagues::create))
        .route("/leagues/join", post(leagues::join))
        .route("/leagues/{id}", get(leagues::show))
        .route("/leagues/{id}/clubs", get(leagues::clubs))
        .route("/catalog/leagues", get(catalog::leagues))
}
