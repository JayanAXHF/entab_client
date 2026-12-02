use clap::{CommandFactory, Parser};
use cli::Cli;
use client_core::{
    login::{self, Login, LoginOutput},
    new_entab::{CLIENT, State, TOKEN},
};
use color_eyre::{Result, eyre::eyre};
use std::io;

use crate::app::App;

mod action;
mod app;
mod cli;
mod components;
mod config;
mod errors;
mod logging;
mod tui;

#[tokio::main]
async fn main() -> Result<()> {
    crate::errors::init()?;
    crate::logging::init()?;

    let args = Cli::parse();
    if let Some(command) = args.command {
        match command {
            cli::Command::Completions { shell } => {
                let mut cmd = Cli::command();
                let name = cmd.get_name().to_string();
                clap_complete::generate(shell, &mut cmd, name, &mut io::stdout());
                return Ok(());
            }
        }
    }

    let _ = login::VERSION.set(login::Version::New);
    let LoginOutput::New(client, token) = Login::login(false, true)
        .await
        .map_err(|e| eyre!(Box::<dyn std::error::Error + Send + Sync>::from(e)))?
    else {
        unreachable!()
    };

    let _ = TOKEN.set(token.clone());

    let _ = CLIENT.set(client.clone());

    let state = State::new(client, token);
    let mut app = App::new(args.tick_rate, args.frame_rate, state)?;
    app.run().await?;
    Ok(())
}
