//! Background execution for commands and workflows.
//!
//! The TUI event loop never blocks on a child process: workers send messages over
//! a channel, and workflow confirmations are answered from a modal dialog.

use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use vaulta_core::models::{Workflow, WorkflowRun, WorkflowStep};
use vaulta_core::service::{StepDecision, WorkflowObserver, WorkflowRunOptions};
use vaulta_core::{ExecOptions, ExecResult, Invocation, Risk, Vaulta};

pub enum BgMessage {
    CommandDone {
        command_id: String,
        result: ExecResult,
    },
    CommandFailed {
        command_id: String,
        message: String,
    },
    WorkflowStep {
        index: usize,
        total: usize,
        name: String,
        result: ExecResult,
    },
    WorkflowConfirm {
        step_name: String,
        command: String,
        risk: Risk,
        reasons: Vec<String>,
        sender: Sender<bool>,
    },
    WorkflowDone(WorkflowRun),
    WorkflowFailed(String),
}

pub struct TuiObserver {
    pub sender: Sender<BgMessage>,
    pub answer: Sender<bool>,
    pub confirm: Receiver<bool>,
}

impl TuiObserver {
    fn started(
        &self,
        index: usize,
        total: usize,
        name: String,
        command: String,
        kind: &'static str,
    ) {
        let _ = self.sender.send(BgMessage::WorkflowStep {
            index,
            total,
            name,
            result: ExecResult {
                command,
                invocation_kind: kind,
                exit_code: None,
                success: true,
                stdout: String::new(),
                stderr: String::new(),
                duration_ms: 0,
                timed_out: false,
                cancelled: false,
            },
        });
    }
}

impl WorkflowObserver for TuiObserver {
    fn workflow_started(&mut self, workflow: &Workflow) {
        self.started(
            0,
            workflow.steps.len(),
            workflow.name.clone(),
            String::new(),
            "plan",
        );
    }

    fn step_started(&mut self, step: &WorkflowStep, index: usize, total: usize) {
        self.started(
            index + 1,
            total,
            step.name.clone(),
            step.command.clone(),
            "started",
        );
    }

    fn confirm_step(&mut self, step: &WorkflowStep, _index: usize, risk: Risk) -> StepDecision {
        if !risk.requires_confirmation() {
            return StepDecision::Run;
        }
        let reasons = vaulta_core::risk::classify(&step.command).reasons;
        if self
            .sender
            .send(BgMessage::WorkflowConfirm {
                step_name: step.name.clone(),
                command: step.command.clone(),
                risk,
                reasons,
                sender: self.answer.clone(),
            })
            .is_err()
        {
            return StepDecision::Cancel;
        }
        match self.confirm.recv() {
            Ok(true) => StepDecision::Run,
            _ => StepDecision::Cancel,
        }
    }

    fn step_finished(&mut self, step: &WorkflowStep, result: &ExecResult) {
        let _ = self.sender.send(BgMessage::WorkflowStep {
            index: 0,
            total: 0,
            name: step.name.clone(),
            result: result.clone(),
        });
    }

    fn workflow_finished(&mut self, run: &WorkflowRun) {
        let _ = self.sender.send(BgMessage::WorkflowDone(run.clone()));
    }
}

pub fn spawn_command(
    command_id: String,
    invocation: Invocation,
    options: ExecOptions,
    sender: Sender<BgMessage>,
) {
    std::thread::spawn(move || {
        let message = match vaulta_core::execution::execute(&invocation, &options) {
            Ok(result) => BgMessage::CommandDone { command_id, result },
            Err(error) => BgMessage::CommandFailed {
                command_id,
                message: error.to_string(),
            },
        };
        let _ = sender.send(message);
    });
}

pub fn spawn_workflow(vaulta: Arc<Vaulta>, workflow_id: String, sender: Sender<BgMessage>) {
    let (answer_tx, answer_rx) = std::sync::mpsc::channel::<bool>();
    std::thread::spawn(move || {
        let mut observer = TuiObserver {
            sender: sender.clone(),
            answer: answer_tx,
            confirm: answer_rx,
        };
        if let Err(error) =
            vaulta.run_workflow(&workflow_id, &WorkflowRunOptions::default(), &mut observer)
        {
            let _ = sender.send(BgMessage::WorkflowFailed(error.to_string()));
        }
    });
}
