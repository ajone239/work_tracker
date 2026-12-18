mod config;
mod csv;
mod db;
mod time;
mod tui;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde::Deserialize;

use config::Config;
use db::{Filter, Store, TaskPatch};

#[derive(Parser)]
#[command(about = "Contract work tracker")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Open the TUI (default when no subcommand is given)
    Tui {
        #[arg(short, long)]
        client: Option<String>,
        /// YYYY-MM
        #[arg(short, long)]
        month: Option<String>,
    },
    /// Print the invoice CSV to stdout
    Csv {
        #[arg(short, long)]
        client: Option<String>,
        /// YYYY-MM
        #[arg(short, long)]
        month: Option<String>,
    },
    /// List tasks (filters are ANDed)
    List {
        #[arg(short, long)]
        client: Option<String>,
        #[arg(short, long)]
        id: Option<i64>,
        #[arg(short = 'k', long)]
        comment: Option<String>,
    },
    /// Edit a task with a JSON patch, e.g. '{"minutes": 45, "start": "2026-12-10 14:05"}'
    /// Keys: client, comment, start ("YYYY-MM-DD HH:MM" local), minutes
    Edit { id: i64, json: String },
    /// Remove a task by id
    Rm { id: i64 },
    /// Manage clients
    Client {
        #[command(subcommand)]
        cmd: ClientCmd,
    },
}

#[derive(Subcommand)]
enum ClientCmd {
    /// Add a client with an hourly rate
    Add { name: String, rate: f64 },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonPatch {
    client: Option<String>,
    comment: Option<String>,
    start: Option<String>,
    minutes: Option<i64>,
}

fn range(month: Option<&str>, offset: i64) -> Result<Option<(i64, i64)>> {
    month.map(|m| time::month_range(m, offset)).transpose()
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let offset = Config::load()?.offset_secs();
    let store = Store::open(&config::db_path()?)?;

    match cli.cmd.unwrap_or(Cmd::Tui { client: None, month: None }) {
        Cmd::Tui { client, month } => {
            let filter = Filter { range: range(month.as_deref(), offset)?, client, ..Default::default() };
            tui::run(store, filter, offset)?;
        }
        Cmd::Csv { client, month } => {
            let filter = Filter { range: range(month.as_deref(), offset)?, client, ..Default::default() };
            let tasks = store.list(&filter)?;
            csv::write(&mut std::io::stdout().lock(), &tasks, offset)?;
        }
        Cmd::List { client, id, comment } => {
            let now = time::now();
            let tasks = store.list(&Filter { client, id, comment, range: None })?;
            println!("{:>5}  {:<12} {:<12} {:<16} {:>7}", "id", "client", "comment", "start", "minutes");
            for t in tasks {
                let mins = match t.elapsed {
                    Some(e) => time::whole_minutes(e).to_string(),
                    None => format!("*{}", time::whole_minutes(t.secs(now))),
                };
                println!(
                    "{:>5}  {:<12} {:<12} {:<16} {:>7}",
                    t.id,
                    t.client,
                    t.comment,
                    time::fmt_datetime(t.start, offset),
                    mins
                );
            }
        }
        Cmd::Edit { id, json } => {
            let p: JsonPatch = serde_json::from_str(&json).context("parsing JSON patch")?;
            let patch = TaskPatch {
                client: p.client,
                comment: p.comment,
                start: p.start.map(|s| time::parse_datetime(&s, offset)).transpose()?,
                elapsed: p.minutes.map(|m| m * 60),
            };
            store.edit_task(id, &patch)?;
        }
        Cmd::Rm { id } => store.remove_task(id)?,
        Cmd::Client { cmd: ClientCmd::Add { name, rate } } => store.add_client(&name, rate)?,
    }
    Ok(())
}
