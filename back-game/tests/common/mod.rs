#![allow(
    dead_code,
    reason = "each test crate uses a different subset of these helpers"
)]

use std::{
    str::FromStr,
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use back_game::{domain::account::Role, http::router, services::accounts, state::AppState};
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
        .max_connections(5)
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
    sqlx::query(AssertSqlSafe(format!(
        r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#
    )))
    .execute(server)
    .await
    .expect("the test role drops its own databases");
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

pub async fn seed_catalog(pool: &PgPool) {
    sqlx::query(
        r"
        INSERT INTO catalog_players (
            ea_id, name, age, primary_position,
            velocidade, finalizacao, passe, drible, defesa, fisico, goleiro,
            overall, ea_overall, nation, league, team
        )
        SELECT
            l.first_id + t * 100 + p.slot,
            'Jogador ' || l.prefix || t || '-' || p.slot,
            25,
            p.position,
            v.rating, v.rating, v.rating, v.rating, v.rating, v.rating,
            CASE WHEN p.position = 'GOL' THEN v.rating ELSE 10 END,
            v.rating, v.rating, 'Alemanha', l.league, l.prefix || ' ' || lpad(t::text, 2, '0')
        FROM (VALUES
            ('Bundesliga', 'A', 18, 80, 16, 100000),
            ('Bundesliga 2', 'B', 18, 70, 16, 200000),
            ('3. Liga', 'C', 5, 62, 12, 300000)
        ) AS l (league, prefix, teams, base, squad, first_id)
        CROSS JOIN LATERAL generate_series(1, l.teams) AS t
        CROSS JOIN LATERAL unnest(ARRAY[
            'GOL', 'LD', 'ZAG', 'ZAG', 'LE', 'VOL', 'MC', 'MC',
            'MEI', 'PD', 'PE', 'ATA', 'ATA', 'GOL', 'ZAG', 'MC'
        ]) WITH ORDINALITY AS p (position, slot)
        CROSS JOIN LATERAL (SELECT (l.base - t)::smallint AS rating) AS v
        WHERE p.slot <= l.squad
        ",
    )
    .execute(pool)
    .await
    .expect("seed the catalog");
}
