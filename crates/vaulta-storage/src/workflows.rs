//! Workflow repository, including persisted run history.

use std::collections::HashMap;

use rusqlite::{params, Connection, Row};

use vaulta_core::errors::VaultaError;
use vaulta_core::models::{RunStatus, Workflow, WorkflowRun, WorkflowRunStep, WorkflowStep};

use crate::util::{optional_stamp, parse_time, stamp, StoreResult};

const WORKFLOW_COLUMNS: &str = "id, name, description, continue_on_error, created_at, updated_at, \
     last_run_at, last_status";

const RUN_COLUMNS: &str = "id, workflow_id, workflow_name, started_at, finished_at, status";

fn workflow_from_row(row: &Row<'_>) -> rusqlite::Result<Workflow> {
    let status: Option<String> = row.get("last_status")?;
    Ok(Workflow {
        id: row.get("id")?,
        name: row.get("name")?,
        description: row.get("description")?,
        continue_on_error: row.get::<_, i64>("continue_on_error")? != 0,
        created_at: parse_time(&row.get::<_, String>("created_at")?),
        updated_at: parse_time(&row.get::<_, String>("updated_at")?),
        last_run_at: row
            .get::<_, Option<String>>("last_run_at")?
            .map(|value| parse_time(&value)),
        last_status: status.and_then(|value| value.parse().ok()),
        steps: Vec::new(),
    })
}

fn step_from_row(row: &Row<'_>) -> rusqlite::Result<WorkflowStep> {
    let env: String = row.get("env")?;
    Ok(WorkflowStep {
        id: row.get("id")?,
        position: row.get("position")?,
        name: row.get("name")?,
        command: row.get("command")?,
        template_id: row.get("template_id")?,
        description: row.get("description")?,
        cwd: row.get("cwd")?,
        env: serde_json::from_str(&env).unwrap_or_default(),
        confirm: row.get::<_, i64>("confirm")? != 0,
        continue_on_error: row
            .get::<_, Option<i64>>("continue_on_error")?
            .map(|v| v != 0),
        risk: vaulta_core::execution::command_risk(&row.get::<_, String>("command")?),
    })
}

fn run_from_row(row: &Row<'_>) -> rusqlite::Result<WorkflowRun> {
    let status: String = row.get("status")?;
    Ok(WorkflowRun {
        id: row.get("id")?,
        workflow_id: row.get("workflow_id")?,
        workflow_name: row.get("workflow_name")?,
        started_at: parse_time(&row.get::<_, String>("started_at")?),
        finished_at: row
            .get::<_, Option<String>>("finished_at")?
            .map(|value| parse_time(&value)),
        status: status.parse().unwrap_or(RunStatus::Pending),
        steps: Vec::new(),
    })
}

fn run_step_from_row(row: &Row<'_>) -> rusqlite::Result<WorkflowRunStep> {
    let status: String = row.get("status")?;
    Ok(WorkflowRunStep {
        id: row.get("id")?,
        run_id: row.get("run_id")?,
        step_id: row.get("step_id")?,
        position: row.get("position")?,
        name: row.get("name")?,
        command: row.get("command")?,
        status: status.parse().unwrap_or(RunStatus::Pending),
        exit_code: row.get("exit_code")?,
        stdout: row.get("stdout")?,
        stderr: row.get("stderr")?,
        started_at: row
            .get::<_, Option<String>>("started_at")?
            .map(|value| parse_time(&value)),
        finished_at: row
            .get::<_, Option<String>>("finished_at")?
            .map(|value| parse_time(&value)),
    })
}

fn write_steps(
    conn: &Connection,
    workflow_id: &str,
    steps: &[WorkflowStep],
) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM workflow_steps WHERE workflow_id = ?1",
        params![workflow_id],
    )?;
    for (index, step) in steps.iter().enumerate() {
        let env = serde_json::to_string(&step.env).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "INSERT INTO workflow_steps (id, workflow_id, position, name, command, template_id, \
             description, cwd, env, confirm, continue_on_error) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                step.id,
                workflow_id,
                index as i64,
                step.name,
                step.command,
                step.template_id,
                step.description,
                step.cwd,
                env,
                step.confirm as i64,
                step.continue_on_error.map(|value| value as i64),
            ],
        )?;
    }
    Ok(())
}

fn load_steps(conn: &Connection, workflows: &mut [Workflow]) -> rusqlite::Result<()> {
    if workflows.is_empty() {
        return Ok(());
    }
    let mut grouped: HashMap<String, Vec<WorkflowStep>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT id, workflow_id, position, name, command, template_id, description, cwd, env, \
         confirm, continue_on_error FROM workflow_steps ORDER BY workflow_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(1)?, step_from_row(row)?))
    })?;
    for row in rows {
        let (workflow_id, step) = row?;
        grouped.entry(workflow_id).or_default().push(step);
    }
    for workflow in workflows.iter_mut() {
        let mut steps = grouped.remove(&workflow.id).unwrap_or_default();
        steps.sort_by_key(|step| step.position);
        workflow.steps = steps;
    }
    Ok(())
}

fn load_run_steps(conn: &Connection, runs: &mut [WorkflowRun]) -> rusqlite::Result<()> {
    if runs.is_empty() {
        return Ok(());
    }
    let mut grouped: HashMap<String, Vec<WorkflowRunStep>> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT id, run_id, step_id, position, name, command, status, exit_code, stdout, stderr, \
         started_at, finished_at FROM workflow_run_steps ORDER BY run_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(1)?, run_step_from_row(row)?))
    })?;
    for row in rows {
        let (run_id, step) = row?;
        grouped.entry(run_id).or_default().push(step);
    }
    for run in runs.iter_mut() {
        let mut steps = grouped.remove(&run.id).unwrap_or_default();
        steps.sort_by_key(|step| step.position);
        run.steps = steps;
    }
    Ok(())
}

fn write_run(conn: &Connection, run: &WorkflowRun) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO workflow_runs (id, workflow_id, workflow_name, started_at, finished_at, status) \
         VALUES (?1,?2,?3,?4,?5,?6) \
         ON CONFLICT(id) DO UPDATE SET workflow_name=excluded.workflow_name, \
         finished_at=excluded.finished_at, status=excluded.status",
        params![
            run.id,
            run.workflow_id,
            run.workflow_name,
            stamp(&run.started_at),
            optional_stamp(run.finished_at),
            run.status.as_str(),
        ],
    )?;
    conn.execute(
        "DELETE FROM workflow_run_steps WHERE run_id = ?1",
        params![run.id],
    )?;
    for (index, step) in run.steps.iter().enumerate() {
        conn.execute(
            "INSERT INTO workflow_run_steps (id, run_id, step_id, position, name, command, status, \
             exit_code, stdout, stderr, started_at, finished_at) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                step.id,
                run.id,
                step.step_id,
                index as i64,
                step.name,
                step.command,
                step.status.as_str(),
                step.exit_code,
                step.stdout,
                step.stderr,
                optional_stamp(step.started_at),
                optional_stamp(step.finished_at),
            ],
        )?;
    }
    Ok(())
}

impl crate::SqliteStore {
    pub(crate) fn insert_workflow_impl(&self, workflow: &Workflow) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        transaction.execute(
            "INSERT INTO workflows (id, name, description, continue_on_error, created_at, \
             updated_at, last_run_at, last_status) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                workflow.id,
                workflow.name,
                workflow.description,
                workflow.continue_on_error as i64,
                stamp(&workflow.created_at),
                stamp(&workflow.updated_at),
                optional_stamp(workflow.last_run_at),
                workflow.last_status.map(|status| status.as_str()),
            ],
        )?;
        write_steps(&transaction, &workflow.id, &workflow.steps)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn update_workflow_impl(&self, workflow: &Workflow) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        let changed = transaction.execute(
            "UPDATE workflows SET name=?2, description=?3, continue_on_error=?4, updated_at=?5, \
             last_run_at=?6, last_status=?7 WHERE id=?1",
            params![
                workflow.id,
                workflow.name,
                workflow.description,
                workflow.continue_on_error as i64,
                stamp(&workflow.updated_at),
                optional_stamp(workflow.last_run_at),
                workflow.last_status.map(|status| status.as_str()),
            ],
        )?;
        if changed == 0 {
            return Err(VaultaError::not_found("workflow", &workflow.id).into());
        }
        write_steps(&transaction, &workflow.id, &workflow.steps)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn delete_workflow_impl(&self, id: &str) -> StoreResult<()> {
        let guard = self.lock()?;
        let changed = guard.execute("DELETE FROM workflows WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(VaultaError::not_found("workflow", id).into());
        }
        Ok(())
    }

    pub(crate) fn get_workflow_impl(&self, id: &str) -> StoreResult<Option<Workflow>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {WORKFLOW_COLUMNS} FROM workflows WHERE id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], workflow_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut workflow = row?;
        load_steps(&guard, std::slice::from_mut(&mut workflow))?;
        Ok(Some(workflow))
    }

    pub(crate) fn find_workflow_by_prefix_impl(&self, prefix: &str) -> StoreResult<Workflow> {
        if let Some(workflow) = self.get_workflow_impl(prefix)? {
            return Ok(workflow);
        }
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {WORKFLOW_COLUMNS} FROM workflows WHERE id LIKE ?1 LIMIT 2"
        ))?;
        let rows = statement.query_map(params![format!("{prefix}%")], workflow_from_row)?;
        let mut found = Vec::new();
        for row in rows {
            found.push(row?);
        }
        match found.len() {
            0 => Err(VaultaError::not_found("workflow", prefix).into()),
            1 => {
                let mut workflow = found.pop().expect("exactly one workflow");
                load_steps(&guard, std::slice::from_mut(&mut workflow))?;
                Ok(workflow)
            }
            _ => Err(VaultaError::Ambiguous {
                id: prefix.to_string(),
                candidates: 2,
            }
            .into()),
        }
    }

    pub(crate) fn list_workflows_impl(&self) -> StoreResult<Vec<Workflow>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {WORKFLOW_COLUMNS} FROM workflows ORDER BY updated_at DESC"
        ))?;
        let rows = statement.query_map([], workflow_from_row)?;
        let mut workflows = Vec::new();
        for row in rows {
            workflows.push(row?);
        }
        load_steps(&guard, &mut workflows)?;
        Ok(workflows)
    }

    pub(crate) fn insert_workflow_run_impl(&self, run: &WorkflowRun) -> StoreResult<()> {
        let mut guard = self.lock()?;
        let transaction = guard.transaction()?;
        write_run(&transaction, run)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn get_workflow_run_impl(&self, id: &str) -> StoreResult<Option<WorkflowRun>> {
        let guard = self.lock()?;
        let mut statement = guard.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE id = ?1"
        ))?;
        let mut rows = statement.query_map(params![id], run_from_row)?;
        let Some(row) = rows.next() else {
            return Ok(None);
        };
        let mut run = row?;
        load_run_steps(&guard, std::slice::from_mut(&mut run))?;
        Ok(Some(run))
    }

    pub(crate) fn list_workflow_runs_impl(
        &self,
        workflow_id: Option<&str>,
        limit: usize,
    ) -> StoreResult<Vec<WorkflowRun>> {
        let guard = self.lock()?;
        let mut runs = Vec::new();
        if let Some(workflow_id) = workflow_id {
            let mut statement = guard.prepare(&format!(
                "SELECT {RUN_COLUMNS} FROM workflow_runs WHERE workflow_id = ?1 \
                 ORDER BY started_at DESC LIMIT ?2"
            ))?;
            let rows = statement.query_map(params![workflow_id, limit as i64], run_from_row)?;
            for row in rows {
                runs.push(row?);
            }
        } else {
            let mut statement = guard.prepare(&format!(
                "SELECT {RUN_COLUMNS} FROM workflow_runs ORDER BY started_at DESC LIMIT ?1"
            ))?;
            let rows = statement.query_map(params![limit as i64], run_from_row)?;
            for row in rows {
                runs.push(row?);
            }
        }
        load_run_steps(&guard, &mut runs)?;
        Ok(runs)
    }
}
