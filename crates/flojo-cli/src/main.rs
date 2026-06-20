use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "flojo")]
#[command(
    about = "CLI para crear, ejecutar y publicar servidores FlojoMCP",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    New(NewArgs),
    Run(RunArgs),
    Mcpize(McpizeArgs),
}

#[derive(Parser)]
struct NewArgs {
    name: String,
    #[arg(short, long, default_value = ".")]
    path: PathBuf,
    /// Path to the local flojo-mcp crate to use as a dependency.
    #[arg(long)]
    flojo_path: Option<PathBuf>,
    /// Use HTTP streamable transport instead of stdio.
    #[arg(long)]
    http: bool,
}

#[derive(Parser)]
struct RunArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
}

#[derive(Parser)]
struct McpizeArgs {
    #[arg(default_value = ".")]
    path: PathBuf,
    #[arg(long, default_value = "8080")]
    port: u16,
    #[arg(long, default_value = "flojo-server")]
    name: String,
    #[arg(long)]
    description: Option<String>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::New(args) => cmd_new(args),
        Commands::Run(args) => cmd_run(args),
        Commands::Mcpize(args) => cmd_mcpize(args),
    }
}

fn cmd_new(args: NewArgs) -> Result<()> {
    let project_dir = args.path.join(&args.name);
    fs::create_dir_all(&project_dir)
        .with_context(|| format!("failed to create directory {}", project_dir.display()))?;

    write_file(
        &project_dir.join("Cargo.toml"),
        &cargo_toml(&args.name, args.flojo_path.as_deref(), args.http),
    )?;
    fs::create_dir_all(project_dir.join("src"))?;
    write_file(&project_dir.join("src/main.rs"), &main_rs(args.http))?;

    println!("Created FlojoMCP project at {}", project_dir.display());
    Ok(())
}

fn cmd_run(args: RunArgs) -> Result<()> {
    let path = args.path.canonicalize()?;
    let status = Command::new("cargo")
        .arg("run")
        .arg("--release")
        .current_dir(&path)
        .status()
        .with_context(|| format!("failed to run cargo in {}", path.display()))?;

    if !status.success() {
        anyhow::bail!("cargo run failed with status {}", status);
    }
    Ok(())
}

fn cmd_mcpize(args: McpizeArgs) -> Result<()> {
    let path = args.path.canonicalize()?;

    let package_name = read_package_name(&path)?;
    let name = sanitize_name(&args.name);
    let description = args
        .description
        .unwrap_or_else(|| format!("FlojoMCP server: {name}"));

    write_file(&path.join("Dockerfile"), &dockerfile(&package_name))?;
    write_file(&path.join(".dockerignore"), &dockerignore())?;
    write_file(
        &path.join("mcpize.yaml"),
        &mcpize_yaml(&name, &description, args.port),
    )?;

    println!("Generated MCPize packaging files in {}", path.display());
    println!("  - Dockerfile");
    println!("  - .dockerignore");
    println!("  - mcpize.yaml");
    println!("\nNext steps:");
    println!("  1. Ensure your server uses flojo_run_http and the 'http' feature.");
    println!("  2. docker build -t {name} .");
    println!("  3. mcpize deploy");
    Ok(())
}

fn read_package_name(path: &Path) -> Result<String> {
    let cargo_toml = fs::read_to_string(path.join("Cargo.toml"))
        .with_context(|| "failed to read Cargo.toml; run `flojo mcpize` in a Rust project root")?;
    let doc = cargo_toml
        .parse::<toml::Value>()
        .with_context(|| "failed to parse Cargo.toml")?;
    doc.get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .map(|s| s.to_string())
        .with_context(|| "Cargo.toml missing [package] name")
}

fn write_file(path: &Path, contents: &str) -> Result<()> {
    fs::write(path, contents).with_context(|| format!("failed to write {}", path.display()))
}

fn cargo_toml(name: &str, flojo_path: Option<&Path>, http: bool) -> String {
    let flojo_dep = match flojo_path {
        Some(p) => {
            let path = p.to_string_lossy().replace('\\', "/");
            if http {
                format!(
                    "flojo-mcp = {{ path = \"{}\", features = [\"http\"] }}\n",
                    path
                )
            } else {
                format!("flojo-mcp = {{ path = \"{}\" }}\n", path)
            }
        }
        None => {
            if http {
                "flojo-mcp = { version = \"0.1.0\", features = [\"http\"] }\n".to_string()
            } else {
                "flojo-mcp = \"0.1.0\"\n".to_string()
            }
        }
    };
    format!(
        r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"

[dependencies]
{flojo_dep}tokio = {{ version = "1", features = ["full"] }}
"#
    )
}

fn main_rs(http: bool) -> String {
    if http {
        r#"use flojo_mcp::prelude::*;

#[flojo_mcp(name = "example", version = "0.1.0")]
struct ExampleServer;

#[tool(description = "Say hello")]
async fn hello(name: String) -> Result<String, ToolError> {
    Ok(format!("Hello, {}!", name))
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    let addr = std::env::var("FLOJO_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    flojo_run_http(ExampleServer::new, &addr).await
}
"#
        .to_string()
    } else {
        r#"use flojo_mcp::prelude::*;

#[flojo_mcp(name = "example", version = "0.1.0")]
struct ExampleServer;

#[tool(description = "Say hello")]
async fn hello(name: String) -> Result<String, ToolError> {
    Ok(format!("Hello, {}!", name))
}

#[tokio::main]
async fn main() -> Result<(), ServerError> {
    flojo_run_stdio(ExampleServer::new()).await
}
"#
        .to_string()
    }
}

fn dockerfile(name: &str) -> String {
    format!(
        r#"# Build stage
FROM rust:1.85-slim-bookworm AS builder
WORKDIR /app
COPY . .
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
RUN cargo build --release --features http

# Runtime stage
FROM gcr.io/distroless/cc-debian12
COPY --from=builder /app/target/release/{name} /usr/local/bin/server
EXPOSE 8080
ENV FLOJO_ADDR=0.0.0.0:8080
ENTRYPOINT ["/usr/local/bin/server"]
"#
    )
}

fn dockerignore() -> String {
    r#"target/
Dockerfile
.dockerignore
.git
.gitignore
mcpize.yaml
README.md
"#
    .to_string()
}

fn mcpize_yaml(name: &str, description: &str, port: u16) -> String {
    format!(
        r#"version: 1
name: {name}
description: |
  {description}

runtime: container

build:
  dockerfile: Dockerfile

startCommand:
  type: http
  port: {port}
  path: /mcp
"#
    )
}

fn sanitize_name(name: &str) -> String {
    name.to_lowercase()
        .replace([' ', '_'], "-")
        .replace(|c: char| !c.is_alphanumeric() && c != '-', "")
}
