//! One independent local shell per terminal pane. No Agent or translation code can send input.
use async_channel::{Receiver, Sender};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::PathBuf,
    thread,
};

pub fn default_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
        .unwrap_or_else(|| "/bin/sh".into())
}
pub fn shells() -> Vec<PathBuf> {
    let mut choices = vec![];
    let mut seen = std::collections::HashSet::new();
    for line in std::fs::read_to_string("/etc/shells")
        .unwrap_or_default()
        .lines()
        .chain(["/bin/sh", "/bin/bash", "/usr/bin/zsh", "/usr/bin/fish"])
    {
        let path = PathBuf::from(line.trim());
        if path.is_absolute()
            && path.is_file()
            && let Ok(real) = path.canonicalize()
            && seen.insert((real, path.file_name().map(|n| n.to_owned())))
        {
            choices.push(path)
        }
    }
    choices
}
pub struct Process {
    pub shell: PathBuf,
    pub directory: PathBuf,
    master: Box<dyn MasterPty + Send>,
    input: Sender<Vec<u8>>,
    pub parser: vt100::Parser,
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
}
impl Process {
    pub fn start(shell: PathBuf, directory: PathBuf) -> anyhow::Result<(Self, Receiver<Vec<u8>>)> {
        anyhow::ensure!(
            shell.is_absolute() && shell.is_file(),
            "Choose a valid executable in Settings → Terminal"
        );
        let pair = native_pty_system().openpty(PtySize {
            cols: 80,
            rows: 12,
            ..Default::default()
        })?;
        let mut command = CommandBuilder::new(&shell);
        command.cwd(&directory);
        command.env("SHELL", &shell);
        command.env("TERM", "xterm-256color");
        command.env("TERM_PROGRAM", "SubBake");
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(command)?;
        drop(pair.slave);

        let (send, receive) = async_channel::bounded(32);
        thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || send.send_blocking(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let (input, rx) = async_channel::bounded::<Vec<u8>>(128);
        thread::spawn(move || {
            while let Ok(bytes) = rx.recv_blocking() {
                if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
                    break;
                }
            }
        });
        Ok((
            Self {
                shell,
                directory,
                master: pair.master,
                input,
                parser: vt100::Parser::new(12, 80, 3000),
                child: Some(child),
            },
            receive,
        ))
    }
    pub fn exited(&self) -> bool {
        self.child.is_none()
    }
    pub fn finish(&mut self) {
        if let Some(mut child) = self.child.take() {
            thread::spawn(move || {
                if let Ok(None) = child.try_wait() {
                    let _ = child.kill();
                }
                let _ = child.wait();
            });
        }
    }
    pub fn write(&mut self, data: Vec<u8>) -> bool {
        self.parser.screen_mut().set_scrollback(0);
        self.input.try_send(data).is_ok()
    }
    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.parser.screen().size() != (rows, cols)
            && self
                .master
                .resize(PtySize {
                    rows,
                    cols,
                    ..Default::default()
                })
                .is_ok()
        {
            self.parser.screen_mut().set_size(rows, cols)
        }
    }
}
pub fn encode(key: &gpui::Keystroke, application: bool) -> Option<Vec<u8>> {
    let k = key.key.as_str();
    let mods = key.modifiers;
    let mut data = match k {
        "enter" => vec![13],
        "escape" => vec![27],
        "backspace" => vec![127],
        "tab" if mods.shift => b"\x1b[Z".to_vec(),
        "tab" => vec![9],
        "delete" => b"\x1b[3~".to_vec(),
        "pageup" => b"\x1b[5~".to_vec(),
        "pagedown" => b"\x1b[6~".to_vec(),
        "up" | "down" | "right" | "left" | "home" | "end" => {
            let code = match k {
                "up" => b'A',
                "down" => b'B',
                "right" => b'C',
                "left" => b'D',
                "home" => b'H',
                _ => b'F',
            };
            vec![27, if application { b'O' } else { b'[' }, code]
        }
        "space" => vec![if mods.control { 0 } else { 32 }],
        _ if mods.control && k.len() == 1 => vec![k.as_bytes()[0] & 31],
        _ => key
            .key_char
            .as_deref()
            .or_else(|| (k.chars().count() == 1).then_some(k))?
            .as_bytes()
            .to_vec(),
    };
    if mods.alt {
        data.insert(0, 27)
    }
    Some(data)
}

impl Drop for Process {
    fn drop(&mut self) {
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;
    use std::time::{Duration, Instant};

    #[test]
    fn terminal_keys_respect_control_and_cursor_modes() {
        for (key, application, bytes) in [
            ("ctrl-c", false, &b"\x03"[..]),
            ("up", false, b"\x1b[A"),
            ("up", true, b"\x1bOA"),
            ("enter", false, b"\r"),
            ("backspace", false, b"\x7f"),
        ] {
            let key = Keystroke::parse(key).expect("test keystroke");
            assert_eq!(encode(&key, application).as_deref(), Some(bytes));
        }
    }

    #[test]
    fn local_shell_runs_in_selected_directory_and_handles_resize() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let (mut p, rx) = Process::start("/bin/sh".into(), root.path().into())?;
        p.resize(15, 100);
        assert!(p.write(b"pwd; stty size; echo result=$((7*6)); exit\r".to_vec()));
        let limit = Instant::now() + Duration::from_secs(4);
        while Instant::now() < limit {
            if let Ok(data) = rx.try_recv() {
                p.parser.process(&data)
            } else if rx.is_closed() {
                break;
            } else {
                thread::sleep(Duration::from_millis(10))
            }
        }
        let output = p.parser.screen().contents();
        assert!(output.contains(root.path().to_string_lossy().as_ref()));
        assert!(output.contains("15 100"));
        assert!(output.contains("result=42"));
        Ok(())
    }
}
