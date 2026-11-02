#![allow(
    dead_code,
    reason = "each test crate uses a different subset of these helpers"
)]

use std::{
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use back_game::{
    clock::FixedClock, domain::account::Role, http::router, services::accounts, state::AppState,
};
use chrono::{DateTime, Utc};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tower::ServiceExt;

const CLEANUP_LOCK: i64 = 7_316_431;
const SESSION_COOKIE: &str = "__Host-sid";

static NEXT_DATABASE: AtomicU32 = AtomicU32::new(0);

pub struct TestDb {
    pub pool: PgPool,
    server: PgPool,
    name: String,
}

pub async fn database() -> TestDb {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL").expect(
        "TEST_DATABASE_URL must point to the gamefut_test database (see infra/postgres/local/README.md)",
    );
    let options = PgConnectOptions::from_str(&url).expect("TEST_DATABASE_URL is a valid URL");
    let server = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options.clone())
        .await
        .expect("the test server accepts connections");

    for stale in stale_databases(&server).await {
        drop_database(&server, &stale).await;
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    let name = format!(
        "gamefut_t_{}_{}_{}",
        std::process::id(),
        nanos,
        NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
    );
    sqlx::query(AssertSqlSafe(format!(
        r#"CREATE DATABASE "{name}" TEMPLATE template0 ENCODING 'UTF8' LOCALE 'C'"#
    )))
    .execute(&server)
    .await
    .expect("the test role can create databases");
    sqlx::query("INSERT INTO test_databases (name) VALUES ($1)")
        .bind(&name)
        .execute(&server)
        .await
        .expect("the test database is registered");

    let pool = PgPoolOptions::new()
        .max_connections(3)
        .connect_with(options.database(&name))
        .await
        .expect("the new test database accepts connections");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations run on an empty database");

    TestDb { pool, server, name }
}

async fn stale_databases(server: &PgPool) -> Vec<String> {
    let mut transaction = server.begin().await.expect("transaction");
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(CLEANUP_LOCK)
        .execute(&mut *transaction)
        .await
        .expect("cleanup lock");
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS test_databases (name text PRIMARY KEY, created_at timestamptz NOT NULL DEFAULT now())",
    )
    .execute(&mut *transaction)
    .await
    .expect("registry of test databases");
    let stale: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM test_databases WHERE created_at < now() - interval '1 hour'",
    )
    .fetch_all(&mut *transaction)
    .await
    .expect("stale test databases");
    transaction.commit().await.expect("commit");
    stale
}

async fn drop_database(server: &PgPool, name: &str) {
    let plain = sqlx::query(AssertSqlSafe(format!(
        r#"DROP DATABASE IF EXISTS "{name}""#
    )))
    .execute(server)
    .await;
    if plain.is_err() {
        sqlx::query(AssertSqlSafe(format!(
            r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#
        )))
        .execute(server)
        .await
        .expect("the test role drops its own databases");
    }
    sqlx::query("DELETE FROM test_databases WHERE name = $1")
        .bind(name)
        .execute(server)
        .await
        .expect("the test database is unregistered");
}

impl TestDb {
    pub fn app(&self) -> Router {
        router(AppState::new(self.pool.clone()))
    }

    pub fn app_at(&self, now: DateTime<Utc>) -> Router {
        router(AppState::with_clock(
            self.pool.clone(),
            Arc::new(FixedClock(now)),
        ))
    }

    pub async fn finish(self) {
        self.pool.close().await;
        drop_database(&self.server, &self.name).await;
    }
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Reply {
    pub fn session(&self) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .find(|value| value.starts_with(&format!("{SESSION_COOKIE}=")))
            .and_then(|value| value.split(';').next())
            .map(str::to_owned)
    }

    pub fn set_cookie(&self) -> String {
        self.headers
            .get(header::SET_COOKIE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    }
}

pub async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("valid request");
    raw(app, request).await
}

pub async fn raw(app: &Router, request: Request<Body>) -> Reply {
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("the router is infallible");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("readable body")
        .to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("json body")
    };
    Reply {
        status,
        headers,
        body,
    }
}

pub async fn invite(pool: &PgPool, role: Role) -> String {
    accounts::bootstrap_invite(pool, role)
        .await
        .expect("invite created")
        .expose()
        .to_owned()
}

pub async fn register(app: &Router, invite: &str, email: &str) -> Reply {
    send(
        app,
        Method::POST,
        "/v1/auth/register",
        None,
        Some(json!({
            "invite": invite,
            "email": email,
            "display_name": "Tecnico",
            "password": "senha-forte-123",
        })),
    )
    .await
}

pub async fn signed_up(db: &TestDb, app: &Router, email: &str, role: Role) -> String {
    let token = invite(&db.pool, role).await;
    let reply = register(app, &token, email).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    reply.session().expect("a session cookie")
}

pub const SEEDED_LEAGUE: &str = "Bundesliga";

pub struct FakeLeague {
    pub league: &'static str,
    pub prefix: &'static str,
    pub teams: i32,
    pub base: i32,
    pub squad: i32,
    pub first_id: i32,
}

pub async fn seed_league(pool: &PgPool, fake: &FakeLeague) {
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        SELECT
            $5 + t * 100 + p.slot,
            'Jogador ' || $2 || t || '-' || p.slot,
            25,
            p.position,
            v.rating, v.rating, v.rating, v.rating, v.rating, v.rating,
            CASE WHEN p.position = 'GOL' THEN v.rating ELSE 10 END,
            v.rating, v.rating, 'Teste', $1, $2 || ' ' || lpad(t::text, 2, '0')
        FROM generate_series(1, $3) AS t
        CROSS JOIN LATERAL unnest(ARRAY[
            'GOL', 'LD', 'ZAG', 'ZAG', 'LE', 'VOL', 'MC', 'MC',
            'MEI', 'PD', 'PE', 'ATA', 'ATA', 'GOL', 'ZAG', 'MC'
        ]) WITH ORDINALITY AS p (position, slot)
        CROSS JOIN LATERAL (SELECT ($4 - t)::smallint AS rating) AS v
        WHERE p.slot <= $6
        ",
    )
    .bind(fake.league)
    .bind(fake.prefix)
    .bind(fake.teams)
    .bind(fake.base)
    .bind(fake.first_id)
    .bind(fake.squad)
    .execute(pool)
    .await
    .expect("seed a fake league");
}

pub async fn seed_catalog(pool: &PgPool) {
    for fake in [
        FakeLeague {
            league: "Bundesliga",
            prefix: "A",
            teams: 18,
            base: 80,
            squad: 16,
            first_id: 100_000,
        },
        FakeLeague {
            league: "Bundesliga 2",
            prefix: "B",
            teams: 18,
            base: 70,
            squad: 16,
            first_id: 200_000,
        },
        FakeLeague {
            league: "3. Liga",
            prefix: "C",
            teams: 5,
            base: 62,
            squad: 12,
            first_id: 300_000,
        },
    ] {
        seed_league(pool, &fake).await;
    }
}

pub const EXTRA_POSITIONS: [&str; 14] = [
    "GOL", "LD", "ZAG", "ZAG", "LE", "VOL", "MC", "MC", "MEI", "PD", "PE", "ATA", "ATA", "GOL",
];

pub async fn grow_squad(pool: &PgPool, team: &str, first_id: i32) {
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        SELECT
            $2 + s,
            'Reserva ' || $1 || ' ' || s,
            22,
            p.position,
            r.rating, r.rating, r.rating, r.rating, r.rating, r.rating,
            CASE WHEN p.position = 'GOL' THEN r.rating ELSE 10 END,
            r.rating, r.rating, 'Teste', $3, $1
        FROM generate_series(1, array_length($4::text[], 1)) AS s
        CROSS JOIN LATERAL (SELECT ($4::text[])[s] AS position) AS p
        CROSS JOIN LATERAL (SELECT (50 + s)::smallint AS rating) AS r
        ",
    )
    .bind(team)
    .bind(first_id)
    .bind(SEEDED_LEAGUE)
    .bind(EXTRA_POSITIONS.as_slice())
    .execute(pool)
    .await
    .expect("add reserves to a catalog team");
}
