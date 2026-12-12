//! Intent lexicon.
//!
//! This is a deterministic phrase-to-command map, not an embedding model. It
//! lets `vaulta search "undo last commit but keep changes"` find
//! `git reset --soft HEAD~1` using wording that does not appear in the saved
//! command. Every matched intent is reported, so ranking stays explainable.

#[derive(Debug, Clone)]
pub struct IntentSignal {
    pub label: &'static str,
    pub weight: f64,
    /// Alternative keyword sets. A candidate scores against the best one.
    pub keywords: Vec<Vec<String>>,
}

struct Rule {
    label: &'static str,
    phrases: &'static [&'static str],
    keywords: &'static [&'static [&'static str]],
    weight: f64,
}

const RULES: &[Rule] = &[
    Rule {
        label: "undo a commit but keep changes",
        phrases: &[
            "undo last commit",
            "undo commit",
            "uncommit",
            "keep changes",
        ],
        keywords: &[&["git", "reset", "--soft"]],
        weight: 4.5,
    },
    Rule {
        label: "rebuild container images",
        phrases: &[
            "rebuild containers",
            "rebuild docker",
            "rebuild services",
            "rebuild images",
        ],
        keywords: &[
            &["docker", "compose", "up", "--build"],
            &["docker", "build"],
        ],
        weight: 4.0,
    },
    Rule {
        label: "list running containers",
        phrases: &["list containers", "running containers", "show containers"],
        keywords: &[&["docker", "ps"]],
        weight: 3.5,
    },
    Rule {
        label: "container logs",
        phrases: &["container logs", "docker logs", "view logs", "tail logs"],
        keywords: &[&["docker", "logs"], &["docker", "compose", "logs"]],
        weight: 3.5,
    },
    Rule {
        label: "find resource-heavy processes",
        phrases: &[
            "too much memory",
            "high cpu",
            "heavy processes",
            "top processes",
            "using too much",
        ],
        keywords: &[&["ps"], &["top"], &["get-process", "sort-object"]],
        weight: 3.5,
    },
    Rule {
        label: "check occupied ports",
        phrases: &[
            "occupied ports",
            "which ports",
            "open ports",
            "port is in use",
            "ports in use",
        ],
        keywords: &[
            &["netstat"],
            &["ss", "-tulpn"],
            &["lsof", "-i"],
            &["get-netstat"],
        ],
        weight: 4.0,
    },
    Rule {
        label: "start a Django development server",
        phrases: &[
            "django server",
            "django development",
            "start django",
            "run django",
        ],
        keywords: &[&["manage.py", "runserver"]],
        weight: 4.5,
    },
    Rule {
        label: "back up a PostgreSQL database",
        phrases: &[
            "backup postgres",
            "back up postgres",
            "postgres backup",
            "dump database",
            "backup database",
        ],
        keywords: &[&["pg_dump"], &["mysqldump"], &["mongodump"]],
        weight: 4.5,
    },
    Rule {
        label: "restore a PostgreSQL database",
        phrases: &["restore postgres", "restore database", "import dump"],
        keywords: &[&["pg_restore"], &["psql", "-f"], &["mysql"]],
        weight: 4.0,
    },
    Rule {
        label: "inspect git history",
        phrases: &[
            "git history",
            "commit history",
            "show commits",
            "log of commits",
        ],
        keywords: &[&["git", "log"]],
        weight: 3.5,
    },
    Rule {
        label: "check repository status",
        phrases: &["git status", "changed files", "what changed"],
        keywords: &[&["git", "status"], &["git", "diff"]],
        weight: 3.0,
    },
    Rule {
        label: "switch branches",
        phrases: &["switch branch", "change branch", "checkout branch"],
        keywords: &[&["git", "switch"], &["git", "checkout"]],
        weight: 3.0,
    },
    Rule {
        label: "install dependencies",
        phrases: &[
            "install dependencies",
            "install packages",
            "add dependencies",
        ],
        keywords: &[
            &["npm", "install"],
            &["pip", "install"],
            &["cargo", "add"],
            &["pnpm", "install"],
        ],
        weight: 3.5,
    },
    Rule {
        label: "run the test suite",
        phrases: &["run tests", "test suite", "run the tests"],
        keywords: &[
            &["cargo", "test"],
            &["npm", "test"],
            &["pytest"],
            &["go", "test"],
        ],
        weight: 3.5,
    },
    Rule {
        label: "apply database migrations",
        phrases: &["run migrations", "apply migrations", "migrate database"],
        keywords: &[
            &["migrate"],
            &["alembic", "upgrade"],
            &["prisma", "migrate"],
        ],
        weight: 3.5,
    },
    Rule {
        label: "delete Docker build cache and unused data",
        phrases: &[
            "clean docker",
            "docker cleanup",
            "free docker space",
            "prune docker",
        ],
        keywords: &[&["docker", "system", "prune"]],
        weight: 4.0,
    },
    Rule {
        label: "stop and remove Compose services",
        phrases: &[
            "stop containers",
            "stop compose",
            "shut down containers",
            "stop docker",
        ],
        keywords: &[&["docker", "compose", "down"]],
        weight: 3.5,
    },
    Rule {
        label: "list Kubernetes pods",
        phrases: &["list pods", "get pods", "show pods", "kubernetes pods"],
        keywords: &[&["kubectl", "get", "pods"]],
        weight: 4.0,
    },
    Rule {
        label: "read pod logs",
        phrases: &["pod logs", "kubernetes logs"],
        keywords: &[&["kubectl", "logs"]],
        weight: 3.5,
    },
    Rule {
        label: "scale a deployment",
        phrases: &["scale deployment", "scale pods", "increase replicas"],
        keywords: &[&["kubectl", "scale"]],
        weight: 4.0,
    },
    Rule {
        label: "restart a system service",
        phrases: &["restart service", "restart nginx", "restart daemon"],
        keywords: &[&["systemctl", "restart"], &["service", "restart"]],
        weight: 4.0,
    },
    Rule {
        label: "read system logs",
        phrases: &["system logs", "journal logs", "read logs"],
        keywords: &[&["journalctl"]],
        weight: 3.5,
    },
    Rule {
        label: "check disk usage",
        phrases: &["disk space", "disk usage", "how much space", "free space"],
        keywords: &[&["df", "-h"], &["du", "-sh"], &["get-psdrive"]],
        weight: 3.5,
    },
    Rule {
        label: "check memory usage",
        phrases: &["memory usage", "free memory", "ram usage"],
        keywords: &[&["free", "-h"], &["vmstat"], &["get-ciminstance"]],
        weight: 3.5,
    },
    Rule {
        label: "connect to a server over SSH",
        phrases: &["ssh into", "connect to server", "remote shell", "ssh to"],
        keywords: &[&["ssh"]],
        weight: 3.5,
    },
    Rule {
        label: "search file contents",
        phrases: &["search text", "find text", "search in files", "grep for"],
        keywords: &[&["rg"], &["grep"], &["select-string"]],
        weight: 3.0,
    },
    Rule {
        label: "pretty-print JSON",
        phrases: &["pretty json", "format json", "read json"],
        keywords: &[&["jq"]],
        weight: 3.0,
    },
    Rule {
        label: "extract a compressed archive",
        phrases: &["extract archive", "unzip file", "untar", "extract tar"],
        keywords: &[&["tar", "-x"], &["unzip"]],
        weight: 3.5,
    },
    Rule {
        label: "copy files between machines",
        phrases: &["copy files", "sync files", "upload files", "transfer files"],
        keywords: &[&["rsync"], &["scp"], &["robocopy"]],
        weight: 3.0,
    },
    Rule {
        label: "make a script executable",
        phrases: &[
            "make executable",
            "chmod executable",
            "executable permission",
        ],
        keywords: &[&["chmod", "+x"]],
        weight: 3.0,
    },
    Rule {
        label: "kill a process",
        phrases: &["kill process", "stop process", "terminate process"],
        keywords: &[&["kill"], &["pkill"], &["stop-process"]],
        weight: 3.5,
    },
    Rule {
        label: "run a Rust project",
        phrases: &["run rust", "rust dev server", "watch rust"],
        keywords: &[&["cargo", "run"], &["cargo", "watch"]],
        weight: 3.5,
    },
    Rule {
        label: "build the project",
        phrases: &["build project", "compile project", "make build"],
        keywords: &[
            &["cargo", "build"],
            &["npm", "run", "build"],
            &["docker", "build"],
        ],
        weight: 3.0,
    },
];

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_')
        .filter(|word| !word.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn word_matches(query_word: &str, phrase_word: &str) -> bool {
    query_word == phrase_word
        || query_word.starts_with(phrase_word)
        || (phrase_word.starts_with(query_word) && query_word.len() >= 4)
}

fn phrase_matches(query_words: &[String], phrase: &str) -> bool {
    let phrase_words = tokenize(phrase);
    if phrase_words.is_empty() {
        return false;
    }
    phrase_words.iter().all(|phrase_word| {
        query_words
            .iter()
            .any(|word| word_matches(word, phrase_word))
    })
}

/// Signals for every rule whose phrase appears in the query.
pub fn signals(query: &str) -> Vec<IntentSignal> {
    let query_words = tokenize(query);
    if query_words.is_empty() {
        return Vec::new();
    }
    RULES
        .iter()
        .filter(|rule| {
            rule.phrases
                .iter()
                .any(|phrase| phrase_matches(&query_words, phrase))
        })
        .map(|rule| IntentSignal {
            label: rule.label,
            weight: rule.weight,
            keywords: rule
                .keywords
                .iter()
                .map(|set| set.iter().map(|word| word.to_lowercase()).collect())
                .collect(),
        })
        .collect()
}

/// Score one candidate against one intent in `0.0..=weight`.
pub fn score(signal: &IntentSignal, candidate_lower: &str) -> f64 {
    let mut best: f64 = 0.0;
    for keywords in &signal.keywords {
        if keywords.is_empty() {
            continue;
        }
        let matched = keywords
            .iter()
            .filter(|keyword| candidate_lower.contains(keyword.as_str()))
            .count();
        let coverage = matched as f64 / keywords.len() as f64;
        if coverage > 0.0 {
            best = best.max(coverage.powf(1.2) * signal.weight);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_commit_intent_is_understood() {
        let signals = signals("undo last git commit but keep changes");
        assert!(signals
            .iter()
            .any(|signal| signal.label == "undo a commit but keep changes"));
        let signal = signals
            .iter()
            .find(|signal| signal.label == "undo a commit but keep changes")
            .unwrap();
        assert!(score(signal, "git reset --soft head~1") > 4.0);
        assert!(score(signal, "kubectl get pods") == 0.0);
    }

    #[test]
    fn docker_rebuild_intent_matches_compose_up() {
        let signals = signals("rebuild docker containers");
        assert!(signals
            .iter()
            .any(|signal| signal.label == "rebuild container images"));
    }

    #[test]
    fn plain_queries_produce_no_intent_noise() {
        assert!(signals("frobnicate the widget").is_empty());
    }

    #[test]
    fn ports_intent_finds_netstat() {
        let signals = signals("check which ports are occupied");
        let signal = signals
            .iter()
            .find(|signal| signal.label == "check occupied ports")
            .expect("ports intent");
        assert!(score(signal, "netstat -ano | findstr :8080") > 3.0);
    }

    #[test]
    fn django_intent_works() {
        let signals = signals("start my django development server");
        assert_eq!(signals.len(), 1);
        assert!(score(&signals[0], "python manage.py runserver 0.0.0.0:8000") > 4.0);
    }
}
