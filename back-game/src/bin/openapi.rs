use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Context;
use back_game::http;

const DEFAULT_PATH: &str = "openapi.json";

fn main() -> anyhow::Result<()> {
    let path = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| DEFAULT_PATH.to_owned()),
    );
    let spec = http::api_spec()
        .to_pretty_json()
        .context("serialize the OpenAPI spec")?;
    fs::write(&path, format!("{spec}\n"))
        .with_context(|| format!("write the OpenAPI spec to {}", path.display()))?;
    writeln!(
        io::stdout().lock(),
        "Contrato OpenAPI gravado em {}",
        path.display()
    )?;
    Ok(())
}
