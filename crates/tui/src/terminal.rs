use std::io::{self, stdout, Stdout};
use std::process::{Command, Stdio};

use arch_helper_core::{CommandSpec, PrivilegeLevel};
use crossterm::cursor::{Hide, Show};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

pub struct Session {
    pub terminal: Terminal<CrosstermBackend<Stdout>>,
    active: bool,
}

fn restore() -> io::Result<()> {
    let raw = disable_raw_mode();
    let screen = execute!(stdout(), LeaveAlternateScreen, Show);
    raw.and(screen)
}

impl Session {
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        if let Err(error) = execute!(stdout(), EnterAlternateScreen, Hide) {
            let _ = restore();
            return Err(error);
        }
        match Terminal::new(CrosstermBackend::new(stdout())) {
            Ok(terminal) => Ok(Self {
                terminal,
                active: true,
            }),
            Err(error) => {
                let _ = restore();
                Err(error)
            }
        }
    }

    pub fn leave(&mut self) -> io::Result<()> {
        let result = restore();
        self.active = result.is_err();
        result
    }

    pub fn resume(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        if let Err(error) = execute!(stdout(), EnterAlternateScreen, Hide) {
            let _ = restore();
            return Err(error);
        }
        self.active = true;
        self.terminal.clear()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.active {
            let _ = restore();
        }
    }
}

/// Komutlar terminale bağlı çalışır. İlk başarısız komutta durulur.
pub fn execute_commands<'a>(commands: impl IntoIterator<Item = &'a CommandSpec>) -> io::Result<()> {
    for spec in commands {
        let mut command = if spec.privilege == PrivilegeLevel::Root {
            let mut sudo = Command::new("sudo");
            sudo.arg(&spec.program);
            sudo
        } else {
            Command::new(&spec.program)
        };
        let status = command
            .args(&spec.args)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "{} başarısız oldu: {status}",
                spec.program
            )));
        }
    }
    Ok(())
}
