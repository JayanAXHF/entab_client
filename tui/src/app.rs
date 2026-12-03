use std::io::Write;

use client_core::{AssignmentType, new_entab::State};
use color_eyre::Result;
use crossterm::event::KeyEvent;
use ratatui::prelude::Rect;
use serde::{Deserialize, Serialize};
use strum::{AsRefStr, EnumIter};
use tempfile::NamedTempFile;
use tokio::sync::mpsc;
use tracing::{debug, error, info};

use crate::{
    action::Action,
    components::{Component, details::Details, download_popup::Popup, home::Home, list::List},
    config::Config,
    tui::{Event, Tui},
};

pub struct App {
    config: Config,
    tick_rate: f64,
    frame_rate: f64,
    components: Vec<Box<dyn Component>>,
    should_quit: bool,
    should_suspend: bool,
    mode: Mode,
    last_tick_key_events: Vec<KeyEvent>,
    action_tx: mpsc::UnboundedSender<Action>,
    action_rx: mpsc::UnboundedReceiver<Action>,
    assignment_type: AssignmentType,
    reqwest_state: State,
}

#[derive(
    Default, Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, AsRefStr, EnumIter,
)]
pub enum Mode {
    #[default]
    Home,
    ListScreen,
    CurrentAssignmentScreen,
}

impl App {
    pub fn new(tick_rate: f64, frame_rate: f64, reqwest_state: State) -> Result<Self> {
        let (action_tx, action_rx) = mpsc::unbounded_channel();
        Ok(Self {
            reqwest_state,
            tick_rate,
            frame_rate,
            components: vec![
                Box::new(Home::new()),
                Box::new(List::new()),
                Box::new(Details::new()),
                Box::new(Popup::new()),
            ],
            should_quit: false,
            should_suspend: false,
            config: Config::new()?,
            mode: Mode::Home,
            last_tick_key_events: Vec::new(),
            action_tx,
            action_rx,
            assignment_type: AssignmentType::default(),
        })
    }

    pub async fn run(&mut self) -> Result<()> {
        let mut tui = Tui::new()?
            // .mouse(true) // uncomment this line to enable mouse support
            .tick_rate(self.tick_rate)
            .frame_rate(self.frame_rate);
        tui.enter()?;

        for component in self.components.iter_mut() {
            component.register_action_handler(self.action_tx.clone())?;
        }
        for component in self.components.iter_mut() {
            component.register_config_handler(self.config.clone())?;
        }
        for component in self.components.iter_mut() {
            component.init(tui.size()?)?;
        }

        let action_tx = self.action_tx.clone();
        loop {
            self.handle_events(&mut tui).await?;
            self.handle_actions(&mut tui).await?;
            if self.should_suspend {
                tui.suspend()?;
                action_tx.send(Action::Resume)?;
                action_tx.send(Action::ClearScreen)?;
                // tui.mouse(true);
                tui.enter()?;
            } else if self.should_quit {
                tui.stop()?;
                break;
            }
        }
        tui.exit()?;
        Ok(())
    }

    async fn handle_events(&mut self, tui: &mut Tui) -> Result<()> {
        let Some(event) = tui.next_event().await else {
            return Ok(());
        };
        let action_tx = self.action_tx.clone();
        match event {
            Event::Quit => action_tx.send(Action::Quit)?,
            Event::Tick => action_tx.send(Action::Tick)?,
            Event::Render => action_tx.send(Action::Render)?,
            Event::Resize(x, y) => action_tx.send(Action::Resize(x, y))?,
            Event::Key(key) => self.handle_key_event(key)?,
            _ => {}
        }
        for component in self.components.iter_mut() {
            if let Some(action) = component.handle_events(Some(event.clone()))? {
                action_tx.send(action)?;
            }
        }
        Ok(())
    }

    fn handle_key_event(&mut self, key: KeyEvent) -> Result<()> {
        let action_tx = self.action_tx.clone();
        let Some(keymap) = self.config.keybindings.get(&self.mode) else {
            return Ok(());
        };

        info!("Got key: {key:?}");
        match keymap.get(&vec![key]) {
            Some(action) => {
                info!("Got action: {action:?}");
                action_tx.send(action.clone())?;
            }
            _ => {
                // If the key was not handled as a single key action,
                // then consider it for multi-key combinations.
                self.last_tick_key_events.push(key);

                // Check for multi-key combinations
                if let Some(action) = keymap.get(&self.last_tick_key_events) {
                    info!("Got action: {action:?}");
                    action_tx.send(action.clone())?;
                }
            }
        }
        Ok(())
    }

    async fn handle_actions(&mut self, tui: &mut Tui) -> Result<()> {
        while let Ok(action) = self.action_rx.try_recv() {
            if action != Action::Tick && action != Action::Render {
                debug!("{action:?}");
            }
            match action {
                Action::Tick => {
                    self.last_tick_key_events.drain(..);
                }
                Action::Quit => self.should_quit = true,
                Action::Suspend => self.should_suspend = true,
                Action::Resume => self.should_suspend = false,
                Action::ClearScreen => tui.terminal.clear()?,
                Action::Resize(w, h) => self.handle_resize(tui, w, h)?,
                Action::Render => self.render(tui)?,
                Action::Mode(mode) => self.mode = mode,
                Action::AssignmentType(type_) => self.assignment_type = type_,
                Action::StartZathura { ref attachment } => {
                    let Ok(url) = self
                        .reqwest_state
                        .attachment_url(&attachment.name, &self.assignment_type.to_string())
                        .await
                    else {
                        error!("Failed to get file url: {:?}", &attachment.name);
                        continue;
                    };
                    let Ok(res) = reqwest::get(&url).await else {
                        error!("Failed to download file: {:?}", url);
                        continue;
                    };
                    let mut file = NamedTempFile::new()?;
                    let content = res.bytes().await;
                    if let Ok(content) = content {
                        file.write_all(&content).unwrap();
                    } else {
                        error!("Failed to download file: {:?}", url);
                    }

                    let path = file.into_temp_path();
                    let _ = std::process::Command::new("zathura")
                        .stdout(std::process::Stdio::null())
                        .arg(path.to_str().unwrap())
                        .output()?;
                }
                Action::StartDownload(ref attachments) => {
                    let state = &self.reqwest_state;
                    for item in attachments {
                        let name = &item.name;
                        let Ok(url) = state
                            .attachment_url(name, &self.assignment_type.to_string())
                            .await
                        else {
                            error!("Failed to get file url: {:?}", name);
                            continue;
                        };
                        info!(?url, ?name);
                        let Ok(res) = reqwest::get(&url).await else {
                            error!("Failed to download file: {:?}", url);
                            continue;
                        };
                        let mut file = std::fs::File::create(name).unwrap();
                        let content = res.bytes().await;
                        if let Ok(content) = content {
                            file.write_all(&content).unwrap();
                        } else {
                            error!("Failed to download file: {:?}", url);
                        }
                    }
                    self.action_tx.send(Action::FinishDownload)?;
                }
                _ => {}
            }
            for component in self.components.iter_mut() {
                if let Some(action) = component.update(action.clone())? {
                    self.action_tx.send(action)?
                };
            }
        }
        Ok(())
    }

    fn handle_resize(&mut self, tui: &mut Tui, w: u16, h: u16) -> Result<()> {
        tui.resize(Rect::new(0, 0, w, h))?;
        self.render(tui)?;
        Ok(())
    }

    fn render(&mut self, tui: &mut Tui) -> Result<()> {
        tui.draw(|frame| {
            for component in self.components.iter_mut() {
                if self.mode == component.get_mode()
                    && let Err(err) = component.draw(frame, frame.area())
                {
                    let _ = self
                        .action_tx
                        .send(Action::Error(format!("Failed to draw: {:?}", err)));
                }
            }
        })?;
        Ok(())
    }
}
