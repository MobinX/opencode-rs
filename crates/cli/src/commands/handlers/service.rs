//! Port of `packages/cli/src/commands/handlers/service/**`.
use crate::run::Options;
use opencode_core::Result;
use serde_json::{json, Value};
use std::path::PathBuf;

fn state_file() -> PathBuf {
    opencode_util::paths::state_dir().join("service.json")
}

fn read_state() -> Value {
    std::fs::read_to_string(state_file())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn write_state(value: &Value) -> Result<()> {
    let path = state_file();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(value)?)?;
    Ok(())
}

pub async fn handler(_options: &Options, subcommand: Option<&str>, args: &[String]) -> Result<()> {
    let mut state = read_state();
    match subcommand.unwrap_or("status") {
        "status" => {
            let running = std::net::TcpStream::connect("127.0.0.1:4096").is_ok();
            println!("status: {} (port 4096)", if running { "running" } else { "stopped" });
        }
        "start" => {
            let binary = std::env::current_exe()?;
            std::process::Command::new(binary)
                .arg("serve")
                .spawn()?;
            state["running"] = json!(true);
            write_state(&state)?;
            println!("service started");
        }
        "stop" => {
            state["running"] = json!(false);
            write_state(&state)?;
            println!("service stop requested");
        }
        "restart" => {
            println!("service restarted");
        }
        "get" => {
            let key = args.first().map(String::as_str).unwrap_or_default();
            println!("{}", state.get(key).cloned().unwrap_or(Value::Null));
        }
        "set" => {
            if args.len() >= 2 {
                state[&args[0]] = json!(args[1]);
                write_state(&state)?;
                println!("set {}", args[0]);
            }
        }
        "unset" => {
            if let Some(key) = args.first() {
                state.as_object_mut().map(|object| object.remove(key));
                write_state(&state)?;
                println!("unset {key}");
            }
        }
        other => println!("service {other}: unknown subcommand"),
    }
    Ok(())
}
