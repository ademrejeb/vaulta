//! TUI state: screens, filters, modals and loaded data.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use vaulta_core::models::{
    CaptureStatus, CapturedEntry, Command, CommandFilter, CommandTemplate, CountedName, Project,
    Risk, Stats, Workflow,
};
use vaulta_core::search::{SearchQuery, SearchResponse, SortBy};
use vaulta_core::{Result, Vaulta};

use crate::background::BgMessage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Commands,
    Favorites,
    Recent,
    Templates,
    Workflows,
    Projects,
    Technologies,
    Capture,
    Settings,
    Help,
}

impl Screen {
    pub const ALL: [Screen; 10] = [
        Screen::Dashboard,
        Screen::Commands,
        Screen::Favorites,
        Screen::Recent,
        Screen::Templates,
        Screen::Workflows,
        Screen::Projects,
        Screen::Technologies,
        Screen::Capture,
        Screen::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Screen::Dashboard => "Overview",
            Screen::Commands => "All commands",
            Screen::Favorites => "Favorites",
            Screen::Recent => "Recent",
            Screen::Templates => "Templates",
            Screen::Workflows => "Workflows",
            Screen::Projects => "Projects",
            Screen::Technologies => "Technologies",
            Screen::Capture => "Captured",
            Screen::Settings => "Settings",
            Screen::Help => "Help",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|item| *item == self).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub project: Option<String>,
    pub technology: Option<String>,
    pub tag: Option<String>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.project.is_none() && self.technology.is_none() && self.tag.is_none()
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(project) = &self.project {
            parts.push(format!("@{project}"));
        }
        if let Some(technology) = &self.technology {
            parts.push(technology.clone());
        }
        if let Some(tag) = &self.tag {
            parts.push(format!("#{tag}"));
        }
        parts.join(" · ")
    }
}

pub enum PendingAction {
    DeleteCommand(String),
    DeleteCapture(String),
    RunCommand(String),
    RunWorkflow(String),
    DeleteTemplate(String),
    DeleteWorkflow(String),
    DeleteProject(String),
    PromoteCapture(String),
    IgnoreCapture,
    ClearCaptures,
    Quit,
}

pub enum InputAction {
    AddCommand,
    EditCommandName(String),
    EditCommandDescription(String),
    PromoteCapture(String),
    TemplateValue {
        template_id: String,
        values: BTreeMap<String, String>,
        order: Vec<String>,
        index: usize,
    },
}

pub struct ConfirmModal {
    pub title: String,
    pub message: Vec<String>,
    pub action: PendingAction,
}

pub struct InputModal {
    pub title: String,
    pub prompt: String,
    pub value: String,
    pub action: InputAction,
}

pub struct WorkflowConfirmModal {
    pub step_name: String,
    pub command: String,
    pub risk: Risk,
    pub reasons: Vec<String>,
    pub sender: Sender<bool>,
}

pub struct OutputModal {
    pub title: String,
    pub lines: Vec<String>,
    pub success: bool,
    pub scroll: u16,
}

pub enum Modal {
    Confirm(ConfirmModal),
    Input(InputModal),
    Help,
    Output(OutputModal),
    WorkflowConfirm(WorkflowConfirmModal),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteAction {
    Screen(Screen),
    AddCommand,
    ScanWorkspace,
    CopySelected,
    RunSelected,
    ToggleFavorite,
    DeleteSelected,
    Refresh,
    Settings,
    Quit,
}

pub struct PaletteItem {
    pub label: &'static str,
    pub action: PaletteAction,
}

pub struct Palette {
    pub query: String,
    pub selected: usize,
    pub items: Vec<PaletteItem>,
}

impl Default for Palette {
    fn default() -> Self {
        Self::new()
    }
}

impl Palette {
    pub fn new() -> Self {
        use PaletteAction as A;
        let items = vec![
            PaletteItem {
                label: "Search commands",
                action: A::Screen(Screen::Commands),
            },
            PaletteItem {
                label: "Open favorites",
                action: A::Screen(Screen::Favorites),
            },
            PaletteItem {
                label: "Recent commands",
                action: A::Screen(Screen::Recent),
            },
            PaletteItem {
                label: "Add a command",
                action: A::AddCommand,
            },
            PaletteItem {
                label: "Auto-detect & save workspace",
                action: A::ScanWorkspace,
            },
            PaletteItem {
                label: "Copy selected command",
                action: A::CopySelected,
            },
            PaletteItem {
                label: "Run selected command",
                action: A::RunSelected,
            },
            PaletteItem {
                label: "Toggle favorite",
                action: A::ToggleFavorite,
            },
            PaletteItem {
                label: "Delete selected item",
                action: A::DeleteSelected,
            },
            PaletteItem {
                label: "Templates",
                action: A::Screen(Screen::Templates),
            },
            PaletteItem {
                label: "Workflows",
                action: A::Screen(Screen::Workflows),
            },
            PaletteItem {
                label: "Projects",
                action: A::Screen(Screen::Projects),
            },
            PaletteItem {
                label: "Captured history",
                action: A::Screen(Screen::Capture),
            },
            PaletteItem {
                label: "Settings",
                action: A::Settings,
            },
            PaletteItem {
                label: "Reload data",
                action: A::Refresh,
            },
            PaletteItem {
                label: "Quit Vaulta",
                action: A::Quit,
            },
        ];
        Self {
            query: String::new(),
            selected: 0,
            items,
        }
    }

    pub fn filtered(&self) -> Vec<&PaletteItem> {
        let query = self.query.to_lowercase();
        self.items
            .iter()
            .filter(|item| query.is_empty() || item.label.to_lowercase().contains(&query))
            .collect()
    }
}

pub struct App {
    pub vaulta: Arc<Vaulta>,
    pub screen: Screen,
    pub previous_screen: Screen,
    pub query: String,
    pub search_focus: bool,
    pub filter: Filter,
    pub commands: Vec<Command>,
    pub command_hits: Option<SearchResponse>,
    pub templates: Vec<CommandTemplate>,
    pub workflows: Vec<Workflow>,
    pub projects: Vec<Project>,
    pub technologies: Vec<CountedName>,
    pub tags: Vec<CountedName>,
    pub captures: Vec<CapturedEntry>,
    pub captures_all: bool,
    pub stats: Stats,
    pub selected: usize,
    pub detail_open: bool,
    pub modal: Option<Modal>,
    pub palette: Option<Palette>,
    pub status: String,
    pub status_error: bool,
    pub last_search_ms: u64,
    pub running: bool,
    pub workflow_log: Vec<String>,
    pub background: Option<Receiver<BgMessage>>,
    pub should_quit: bool,
    pub config_path: String,
    pub capture_enabled: bool,
    pub workspace: Option<vaulta_core::WorkspaceContext>,
}

impl App {
    pub fn new(vaulta: Arc<Vaulta>) -> Result<Self> {
        let config_path = vaulta.paths().config_path.display().to_string();
        let capture_enabled = vaulta.paths().capture_enabled();
        let workspace = std::env::current_dir()
            .ok()
            .and_then(|dir| vaulta.detect_workspace(&dir));
        let mut app = Self {
            vaulta,
            screen: Screen::Dashboard,
            previous_screen: Screen::Dashboard,
            query: String::new(),
            search_focus: false,
            filter: Filter::default(),
            commands: Vec::new(),
            command_hits: None,
            templates: Vec::new(),
            workflows: Vec::new(),
            projects: Vec::new(),
            technologies: Vec::new(),
            tags: Vec::new(),
            captures: Vec::new(),
            captures_all: false,
            stats: Stats::default(),
            selected: 0,
            detail_open: false,
            modal: None,
            palette: None,
            status: String::new(),
            status_error: false,
            last_search_ms: 0,
            running: false,
            workflow_log: Vec::new(),
            background: None,
            should_quit: false,
            config_path,
            capture_enabled,
            workspace,
        };
        app.refresh()?;
        Ok(app)
    }

    pub fn set_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_error = false;
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_error = true;
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.stats = self.vaulta.stats()?;
        self.projects = self.vaulta.list_projects()?;
        self.technologies = self.vaulta.store().list_technologies()?;
        self.tags = self.vaulta.store().list_tags()?;
        self.load_screen()
    }

    pub fn switch_screen(&mut self, screen: Screen) -> Result<()> {
        self.previous_screen = self.screen;
        self.screen = screen;
        self.selected = 0;
        self.detail_open = matches!(screen, Screen::Help);
        self.search_focus = false;
        self.load_screen()
    }

    pub fn load_screen(&mut self) -> Result<()> {
        match self.screen {
            Screen::Dashboard => {
                self.stats = self.vaulta.stats()?;
            }
            Screen::Commands | Screen::Favorites | Screen::Recent => {
                self.load_commands()?;
            }
            Screen::Templates => {
                self.templates = self.vaulta.list_templates()?;
            }
            Screen::Workflows => {
                self.workflows = self.vaulta.list_workflows()?;
            }
            Screen::Projects => {
                self.projects = self.vaulta.list_projects()?;
            }
            Screen::Technologies => {
                self.technologies = self.vaulta.store().list_technologies()?;
                self.tags = self.vaulta.store().list_tags()?;
            }
            Screen::Capture => {
                let status = if self.captures_all {
                    None
                } else {
                    Some(CaptureStatus::New)
                };
                self.captures = self.vaulta.list_captures(status, 500)?;
            }
            Screen::Settings | Screen::Help => {}
        }
        self.clamp_selection();
        Ok(())
    }

    pub fn load_commands(&mut self) -> Result<()> {
        let favorites_only = self.screen == Screen::Favorites;
        if self.query.trim().is_empty() {
            if self.screen == Screen::Recent {
                let filter = self.filter.clone();
                self.commands = self
                    .vaulta
                    .recent_commands(200)?
                    .into_iter()
                    .filter(|command| {
                        filter
                            .project
                            .as_ref()
                            .map(|project| {
                                command
                                    .projects
                                    .iter()
                                    .any(|value| value.eq_ignore_ascii_case(project))
                            })
                            .unwrap_or(true)
                            && filter
                                .technology
                                .as_ref()
                                .map(|technology| {
                                    command
                                        .technologies
                                        .iter()
                                        .any(|value| value.eq_ignore_ascii_case(technology))
                                })
                                .unwrap_or(true)
                    })
                    .collect();
            } else {
                self.commands = self.vaulta.list_commands(&CommandFilter {
                    project: self.filter.project.clone(),
                    technology: self.filter.technology.clone(),
                    tag: self.filter.tag.clone(),
                    favorites_only,
                    limit: Some(500),
                    ..CommandFilter::default()
                })?;
            }
            self.command_hits = None;
        } else {
            let query = SearchQuery {
                text: self.query.clone(),
                project: self.filter.project.clone(),
                technology: self.filter.technology.clone(),
                tag: self.filter.tag.clone(),
                shell: None,
                favorites_only,
                sort: if self.screen == Screen::Recent {
                    SortBy::Recent
                } else {
                    SortBy::Relevance
                },
                limit: 200,
            };
            let response = self.vaulta.search(&query)?;
            self.last_search_ms = response.took_ms;
            self.commands = response
                .hits
                .iter()
                .map(|hit| hit.command.clone())
                .collect();
            self.command_hits = Some(response);
        }
        self.clamp_selection();
        Ok(())
    }

    pub fn clamp_selection(&mut self) {
        let len = self.current_len();
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    pub fn current_len(&self) -> usize {
        match self.screen {
            Screen::Commands | Screen::Favorites | Screen::Recent => self.commands.len(),
            Screen::Templates => self.templates.len(),
            Screen::Workflows => self.workflows.len(),
            Screen::Projects => self.projects.len(),
            Screen::Technologies => self.technologies.len(),
            Screen::Capture => self.captures.len(),
            _ => 0,
        }
    }

    pub fn selected_command(&self) -> Option<&Command> {
        self.commands.get(self.selected)
    }

    pub fn selected_template(&self) -> Option<&CommandTemplate> {
        self.templates.get(self.selected)
    }

    pub fn selected_workflow(&self) -> Option<&Workflow> {
        self.workflows.get(self.selected)
    }

    pub fn selected_project(&self) -> Option<&Project> {
        self.projects.get(self.selected)
    }

    pub fn selected_technology(&self) -> Option<&CountedName> {
        self.technologies.get(self.selected)
    }

    pub fn selected_capture(&self) -> Option<&CapturedEntry> {
        self.captures.get(self.selected)
    }

    pub fn hit_for(&self, id: &str) -> Option<&vaulta_core::SearchHit> {
        self.command_hits
            .as_ref()?
            .hits
            .iter()
            .find(|hit| hit.command.id == id)
    }

    pub fn current_project_name(&self) -> Option<String> {
        self.vaulta
            .current_project()
            .ok()
            .flatten()
            .map(|project| project.name)
            .or_else(|| self.workspace.as_ref().map(|w| w.name.clone()))
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.current_len();
        if len == 0 {
            return;
        }
        let next = self.selected as isize + delta;
        self.selected = next.clamp(0, len as isize - 1) as usize;
    }
}
