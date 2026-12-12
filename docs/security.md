# Security and privacy

Vaulta stores commands that can modify or destroy systems. The design assumes that a command database is sensitive and that the user — not the tool — decides when something runs.

## Trust boundaries

- **Local database**: single-user SQLite file. Filesystem permissions of the data directory are the access control.
- **Shell profiles**: Vaulta edits only its marked block, with a backup before every change.
- **Shell spool**: base64 records written by hooks; read and deleted by Vaulta.
- **Archives**: JSON or authenticated encryption; import validates before merging.
- **Sync directory**: provider sees ciphertext only; passphrase never leaves the device.
- **Child processes**: run with the user's privileges, from the recorded cwd, after explicit confirmation. Vaulta is not a sandbox.

## Execution policy

Risk levels are computed by ordered rules in `vaulta-core/src/risk.rs`, each contributing a human-readable reason:

| level | examples | confirmation |
|---|---|---|
| informational | `git status`, `docker ps`, `Get-Process` | normal prompt (configurable) |
| normal | `cargo build`, `docker compose up -d` | normal prompt (configurable) |
| elevated | `sudo …`, `systemctl restart`, `git push --force`, `chmod` | always |
| destructive | `rm -rf`, `git reset --hard`, `docker system prune`, `DROP DATABASE`, `curl … \| bash`, `find -delete` | always |
| unknown | nested shell payloads, `eval`, unrecognized tools | always |

Rules are conservative: an unrecognised tool is "unknown", not "normal". `--yes` cannot approve elevated/destructive/unknown commands or workflow steps; that requires `--force`, or an interactive confirmation. The TUI asks per risky workflow step and sends the answer to the worker thread.

Execution planning:

- commands without shell syntax run as **direct argv** (program + quoted arguments), no interpolation;
- commands containing `| & ; < > $ \` * ? ( )` or newlines are identified as **shell** invocations and run through the configured shell;
- templates rendered for a shell quote every value with the target shell's rules, so values remain data.

No path executes on startup, search, capture ingestion or import. There is no daemon.

## Secret redaction

Applied before capture storage (configurable with `capture.redact_secrets`). Built-in rules:

- private key blocks (PEM/OpenSSH);
- connection-string credentials (`postgres://user:password@…`, MySQL, MongoDB, Redis, AMQP);
- `Authorization: Bearer/Basic/Token …`;
- `*PASSWORD*`, `*SECRET*`, `*TOKEN*`, `*API_KEY*`, `*ACCESS_KEY*`, `*PRIVATE_KEY*`, `*CLIENT_SECRET*` assignments;
- credential flags (`--password`, `--token`, `--api-key`, `--client-secret`, …);
- AWS access/secret keys, GitHub tokens/PATs, Slack tokens, Stripe live keys, Google API keys, JWTs, npm tokens, OpenAI-style keys;
- high-entropy base64-ish tokens (length ≥ 40, mixed classes, entropy ≥ 3.6), excluding hex digests/git SHAs.

Custom patterns can be supplied through `Redactor::with_custom_patterns`; invalid patterns are rejected. Redaction is deliberately described as best effort: false negatives are possible, and false positives can remove legitimate values from captured history. Captures are never promoted automatically, which gives the user a review gate.

Redaction never runs on saved commands, templates or workflows: those are the user's explicit knowledge base. It runs on shell-captured data.

## Encryption

Encrypted exports/sync snapshots use a versioned envelope:

```text
VAULTA-ENC-1
{"version":1,"kdf":{"id":"argon2id","m_cost":19456,"t_cost":2,"p_cost":1,"salt":"…"},
 "cipher":"xchacha20poly1305","nonce":"…","ciphertext":"…"}
```

- **KDF**: Argon2id, 19 MiB memory, 2 passes, 1 lane (OWASP minimum), 16-byte random salt.
- **AEAD**: XChaCha20-Poly1305, 24-byte random nonce per message, 32-byte key.
- **AAD**: `VAULTA-ENC-1|v1|argon2id|xchacha20poly1305`, so the header cannot be swapped for a different format.
- **Validation**: magic, format version, cipher/KDF names, nonce length, salt length, and KDF cost bounds (prevents hostile memory/CPU exhaustion).
- Wrong passphrase and tampering both fail authentication; wrong passphrase is reported distinctly.
- Keys live only in memory; they are zeroed after use. Passphrases are never logged, stored or included in archives. Temporary files are not used for plaintext crypto material.
- There is no recovery. A lost passphrase means a lost archive.

The crypto implementation is exercised by tests for round-trip, wrong passphrase, tampering, nonce uniqueness, header leakage and absurd KDF parameters. This is standard-library-level composition of reviewed RustCrypto crates, not custom cryptography.

## Sync

- Every payload is encrypted locally before `SyncProvider::put`.
- Each device writes its own snapshot keyed by a random device id stored in settings.
- Pull merges other devices' snapshots; conflicts are reported, local wins on equal timestamps.
- Deletions use tombstones with timestamps; a tombstone never deletes newer local work.
- The filesystem provider rejects path traversal and non-portable key characters.
- No Vaulta-operated service exists, and nothing is sent anywhere automatically.

## Data at rest

- Database: WAL mode, foreign keys on. File permissions come from the OS directory. Full-disk encryption is recommended and outside Vaulta's scope.
- Backups (`vaulta backup`, pre-migration copies) contain plaintext commands; store them accordingly.
- Logs (`VAULTA_LOG`) go to stderr, never to a hidden telemetry endpoint.

## Non-goals / limits

- Vaulta does not sandbox commands, filter network access or enforce least privilege.
- Automatic redaction cannot prove a string is not a secret.
- Clipboard contents are visible to other desktop applications.
- Shell integration is code in your profile; review `--print` output before installing if your threat model requires it.
- No security audit has certified this project; review the code and the tests.

## Reporting

If you find a vulnerability, open a private security advisory (or contact the maintainers listed in the repository) rather than a public issue. Include a reproduction and the affected version (`vaulta --version`).
