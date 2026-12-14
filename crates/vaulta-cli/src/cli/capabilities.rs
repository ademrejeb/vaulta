//! Agent-facing capability manifest for Vaulta.
//!
//! Deliberately excludes run/capture/edit/import and other mutating or
//! host-executing commands. Agents can retrieve knowledge; humans decide when
//! a saved command is executed.

use crate::cli::{CliError, CliResult};

pub fn print() -> CliResult<()> {
    let manifest = serde_json::json!({
        "schema_version": 1,
        "name": "vaulta",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Local-first command knowledge base. Search, inspect and reuse saved terminal knowledge, templates, workflows and projects.",
        "safety": {
            "read_only": true,
            "executes_commands": false,
            "mutates_knowledge": false,
            "network": "none",
            "requires": ["a local Vaulta database (created on demand)"],
            "notes": [
                "The capability manifest exposes retrieval and inspection only.",
                "`vaulta run` is intentionally not exposed to agents; execution requires a human decision and risk confirmation.",
                "Captured shell history is never uploaded and is not exposed by these tools."
            ]
        },
        "commands": [
            {
                "name": "doctor",
                "title": "Database and knowledge status",
                "description": "Return counts and health information for the local command knowledge base.",
                "argv": ["--json", "doctor"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "search",
                "title": "Hybrid command search",
                "description": "Search saved commands with exact, FTS, fuzzy and intent-aware layers. Use natural language when exact syntax is forgotten.",
                "argv": ["--json", "search", "{{query}}"],
                "input_schema": {
                    "type": "object",
                    "properties": {"query": {"type": "string", "description": "Natural-language or keyword query."}},
                    "required": ["query"],
                    "additionalProperties": false
                },
                "read_only": true,
                "timeout_seconds": 30,
                "examples": [{"query": "undo last git commit but keep changes"}]
            },
            {
                "name": "advise",
                "title": "Procedural intelligence bundle",
                "description": "Return one compact, deterministic, read-only context bundle for a task: best workflow, reusable commands, templates with missing variables, warnings and suggested next retrieval. Never executes anything.",
                "argv": ["--json", "advise", "{{task}}"],
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "task": {"type": "string", "description": "Natural-language task description."},
                        "project": {"type": "string", "description": "Optional project name to prefer/filter."},
                        "tech": {"type": "string", "description": "Optional technology name to prefer/filter."},
                        "budget": {"type": "integer", "minimum": 1, "description": "Approximate token budget (default 1200)."}
                    },
                    "required": ["task"],
                    "additionalProperties": false
                },
                "read_only": true,
                "timeout_seconds": 30,
                "examples": [{"task": "rebuild docker", "budget": 1200}]
            },
            {
                "name": "show",
                "title": "Show a saved command",
                "description": "Return one command's content, metadata, risk classification, explanation and related items by id or unique prefix.",
                "argv": ["--json", "show", "{{id}}"],
                "input_schema": {
                    "type": "object",
                    "properties": {"id": {"type": "string", "description": "Command id or unique prefix."}},
                    "required": ["id"],
                    "additionalProperties": false
                },
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "list",
                "title": "List saved commands",
                "description": "List saved commands, optionally filtered by project, technology, tag, shell or favorite status.",
                "argv": ["--json", "list"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "recent",
                "title": "Recently used commands",
                "description": "Return commands ordered by recent use.",
                "argv": ["--json", "recent"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "suggest",
                "title": "Project-aware suggestions",
                "description": "Suggest saved commands for the current project context.",
                "argv": ["--json", "suggest"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "stats",
                "title": "Usage statistics",
                "description": "Return command/template/workflow counts and usage statistics.",
                "argv": ["--json", "stats"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "template.list",
                "title": "List command templates",
                "description": "List reusable command templates and their variable metadata.",
                "argv": ["--json", "template", "list"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "workflow.list",
                "title": "List workflows",
                "description": "List multi-step workflows and their status metadata. Execution is not exposed.",
                "argv": ["--json", "workflow", "list"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "project.list",
                "title": "List projects",
                "description": "List known projects and technology context used for command relevance.",
                "argv": ["--json", "project", "list"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            },
            {
                "name": "doctor",
                "title": "Installation diagnostics",
                "description": "Check database integrity, configuration and shell integration without changing anything.",
                "argv": ["--json", "doctor"],
                "input_schema": {"type": "object", "properties": {}, "additionalProperties": false},
                "read_only": true,
                "timeout_seconds": 30,
                "examples": []
            }
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&manifest).map_err(CliError::Json)?
    );
    Ok(())
}
