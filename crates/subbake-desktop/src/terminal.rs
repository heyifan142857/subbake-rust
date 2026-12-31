//! One independent local shell per terminal pane. No Agent or translation code can send input.
use crate::preferences::Preferences;
use async_channel::{Receiver, Sender};
use gpui::{App, Font, FontFeatures, FontWeight, px};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    thread,
};

const FALLBACK_FONTS: [&str; 5] = [
    "JetBrains Mono",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Ubuntu Mono",
];

#[derive(Clone)]
pub struct TermMetrics {
    pub family: String,
    pub font: Font,
    pub font_px: f32,
    pub line_px: f32,
    pub cell_width: f32,
}

pub fn line_height_px(prefs: &Preferences) -> f32 {
    let font_px = prefs.terminal_font_size.clamp(8, 36) as f32;
    (font_px * prefs.terminal_line_height_percent.clamp(105, 200) as f32 / 100.0)
        .round()
        .max(font_px)
}

impl TermMetrics {
    pub fn new(prefs: &Preferences, cx: &App) -> Self {
        let names = cx.text_system().all_font_names();
        let family = if prefs.terminal_font_family != "auto"
            && !prefs.terminal_font_family.trim().is_empty()
        {
            prefs.terminal_font_family.clone()
        } else {
            FALLBACK_FONTS
                .into_iter()
                .find(|name| names.iter().any(|n| n.as_str() == *name))
                .unwrap_or("monospace")
                .to_owned()
        };
        let font_px = prefs.terminal_font_size.clamp(8, 36) as f32;
        let mut font = gpui::font(family.clone());
        font.weight = FontWeight(prefs.terminal_font_weight.clamp(100, 900) as f32);
        font.features = if prefs.terminal_font_ligatures {
            FontFeatures::default()
        } else {
            FontFeatures::disable_ligatures()
        };
        let font_id = cx.text_system().resolve_font(&font);
        let cell_width = cx
            .text_system()
            .advance(font_id, px(font_px), 'M')
            .map_or(font_px * 0.6, |s| f32::from(s.width))
            .max(3.0);
        Self {
            family,
            line_px: line_height_px(prefs),
            font,
            font_px,
            cell_width,
        }
    }
}

pub fn is_executable_file(path: &Path) -> bool {
    path.is_file()
        && path
            .metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

pub fn resolve_executable(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    if !path.to_string_lossy().contains('/') {
        let search = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&search) {
            let candidate = dir.join(path);
            if is_executable_file(&candidate) {
                return Some(if candidate.is_absolute() {
                    candidate
                } else {
                    std::env::current_dir().ok()?.join(candidate)
                });
            }
        }
        return None;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    is_executable_file(&absolute).then_some(absolute)
}

pub fn expand_home(input: &str) -> PathBuf {
    if (input == "~" || input.starts_with("~/"))
        && let Some(home) = std::env::var_os("HOME")
    {
        let home = PathBuf::from(home);
        return if input == "~" {
            home
        } else {
            home.join(&input[2..])
        };
    }
    PathBuf::from(input)
}

pub fn split_shell_words(input: &str) -> Result<Vec<String>, String> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    if input.contains('\0') {
        return Err("arguments cannot contain NUL bytes".into());
    }
    let mut words = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote = Quote::None;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Quote::None => match ch {
                c if c.is_whitespace() => {
                    if started {
                        words.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                '\'' => {
                    quote = Quote::Single;
                    started = true;
                }
                '"' => {
                    quote = Quote::Double;
                    started = true;
                }
                '\\' => {
                    let escaped = chars
                        .next()
                        .ok_or_else(|| "unterminated escape at end of arguments".to_string())?;
                    current.push(escaped);
                    started = true;
                }
                _ => {
                    current.push(ch);
                    started = true;
                }
            },
            Quote::Single => {
                if ch == '\'' {
                    quote = Quote::None;
                } else {
                    current.push(ch);
                }
            }
            Quote::Double => match ch {
                '"' => quote = Quote::None,
                '\\' => {
                    let escaped = chars
                        .next()
                        .ok_or_else(|| "unterminated escape inside double quotes".to_string())?;
                    if escaped == '"' || escaped == '\\' {
                        current.push(escaped);
                    } else {
                        current.push('\\');
                        current.push(escaped);
                    }
                }
                _ => current.push(ch),
            },
        }
    }
    match quote {
        Quote::Single => return Err("unterminated single quote".into()),
        Quote::Double => return Err("unterminated double quote".into()),
        Quote::None => {}
    }
    if started {
        words.push(current);
    }
    Ok(words)
}

pub fn parse_env_lines(input: &str) -> Result<Vec<(String, String)>, String> {
    let mut entries = Vec::new();
    for (index, line) in input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("line {} must be KEY=VALUE", index + 1));
        };
        let key = key.trim();
        let mut chars = key.chars();
        let valid_first = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid_first || !valid_rest {
            return Err(format!(
                "invalid environment variable name on line {}",
                index + 1
            ));
        }
        entries.push((key.to_owned(), value.to_owned()));
    }
    Ok(entries)
}

pub struct ShellLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub scrollback: usize,
}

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
    #[cfg(test)]
    pub fn start(shell: PathBuf, directory: PathBuf) -> anyhow::Result<(Self, Receiver<Vec<u8>>)> {
        Self::start_configured(ShellLaunch {
            program: shell,
            args: Vec::new(),
            cwd: directory,
            env: Vec::new(),
            scrollback: 3000,
        })
    }
    pub fn start_configured(launch: ShellLaunch) -> anyhow::Result<(Self, Receiver<Vec<u8>>)> {
        anyhow::ensure!(
            launch.program.is_absolute() && is_executable_file(&launch.program),
            "Choose a valid executable in Settings → Terminal"
        );
        let pair = native_pty_system().openpty(PtySize {
            cols: 80,
            rows: 12,
            ..Default::default()
        })?;
        let mut command = CommandBuilder::new(&launch.program);
        command.args(&launch.args);
        command.cwd(&launch.cwd);
        command.env_remove("SHLVL");
        command.env("SHELL", &launch.program);
        command.env("TERM", "xterm-256color");
        command.env("TERM_PROGRAM", "SubBake");
        if std::env::var_os("LANG").is_none() {
            command.env("LANG", "en_US.UTF-8");
        }
        for (key, value) in &launch.env {
            command.env(key, value);
        }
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
                shell: launch.program,
                directory: launch.cwd,
                master: pair.master,
                input,
                parser: vt100::Parser::new(12, 80, launch.scrollback),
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
    fn shell_words_handle_quotes_and_escapes() {
        let words = split_shell_words(
            r#"  --login  '/tmp/with space' "" "quoted \"word\"" "back\\slash" plain\ word ''  "#,
        )
        .expect("valid shell words");
        assert_eq!(
            words,
            [
                "--login",
                "/tmp/with space",
                "",
                "quoted \"word\"",
                "back\\slash",
                "plain word",
                "",
            ]
        );
        assert!(
            split_shell_words("   \t\n ")
                .expect("valid test value")
                .is_empty()
        );
        assert_eq!(
            split_shell_words("'a\\b'").expect("valid test value"),
            ["a\\b"]
        );
        assert_eq!(
            split_shell_words("\"a\\qb\"").expect("valid test value"),
            ["a\\qb"],
            "backslash before non-special characters stays literal"
        );
    }

    #[test]
    fn shell_words_reject_unterminated_and_nul() {
        for bad in ["'unclosed", "\"unclosed", "trail\\", "\"trail\\", "a\0b"] {
            assert!(
                split_shell_words(bad).is_err(),
                "expected error for {bad:?}"
            );
        }
    }

    #[test]
    fn env_lines_validate_keys_and_keep_values() {
        let parsed =
            parse_env_lines("\n# comment\n  FOO_1 =hello world=a=b  \n_BAR=\n#OTHER=skip\n")
                .expect("valid env lines");
        assert_eq!(
            parsed,
            [
                ("FOO_1".to_string(), "hello world=a=b  ".to_string()),
                ("_BAR".to_string(), String::new()),
            ]
        );
        for bad in ["MISSING", "1NUM=x", "HAS SPACE=x", "BAD-KEY=x", "=empty"] {
            assert!(parse_env_lines(bad).is_err(), "expected error for {bad:?}");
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
