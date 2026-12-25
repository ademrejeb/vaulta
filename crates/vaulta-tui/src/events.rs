//! Keyboard handling for every screen and modal.

use std::collections::BTreeMap;
use std::sync::mpsc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use vaulta_core::models::NewCommand;
use vaulta_core::{ExecOptions, Result};

use crate::background::{self, BgMessage};
use crate::state::{
    App, ConfirmModal, InputAction, InputModal, Modal, OutputModal, Palette, PaletteAction,
    PendingAction, Screen, WorkflowConfirmModal,
};

impl App {
    pub fn on_key(&mut self, key: KeyEvent) -> Result<()> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
            self.palette = Some(Palette::new());
            return Ok(());
        }
        if self.modal.is_some() {
            return self.handle_modal(key);
        }
        if self.palette.is_some() {
            return self.handle_palette(key);
        }
        if self.search_focus {
            return self.handle_search_key(key);
        }
        self.handle_global_key(key)
    }

    fn handle_global_key(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('/') => {
                if !matches!(
                    self.screen,
                    Screen::Commands | Screen::Favorites | Screen::Recent
                ) {
                    self.switch_screen(Screen::Commands)?;
                }
                self.search_focus = true;
            }
            KeyCode::Tab => {
                let next = (self.screen.index() + 1) % Screen::ALL.len();
                self.switch_screen(Screen::ALL[next])?;
            }
            KeyCode::BackTab => {
                let len = Screen::ALL.len();
                let next = (self.screen.index() + len - 1) % len;
                self.switch_screen(Screen::ALL[next])?;
            }
            KeyCode::Char(ch @ '1'..='9') => {
                let index = ch as usize - '1' as usize;
                if let Some(screen) = Screen::ALL.get(index) {
                    self.switch_screen(*screen)?;
                }
            }
            KeyCode::Esc => {
                if self.detail_open {
                    self.detail_open = false;
                } else if !self.filter.is_empty() {
                    self.filter = Default::default();
                    self.load_screen()?;
                    self.set_status("filters cleared");
                } else if !self.query.is_empty() {
                    self.query.clear();
                    self.load_screen()?;
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.move_selection(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_selection(-1),
            KeyCode::Char('g') => self.selected = 0,
            KeyCode::Char('G') => {
                let len = self.current_len();
                self.selected = len.saturating_sub(1);
            }
            KeyCode::Enter => return self.activate_selected(),
            KeyCode::Char('n') => self.open_add_command(),
            KeyCode::Char('e') => self.begin_edit_name()?,
            KeyCode::Char('E') => self.begin_edit_description()?,
            KeyCode::Char('d') => self.begin_delete()?,
            KeyCode::Char('f') => self.toggle_favorite()?,
            KeyCode::Char('c') => self.copy_selected()?,
            KeyCode::Char('r') => self.begin_run()?,
            KeyCode::Char('R') => return self.begin_workflow_run(),
            KeyCode::Char('u') => return self.begin_template_use(),
            KeyCode::Char('p') => return self.begin_promote_capture(),
            KeyCode::Char('i') => {
                if let Some(capture) = self.selected_capture().cloned() {
                    self.vaulta.ignore_capture(&capture.id)?;
                    self.load_screen()?;
                    self.set_status("capture ignored");
                }
            }
            KeyCode::Char('a') if self.screen == Screen::Capture => {
                self.captures_all = !self.captures_all;
                self.load_screen()?;
                self.set_status(if self.captures_all {
                    "showing all captures"
                } else {
                    "showing new captures only"
                });
            }
            KeyCode::Char('s') if self.screen == Screen::Capture => {
                let summary = ingest_captures(self)?;
                self.set_status(format!(
                    "ingested {} capture(s), {} skipped",
                    summary.0, summary.1
                ));
                self.load_screen()?;
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> Result<()> {
        match key.code {
            KeyCode::Esc => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.load_commands()?;
                } else {
                    self.search_focus = false;
                }
            }
            KeyCode::Enter => {
                self.search_focus = false;
                if !self.commands.is_empty() {
                    self.detail_open = true;
                }
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.load_commands()?;
            }
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            KeyCode::Char(ch) => {
                self.query.push(ch);
                self.load_commands()?;
            }
            _ => {}
        }
        Ok(())
    }

    fn activate_selected(&mut self) -> Result<()> {
        match self.screen {
            Screen::Commands | Screen::Favorites | Screen::Recent => {
                if self.selected_command().is_some() {
                    self.detail_open = !self.detail_open;
                }
            }
            Screen::Templates => return self.begin_template_use(),
            Screen::Workflows => {
                if self.selected_workflow().is_some() {
                    self.detail_open = !self.detail_open;
                }
            }
            Screen::Projects => {
                if let Some(project) = self.selected_project().cloned() {
                    self.vaulta.set_current_project(Some(&project.name))?;
                    self.set_status(format!("current project: {}", project.name));
                }
            }
            Screen::Technologies => {
                if let Some(technology) = self.selected_technology().cloned() {
                    self.filter.technology = Some(technology.name.clone());
                    self.switch_screen(Screen::Commands)?;
                    self.set_status(format!("filtered by {}", technology.name));
                }
            }
            Screen::Capture => return self.begin_promote_capture(),
            Screen::Settings | Screen::Dashboard | Screen::Help => {}
        }
        Ok(())
    }

    fn open_add_command(&mut self) {
        self.modal = Some(Modal::Input(InputModal {
            title: "New command".into(),
            prompt: "Command text".into(),
            value: String::new(),
            action: InputAction::AddCommand,
        }));
    }

    fn begin_edit_name(&mut self) -> Result<()> {
        if let Some(command) = self.selected_command().cloned() {
            self.modal = Some(Modal::Input(InputModal {
                title: "Edit name".into(),
                prompt: "Name".into(),
                value: command.name,
                action: InputAction::EditCommandName(command.id),
            }));
        }
        Ok(())
    }

    fn begin_edit_description(&mut self) -> Result<()> {
        if let Some(command) = self.selected_command().cloned() {
            self.modal = Some(Modal::Input(InputModal {
                title: "Edit description".into(),
                prompt: "Description".into(),
                value: command.description,
                action: InputAction::EditCommandDescription(command.id),
            }));
        }
        Ok(())
    }

    fn begin_delete(&mut self) -> Result<()> {
        let action = match self.screen {
            Screen::Commands | Screen::Favorites | Screen::Recent => {
                self.selected_command().map(|command| {
                    (
                        format!("Delete `{}`?", command.name),
                        PendingAction::DeleteCommand(command.id.clone()),
                    )
                })
            }
            Screen::Templates => self.selected_template().map(|template| {
                (
                    format!("Delete template `{}`?", template.name),
                    PendingAction::DeleteTemplate(template.id.clone()),
                )
            }),
            Screen::Workflows => self.selected_workflow().map(|workflow| {
                (
                    format!("Delete workflow `{}`?", workflow.name),
                    PendingAction::DeleteWorkflow(workflow.id.clone()),
                )
            }),
            Screen::Projects => self.selected_project().map(|project| {
                (
                    format!("Delete project `{}`? Commands are kept.", project.name),
                    PendingAction::DeleteProject(project.id.clone()),
                )
            }),
            Screen::Capture => self.selected_capture().map(|capture| {
                (
                    "Delete this captured command?".to_string(),
                    PendingAction::DeleteCapture(capture.id.clone()),
                )
            }),
            _ => None,
        };
        if let Some((message, action)) = action {
            self.modal = Some(Modal::Confirm(ConfirmModal {
                title: "Confirm".into(),
                message: vec![message],
                action,
            }));
        }
        Ok(())
    }

    fn toggle_favorite(&mut self) -> Result<()> {
        if let Some(command) = self.selected_command().cloned() {
            let updated = self.vaulta.set_favorite(&command.id, !command.favorite)?;
            self.load_screen()?;
            self.set_status(format!(
                "{} favorite: {}",
                if updated.favorite { "added" } else { "removed" },
                updated.name
            ));
        }
        Ok(())
    }

    fn copy_selected(&mut self) -> Result<()> {
        let text = match self.screen {
            Screen::Commands | Screen::Favorites | Screen::Recent => self
                .selected_command()
                .map(|command| command.command.clone()),
            Screen::Templates => self
                .selected_template()
                .map(|template| template.content.clone()),
            Screen::Capture => self
                .selected_capture()
                .map(|capture| capture.command.clone()),
            Screen::Settings => Some(self.config_path.clone()),
            _ => None,
        };
        let Some(text) = text else {
            self.set_error("nothing to copy on this screen");
            return Ok(());
        };
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text.clone())) {
            Ok(()) => self.set_status("copied to clipboard"),
            Err(error) => self.set_error(format!("clipboard unavailable: {error}")),
        }
        if let Some(command) = self.selected_command() {
            let _ = self.vaulta.mark_used(
                &command.id,
                vaulta_core::UsageAction::Copy,
                command.shell,
                command.cwd.clone(),
                None,
            );
        }
        Ok(())
    }

    fn begin_run(&mut self) -> Result<()> {
        if self.running {
            self.set_error("a process is already running");
            return Ok(());
        }
        let Some(command) = self.selected_command().cloned() else {
            self.set_error("no command selected");
            return Ok(());
        };
        let assessment = vaulta_core::risk::classify(&command.command);
        let mut message = vec![
            format!("command: {}", command.command),
            format!("risk:    {}", assessment.risk),
        ];
        if let Some(cwd) = &command.cwd {
            message.push(format!("cwd:     {cwd}"));
        }
        for reason in assessment.reasons.iter().take(4) {
            message.push(format!("         - {reason}"));
        }
        self.modal = Some(Modal::Confirm(ConfirmModal {
            title: "Run command".into(),
            message,
            action: PendingAction::RunCommand(command.id),
        }));
        Ok(())
    }

    fn begin_workflow_run(&mut self) -> Result<()> {
        if self.running {
            self.set_error("a process is already running");
            return Ok(());
        }
        let Some(workflow) = self.selected_workflow().cloned() else {
            self.set_error("no workflow selected");
            return Ok(());
        };
        let mut message = vec![format!("workflow: {}", workflow.name)];
        for (index, step) in workflow.ordered_steps().iter().enumerate() {
            message.push(format!("  {}. {}  [{}]", index + 1, step.name, step.risk));
        }
        message.push("Risky steps ask for confirmation while running.".to_string());
        self.modal = Some(Modal::Confirm(ConfirmModal {
            title: "Run workflow".into(),
            message,
            action: PendingAction::RunWorkflow(workflow.id),
        }));
        Ok(())
    }

    fn begin_template_use(&mut self) -> Result<()> {
        let Some(template) = self.selected_template().cloned() else {
            self.set_error("no template selected");
            return Ok(());
        };
        let order: Vec<String> = template
            .variables
            .iter()
            .map(|variable| variable.name.clone())
            .collect();
        if order.is_empty() {
            let resolved = self
                .vaulta
                .resolve_template(&template.id, BTreeMap::new())?;
            let _ = self.vaulta.store().record_template_use(&template.id);
            self.copy_resolved(&resolved);
            return Ok(());
        }
        let first = &template.variables[0];
        self.modal = Some(Modal::Input(InputModal {
            title: format!("{} — {}", template.name, first.name),
            prompt: first.label.clone(),
            value: first.default.clone().unwrap_or_default(),
            action: InputAction::TemplateValue {
                template_id: template.id,
                values: BTreeMap::new(),
                order,
                index: 0,
            },
        }));
        Ok(())
    }

    fn copy_resolved(&mut self, resolved: &vaulta_core::ResolvedCommand) {
        let copied = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(resolved.command.clone()))
            .is_ok();
        self.modal = Some(Modal::Output(OutputModal {
            title: format!("Resolved: {}", resolved.name),
            lines: vec![
                resolved.command.clone(),
                String::new(),
                format!("risk: {}", resolved.risk),
                if copied {
                    "copied to clipboard".to_string()
                } else {
                    "clipboard unavailable — select and copy manually".to_string()
                },
            ],
            success: true,
            scroll: 0,
        }));
    }

    fn begin_promote_capture(&mut self) -> Result<()> {
        let Some(capture) = self.selected_capture().cloned() else {
            self.set_error("no capture selected");
            return Ok(());
        };
        let suggestion = vaulta_core::suggest::suggest(&capture.command, Some(capture.shell));
        self.modal = Some(Modal::Input(InputModal {
            title: "Promote capture".into(),
            prompt: "Command name".into(),
            value: suggestion.name,
            action: InputAction::PromoteCapture(capture.id),
        }));
        Ok(())
    }

    fn handle_modal(&mut self, key: KeyEvent) -> Result<()> {
        let Some(modal) = self.modal.take() else {
            return Ok(());
        };
        match modal {
            Modal::Confirm(confirm) => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    self.execute_pending(confirm.action)?;
                }
                KeyCode::Char('n') | KeyCode::Esc => {
                    self.set_status("cancelled");
                }
                _ => self.modal = Some(Modal::Confirm(confirm)),
            },
            Modal::Input(mut input) => match key.code {
                KeyCode::Esc => self.set_status("cancelled"),
                KeyCode::Backspace => {
                    input.value.pop();
                    self.modal = Some(Modal::Input(input));
                }
                KeyCode::Enter => self.submit_input(input)?,
                KeyCode::Char(ch) => {
                    input.value.push(ch);
                    self.modal = Some(Modal::Input(input));
                }
                _ => self.modal = Some(Modal::Input(input)),
            },
            Modal::Help => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter | KeyCode::Char('?')
                ) {
                    // closed
                } else {
                    self.modal = Some(Modal::Help);
                }
            }
            Modal::Output(mut output) => match key.code {
                KeyCode::Up => {
                    output.scroll = output.scroll.saturating_sub(1);
                    self.modal = Some(Modal::Output(output));
                }
                KeyCode::Down => {
                    output.scroll = output.scroll.saturating_add(1);
                    self.modal = Some(Modal::Output(output));
                }
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => {}
                _ => self.modal = Some(Modal::Output(output)),
            },
            Modal::WorkflowConfirm(confirm) => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    let _ = confirm.sender.send(true);
                    self.set_status("step approved");
                }
                KeyCode::Char('n') | KeyCode::Esc => {
                    let _ = confirm.sender.send(false);
                    self.set_status("step cancelled");
                }
                _ => self.modal = Some(Modal::WorkflowConfirm(confirm)),
            },
        }
        Ok(())
    }

    fn submit_input(&mut self, input: InputModal) -> Result<()> {
        match input.action {
            InputAction::AddCommand => {
                let text = input.value.trim().to_string();
                if text.is_empty() {
                    self.set_error("command cannot be empty");
                    return Ok(());
                }
                let result = self.vaulta.add_command(NewCommand {
                    command: text,
                    ..NewCommand::default()
                })?;
                self.set_status(format!("saved: {}", result.command.name));
                self.load_screen()?;
            }
            InputAction::EditCommandName(id) => {
                let mut command = self.vaulta.get_command(&id)?;
                command.name = input.value.trim().to_string();
                self.vaulta.save_command(command)?;
                self.set_status("name updated");
                self.load_screen()?;
            }
            InputAction::EditCommandDescription(id) => {
                let mut command = self.vaulta.get_command(&id)?;
                command.description = input.value.trim().to_string();
                self.vaulta.save_command(command)?;
                self.set_status("description updated");
                self.load_screen()?;
            }
            InputAction::PromoteCapture(id) => {
                let name = input.value.trim();
                let command = self.vaulta.promote_capture(
                    &id,
                    if name.is_empty() {
                        None
                    } else {
                        Some(name.to_string())
                    },
                )?;
                self.set_status(format!("promoted: {}", command.name));
                self.load_screen()?;
            }
            InputAction::TemplateValue {
                template_id,
                mut values,
                order,
                index,
            } => {
                let name = order.get(index).cloned().unwrap_or_default();
                values.insert(name.clone(), input.value.trim().to_string());
                if index + 1 < order.len() {
                    let template = self.vaulta.get_template(&template_id)?;
                    let next_name = &order[index + 1];
                    let variable = template
                        .variables
                        .iter()
                        .find(|variable| &variable.name == next_name);
                    self.modal = Some(Modal::Input(InputModal {
                        title: format!("{} — {}", template.name, next_name),
                        prompt: variable
                            .map(|variable| variable.label.clone())
                            .unwrap_or_else(|| next_name.clone()),
                        value: variable
                            .and_then(|variable| variable.default.clone())
                            .unwrap_or_default(),
                        action: InputAction::TemplateValue {
                            template_id,
                            values,
                            order,
                            index: index + 1,
                        },
                    }));
                } else {
                    let resolved = self.vaulta.resolve_template(&template_id, values)?;
                    let _ = self.vaulta.store().record_template_use(&template_id);
                    self.copy_resolved(&resolved);
                }
            }
        }
        Ok(())
    }

    fn execute_pending(&mut self, action: PendingAction) -> Result<()> {
        match action {
            PendingAction::DeleteCommand(id) => {
                let command = self.vaulta.delete_command(&id)?;
                self.set_status(format!("deleted: {}", command.name));
                self.load_screen()?;
            }
            PendingAction::DeleteTemplate(id) => {
                let template = self.vaulta.delete_template(&id)?;
                self.set_status(format!("deleted template: {}", template.name));
                self.load_screen()?;
            }
            PendingAction::DeleteWorkflow(id) => {
                let workflow = self.vaulta.delete_workflow(&id)?;
                self.set_status(format!("deleted workflow: {}", workflow.name));
                self.load_screen()?;
            }
            PendingAction::DeleteProject(id) => {
                self.vaulta.store().delete_project(&id)?;
                self.vaulta.store().record_tombstone("project", &id)?;
                self.set_status("project deleted");
                self.load_screen()?;
            }
            PendingAction::PromoteCapture(id) => {
                self.vaulta.promote_capture(&id, None)?;
                self.set_status("capture promoted");
                self.load_screen()?;
            }
            PendingAction::DeleteCapture(id) => {
                self.vaulta.delete_capture(&id)?;
                self.set_status("capture deleted");
                self.load_screen()?;
            }
            PendingAction::IgnoreCapture => {}
            PendingAction::ClearCaptures => {
                let removed = self.vaulta.clear_captures()?;
                self.set_status(format!("{removed} capture(s) cleared"));
                self.load_screen()?;
            }
            PendingAction::RunCommand(id) => {
                let command = self.vaulta.get_command(&id)?;
                let invocation = vaulta_core::execution::plan(
                    &command.command,
                    command.shell.or(Some(self.vaulta.config().default_shell())),
                )?;
                let env = vaulta_core::execution::parse_env(&command.env)?;
                let options = ExecOptions {
                    shell: command.shell,
                    cwd: command
                        .cwd
                        .as_ref()
                        .map(std::path::PathBuf::from)
                        .or_else(|| std::env::current_dir().ok()),
                    env,
                    timeout: None,
                    cancel: None,
                    max_output_bytes: 512 * 1024,
                };
                let (sender, receiver) = mpsc::channel();
                self.background = Some(receiver);
                self.running = true;
                background::spawn_command(command.id, invocation, options, sender);
                self.set_status("running command…");
            }
            PendingAction::RunWorkflow(id) => {
                self.workflow_log.clear();
                let (sender, receiver) = mpsc::channel();
                self.background = Some(receiver);
                self.running = true;
                background::spawn_workflow(self.vaulta.clone(), id, sender);
                self.set_status("running workflow…");
            }
            PendingAction::Quit => self.should_quit = true,
        }
        Ok(())
    }

    fn handle_palette(&mut self, key: KeyEvent) -> Result<()> {
        let Some(mut palette) = self.palette.take() else {
            return Ok(());
        };
        match key.code {
            KeyCode::Esc => return Ok(()),
            KeyCode::Up => {
                palette.selected = palette.selected.saturating_sub(1);
                self.palette = Some(palette);
            }
            KeyCode::Down => {
                let len = palette.filtered().len();
                if len > 0 {
                    palette.selected = (palette.selected + 1).min(len - 1);
                }
                self.palette = Some(palette);
            }
            KeyCode::Backspace => {
                palette.query.pop();
                palette.selected = 0;
                self.palette = Some(palette);
            }
            KeyCode::Char(ch) => {
                palette.query.push(ch);
                palette.selected = 0;
                self.palette = Some(palette);
            }
            KeyCode::Enter => {
                let action = palette
                    .filtered()
                    .get(palette.selected)
                    .map(|item| item.action);
                if let Some(action) = action {
                    self.run_palette_action(action)?;
                }
            }
            _ => self.palette = Some(palette),
        }
        Ok(())
    }

    fn run_palette_action(&mut self, action: PaletteAction) -> Result<()> {
        match action {
            PaletteAction::Screen(screen) => self.switch_screen(screen)?,
            PaletteAction::AddCommand => self.open_add_command(),
            PaletteAction::ScanWorkspace => match std::env::current_dir() {
                Ok(dir) => match self.vaulta.sync_workspace(&dir, true) {
                    Ok(result) => {
                        self.workspace = Some(result.context);
                        self.refresh()?;
                        self.set_status(format!(
                            "synced {}: {} added, {} already saved",
                            result.project.name,
                            result.commands_added.len(),
                            result.commands_skipped
                        ));
                    }
                    Err(error) => self.set_error(error.to_string()),
                },
                Err(error) => self.set_error(error.to_string()),
            },
            PaletteAction::CopySelected => self.copy_selected()?,
            PaletteAction::RunSelected => self.begin_run()?,
            PaletteAction::ToggleFavorite => self.toggle_favorite()?,
            PaletteAction::DeleteSelected => self.begin_delete()?,
            PaletteAction::Refresh => {
                self.refresh()?;
                self.set_status("reloaded");
            }
            PaletteAction::Settings => self.switch_screen(Screen::Settings)?,
            PaletteAction::Quit => self.should_quit = true,
        }
        Ok(())
    }

    pub fn poll_background(&mut self) {
        let mut messages = Vec::new();
        if let Some(receiver) = &self.background {
            while let Ok(message) = receiver.try_recv() {
                messages.push(message);
            }
        }
        for message in messages {
            self.handle_background(message);
        }
    }

    fn handle_background(&mut self, message: BgMessage) {
        match message {
            BgMessage::CommandDone { command_id, result } => {
                self.running = false;
                self.background = None;
                if let Ok(command) = self.vaulta.get_command(&command_id) {
                    let _ = self.vaulta.mark_used(
                        &command.id,
                        vaulta_core::UsageAction::Run,
                        command.shell,
                        command.cwd.clone(),
                        result.exit_code,
                    );
                }
                let mut lines = Vec::new();
                if !result.stdout.is_empty() {
                    lines.extend(result.stdout.lines().map(ToString::to_string));
                }
                if !result.stderr.is_empty() {
                    lines.push(String::new());
                    lines.extend(result.stderr.lines().map(ToString::to_string));
                }
                lines.push(String::new());
                lines.push(format!(
                    "{} · {} ms · {}",
                    result.summary(),
                    result.duration_ms,
                    result.invocation_kind
                ));
                self.modal = Some(Modal::Output(OutputModal {
                    title: "Command output".into(),
                    lines,
                    success: result.success,
                    scroll: 0,
                }));
                self.set_status(format!("command {}", result.summary()));
            }
            BgMessage::CommandFailed {
                command_id,
                message,
            } => {
                let _ = command_id;
                self.running = false;
                self.background = None;
                self.modal = Some(Modal::Output(OutputModal {
                    title: "Command failed".into(),
                    lines: vec![message.clone()],
                    success: false,
                    scroll: 0,
                }));
                self.set_error(message);
            }
            BgMessage::WorkflowStep {
                index,
                total,
                name,
                result,
            } => {
                if result.invocation_kind == "started" {
                    self.workflow_log
                        .push(format!("[{index}/{total}] {name}  {}", result.command));
                } else if result.invocation_kind == "plan" {
                    self.workflow_log.push(format!("▶ {name}"));
                } else {
                    self.workflow_log.push(format!(
                        "  {} {} · {} ms",
                        name,
                        result.summary(),
                        result.duration_ms
                    ));
                    for line in result.stdout.lines().take(4) {
                        self.workflow_log.push(format!("    {line}"));
                    }
                    for line in result.stderr.lines().take(4) {
                        self.workflow_log.push(format!("  ! {line}"));
                    }
                }
                self.workflow_log.truncate(500);
            }
            BgMessage::WorkflowConfirm {
                step_name,
                command,
                risk,
                reasons,
                sender,
            } => {
                self.modal = Some(Modal::WorkflowConfirm(WorkflowConfirmModal {
                    step_name,
                    command,
                    risk,
                    reasons,
                    sender,
                }));
            }
            BgMessage::WorkflowDone(run) => {
                self.running = false;
                self.background = None;
                self.workflow_log.push(format!(
                    "finished: {} in {} step(s)",
                    run.status,
                    run.steps.len()
                ));
                let mut lines = self.workflow_log.clone();
                lines.push(String::new());
                lines.push(format!("run id: {}", run.id));
                self.modal = Some(Modal::Output(OutputModal {
                    title: format!("Workflow {}", run.status),
                    lines,
                    success: run.status == vaulta_core::RunStatus::Success,
                    scroll: 0,
                }));
                let _ = self.load_screen();
            }
            BgMessage::WorkflowFailed(error) => {
                self.running = false;
                self.background = None;
                self.modal = Some(Modal::Output(OutputModal {
                    title: "Workflow failed".into(),
                    lines: vec![error.clone()],
                    success: false,
                    scroll: 0,
                }));
                self.set_error(error);
            }
        }
    }
}

/// Ingest shell spool from the Capture screen. Returns (stored, skipped).
pub(crate) fn ingest_captures(app: &mut App) -> Result<(usize, usize)> {
    let records = vaulta_shell::drain_spool(&app.vaulta.paths().spool_dir)?;
    let mut stored = 0;
    let mut skipped = 0;
    for record in records {
        let outcome = app.vaulta.ingest_capture(vaulta_core::CaptureInput {
            command: record.command,
            shell: record.shell,
            cwd: record.cwd,
            executed_at: Some(record.executed_at),
            exit_code: record.exit_code,
        })?;
        if outcome.stored {
            stored += 1;
        } else {
            skipped += 1;
        }
    }
    Ok((stored, skipped))
}
