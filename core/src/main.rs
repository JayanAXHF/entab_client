use clap::Parser;
use client_core::login::{Login, LoginOutput};
use client_core::new_entab::{State, CLIENT, TOKEN};
use client_core::{login, AssignmentType};
use crossterm::cursor::SavePosition;
use crossterm::ExecutableCommand;
use std::io::stdout;
use tracing_subscriber::field::MakeExt;

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long)]
    login: bool,

    #[arg(short, long, default_value_t = AssignmentType::Homework)]
    type_: AssignmentType,

    #[arg(short, long, default_value_t = true)]
    store_credentials: bool,

    #[arg(short, long, default_value_t = true)]
    fetch_credentials: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _cleanup = client_core::Cleanup;
    let args = Args::parse();
    let _ = login::VERSION.set(login::Version::New);
    let LoginOutput::New(client, token) = Login::login(false, true).await? else {
        unreachable!()
    };

    let _ = TOKEN.set(token.clone());

    let _ = CLIENT.set(client.clone());

    let state = State::new(client, token);

    stdout().execute(SavePosition)?;
    tracing_subscriber::fmt()
        .map_fmt_fields(|f| f.debug_alt())
        .init();
    let mut app = client_core::App::new(args.type_, state).await;
    app.run().await?;
    Ok(())
}
