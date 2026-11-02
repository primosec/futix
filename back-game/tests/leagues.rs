#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode, header},
};
use back_game::{domain::account::Role, services::leagues::MAX_MEMBERS};
use serde_json::{Value, json};

use common::{Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

async fn create_league(app: &Router, session: &str, mode: &str) -> Reply {
    send(
        app,
        Method::POST,
        "/v1/leagues",
        Some(session),
        Some(json!({"name": "Liga dos Amigos", "mode": mode, "source_league": SEEDED_LEAGUE})),
    )
    .await
}

async fn seeded(email: &str) -> (TestDb, Router, String) {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app();
    let session = signed_up(&db, &app, email, Role::Player).await;
    (db, app, session)
}

fn clubs_of(reply: &Reply) -> Vec<Value> {
    reply.body["clubs"]
        .as_array()
        .cloned()
        .expect("clubs array")
}

fn names_in_division(clubs: &[Value], division: i64) -> Vec<String> {
    clubs
        .iter()
        .filter(|club| club["division"] == division)
        .filter_map(|club| club["name"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn creating_a_league_returns_its_code_and_location() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;

    let reply = create_league(&app, &owner, "real").await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let id = reply.body["id"].as_str().expect("id");
    assert_eq!(reply.headers[header::LOCATION], format!("/v1/leagues/{id}"));
    assert_eq!(reply.body["code"].as_str().map(str::len), Some(8));
    assert_eq!(reply.body["members"], 1);
    assert_eq!(reply.body["is_owner"], true);
    assert_eq!(reply.body["mode"], "real");
    assert_eq!(reply.body["source_league"], SEEDED_LEAGUE);
    assert_eq!(reply.body["status"], "setup");
    assert_eq!(
        (
            reply.body["missing_first"].clone(),
            reply.body["missing_second"].clone()
        ),
        (json!(0), json!(0))
    );
    db.finish().await;
}

#[tokio::test]
async fn a_real_league_completes_both_divisions_from_the_divisions_below() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    let league = create_league(&app, &owner, "real").await;
    let path = format!(
        "/v1/leagues/{}/clubs",
        league.body["id"].as_str().expect("id")
    );

    let reply = send(&app, Method::GET, &path, Some(&owner), None).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let clubs = clubs_of(&reply);
    let first = names_in_division(&clubs, 1);
    let second = names_in_division(&clubs, 2);
    assert_eq!((first.len(), second.len()), (20, 20));
    assert!(first.contains(&"B 01".to_owned()) && first.contains(&"B 02".to_owned()));
    assert!(!first.contains(&"B 03".to_owned()));
    for promoted in ["C 01", "C 02", "C 03", "C 04"] {
        assert!(second.contains(&promoted.to_owned()), "{promoted}");
    }
    assert!(!second.contains(&"C 05".to_owned()));

    for club in &clubs {
        let expected = if club["name"]
            .as_str()
            .is_some_and(|name| name.starts_with('C'))
        {
            15
        } else {
            16
        };
        assert_eq!(club["players"], expected, "{club}");
        assert!(club["coach"].is_null());
    }
    let strengths: Vec<f64> = clubs
        .iter()
        .filter(|club| club["division"] == 1)
        .filter_map(|club| club["strength"].as_f64())
        .collect();
    assert!(strengths.windows(2).all(|pair| pair[0] >= pair[1]));

    let (linked, called_up): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE catalog_player_id IS NOT NULL), count(*) FILTER (WHERE academy_seasons > 0) FROM players",
    )
    .fetch_one(&db.pool)
    .await
    .expect("count players");
    assert_eq!((linked, called_up), (20 * 16 + 16 * 16 + 4 * 12, 4 * 3));
    db.finish().await;
}

#[tokio::test]
async fn a_base_league_deals_balanced_generated_squads() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    let league = create_league(&app, &owner, "base").await;
    assert_eq!(league.status, StatusCode::CREATED, "{}", league.body);
    let path = format!(
        "/v1/leagues/{}/clubs",
        league.body["id"].as_str().expect("id")
    );

    let clubs = clubs_of(&send(&app, Method::GET, &path, Some(&owner), None).await);
    assert_eq!(clubs.len(), 40);
    assert!(clubs.iter().all(|club| club["players"] == 20));
    let strengths: Vec<f64> = clubs
        .iter()
        .filter_map(|club| club["strength"].as_f64())
        .collect();
    let spread = strengths.iter().copied().fold(f64::MIN, f64::max)
        - strengths.iter().copied().fold(f64::MAX, f64::min);
    assert!(spread <= 1.5, "strength spread {spread}");

    let real: i64 =
        sqlx::query_scalar("SELECT count(*) FROM players WHERE catalog_player_id IS NOT NULL")
            .fetch_one(&db.pool)
            .await
            .expect("count players");
    assert_eq!(real, 0);
    db.finish().await;
}

#[tokio::test]
async fn leagues_outside_the_catalog_are_refused() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    for (source, code) in [
        ("Eredivisie", "unsupported_league"),
        ("Ligue 1 McDonald's", "unsupported_league"),
    ] {
        let reply = send(
            &app,
            Method::POST,
            "/v1/leagues",
            Some(&owner),
            Some(json!({"name": "Liga Boa", "mode": "real", "source_league": source})),
        )
        .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{source}");
        assert_eq!(reply.body["code"], code, "{source}");
    }
    let leagues: i64 = sqlx::query_scalar("SELECT count(*) FROM leagues")
        .fetch_one(&db.pool)
        .await
        .expect("count leagues");
    assert_eq!(leagues, 0);
    db.finish().await;
}

#[tokio::test]
async fn the_catalog_lists_every_league_with_what_each_division_misses() {
    let (db, app, user) = seeded("a@exemplo.com").await;
    let reply = send(&app, Method::GET, "/v1/catalog/leagues", Some(&user), None).await;
    assert_eq!(reply.status, StatusCode::OK);
    let leagues = reply.body["leagues"].as_array().expect("leagues");
    let find = |name: &str| {
        leagues
            .iter()
            .find(|league| league["name"] == name)
            .cloned()
            .expect("listed league")
    };
    let germany = find(SEEDED_LEAGUE);
    assert_eq!(germany["clubs"], 18);
    assert_eq!(germany["third_division"], "3. Liga");
    assert_eq!(
        (
            germany["missing_first"].clone(),
            germany["missing_second"].clone()
        ),
        (json!(0), json!(0))
    );
    let third = find("3. Liga");
    assert_eq!(
        (
            third["missing_first"].clone(),
            third["missing_second"].clone()
        ),
        (json!(15), json!(20))
    );
    assert!(third["second_division"].is_null());
    assert_eq!(leagues.len(), 3);

    let anonymous = send(&app, Method::GET, "/v1/catalog/leagues", None, None).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    db.finish().await;
}

#[tokio::test]
async fn friends_join_with_the_code_once() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    let friend = signed_up(&db, &app, "amigo@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner, "real").await;
    let code = league.body["code"].as_str().expect("code");
    let typed = format!("{}-{}", &code[..4], &code[4..]).to_lowercase();

    let joined = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&friend),
        Some(json!({"code": typed})),
    )
    .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(joined.body["members"], 2);
    assert_eq!(joined.body["is_owner"], false);

    let again = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&friend),
        Some(json!({"code": code})),
    )
    .await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["code"], "already_member");

    let listed = send(&app, Method::GET, "/v1/leagues", Some(&friend), None).await;
    assert_eq!(listed.body["leagues"].as_array().map(Vec::len), Some(1));
    db.finish().await;
}

#[tokio::test]
async fn unknown_and_malformed_codes_are_refused() {
    let db = database().await;
    let app = db.app();
    let user = signed_up(&db, &app, "a@exemplo.com", Role::Player).await;

    let unknown = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&user),
        Some(json!({"code": "ZZZZ2222"})),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert!(unknown.body["request_id"].is_string());

    let malformed = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&user),
        Some(json!({"code": "O0I1"})),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(malformed.body["code"], "invalid_code");
    db.finish().await;
}

#[tokio::test]
async fn a_league_and_its_clubs_are_visible_only_to_members() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    let outsider = signed_up(&db, &app, "fora@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner, "real").await;
    let path = format!("/v1/leagues/{}", league.body["id"].as_str().expect("id"));
    let clubs = format!("{path}/clubs");

    for (session, status) in [(&owner, StatusCode::OK), (&outsider, StatusCode::NOT_FOUND)] {
        assert_eq!(
            send(&app, Method::GET, &path, Some(session), None)
                .await
                .status,
            status
        );
        assert_eq!(
            send(&app, Method::GET, &clubs, Some(session), None)
                .await
                .status,
            status
        );
    }
    assert_eq!(
        send(
            &app,
            Method::GET,
            "/v1/leagues/nao-e-uuid",
            Some(&owner),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let listed = send(&app, Method::GET, "/v1/leagues", Some(&outsider), None).await;
    assert_eq!(listed.body["leagues"].as_array().map(Vec::len), Some(0));
    db.finish().await;
}

#[tokio::test]
async fn a_full_league_refuses_new_members() {
    let (db, app, owner) = seeded("dono@exemplo.com").await;
    let late = signed_up(&db, &app, "atrasado@exemplo.com", Role::Player).await;
    let league = create_league(&app, &owner, "base").await;
    let id: uuid::Uuid = league.body["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .expect("league id");

    sqlx::query(
        r"
        WITH filler AS (
            INSERT INTO users (email, display_name, password_hash)
            SELECT 'extra' || n || '@exemplo.com', 'Extra ' || n, 'x'
            FROM generate_series(2, $2) AS n
            RETURNING id
        )
        INSERT INTO league_members (league_id, user_id) SELECT $1, id FROM filler
        ",
    )
    .bind(id)
    .bind(MAX_MEMBERS)
    .execute(&db.pool)
    .await
    .expect("fill the league");

    let reply = send(
        &app,
        Method::POST,
        "/v1/leagues/join",
        Some(&late),
        Some(json!({"code": league.body["code"]})),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    assert_eq!(reply.body["code"], "league_full");
    db.finish().await;
}

#[tokio::test]
async fn leagues_need_a_session_and_valid_fields() {
    let (db, app, user) = seeded("a@exemplo.com").await;

    let anonymous = send(
        &app,
        Method::POST,
        "/v1/leagues",
        None,
        Some(json!({"name": "Liga", "mode": "real", "source_league": SEEDED_LEAGUE})),
    )
    .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    for (body, code) in [
        (
            json!({"name": "AB", "mode": "real", "source_league": SEEDED_LEAGUE}),
            "invalid_league_name",
        ),
        (
            json!({"name": "Liga Boa", "mode": "misto", "source_league": SEEDED_LEAGUE}),
            "invalid_mode",
        ),
    ] {
        let reply = send(&app, Method::POST, "/v1/leagues", Some(&user), Some(body)).await;
        assert_eq!(reply.body["code"], code);
    }
    db.finish().await;
}
