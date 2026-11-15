#![allow(
    clippy::expect_used,
    reason = "test setup failures should abort the test"
)]

mod common;

use axum::{
    Router,
    http::{Method, StatusCode},
};
use back_game::domain::{
    account::Role,
    card::{DETAILED, GOALKEEPING},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{Reply, SEEDED_LEAGUE, TestDb, database, seed_catalog, send, signed_up};

const NOW: &str = "2026-11-04T13:00:00Z";

struct Editor {
    db: TestDb,
    app: Router,
    admin: String,
    coach: String,
}

impl Editor {
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Reply {
        send(&self.app, method, path, Some(&self.admin), body).await
    }

    async fn create(&self, body: Value) -> Value {
        let reply = self
            .call(Method::POST, "/v1/editor/players", Some(body))
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        reply.body
    }

    async fn show(&self, id: &str) -> Reply {
        self.call(Method::GET, &format!("/v1/editor/players/{id}"), None)
            .await
    }
}

fn at(raw: &str) -> DateTime<Utc> {
    raw.parse().expect("valid timestamp")
}

async fn editor() -> Editor {
    let db = database().await;
    seed_catalog(&db.pool).await;
    let app = db.app_at(at(NOW));
    let admin = signed_up(&db, &app, "admin@exemplo.com", Role::Admin).await;
    let coach = signed_up(&db, &app, "tecnico@exemplo.com", Role::Player).await;
    Editor {
        db,
        app,
        admin,
        coach,
    }
}

fn details() -> Value {
    json!({
        "attributes": DETAILED
            .iter()
            .rev()
            .zip(60..)
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect::<Vec<_>>(),
        "goalkeeping": [],
        "weak_foot": 4,
        "skill_moves": 3,
        "preferred_foot": "left",
        "height_cm": 177,
        "weight_kg": 72,
        "play_styles": ["Finesse Shot", "Rapid"],
    })
}

fn draft(name: &str, team: &str) -> Value {
    json!({
        "name": name,
        "age": 21,
        "primary_position": "ATA",
        "alternative_positions": ["PE", "ATA", "PE"],
        "ratings": {
            "velocidade": 75, "finalizacao": 75, "passe": 75, "drible": 75,
            "defesa": 75, "fisico": 75, "goleiro": 10
        },
        "nation": "Brasil",
        "league": SEEDED_LEAGUE,
        "team": team,
        "ceiling": 90,
        "details": details(),
    })
}

async fn catalog_id(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM catalog_players WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .expect("catalog player")
}

async fn new_league(editor: &Editor) -> String {
    let created = send(
        &editor.app,
        Method::POST,
        "/v1/leagues",
        Some(&editor.coach),
        Some(json!({"name": "Liga Teste", "mode": "real", "source_league": SEEDED_LEAGUE})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    created.body["id"].as_str().expect("league id").to_owned()
}

async fn check_search(editor: &Editor, id: &str) {
    let found = editor
        .call(
            Method::GET,
            "/v1/editor/players?name=ENDRICK&league=Bundesliga&team=A%2003",
            None,
        )
        .await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["total"], 1);
    assert_eq!(found.body["players"][0]["id"], id);
    assert_eq!(found.body["players"][0]["created"], true);
    assert_eq!(found.body["players"][0]["edited"], true);
    let team = editor
        .call(Method::GET, "/v1/editor/players?team=A%2003&limit=5", None)
        .await;
    assert_eq!(team.body["total"], 17);
    assert_eq!(team.body["players"].as_array().map(Vec::len), Some(5));
    let last_page = editor
        .call(
            Method::GET,
            "/v1/editor/players?team=A%2003&limit=5&offset=15",
            None,
        )
        .await;
    assert_eq!(last_page.body["players"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn only_administrators_use_the_editor() {
    let editor = editor().await;
    let imported = catalog_id(&editor.db.pool, "Jogador A3-12").await;
    let calls = [
        (Method::GET, "/v1/editor/players".to_owned(), None),
        (
            Method::POST,
            "/v1/editor/players".to_owned(),
            Some(draft("Novo", "A 03")),
        ),
        (Method::GET, format!("/v1/editor/players/{imported}"), None),
        (
            Method::PUT,
            format!("/v1/editor/players/{imported}"),
            Some(draft("Novo", "A 03")),
        ),
        (
            Method::DELETE,
            format!("/v1/editor/players/{imported}"),
            None,
        ),
    ];
    for (method, path, body) in calls {
        let coach = send(
            &editor.app,
            method.clone(),
            &path,
            Some(&editor.coach),
            body.clone(),
        )
        .await;
        assert_eq!(coach.status, StatusCode::FORBIDDEN, "{method} {path}");
        let anonymous = send(&editor.app, method.clone(), &path, None, body).await;
        assert_eq!(
            anonymous.status,
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
    }
    let malformed = send(
        &editor.app,
        Method::POST,
        "/v1/editor/players",
        Some(&editor.coach),
        Some(json!({"name": 1})),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::FORBIDDEN);
    let untouched: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT edited_at FROM catalog_players WHERE id = $1")
            .bind(imported)
            .fetch_one(&editor.db.pool)
            .await
            .expect("catalog player");
    assert_eq!(untouched, None);
    editor.db.finish().await;
}

#[tokio::test]
async fn a_created_player_joins_the_leagues_created_afterwards_with_its_ceiling() {
    let editor = editor().await;
    let created = editor.create(draft("  Endrick Teste  ", "A 03")).await;
    assert_eq!(created["name"], "Endrick Teste");
    assert_eq!(created["created"], true);
    assert_eq!(created["ea_id"], Value::Null);
    assert_eq!(created["ea_overall"], Value::Null);
    assert_eq!(created["overall"], 75);
    assert_eq!(created["alternative_positions"], json!(["PE"]));
    assert_eq!(created["ceiling"], 90);
    assert_eq!(created["edited_at"], NOW);
    assert_eq!(created["leagues"], 0);
    let attributes = created["details"]["attributes"]
        .as_array()
        .expect("detailed attributes");
    assert_eq!(attributes.len(), DETAILED.len());
    assert_eq!(attributes[0], json!({"name": "acceleration", "value": 88}));
    assert_eq!(
        created["details"]["play_styles"],
        json!(["Finesse Shot", "Rapid"])
    );
    let id = created["id"].as_str().expect("id").to_owned();

    check_search(&editor, &id).await;

    let league = new_league(&editor).await;
    let copy: (Uuid, i16, i16) = sqlx::query_as(
        r"
        SELECT p.id, p.ceiling, c.division
        FROM players p JOIN clubs c ON c.id = p.club_id
        WHERE p.catalog_player_id = $1 AND c.name = 'A 03'
        ",
    )
    .bind(Uuid::parse_str(&id).expect("uuid"))
    .fetch_one(&editor.db.pool)
    .await
    .expect("league copy");
    assert_eq!((copy.1, copy.2), (90, 1));
    let card = send(
        &editor.app,
        Method::GET,
        &format!("/v1/leagues/{league}/players/{}", copy.0),
        Some(&editor.coach),
        None,
    )
    .await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    assert_eq!(card.body["base"]["ea_overall"], Value::Null);
    assert_eq!(card.body["base"]["team"], "A 03");
    assert_eq!(card.body["base"]["details"]["preferred_foot"], "left");
    assert!(card.body.get("ceiling").is_none());

    let used = editor.show(&id).await;
    assert_eq!(used.body["leagues"], 1);
    let refused = editor
        .call(Method::DELETE, &format!("/v1/editor/players/{id}"), None)
        .await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["code"], "player_in_use");

    let spare = editor.create(draft("Reserva Avulso", "Sem Time")).await;
    let spare_id = spare["id"].as_str().expect("id");
    let removed = editor
        .call(
            Method::DELETE,
            &format!("/v1/editor/players/{spare_id}"),
            None,
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.body);
    assert_eq!(editor.show(spare_id).await.status, StatusCode::NOT_FOUND);
    let imported = catalog_id(&editor.db.pool, "Jogador A3-12").await;
    let kept = editor
        .call(
            Method::DELETE,
            &format!("/v1/editor/players/{imported}"),
            None,
        )
        .await;
    assert_eq!(kept.status, StatusCode::CONFLICT);
    assert_eq!(kept.body["code"], "imported_player");
    editor.db.finish().await;
}

#[tokio::test]
async fn editing_changes_the_catalog_but_not_the_copies_of_the_leagues() {
    let editor = editor().await;
    let league = new_league(&editor).await;
    let imported = catalog_id(&editor.db.pool, "Jogador A3-12").await;
    let before = editor.show(&imported.to_string()).await;
    assert_eq!(before.status, StatusCode::OK, "{}", before.body);
    assert_eq!(before.body["created"], false);
    assert_eq!(before.body["ea_id"], 100_312);
    assert_eq!(before.body["ceiling"], Value::Null);
    assert_eq!(before.body["details"], Value::Null);
    assert_eq!(before.body["leagues"], 1);

    let mut keeper = draft("Goleiro Editado", "A 07");
    keeper["primary_position"] = json!("GOL");
    keeper["alternative_positions"] = json!([]);
    keeper["ratings"]["goleiro"] = json!(82);
    keeper["ceiling"] = Value::Null;
    keeper["details"]["goalkeeping"] = json!(
        GOALKEEPING
            .iter()
            .map(|name| json!({"name": name, "value": 81}))
            .collect::<Vec<_>>()
    );
    let updated = editor
        .call(
            Method::PUT,
            &format!("/v1/editor/players/{imported}"),
            Some(keeper),
        )
        .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    assert_eq!(updated.body["ea_id"], 100_312);
    assert_eq!(updated.body["ea_overall"], before.body["ea_overall"]);
    assert_eq!(updated.body["primary_position"], "GOL");
    assert_eq!(updated.body["team"], "A 07");
    assert_eq!(updated.body["ceiling"], Value::Null);
    assert_eq!(
        updated.body["details"]["goalkeeping"][4],
        json!({"name": "gk_reflexes", "value": 81})
    );
    assert_eq!(updated.body["edited_at"], NOW);

    let copy: (String, String, i16) = sqlx::query_as(
        "SELECT name, primary_position, goleiro FROM players WHERE league_id = $1 AND catalog_player_id = $2",
    )
    .bind(Uuid::parse_str(&league).expect("uuid"))
    .bind(imported)
    .fetch_one(&editor.db.pool)
    .await
    .expect("league copy");
    assert_eq!(copy, ("Jogador A3-12".to_owned(), "ATA".to_owned(), 10));
    let teams = send(
        &editor.app,
        Method::GET,
        "/v1/catalog/leagues/Bundesliga/teams",
        Some(&editor.coach),
        None,
    )
    .await;
    let size = |name: &str| {
        teams.body["teams"]
            .as_array()
            .expect("teams")
            .iter()
            .find(|team| team["name"] == name)
            .map(|team| team["players"].clone())
    };
    assert_eq!(
        (size("A 03"), size("A 07")),
        (Some(json!(15)), Some(json!(17)))
    );

    let missing = editor
        .call(
            Method::PUT,
            &format!("/v1/editor/players/{}", Uuid::nil()),
            Some(draft("Ninguem", "A 03")),
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(editor.show("nao-e-id").await.status, StatusCode::NOT_FOUND);
    editor.db.finish().await;
}

#[tokio::test]
async fn invalid_drafts_are_refused_with_their_codes() {
    let editor = editor().await;
    let long = "x".repeat(61);
    let cases: Vec<(&str, Value, &str)> = vec![
        ("/name", json!("   "), "invalid_name"),
        ("/name", json!("Nome\u{7}"), "invalid_name"),
        ("/age", json!(14), "invalid_age"),
        ("/ratings/passe", json!(0), "invalid_rating"),
        ("/nation", json!(""), "invalid_nation"),
        ("/league", json!(long), "invalid_league"),
        ("/team", json!("Ti\nme"), "invalid_team"),
        ("/ceiling", json!(74), "invalid_ceiling"),
        ("/details/weak_foot", json!(6), "invalid_weak_foot"),
        ("/details/skill_moves", json!(0), "invalid_skill_moves"),
        ("/details/height_cm", json!(300), "invalid_height"),
        ("/details/weight_kg", json!(20), "invalid_weight"),
        (
            "/details/play_styles",
            json!(["Rapid", "Rapid"]),
            "invalid_play_styles",
        ),
        (
            "/details/goalkeeping",
            json!([{"name": "gk_diving", "value": 80}]),
            "invalid_goalkeeping_attributes",
        ),
        (
            "/details/attributes/0/name",
            json!("sprint_speed"),
            "invalid_detailed_attributes",
        ),
        (
            "/details/attributes/3/value",
            json!(0),
            "invalid_detailed_attributes",
        ),
        ("/primary_position", json!("CB"), "invalid_request"),
        ("/details/preferred_foot", json!("both"), "invalid_request"),
        ("/extra", json!(true), "invalid_request"),
    ];
    for (pointer, value, code) in cases {
        let mut body = draft("Valido", "A 03");
        match body.pointer_mut(pointer) {
            Some(slot) => *slot = value,
            None => {
                body.as_object_mut()
                    .expect("object")
                    .insert(pointer.trim_start_matches('/').to_owned(), value);
            }
        }
        let reply = editor
            .call(Method::POST, "/v1/editor/players", Some(body))
            .await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{pointer}: {}",
            reply.body
        );
        assert_eq!(reply.body["code"], code, "{pointer}");
    }
    for (query, code) in [
        ("limit=0", "invalid_limit"),
        ("limit=101", "invalid_limit"),
        ("limit=dez", "invalid_limit"),
        ("offset=-1", "invalid_offset"),
    ] {
        let reply = editor
            .call(Method::GET, &format!("/v1/editor/players?{query}"), None)
            .await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(reply.body["code"], code, "{query}");
    }
    let created: i64 =
        sqlx::query_scalar("SELECT count(*) FROM catalog_players WHERE ea_id IS NULL")
            .fetch_one(&editor.db.pool)
            .await
            .expect("count");
    assert_eq!(created, 0);
    editor.db.finish().await;
}
