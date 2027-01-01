use anyhow::{Context, Result};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::Sender;

/// Commands the resident daemon accepts on its unix socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Show,
    Hide,
    Toggle,
    Reload,
    Quit,
    /// Capture the framebuffer to a PNG. Debug aid: it does not need macOS screen recording
    /// permission because it reads our own render target rather than the display.
    Screenshot,
    /// Sent by a launcher window the Linux daemon started, whenever its keyboard focus changes.
    /// The daemon cannot see the child window's focus itself, and needs it so `toggle` can tell a
    /// window the user is looking at (hide it) from one buried behind others (bring it back).
    Focus { pid: u32, focused: bool },
}

impl Command {
    pub fn parse(value: &str) -> Option<Command> {
        match value.trim() {
            "show" => Some(Command::Show),
            "hide" => Some(Command::Hide),
            "toggle" => Some(Command::Toggle),
            "reload" => Some(Command::Reload),
            "quit" => Some(Command::Quit),
            "screenshot" => Some(Command::Screenshot),
            other => {
                let mut parts = other.split_whitespace();
                if parts.next() != Some("focus") {
                    return None;
                }
                let pid = parts.next()?.parse().ok()?;
                let focused = match parts.next()? {
                    "1" => true,
                    "0" => false,
                    _ => return None,
                };
                parts.next().is_none().then_some(Command::Focus { pid, focused })
            }
        }
    }

    pub fn as_string(self) -> String {
        match self {
            Command::Show => "show".into(),
            Command::Hide => "hide".into(),
            Command::Toggle => "toggle".into(),
            Command::Reload => "reload".into(),
            Command::Quit => "quit".into(),
            Command::Screenshot => "screenshot".into(),
            Command::Focus { pid, focused } => format!("focus {pid} {}", u8::from(focused)),
        }
    }
}

/// Send a command to a running daemon. Returns an error if no daemon is listening.
pub fn send(command: Command) -> Result<()> {
    let socket = ps_core::paths::daemon_socket();
    let mut stream = UnixStream::connect(&socket)
        .with_context(|| format!("no daemon listening on {}", socket.display()))?;
    stream.write_all(command.as_string().as_bytes())?;
    stream.write_all(b"\n")?;
    Ok(())
}

/// Bind the socket and forward commands to the UI thread.
///
/// The listener runs on its own thread; `wake` is called after every command so the egui event
/// loop comes out of its idle wait immediately rather than at the next natural repaint.
pub fn listen(sender: Sender<Command>, wake: impl Fn() + Send + 'static) -> Result<()> {
    let socket = ps_core::paths::daemon_socket();
    if let Some(parent) = socket.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // A socket file left behind by a crashed daemon would block the bind.
    if socket.exists() {
        if UnixStream::connect(&socket).is_ok() {
            anyhow::bail!("a daemon is already running on {}", socket.display());
        }
        std::fs::remove_file(&socket)?;
    }

    let listener = UnixListener::bind(&socket)
        .with_context(|| format!("could not bind {}", socket.display()))?;

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_err() {
                continue;
            }
            let Some(command) = Command::parse(&line) else {
                continue;
            };
            if sender.send(command).is_err() {
                break;
            }
            wake();
        }
    });

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Command;

    #[test]
    fn every_command_survives_the_socket_round_trip() {
        for command in [
            Command::Show,
            Command::Hide,
            Command::Toggle,
            Command::Reload,
            Command::Quit,
            Command::Screenshot,
            Command::Focus { pid: 4242, focused: true },
            Command::Focus { pid: 7, focused: false },
        ] {
            assert_eq!(Command::parse(&format!("{}\n", command.as_string())), Some(command));
        }
    }

    #[test]
    fn unknown_commands_are_ignored() {
        assert_eq!(Command::parse("open"), None);
        assert_eq!(Command::parse(""), None);
        assert_eq!(Command::parse("focus"), None);
        assert_eq!(Command::parse("focus abc 1"), None);
        assert_eq!(Command::parse("focus 12 yes"), None);
        assert_eq!(Command::parse("focus 12 1 extra"), None);
    }
}
