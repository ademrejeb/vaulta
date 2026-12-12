//! Deterministic command explanations.
//!
//! These are pattern-based explanations for common tools. When Vaulta does not
//! recognise a command it says so instead of inventing meaning.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
    Low,
    Unavailable,
}

impl Confidence {
    pub fn as_str(self) -> &'static str {
        match self {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
            Confidence::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainedPart {
    pub segment: String,
    pub meaning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    pub summary: String,
    pub parts: Vec<ExplainedPart>,
    pub confidence: Confidence,
    pub notes: Vec<String>,
}

impl Explanation {
    fn unknown(command: &str) -> Self {
        let executable = command.split_whitespace().next().unwrap_or(command);
        Self {
            summary: format!("Vaulta cannot confidently explain `{executable}`."),
            parts: Vec::new(),
            confidence: Confidence::Unavailable,
            notes: vec![
                "Only common tools have built-in explanations (docker, git, kubectl, cargo, npm, systemctl, ssh and a few shell utilities).".to_string(),
                "Add your own notes to this command so future-you knows what it does.".to_string(),
            ],
        }
    }

    fn part(mut self, segment: impl Into<String>, meaning: impl Into<String>) -> Self {
        self.parts.push(ExplainedPart {
            segment: segment.into(),
            meaning: meaning.into(),
        });
        self
    }
}

/// Plain-text explanation, used in CLI output and export.
pub fn explain_text(command: &str) -> String {
    let explanation = explain(command);
    let mut out = String::new();
    out.push_str(&explanation.summary);
    out.push('\n');
    for part in &explanation.parts {
        out.push_str(&format!("  {:<28} {}\n", part.segment, part.meaning));
    }
    if explanation.confidence == Confidence::Unavailable {
        for note in &explanation.notes {
            out.push_str(&format!("  note: {note}\n"));
        }
    }
    out
}

pub fn explain(command: &str) -> Explanation {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Explanation {
            summary: "Empty command.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Unavailable,
            notes: Vec::new(),
        };
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let executable = words[0];

    let explanation = match executable.to_ascii_lowercase().as_str() {
        "docker" => explain_docker(trimmed, &words),
        "docker-compose" => explain_compose(&words[1..], trimmed),
        "git" => explain_git(&words[1..], trimmed),
        "kubectl" => explain_kubectl(&words[1..], trimmed),
        "cargo" => explain_cargo(&words[1..], trimmed),
        "npm" | "pnpm" | "yarn" => explain_node(executable, &words[1..], trimmed),
        "systemctl" => explain_systemctl(&words[1..], trimmed),
        "ssh" => explain_ssh(&words[1..], trimmed),
        "pg_dump" | "psql" => explain_postgres(executable, &words[1..], trimmed),
        "find" => explain_find(&words[1..], trimmed),
        "tar" => explain_tar(&words[1..], trimmed),
        "chmod" | "chown" => explain_permissions(executable, &words[1..], trimmed),
        "curl" | "wget" => explain_http(executable, &words[1..], trimmed),
        "get-process" | "get-childitem" | "get-service" | "get-content" | "select-object"
        | "sort-object" | "where-object" | "measure-object" => explain_powershell(trimmed, &words),
        "python" | "python3" => explain_python(&words[1..], trimmed),
        _ if executable.ends_with("manage.py") => explain_python(&words[1..], trimmed),
        _ => Explanation::unknown(trimmed),
    };
    explanation
}

fn has_flag(words: &[&str], flag: &str) -> bool {
    words
        .iter()
        .any(|word| *word == flag || word.starts_with(&format!("{flag}=")))
}

fn sub<'a>(words: &[&'a str], index: usize) -> &'a str {
    words.get(index).copied().unwrap_or("")
}

fn joined(words: &[&str], from: usize) -> String {
    words
        .iter()
        .skip(from)
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

fn explain_docker(_raw: &str, words: &[&str]) -> Explanation {
    let subcommand = sub(words, 1);
    match subcommand {
        "compose" => explain_compose(&words[2..], _raw),
        "ps" | "container" if has_flag(words, "-a") || has_flag(words, "--all") => Explanation {
            summary: "Lists running and stopped Docker containers.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "ps" => Explanation {
            summary: "Lists running Docker containers.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "images" => Explanation {
            summary: "Lists local Docker images with their tags and sizes.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "run" => Explanation {
            summary: "Creates and starts a new container from an image.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Medium,
            notes: vec![
                "Arguments after the image name are the command run inside the container."
                    .to_string(),
            ],
        },
        "exec" => Explanation {
            summary: "Runs a command inside an already running container.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: match words
                .iter()
                .position(|word| *word == "-it" || *word == "-i")
            {
                Some(_) => {
                    vec!["`-i`/`-t` attach an interactive terminal to the container.".to_string()]
                }
                None => Vec::new(),
            },
        },
        "logs" => Explanation {
            summary: "Streams or prints a container's logs.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "-f") || has_flag(words, "--follow") {
                vec!["`-f` follows new log output until you stop it.".to_string()]
            } else {
                Vec::new()
            },
        },
        "build" => Explanation {
            summary: "Builds a Docker image from a Dockerfile.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "system" => Explanation {
            summary: "Manages Docker's own storage and resources.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Medium,
            notes: if joined(words, 1).contains("prune") {
                vec!["`prune` deletes unused data. Review the flags before running.".to_string()]
            } else {
                Vec::new()
            },
        },
        _ => Explanation {
            summary: format!("Runs the Docker subcommand `{subcommand}`."),
            parts: Vec::new(),
            confidence: Confidence::Low,
            notes: Vec::new(),
        },
    }
}

fn explain_compose(words: &[&str], _raw: &str) -> Explanation {
    // `words` starts at the compose subcommand when reached via `docker compose`.
    let offset = if words.first() == Some(&"compose") {
        1
    } else {
        0
    };
    let subcommand = sub(words, offset);
    let compose_file = words
        .iter()
        .position(|word| *word == "-f" || *word == "--file")
        .and_then(|index| words.get(index + 1))
        .copied();
    let mut explanation = match subcommand {
        "up" => Explanation {
            summary: "Creates and starts the services defined in your Compose file.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "down" => Explanation {
            summary: "Stops and removes the Compose services and network.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "-v") {
                vec!["`-v` also deletes named volumes, which removes their data.".to_string()]
            } else {
                Vec::new()
            },
        },
        "build" => Explanation {
            summary: "Builds the images for the Compose services.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "logs" => Explanation {
            summary: "Shows the logs of Compose services.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "ps" => Explanation {
            summary: "Lists the containers managed by Compose.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "exec" | "run" => Explanation {
            summary: "Runs a command inside a Compose service container.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "pull" => Explanation {
            summary: "Pulls the newest images referenced by the Compose file.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        _ => {
            return Explanation {
                summary: format!("Runs the Docker Compose subcommand `{subcommand}`."),
                parts: Vec::new(),
                confidence: Confidence::Low,
                notes: Vec::new(),
            }
        }
    };
    if has_flag(words, "-d") || has_flag(words, "--detach") {
        explanation = explanation.part(
            "-d / --detach",
            "runs in the background and returns the prompt",
        );
    }
    if has_flag(words, "--build") {
        explanation = explanation.part("--build", "rebuilds images before starting containers");
    }
    if has_flag(words, "--remove-orphans") {
        explanation = explanation.part(
            "--remove-orphans",
            "removes containers for services no longer defined",
        );
    }
    if has_flag(words, "--force-recreate") {
        explanation = explanation.part(
            "--force-recreate",
            "recreates containers even if their config is unchanged",
        );
    }
    if has_flag(words, "-f") || has_flag(words, "--follow") {
        explanation = explanation.part("-f / --follow", "streams logs until interrupted");
    }
    if let Some(file) = compose_file {
        explanation = explanation.part("-f", format!("uses the Compose file `{file}`"));
    }
    explanation
}

fn explain_git(words: &[&str], _raw: &str) -> Explanation {
    let subcommand = sub(words, 0);
    match subcommand {
        "reset" => {
            let mode = if has_flag(words, "--soft") {
                ("--soft", "moves HEAD but keeps changes staged")
            } else if has_flag(words, "--hard") {
                ("--hard", "moves HEAD and discards working-tree changes")
            } else if has_flag(words, "--mixed") {
                ("--mixed", "moves HEAD and unstages changes")
            } else {
                ("", "defaults to --mixed when no mode is given")
            };
            let mut explanation = Explanation {
                summary: "Moves the current branch pointer to another commit.".to_string(),
                parts: Vec::new(),
                confidence: Confidence::High,
                notes: Vec::new(),
            };
            if !mode.0.is_empty() {
                explanation = explanation.part(mode.0, mode.1);
            } else {
                explanation.notes.push(mode.1.to_string());
            }
            let target = words.iter().skip(1).find(|word| !word.starts_with('-'));
            if let Some(target) = target {
                explanation = explanation.part(*target, "the commit the branch is reset to");
            }
            explanation
        }
        "log" => {
            let mut explanation = Explanation {
                summary: "Shows commit history, newest first.".to_string(),
                parts: Vec::new(),
                confidence: Confidence::High,
                notes: Vec::new(),
            };
            if has_flag(words, "--oneline") {
                explanation = explanation.part("--oneline", "one compact line per commit");
            }
            if has_flag(words, "--graph") {
                explanation = explanation.part("--graph", "draws the branch/merge graph");
            }
            if has_flag(words, "--decorate") {
                explanation = explanation.part("--decorate", "shows branch, tag and remote labels");
            }
            if has_flag(words, "--all") {
                explanation =
                    explanation.part("--all", "includes every ref, not just the current branch");
            }
            explanation
        }
        "status" => Explanation {
            summary: "Shows which files changed, are staged, or are untracked.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "diff" => Explanation {
            summary: "Shows line changes between commits, the index and the working tree."
                .to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "--staged") || has_flag(words, "--cached") {
                vec!["`--staged` compares the index to the last commit.".to_string()]
            } else {
                Vec::new()
            },
        },
        "commit" => Explanation {
            summary: "Records staged changes as a new commit.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "-m") || has_flag(words, "--message") {
                vec!["`-m` supplies the commit message inline.".to_string()]
            } else {
                Vec::new()
            },
        },
        "push" => Explanation {
            summary: "Uploads local commits to a remote repository.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "--force") || has_flag(words, "-f") {
                vec!["`--force` can overwrite remote history.".to_string()]
            } else if has_flag(words, "--force-with-lease") {
                vec!["`--force-with-lease` overwrites the remote only if it still matches your last fetch.".to_string()]
            } else {
                Vec::new()
            },
        },
        "clean" => Explanation {
            summary: "Deletes untracked files from the working tree.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: vec!["`-f` is required by Git before it deletes anything.".to_string()],
        },
        "stash" => Explanation {
            summary: "Saves local changes aside so you can switch context.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "rebase" => Explanation {
            summary: "Replays commits on top of another base commit.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Medium,
            notes: Vec::new(),
        },
        "switch" | "checkout" => Explanation {
            summary: "Switches branches or restores files from a commit.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        other => Explanation {
            summary: format!("Runs the Git subcommand `{other}`."),
            parts: Vec::new(),
            confidence: Confidence::Low,
            notes: Vec::new(),
        },
    }
}

fn explain_kubectl(words: &[&str], _raw: &str) -> Explanation {
    let verb = sub(words, 0);
    let resource = sub(words, 1);
    let all_namespaces = has_flag(words, "-A") || has_flag(words, "--all-namespaces");
    let mut explanation = match verb {
        "get" => Explanation {
            summary: format!("Lists Kubernetes `{resource}` objects."),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "describe" => Explanation {
            summary: format!("Shows detailed events and configuration for `{resource}`."),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "logs" => Explanation {
            summary: "Prints the logs of a pod or container.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "apply" => Explanation {
            summary: "Creates or updates cluster resources from manifests.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "delete" => Explanation {
            summary: format!("Deletes Kubernetes `{resource}` objects."),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        other => Explanation {
            summary: format!("Runs the kubectl verb `{other}`."),
            parts: Vec::new(),
            confidence: Confidence::Low,
            notes: Vec::new(),
        },
    };
    if all_namespaces {
        explanation = explanation.part("-A", "queries every namespace, not just the current one");
    }
    if has_flag(words, "-o") {
        if let Some(format) = words
            .iter()
            .position(|word| *word == "-o")
            .and_then(|index| words.get(index + 1))
        {
            explanation = explanation.part("-o", format!("prints output as `{format}`"));
        }
    }
    explanation
}

fn explain_cargo(words: &[&str], _raw: &str) -> Explanation {
    let subcommand = sub(words, 0);
    let mut explanation = match subcommand {
        "build" | "b" => Explanation {
            summary: "Compiles the current crate and its dependencies.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "run" => Explanation {
            summary: "Builds and then runs the current binary crate.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "test" => Explanation {
            summary: "Builds and runs the crate's tests.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "check" => Explanation {
            summary: "Type-checks the crate without producing binaries.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "watch" => Explanation {
            summary: "Re-runs a Cargo command whenever the source changes.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "-x") || has_flag(words, "--exec") {
                vec!["`-x` names the Cargo command to repeat.".to_string()]
            } else {
                Vec::new()
            },
        },
        "clippy" => Explanation {
            summary: "Runs the Clippy linter over the crate.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "fmt" => Explanation {
            summary: "Formats Rust source files with rustfmt.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "install" => Explanation {
            summary: "Builds and installs a binary crate into the Cargo bin directory.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        other => Explanation {
            summary: format!("Runs the Cargo subcommand `{other}`."),
            parts: Vec::new(),
            confidence: Confidence::Low,
            notes: Vec::new(),
        },
    };
    if has_flag(words, "--release") {
        explanation = explanation.part("--release", "uses optimized release settings");
    }
    explanation
}

fn explain_node(executable: &str, words: &[&str], _raw: &str) -> Explanation {
    let subcommand = sub(words, 0);
    let mut explanation = match subcommand {
        "install" | "i" | "add" => Explanation {
            summary: "Installs the project's dependencies into node_modules.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "ci" => Explanation {
            summary: "Installs dependencies exactly as locked, for reproducible builds."
                .to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "run" => Explanation {
            summary: format!("Runs a script defined in package.json via {executable}."),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "test" => Explanation {
            summary: "Runs the project's test script.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        "build" => Explanation {
            summary: "Runs the project's build step.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        },
        other => Explanation {
            summary: format!("Runs the {executable} subcommand `{other}`."),
            parts: Vec::new(),
            confidence: Confidence::Low,
            notes: Vec::new(),
        },
    };
    if has_flag(words, "-g") || has_flag(words, "--global") {
        explanation = explanation.part("-g", "installs the package globally instead of locally");
    }
    if has_flag(words, "--save-dev") || has_flag(words, "-D") {
        explanation = explanation.part(
            "--save-dev",
            "records the package as a development dependency",
        );
    }
    explanation
}

fn explain_systemctl(words: &[&str], _raw: &str) -> Explanation {
    let verb = sub(words, 0);
    let unit = sub(words, 1);
    let summary = match verb {
        "status" => format!("Shows whether `{unit}` is running and its recent log lines."),
        "start" => format!("Starts the `{unit}` service now."),
        "stop" => format!("Stops the `{unit}` service now."),
        "restart" => format!("Restarts the `{unit}` service."),
        "enable" => format!("Makes `{unit}` start automatically at boot."),
        "disable" => format!("Stops `{unit}` from starting automatically at boot."),
        other => format!("Runs the systemctl verb `{other}`."),
    };
    Explanation {
        summary,
        parts: Vec::new(),
        confidence: if verb.is_empty() {
            Confidence::Low
        } else {
            Confidence::High
        },
        notes: Vec::new(),
    }
}

fn explain_ssh(words: &[&str], _raw: &str) -> Explanation {
    let target = words.iter().find(|word| !word.starts_with('-')).copied();
    let summary = match target {
        Some(target) => format!("Opens an SSH session to `{target}`."),
        None => "Opens an SSH session.".to_string(),
    };
    let mut explanation = Explanation {
        summary,
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: Vec::new(),
    };
    if has_flag(words, "-p") {
        if let Some(port) = words
            .iter()
            .position(|word| *word == "-p")
            .and_then(|index| words.get(index + 1))
        {
            explanation = explanation.part("-p", format!("connects to port {port}"));
        }
    }
    if has_flag(words, "-i") {
        explanation = explanation.part("-i", "uses a specific private key file");
    }
    if has_flag(words, "-L") || has_flag(words, "-R") {
        explanation = explanation.part("-L / -R", "forwards a local or remote port");
    }
    explanation
}

fn explain_postgres(executable: &str, words: &[&str], _raw: &str) -> Explanation {
    match executable {
        "pg_dump" => Explanation {
            summary: "Exports a PostgreSQL database to a SQL script.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: vec![
                "Redirecting `>` writes the dump into a file; without it the SQL is printed."
                    .to_string(),
            ],
        },
        _ => Explanation {
            summary: "Opens a PostgreSQL interactive session or runs a SQL statement.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: if has_flag(words, "-c") || has_flag(words, "--command") {
                vec!["`-c` executes one SQL command and exits.".to_string()]
            } else {
                Vec::new()
            },
        },
    }
}

fn explain_find(words: &[&str], _raw: &str) -> Explanation {
    let mut explanation = Explanation {
        summary: "Walks a directory tree and prints matching paths.".to_string(),
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: Vec::new(),
    };
    if let Some(first) = words.first() {
        if !first.starts_with('-') {
            explanation = explanation.part(*first, "the directory tree to search");
        }
    }
    if has_flag(words, "-name") || has_flag(words, "-iname") {
        explanation = explanation.part(
            "-name / -iname",
            "matches the file name, case-sensitively or not",
        );
    }
    if has_flag(words, "-type") {
        explanation = explanation.part(
            "-type",
            "filters by entry type: f for files, d for directories",
        );
    }
    if has_flag(words, "-delete") {
        explanation = explanation.part("-delete", "deletes every matched path");
        explanation
            .notes
            .push("This command deletes files.".to_string());
    }
    if has_flag(words, "-exec") {
        explanation = explanation.part("-exec", "runs a command for each match");
    }
    explanation
}

fn explain_tar(words: &[&str], _raw: &str) -> Explanation {
    let flags = words.first().copied().unwrap_or("");
    let mut explanation = Explanation {
        summary: if flags.contains('x') {
            "Extracts files from a tar archive.".to_string()
        } else if flags.contains('c') {
            "Creates a tar archive.".to_string()
        } else {
            "Lists or manipulates a tar archive.".to_string()
        },
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: Vec::new(),
    };
    if flags.contains('z') {
        explanation = explanation.part("z", "gzip compression");
    }
    if flags.contains('v') {
        explanation = explanation.part("v", "prints every file it processes");
    }
    if flags.contains('f') {
        explanation = explanation.part("f", "the next argument is the archive file");
    }
    explanation
}

fn explain_permissions(executable: &str, words: &[&str], _raw: &str) -> Explanation {
    Explanation {
        summary: if executable == "chmod" {
            "Changes file permission bits.".to_string()
        } else {
            "Changes file ownership.".to_string()
        },
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: if words
            .iter()
            .any(|word| word.contains('R') || *word == "-R" || *word == "--recursive")
        {
            vec!["Recursive mode applies this to every file below the target.".to_string()]
        } else {
            Vec::new()
        },
    }
}

fn explain_http(executable: &str, words: &[&str], _raw: &str) -> Explanation {
    let url = words.iter().find(|word| word.starts_with("http")).copied();
    let mut explanation = Explanation {
        summary: match url {
            Some(url) => format!("Transfers `{url}` over HTTP with {executable}."),
            None => format!("Transfers data over HTTP with {executable}."),
        },
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: Vec::new(),
    };
    if has_flag(words, "-o") || has_flag(words, "-O") {
        explanation = explanation.part("-o / -O", "writes the response to a file");
    }
    if has_flag(words, "-L") {
        explanation = explanation.part("-L", "follows HTTP redirects");
    }
    if has_flag(words, "-X") {
        explanation = explanation.part("-X", "uses a non-GET HTTP method");
    }
    if has_flag(words, "-H") {
        explanation = explanation.part("-H", "adds a request header");
    }
    explanation
}

fn explain_powershell(command: &str, words: &[&str]) -> Explanation {
    let mut explanation = Explanation {
        summary: "Runs PowerShell cmdlets, optionally chained with a pipeline.".to_string(),
        parts: Vec::new(),
        confidence: Confidence::High,
        notes: Vec::new(),
    };
    if words
        .iter()
        .any(|word| word.eq_ignore_ascii_case("get-process"))
    {
        explanation = explanation.part("Get-Process", "lists running Windows processes");
    }
    if words
        .iter()
        .any(|word| word.eq_ignore_ascii_case("sort-object"))
    {
        explanation = explanation.part("Sort-Object", "orders the pipeline by the named property");
    }
    if words
        .iter()
        .any(|word| word.eq_ignore_ascii_case("select-object"))
    {
        explanation = explanation.part(
            "Select-Object",
            "keeps or transforms selected properties/rows",
        );
    }
    if words
        .iter()
        .any(|word| word.eq_ignore_ascii_case("where-object"))
    {
        explanation = explanation.part("Where-Object", "filters pipeline objects by a condition");
    }
    if words
        .iter()
        .any(|word| word.eq_ignore_ascii_case("measure-object"))
    {
        explanation = explanation.part("Measure-Object", "computes counts, sums or averages");
    }
    if command.contains("|") {
        explanation
            .notes
            .push("Each `|` passes objects (not just text) to the next cmdlet.".to_string());
    }
    explanation
}

fn explain_python(words: &[&str], _raw: &str) -> Explanation {
    let joined = words.join(" ");
    if joined.contains("runserver") {
        Explanation {
            summary: "Starts Django's development web server.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: vec![
                "The development server is for local work only; do not expose it publicly."
                    .to_string(),
            ],
        }
    } else if joined.contains("migrate") {
        Explanation {
            summary: "Applies pending Django database migrations.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::High,
            notes: Vec::new(),
        }
    } else if joined.contains("pytest") || joined.contains(" manage.py test") {
        Explanation {
            summary: "Runs the Python test suite.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Medium,
            notes: Vec::new(),
        }
    } else if joined.contains("-m ") {
        Explanation {
            summary: "Runs a Python module as a script.".to_string(),
            parts: Vec::new(),
            confidence: Confidence::Medium,
            notes: Vec::new(),
        }
    } else {
        Explanation::unknown(_raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_git_reset_soft() {
        let explanation = explain("git reset --soft HEAD~1");
        assert_eq!(explanation.confidence, Confidence::High);
        assert!(explanation.summary.contains("branch pointer"));
        assert!(explanation
            .parts
            .iter()
            .any(|part| part.segment == "--soft"));
    }

    #[test]
    fn explains_compose_flags() {
        let explanation = explain("docker compose up -d --build");
        assert!(explanation.summary.contains("Compose"));
        assert!(explanation
            .parts
            .iter()
            .any(|part| part.meaning.contains("background")));
        assert!(explanation
            .parts
            .iter()
            .any(|part| part.meaning.contains("rebuilds")));
    }

    #[test]
    fn explains_kubectl_all_namespaces() {
        let explanation = explain("kubectl get pods -A");
        assert!(explanation.summary.contains("Kubernetes"));
        assert!(explanation.parts.iter().any(|part| part.segment == "-A"));
    }

    #[test]
    fn unsupported_commands_are_honest() {
        let explanation = explain("mytool --frobnicate");
        assert_eq!(explanation.confidence, Confidence::Unavailable);
        assert!(explanation.summary.contains("cannot"));
    }

    #[test]
    fn powershell_explanation_reads_pipeline() {
        let explanation =
            explain("Get-Process | Sort-Object CPU -Descending | Select-Object -First 10");
        assert_eq!(explanation.confidence, Confidence::High);
        assert!(explanation
            .parts
            .iter()
            .any(|part| part.segment == "Sort-Object"));
    }
}
