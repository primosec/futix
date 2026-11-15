use utoipa::{
    Modify, OpenApi,
    openapi::{
        self,
        security::{ApiKey, ApiKeyValue, SecurityScheme},
    },
};

use super::session::SESSION_COOKIE;

pub const SESSION_SCHEME: &str = "session";

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Game-Fut API",
        description = "Football manager played with friends. Errors use application/problem+json (RFC 9457) with a stable `code` and the `request_id` of the request."
    ),
    modifiers(&SessionCookie),
    tags(
        (name = "health", description = "Liveness and readiness"),
        (name = "auth", description = "Registration by invite, login and session"),
        (name = "invites", description = "Invites created by administrators"),
        (name = "catalog", description = "Leagues and teams of the player catalog"),
        (name = "editor", description = "Player editor of the administrators: search, create and change catalog players, the ceiling included; leagues keep the copies they already have"),
        (name = "leagues", description = "Leagues, membership and the preparation week; after each season the server turns it into the next preparation"),
        (name = "matches", description = "Season fixtures, drawn when each preparation starts, results and standings of the current or a past season"),
        (name = "titles", description = "Champions of each season and the trophy gallery of each coach"),
        (name = "clubs", description = "Clubs of a league: claim, replace and complete divisions"),
        (name = "players", description = "Squads and releases"),
        (name = "finances", description = "Club cofre and ledger"),
        (name = "auction", description = "Daily auction: lots drawn by band each day, players put on sale by clubs, open bids held from the cofre, AI clubs bidding up to their ceiling"),
        (name = "offers", description = "Direct offers between clubs; the AI answers for its clubs at once"),
        (name = "lineups", description = "Lineup and tactic of each club, locked from 19:00 until the match is played; open to every member during the preparation"),
        (name = "friendlies", description = "Test friendlies of the preparation: one a day per club, played at once, without fatigue, injuries or XP"),
    )
)]
pub(super) struct ApiDoc;

struct SessionCookie;

impl Modify for SessionCookie {
    fn modify(&self, api: &mut openapi::OpenApi) {
        api.info.license = None;
        api.components
            .get_or_insert_with(openapi::Components::new)
            .add_security_scheme(
                SESSION_SCHEME,
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(SESSION_COOKIE))),
            );
    }
}
