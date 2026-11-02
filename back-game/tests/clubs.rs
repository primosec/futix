#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use back_game::domain::account::Role;
use serde_json::{Value, json};

use common::{
    FakeLeague, Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, seed_league, send, signed_up,
};

struct League {
    id: String,
    code: String,
}

async fn create(app: &Router, session: &str, mode: &str, source: &str) -> (Reply, League) {
    let reply = send(
        app,
        Method::POST,
        "/v1/leagues",
        Some(session),
        Some(json!({"name": "Liga Teste", "mode": mode, "source_league": source})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let league = League {
        id: reply.body["id"].as_str().expect("id").to_owned(),
        code: reply.body["code"].as_str().expect("code").to_owned(),
    };
    (reply, league)
}

async fn german(mode: &str) -> (TestDb, Router, String, League) {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let (_, league) = create(&app, &owner, mode, SEEDED_LEAGUE).await;
    (db, app, owner, league)
}

async fn member(db: &TestDb, app: &Router, league: &League, email: &str) -> String {
    let session = signed_up(db, app, email, Role::Player).await;
    let joined = send(
        app,
        Method::POST,
        "/v1/leagues/join",
        Some(&session),
        Some(json!({"code": league.code})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK);
    session
}

async fn clubs(app: &Router, session: &str, league: &League) -> Vec<Value> {
    let reply = send(
        app,
        Method::GET,
        &format!("/v1/leagues/{}/clubs", league.id),
        Some(session),
        None,
    )
    .await;
    reply.body["clubs"].as_array().cloned().expect("clubs")
}

async fn club_id(app: &Router, session: &str, league: &League, name: &str) -> String {
    clubs(app, session, league)
        .await
        .into_iter()
        .find(|club| club["name"] == name)
        .and_then(|club| club["id"].as_str().map(str::to_owned))
        .expect("club in league")
}

async fn claim(app: &Router, session: &str, league: &League, club: &str) -> Reply {
    send(
        app,
        Method::POST,
        &format!("/v1/leagues/{}/clubs/{club}/claim", league.id),
        Some(session),
        None,
    )
    .await
}

async fn replace(app: &Router, session: &str, league: &League, club: &str, source: Value) -> Reply {
    send(
        app,
        Method::PUT,
        &format!("/v1/leagues/{}/clubs/{club}", league.id),
        Some(session),
        Some(source),
    )
    .await
}

#[tokio::test]
async fn each_coach_takes_one_free_club() {
    let (db, app, owner, league) = german("real").await;
    let friend = member(&db, &app, &league, "amigo@exemplo.com").await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let first = club_id(&app, &owner, &league, "A 01").await;
    let second = club_id(&app, &owner, &league, "A 02").await;

    let taken = claim(&app, &owner, &league, &first).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(taken.body["is_mine"], true);
    assert_eq!(taken.body["coach"], "Tecnico");

    let again = claim(&app, &owner, &league, &second).await;
    assert_eq!(again.body["code"], "already_has_club");
    let stolen = claim(&app, &friend, &league, &first).await;
    assert_eq!(stolen.status, StatusCode::CONFLICT);
    assert_eq!(stolen.body["code"], "club_taken");
    assert_eq!(
        claim(&app, &friend, &league, &second).await.status,
        StatusCode::OK
    );
    assert_eq!(
        claim(&app, &outsider, &league, &second).await.status,
        StatusCode::NOT_FOUND
    );

    let listed = clubs(&app, &friend, &league).await;
    let mine: Vec<&Value> = listed
        .iter()
        .filter(|club| club["is_mine"] == true)
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(
        mine.first().map(|club| club["name"].clone()),
        Some(json!("A 02"))
    );
    db.finish().await;
}

#[tokio::test]
async fn two_coaches_racing_for_the_same_club_leave_one_winner() {
    let (db, app, owner, league) = german("real").await;
    let friend = member(&db, &app, &league, "amigo@exemplo.com").await;
    let target = club_id(&app, &owner, &league, "B 05").await;

    let (first, second) = tokio::join!(
        claim(&app, &owner, &league, &target),
        claim(&app, &friend, &league, &target),
    );
    let mut statuses = [first.status, second.status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    db.finish().await;
}

#[tokio::test]
async fn the_owner_replaces_a_club_with_another_team_from_the_catalog() {
    let (db, app, owner, league) = german("real").await;
    let friend = member(&db, &app, &league, "amigo@exemplo.com").await;
    let target = club_id(&app, &owner, &league, "B 18").await;

    let replaced = replace(
        &app,
        &owner,
        &league,
        &target,
        json!({"league": "3. Liga", "team": "C 05"}),
    )
    .await;
    assert_eq!(replaced.status, StatusCode::OK, "{}", replaced.body);
    assert_eq!(replaced.body["name"], "C 05");
    assert_eq!(replaced.body["division"], 2);
    assert_eq!(replaced.body["source_league"], "3. Liga");
    assert_eq!(replaced.body["players"], 15);
    let squad: i64 = sqlx::query_scalar("SELECT count(*) FROM players WHERE club_id = $1::uuid")
        .bind(&target)
        .fetch_one(&db.pool)
        .await
        .expect("count squad");
    assert_eq!(squad, 15);

    let by_friend = replace(
        &app,
        &friend,
        &league,
        &target,
        json!({"league": "3. Liga", "team": "C 04"}),
    )
    .await;
    assert_eq!(by_friend.status, StatusCode::FORBIDDEN);

    for (source, code) in [
        (
            json!({"league": SEEDED_LEAGUE, "team": "A 01"}),
            "club_already_in_league",
        ),
        (
            json!({"league": "3. Liga", "team": "Nao Existe"}),
            "unknown_team",
        ),
        (json!({"league": "", "team": "C 04"}), "invalid_team"),
    ] {
        let reply = replace(&app, &owner, &league, &target, source).await;
        assert_eq!(reply.body["code"], code);
    }

    let coached = club_id(&app, &owner, &league, "A 03").await;
    claim(&app, &friend, &league, &coached).await;
    let reply = replace(
        &app,
        &owner,
        &league,
        &coached,
        json!({"league": "3. Liga", "team": "C 04"}),
    )
    .await;
    assert_eq!(reply.body["code"], "club_has_coach");
    db.finish().await;
}

#[tokio::test]
async fn a_short_league_is_completed_by_its_owner() {
    let db = database().await;
    for fake in [
        FakeLeague {
            league: "Ligue 1 McDonald's",
            prefix: "F",
            teams: 18,
            base: 78,
            squad: 16,
            first_id: 400_000,
        },
        FakeLeague {
            league: "Ligue 2 BKT",
            prefix: "G",
            teams: 18,
            base: 68,
            squad: 16,
            first_id: 500_000,
        },
        FakeLeague {
            league: "Eredivisie",
            prefix: "E",
            teams: 6,
            base: 72,
            squad: 14,
            first_id: 600_000,
        },
    ] {
        seed_league(&db.pool, &fake).await;
    }
    let app = db.app();
    let owner = signed_up(&db, &app, "dono@exemplo.com", Role::Player).await;
    let (created, league) = create(&app, &owner, "real", "Ligue 1 McDonald's").await;
    assert_eq!(created.body["missing_first"], 0);
    assert_eq!(created.body["missing_second"], 4);
    assert_eq!(clubs(&app, &owner, &league).await.len(), 36);

    let add = |team: &'static str, division: i64| {
        let app = app.clone();
        let owner = owner.clone();
        let path = format!("/v1/leagues/{}/clubs", league.id);
        async move {
            send(
                &app,
                Method::POST,
                &path,
                Some(&owner),
                Some(json!({"division": division, "league": "Eredivisie", "team": team})),
            )
            .await
        }
    };
    for team in ["E 01", "E 02", "E 03", "E 04"] {
        let reply = add(team, 2).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        assert!(reply.headers.contains_key(header::LOCATION));
        assert_eq!(reply.body["players"], 15);
    }
    assert_eq!(add("E 05", 2).await.body["code"], "division_full");
    assert_eq!(add("E 05", 1).await.body["code"], "division_full");
    assert_eq!(add("E 05", 3).await.body["code"], "invalid_division");

    let shown = send(
        &app,
        Method::GET,
        &format!("/v1/leagues/{}", league.id),
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(shown.body["missing_second"], 0);
    assert_eq!(clubs(&app, &owner, &league).await.len(), 40);
    db.finish().await;
}

#[tokio::test]
async fn base_leagues_keep_the_generated_squad_when_a_club_is_swapped() {
    let (db, app, owner, league) = german("base").await;
    let target = club_id(&app, &owner, &league, "B 18").await;
    let reply = replace(
        &app,
        &owner,
        &league,
        &target,
        json!({"league": "3. Liga", "team": "C 05"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["name"], "C 05");
    assert_eq!(reply.body["players"], 20);
    let real: i64 =
        sqlx::query_scalar("SELECT count(*) FROM players WHERE catalog_player_id IS NOT NULL")
            .fetch_one(&db.pool)
            .await
            .expect("count real players");
    assert_eq!(real, 0);
    db.finish().await;
}

#[tokio::test]
async fn clubs_cannot_change_once_the_setup_is_over() {
    let (db, app, owner, league) = german("real").await;
    let started = send(
        &app,
        Method::POST,
        &format!("/v1/leagues/{}/preparation", league.id),
        Some(&owner),
        Some(json!({})),
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    let target = club_id(&app, &owner, &league, "B 18").await;
    let reply = replace(
        &app,
        &owner,
        &league,
        &target,
        json!({"league": "3. Liga", "team": "C 05"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.body["code"], "league_not_in_setup");
    assert_eq!(
        claim(&app, &owner, &league, &target).await.status,
        StatusCode::OK
    );
    db.finish().await;
}

#[tokio::test]
async fn the_catalog_shows_the_teams_of_a_league_by_strength() {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let user = signed_up(&db, &app, "a@exemplo.com", Role::Player).await;

    let reply = send(
        &app,
        Method::GET,
        "/v1/catalog/leagues/3.%20Liga/teams",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let teams = reply.body["teams"].as_array().expect("teams");
    assert_eq!(teams.len(), 5);
    assert_eq!(
        teams.first().map(|team| team["name"].clone()),
        Some(json!("C 01"))
    );
    assert!(teams.iter().all(|team| team["players"] == 12));

    let unknown = send(
        &app,
        Method::GET,
        "/v1/catalog/leagues/Nada/teams",
        Some(&user),
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    db.finish().await;
}
