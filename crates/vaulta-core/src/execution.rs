//! Execution planning and safe process execution.
//!
//! Rules:
//! - Simple commands run as direct argv: no shell parsing, no interpolation.
//! - Commands that genuinely need shell features (pipes, redirection, globs,
//!   variables) are marked as shell invocations and shown with their shell.
//! - Vaulta never auto-executes: every path here is called by an explicit user
//!   action, and risk confirmation happens in the calling layer.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::errors::{Result, VaultaError};
use crate::models::{Risk, Shell};
use crate::risk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    /// Program plus arguments, executed without a shell.
    Direct { program: String, args: Vec<String> },
    /// Full command string handed to a shell. Values must already be quoted.
    Shell { command: String, shell: Shell },
}

impl Invocation {
    pub fn kind(&self) -> &'static str {
        match self {
            Invocation::Direct { .. } => "direct",
            Invocation::Shell { .. } => "shell",
        }
    }

    pub fn display(&self) -> String {
        match self {
            Invocation::Direct { program, args } => {
                let mut parts = vec![quote_display(program)];
                parts.extend(args.iter().map(|arg| quote_display(arg)));
                parts.join(" ")
            }
            Invocation::Shell { command, .. } => command.clone(),
        }
    }

    pub fn program(&self) -> Option<&str> {
        match self {
            Invocation::Direct { program, .. } => Some(program),
            Invocation::Shell { .. } => None,
        }
    }
}

fn quote_display(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_string();
    }
    if value
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, '"' | '\'' | '$' | '`'))
    {
        format!("{value:?}")
    } else {
        value.to_string()
    }
}

/// Characters that require a real shell to interpret.
pub fn needs_shell(command: &str) -> bool {
    let mut quoted: Option<char> = None;
    let chars: Vec<char> = command.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if let Some(active) = quoted {
            if ch == active {
                quoted = None;
            }
            index += 1;
            continue;
        }
        match ch {
            '\'' | '"' => quoted = Some(ch),
            '|' | '&' | ';' | '<' | '>' | '`' | '$' | '*' | '?' | '(' | ')' => return true,
            '\n' | '\r' => return true,
            _ => {}
        }
        index += 1;
    }
    // PowerShell/pipelines and cmd redirection are covered above; `%VAR%` only
    // expands in cmd.exe, which Vaulta does not use as a default shell.
    false
}

/// Split a command line into argv without invoking a shell.
pub fn split_argv(command: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();

    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else if ch == '\\' && active == '"' {
                // Only escape quotes and backslashes inside double quotes so
                // Windows paths survive intact.
                match chars.peek() {
                    Some('"') | Some('\\') => {
                        current.push(chars.next().unwrap_or('\\'));
                    }
                    _ => current.push(ch),
                }
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '\'' | '"' => {
                quote = Some(ch);
                has_token = true;
            }
            '\\' => {
                match chars.peek() {
                    Some(' ') | Some('\t') | Some('"') | Some('\'') | Some('\\') => {
                        current.push(chars.next().unwrap_or('\\'));
                    }
                    _ => current.push(ch),
                }
                has_token = true;
            }
            ch if ch.is_whitespace() => {
                if has_token {
                    words.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            _ => {
                current.push(ch);
                has_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err(VaultaError::invalid("unterminated quote in command"));
    }
    if has_token {
        words.push(current);
    }
    if words.is_empty() {
        return Err(VaultaError::invalid("command is empty"));
    }
    Ok(words)
}

/// Decide how a command should run. Shell-only syntax gets the requested shell;
/// everything else becomes direct argv.
pub fn plan(command: &str, shell: Option<Shell>) -> Result<Invocation> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(VaultaError::invalid("command is empty"));
    }
    if needs_shell(trimmed) {
        let shell = shell.unwrap_or_else(Shell::default_for_platform);
        return Ok(Invocation::Shell {
            command: trimmed.to_string(),
            shell,
        });
    }
    let mut argv = split_argv(trimmed)?;
    let program = argv.remove(0);
    Ok(Invocation::Direct {
        program,
        args: argv,
    })
}

#[derive(Debug, Clone)]
pub struct ExecOptions {
    pub shell: Option<Shell>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub timeout: Option<Duration>,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Maximum bytes kept per stream (default 64 KiB).
    pub max_output_bytes: usize,
}

impl Default for ExecOptions {
    fn default() -> Self {
        Self {
            shell: None,
            cwd: None,
            env: Vec::new(),
            timeout: None,
            cancel: None,
            max_output_bytes: 64 * 1024,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecResult {
    pub command: String,
    pub invocation_kind: &'static str,
    pub exit_code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl ExecResult {
    pub fn summary(&self) -> String {
        if self.cancelled {
            "cancelled".to_string()
        } else if self.timed_out {
            "timed out".to_string()
        } else {
            match self.exit_code {
                Some(0) => "ok".to_string(),
                Some(code) => format!("exit {code}"),
                None => "terminated".to_string(),
            }
        }
    }
}

/// Parse `KEY=VALUE` environment entries.
pub fn parse_env(entries: &[String]) -> Result<Vec<(String, String)>> {
    let mut parsed = Vec::new();
    for entry in entries {
        let (key, value) = entry.split_once('=').ok_or_else(|| {
            VaultaError::invalid(format!("environment entry `{entry}` must be KEY=VALUE"))
        })?;
        if key.trim().is_empty() {
            return Err(VaultaError::invalid("environment variable name is empty"));
        }
        parsed.push((key.trim().to_string(), value.to_string()));
    }
    Ok(parsed)
}

/// Build the OS command for an invocation without running it.
pub fn build_process(invocation: &Invocation, options: &ExecOptions) -> Result<Command> {
    let mut command = match invocation {
        Invocation::Direct { program, args } => {
            let mut command = Command::new(program);
            command.args(args);
            command
        }
        Invocation::Shell {
            command: text,
            shell,
        } => {
            let mut process = Command::new(shell.executable());
            match shell {
                Shell::Powershell => {
                    process
                        .arg("-NoLogo")
                        .arg("-NoProfile")
                        .arg("-NonInteractive")
                        .arg("-Command")
                        .arg(text);
                }
                Shell::Bash | Shell::Zsh | Shell::Fish | Shell::Sh => {
                    process.arg("-c").arg(text);
                }
            }
            process
        }
    };
    if let Some(directory) = &options.cwd {
        if !directory.is_dir() {
            return Err(VaultaError::invalid(format!(
                "working directory does not exist: {}",
                directory.display()
            )));
        }
        command.current_dir(directory);
    }
    for (key, value) in &options.env {
        command.env(key, value);
    }
    command.stdin(Stdio::null());
    command.stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(command)
}

pub fn execute(invocation: &Invocation, options: &ExecOptions) -> Result<ExecResult> {
    let display = invocation.display();
    let kind = invocation.kind();
    let mut process = build_process(invocation, options)?;
    let started = Instant::now();
    let mut child = process.spawn().map_err(|error| {
        VaultaError::Io(std::io::Error::new(
            error.kind(),
            format!("cannot start `{display}`: {error}"),
        ))
    })?;

    let stdout_handle = child
        .stdout
        .take()
        .map(|reader| read_stream(reader, options.max_output_bytes));
    let stderr_handle = child
        .stderr
        .take()
        .map(|reader| read_stream(reader, options.max_output_bytes));

    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        if options
            .cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            let _ = child.kill();
            cancelled = true;
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                return Err(VaultaError::Io(error));
            }
        }
        if let Some(timeout) = options.timeout {
            if started.elapsed() >= timeout {
                let _ = child.kill();
                timed_out = true;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    let stdout = stdout_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let exit_code = status.and_then(|status| status.code());
    let success = !timed_out && !cancelled && status.is_some_and(|status| status.success());

    Ok(ExecResult {
        command: display,
        invocation_kind: kind,
        exit_code,
        success,
        stdout: limit_output(stdout, options.max_output_bytes),
        stderr: limit_output(stderr, options.max_output_bytes),
        duration_ms: started.elapsed().as_millis() as u64,
        timed_out,
        cancelled,
    })
}

fn read_stream<R: Read + Send + 'static>(
    mut reader: R,
    max_output_bytes: usize,
) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let keep_limit = max_output_bytes.saturating_add(1);
        let mut buffer = Vec::with_capacity(keep_limit.min(64 * 1024));
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    let room = keep_limit.saturating_sub(buffer.len());
                    if room > 0 {
                        buffer.extend_from_slice(&chunk[..read.min(room)]);
                    }
                    // Continue draining so the child never blocks on a full pipe.
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buffer).into_owned()
    })
}

fn limit_output(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut cut = max;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n... output truncated by Vaulta ...\n");
    }
    text
}

/// Risk level for a command, using the shared classifier.
pub fn command_risk(command: &str) -> Risk {
    risk::classify(command).risk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_commands_run_without_a_shell() {
        match plan("git status", None).unwrap() {
            Invocation::Direct { program, args } => {
                assert_eq!(program, "git");
                assert_eq!(args, vec!["status"]);
            }
            other => panic!("expected direct, got {other:?}"),
        }
    }

    #[test]
    fn pipes_use_a_shell() {
        let invocation = plan("docker ps | grep web", Some(Shell::Bash)).unwrap();
        assert_eq!(invocation.kind(), "shell");
    }

    #[test]
    fn quotes_group_arguments() {
        let words = split_argv(r#"git commit -m "fix: a b""#).unwrap();
        assert_eq!(words, vec!["git", "commit", "-m", "fix: a b"]);
    }

    #[test]
    fn windows_paths_keep_backslashes() {
        let words = split_argv(r#"git add C:\work\app"#).unwrap();
        assert_eq!(words, vec!["git", "add", r"C:\work\app"]);
    }

    #[test]
    fn unterminated_quote_is_rejected() {
        assert!(split_argv("echo \"oops").is_err());
    }

    #[test]
    fn globs_require_a_shell() {
        assert!(needs_shell("ls *.log"));
    }

    #[test]
    fn environment_entries_are_validated() {
        assert_eq!(
            parse_env(&["A=1".to_string()]).unwrap(),
            vec![("A".to_string(), "1".to_string())]
        );
        assert!(parse_env(&["BROKEN".to_string()]).is_err());
    }

    #[test]
    fn direct_execution_captures_output() {
        let invocation = if cfg!(windows) {
            plan("cmd /c echo hello", Some(Shell::Powershell)).unwrap()
        } else {
            plan("echo hello", None).unwrap()
        };
        let result = execute(&invocation, &ExecOptions::default()).unwrap();
        assert!(result.success, "{result:?}");
        assert!(result.stdout.to_lowercase().contains("hello"));
    }

    #[test]
    fn failing_process_reports_exit_code() {
        let invocation = if cfg!(windows) {
            plan("cmd /c exit 3", None).unwrap()
        } else {
            Invocation::Shell {
                command: "exit 3".into(),
                shell: Shell::Sh,
            }
        };
        let result = execute(&invocation, &ExecOptions::default()).unwrap();
        assert!(!result.success);
        assert_eq!(result.exit_code, Some(3));
    }
}
