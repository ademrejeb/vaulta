//! Rendering for every screen and modal.

use ratatui::prelude::*;
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap};

use vaulta_core::models::{CapturedEntry, Command, Risk, Workflow};

use crate::state::{App, Modal, OutputModal, Palette, Screen};

const ACCENT: Color = Color::Cyan;
const DIM: Color = Color::DarkGray;
const SUCCESS: Color = Color::Green;
const WARNING: Color = Color::Yellow;
const DANGER: Color = Color::Red;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    if area.width < 72 || area.height < 20 {
        let message = Paragraph::new(vec![
            Line::from(Span::styled("Vaulta", Style::default().fg(ACCENT).bold())),
            Line::from("Terminal is too small."),
            Line::from(format!(
                "Need at least 72x20, have {}x{}.",
                area.width, area.height
            )),
        ])
        .wrap(Wrap { trim: true });
        frame.render_widget(message, area);
        return;
    }

    let [header, body, footer] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(8),
        Constraint::Length(2),
    ])
    .areas(area);
    render_header(frame, header, app);
    let [sidebar, main] =
        Layout::horizontal([Constraint::Length(24), Constraint::Min(30)]).areas(body);
    render_sidebar(frame, sidebar, app);
    render_main(frame, main, app);
    render_footer(frame, footer, app);

    if app.palette.is_some() {
        render_palette(frame, area, app);
    }
    if let Some(modal) = &app.modal {
        render_modal(frame, area, modal);
    }
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let project = app
        .current_project_name()
        .unwrap_or_else(|| "no project".to_string());
    let capture = if app.capture_enabled {
        Span::styled("capture on", Style::default().fg(SUCCESS))
    } else {
        Span::styled("capture off", Style::default().fg(DIM))
    };
    let mut line1 = vec![
        Span::styled("VAULTA", Style::default().fg(ACCENT).bold()),
        Span::styled("  command knowledge base", Style::default().fg(DIM)),
        Span::raw("   "),
        Span::styled(format!("@ {project}"), Style::default().fg(WARNING)),
        Span::raw("   "),
        capture,
        Span::raw("   "),
        Span::styled(
            format!(
                "{} commands · {} templates · {} workflows",
                app.stats.commands, app.stats.templates, app.stats.workflows
            ),
            Style::default().fg(DIM),
        ),
    ];
    if !app.filter.is_empty() {
        line1.push(Span::raw("   "));
        line1.push(Span::styled(
            format!("filter: {}", app.filter.summary()),
            Style::default().fg(ACCENT),
        ));
    }

    let mut search = vec![
        Span::styled(" / ", Style::default().fg(ACCENT).bold()),
        Span::raw(app.query.clone()),
    ];
    if app.search_focus {
        search.push(Span::styled("▌", Style::default().fg(ACCENT)));
    }
    if app.query.is_empty() && !app.search_focus {
        search.push(Span::styled(
            "search naturally: \"undo last commit but keep changes\"",
            Style::default().fg(DIM),
        ));
    }
    if let Some(hits) = &app.command_hits {
        if !hits.hits.is_empty() {
            search.push(Span::styled(
                format!(
                    "   {} hits · {} ms · {}",
                    hits.hits.len(),
                    app.last_search_ms,
                    hits.engine
                ),
                Style::default().fg(DIM),
            ));
        }
    }

    let block = Block::bordered()
        .title(Span::styled(" Vaulta ", Style::default().fg(ACCENT).bold()))
        .border_style(Style::default().fg(DIM));
    let paragraph = Paragraph::new(vec![Line::from(line1), Line::from(search)])
        .block(block)
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, area);
}

fn render_sidebar(frame: &mut Frame, area: Rect, app: &App) {
    let pending = app.stats.captured_pending;
    let items: Vec<ListItem> = Screen::ALL
        .iter()
        .enumerate()
        .map(|(index, screen)| {
            let mut label = format!("{} {}", index + 1, screen.label());
            if *screen == Screen::Capture && pending > 0 {
                label.push_str(&format!("  ({pending})"));
            }
            ListItem::new(Line::from(label))
        })
        .collect();
    let list = List::new(items)
        .block(
            Block::bordered()
                .title(Span::styled(" Navigate ", Style::default().fg(ACCENT)))
                .border_style(Style::default().fg(DIM)),
        )
        .highlight_style(Style::default().fg(Color::Black).bg(ACCENT).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.screen.index()));
    frame.render_stateful_widget(list, area, &mut state);
}

fn render_main(frame: &mut Frame, area: Rect, app: &App) {
    match app.screen {
        Screen::Dashboard => render_dashboard(frame, area, app),
        Screen::Commands | Screen::Favorites | Screen::Recent => render_commands(frame, area, app),
        Screen::Templates => render_templates(frame, area, app),
        Screen::Workflows => render_workflows(frame, area, app),
        Screen::Projects => render_projects(frame, area, app),
        Screen::Technologies => render_technologies(frame, area, app),
        Screen::Capture => render_captures(frame, area, app),
        Screen::Settings => render_settings(frame, area, app),
        Screen::Help => render_help_screen(frame, area),
    }
}

fn panel(title: &str) -> Block<'static> {
    Block::bordered()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(ACCENT),
        ))
        .border_style(Style::default().fg(DIM))
}

fn hint_line(text: impl Into<String>) -> Line<'static> {
    Line::from(Span::styled(text.into(), Style::default().fg(DIM)))
}

fn render_dashboard(frame: &mut Frame, area: Rect, app: &App) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);

    let mut stats = vec![
        Line::from(vec![
            Span::styled("Commands     ", Style::default().fg(DIM)),
            Span::styled(
                app.stats.commands.to_string(),
                Style::default().fg(ACCENT).bold(),
            ),
        ]),
        Line::from(vec![
            Span::styled("Favorites    ", Style::default().fg(DIM)),
            Span::raw(app.stats.favorites.to_string()),
        ]),
        Line::from(vec![
            Span::styled("Templates    ", Style::default().fg(DIM)),
            Span::raw(app.stats.templates.to_string()),
        ]),
        Line::from(vec![
            Span::styled("Workflows    ", Style::default().fg(DIM)),
            Span::raw(app.stats.workflows.to_string()),
        ]),
        Line::from(vec![
            Span::styled("Uses         ", Style::default().fg(DIM)),
            Span::raw(app.stats.total_uses.to_string()),
        ]),
        Line::from(vec![
            Span::styled("Captured     ", Style::default().fg(DIM)),
            Span::styled(
                format!("{} awaiting review", app.stats.captured_pending),
                if app.stats.captured_pending > 0 {
                    Style::default().fg(WARNING)
                } else {
                    Style::default().fg(DIM)
                },
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Top technologies",
            Style::default().fg(ACCENT).bold(),
        )),
    ];
    if app.stats.top_technologies.is_empty() {
        stats.push(hint_line("none yet"));
    }
    for item in app.stats.top_technologies.iter().take(6) {
        stats.push(Line::from(vec![
            Span::raw(format!("{:<16}", item.name)),
            Span::styled(item.count.to_string(), Style::default().fg(DIM)),
        ]));
    }
    if let Some(workspace) = &app.workspace {
        if !workspace.commands.is_empty() {
            stats.push(Line::from(""));
            stats.push(Line::from(vec![
                Span::styled("Workspace    ", Style::default().fg(DIM)),
                Span::styled(
                    format!("{} ({} detected)", workspace.name, workspace.commands.len()),
                    Style::default().fg(SUCCESS),
                ),
            ]));
            stats.push(hint_line("Ctrl+K → Auto-detect & save workspace"));
        }
    }
    stats.push(Line::from(""));
    stats.push(hint_line("Press / to search · ? for all shortcuts"));
    frame.render_widget(
        Paragraph::new(stats)
            .block(panel("Overview"))
            .wrap(Wrap { trim: false }),
        left,
    );

    let mut recent = Vec::new();
    if app.stats.recent.is_empty() {
        recent.push(hint_line("nothing used yet — run or copy a command"));
    }
    for command in &app.stats.recent {
        recent.push(Line::from(vec![
            Span::styled("• ", Style::default().fg(ACCENT)),
            Span::styled(command.name.clone(), Style::default().bold()),
            Span::styled(
                format!("  {}", truncate(&command.command, 40)),
                Style::default().fg(DIM),
            ),
        ]));
    }
    recent.push(Line::from(""));
    recent.push(Line::from(Span::styled(
        "Frequent",
        Style::default().fg(ACCENT).bold(),
    )));
    if app.stats.most_used.is_empty() {
        recent.push(hint_line("save a command with n"));
    }
    for command in app.stats.most_used.iter().take(6) {
        recent.push(Line::from(vec![
            Span::styled(
                format!("{:<3}", command.usage_count),
                Style::default().fg(DIM),
            ),
            Span::raw(truncate(&command.name, 32)),
        ]));
    }
    frame.render_widget(
        Paragraph::new(recent)
            .block(panel("Recent & most used"))
            .wrap(Wrap { trim: true }),
        right,
    );
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn render_commands(frame: &mut Frame, area: Rect, app: &App) {
    let title = match app.screen {
        Screen::Favorites => "Favorites",
        Screen::Recent => "Recent",
        _ => "Commands",
    };
    if app.commands.is_empty() {
        let message = if app.query.is_empty() {
            vec![
                Line::from("No commands here yet."),
                Line::from(""),
                hint_line("n  add a command"),
                hint_line("/  search"),
            ]
        } else {
            vec![
                Line::from(format!("No matches for “{}”.", app.query)),
                Line::from(""),
                hint_line("try different wording or Esc to clear"),
            ]
        };
        frame.render_widget(
            Paragraph::new(message)
                .block(panel(title))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }

    if app.detail_open {
        if let Some(command) = app.selected_command() {
            let lines = command_detail(app, command);
            frame.render_widget(
                Paragraph::new(lines)
                    .block(panel(&format!("{title} · detail")))
                    .wrap(Wrap { trim: false }),
                area,
            );
        }
        return;
    }

    let [list_area, preview_area] =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let items: Vec<ListItem> = app
        .commands
        .iter()
        .map(|command| {
            let score = app
                .hit_for(&command.id)
                .map(|hit| format!(" {:.1}", hit.score))
                .unwrap_or_default();
            let favorite = if command.favorite { "*" } else { " " };
            ListItem::new(vec![Line::from(vec![
                Span::styled(format!("{favorite} "), Style::default().fg(WARNING)),
                Span::styled(truncate(&command.name, 30), Style::default().bold()),
                Span::styled(score, Style::default().fg(DIM)),
                Span::raw(" "),
                Span::styled(truncate(&command.command, 34), Style::default().fg(DIM)),
            ])])
        })
        .collect();
    let list = List::new(items)
        .block(panel(&format!("{title} ({})", app.commands.len())))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(command) = app.selected_command() {
        let lines = command_detail(app, command);
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel("Preview"))
                .wrap(Wrap { trim: false }),
            preview_area,
        );
    }
}

fn risk_style(risk: Risk) -> Style {
    match risk {
        Risk::Informational => Style::default().fg(SUCCESS),
        Risk::Normal => Style::default().fg(Color::White),
        Risk::Elevated => Style::default().fg(WARNING),
        Risk::Destructive | Risk::Unknown => Style::default().fg(DANGER).bold(),
    }
}

fn command_detail(app: &App, command: &Command) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            command.name.clone(),
            Style::default().fg(ACCENT).bold(),
        )),
        Line::from(Span::styled(
            command.command.clone(),
            Style::default().fg(Color::LightCyan),
        )),
        Line::from(""),
    ];
    if !command.description.is_empty() {
        lines.push(Line::from(command.description.clone()));
        lines.push(Line::from(""));
    }
    lines.push(Line::from(vec![
        Span::styled("risk     ", Style::default().fg(DIM)),
        Span::styled(command.risk.to_string(), risk_style(command.risk)),
    ]));
    if !command.technologies.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("tech     ", Style::default().fg(DIM)),
            Span::raw(command.technologies.join(", ")),
        ]));
    }
    if !command.tags.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("tags     ", Style::default().fg(DIM)),
            Span::raw(command.tags.join(", ")),
        ]));
    }
    if !command.projects.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("projects ", Style::default().fg(DIM)),
            Span::raw(command.projects.join(", ")),
        ]));
    }
    lines.push(Line::from(vec![
        Span::styled("used     ", Style::default().fg(DIM)),
        Span::raw(format!(
            "{} time(s){}",
            command.usage_count,
            command
                .last_used_at
                .map(|value| format!(", last {}", vaulta_core::time::relative(value)))
                .unwrap_or_default()
        )),
    ]));
    if let Some(hit) = app.hit_for(&command.id) {
        if !hit.reasons.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "Why this matched",
                Style::default().fg(ACCENT).bold(),
            )));
            for reason in hit.reasons.iter().take(6) {
                lines.push(hint_line(format!("  · {reason}")));
            }
        }
    }
    lines.push(Line::from(""));
    let explanation = vaulta_core::explain::explain(&command.command);
    lines.push(Line::from(Span::styled(
        "What it does",
        Style::default().fg(ACCENT).bold(),
    )));
    lines.push(Line::from(explanation.summary));
    for part in explanation.parts.iter().take(8) {
        lines.push(Line::from(vec![
            Span::styled(format!("  {:<24}", part.segment), Style::default().fg(DIM)),
            Span::raw(part.meaning.clone()),
        ]));
    }
    if explanation.confidence == vaulta_core::explain::Confidence::Unavailable {
        lines.push(hint_line(
            "  Vaulta cannot confidently explain this command.",
        ));
    }
    if !command.notes.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Notes",
            Style::default().fg(ACCENT).bold(),
        )));
        lines.push(Line::from(command.notes.clone()));
    }
    lines.push(Line::from(""));
    let assessment = vaulta_core::risk::classify(&command.command);
    if !assessment.reasons.is_empty() {
        lines.push(Line::from(Span::styled(
            "Safety",
            Style::default().fg(ACCENT).bold(),
        )));
        for reason in assessment.reasons.iter().take(4) {
            lines.push(hint_line(format!("  - {reason}")));
        }
    }
    lines.push(Line::from(""));
    lines.push(hint_line(format!("id {}", command.id)));
    lines
}

fn render_templates(frame: &mut Frame, area: Rect, app: &App) {
    if app.templates.is_empty() {
        let message = vec![
            Line::from("No templates yet."),
            Line::from(""),
            hint_line("create one: vaulta template add --name \"Logs\" --content \"docker logs -f {{container}}\""),
        ];
        frame.render_widget(Paragraph::new(message).block(panel("Templates")), area);
        return;
    }
    let [list_area, preview_area] =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(area);
    let items: Vec<ListItem> = app
        .templates
        .iter()
        .map(|template| {
            ListItem::new(Line::from(vec![
                Span::styled(truncate(&template.name, 22), Style::default().bold()),
                Span::raw(" "),
                Span::styled(
                    format!("{} var", template.variables.len()),
                    Style::default().fg(DIM),
                ),
            ]))
        })
        .collect();
    let list = List::new(items)
        .block(panel(&format!("Templates ({})", app.templates.len())))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(template) = app.selected_template() {
        let mut lines = vec![
            Line::from(Span::styled(
                template.name.clone(),
                Style::default().fg(ACCENT).bold(),
            )),
            Line::from(Span::styled(
                template.content.clone(),
                Style::default().fg(Color::LightCyan),
            )),
            Line::from(""),
        ];
        if !template.description.is_empty() {
            lines.push(Line::from(template.description.clone()));
            lines.push(Line::from(""));
        }
        if !template.variables.is_empty() {
            lines.push(Line::from(Span::styled(
                "Variables",
                Style::default().fg(ACCENT).bold(),
            )));
            for variable in &template.variables {
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("  {{ {} }}", variable.name),
                        Style::default().fg(Color::LightCyan),
                    ),
                    Span::styled(
                        format!(
                            "  {} {}{}",
                            variable.kind.as_str(),
                            if variable.required {
                                "required"
                            } else {
                                "optional"
                            },
                            variable
                                .default
                                .as_ref()
                                .map(|value| format!(" · default {value}"))
                                .unwrap_or_default()
                        ),
                        Style::default().fg(DIM),
                    ),
                ]));
            }
        }
        lines.push(Line::from(""));
        lines.push(hint_line("u  fill variables and copy the command"));
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel("Template"))
                .wrap(Wrap { trim: false }),
            preview_area,
        );
    }
}

fn render_workflows(frame: &mut Frame, area: Rect, app: &App) {
    if app.workflows.is_empty() {
        let message = vec![
            Line::from("No workflows yet."),
            Line::from(""),
            hint_line("create one: vaulta workflow add --name \"Restart\" --step \"Stop::docker compose down\""),
        ];
        frame.render_widget(Paragraph::new(message).block(panel("Workflows")), area);
        return;
    }
    let [list_area, detail_area] =
        Layout::horizontal([Constraint::Percentage(40), Constraint::Percentage(60)]).areas(area);
    let items: Vec<ListItem> = app
        .workflows
        .iter()
        .map(|workflow| {
            let status = workflow
                .last_status
                .map(|status| status.to_string())
                .unwrap_or_else(|| "never run".to_string());
            ListItem::new(vec![
                Line::from(Span::styled(
                    truncate(&workflow.name, 26),
                    Style::default().bold(),
                )),
                Line::from(Span::styled(
                    format!("{} steps · {status}", workflow.steps.len()),
                    Style::default().fg(DIM),
                )),
            ])
        })
        .collect();
    let list = List::new(items)
        .block(panel(&format!("Workflows ({})", app.workflows.len())))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(workflow) = app.selected_workflow() {
        let mut lines = workflow_lines(workflow);
        if !app.workflow_log.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                if app.running {
                    "Running"
                } else {
                    "Last run log"
                },
                Style::default().fg(ACCENT).bold(),
            )));
            for entry in app.workflow_log.iter().rev().take(18).rev() {
                lines.push(Line::from(entry.clone()));
            }
        }
        lines.push(Line::from(""));
        lines.push(hint_line("R  run workflow · Enter  steps · d  delete"));
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel("Workflow"))
                .wrap(Wrap { trim: false }),
            detail_area,
        );
    }
}

fn workflow_lines(workflow: &Workflow) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        workflow.name.clone(),
        Style::default().fg(ACCENT).bold(),
    ))];
    if !workflow.description.is_empty() {
        lines.push(Line::from(workflow.description.clone()));
    }
    lines.push(Line::from(vec![
        Span::styled("on error ", Style::default().fg(DIM)),
        Span::raw(if workflow.continue_on_error {
            "continue"
        } else {
            "stop"
        }),
    ]));
    lines.push(Line::from(""));
    for (index, step) in workflow.ordered_steps().iter().enumerate() {
        lines.push(Line::from(vec![
            Span::styled(format!("{:>2}. ", index + 1), Style::default().fg(DIM)),
            Span::styled(step.name.clone(), Style::default().bold()),
            Span::styled(format!("  {}", step.risk), risk_style(step.risk)),
        ]));
        lines.push(Line::from(Span::styled(
            format!("    {}", step.command),
            Style::default().fg(Color::LightCyan),
        )));
    }
    if let (Some(last), Some(status)) = (workflow.last_run_at, workflow.last_status) {
        lines.push(Line::from(""));
        lines.push(hint_line(format!(
            "last run {} · {}",
            vaulta_core::time::relative(last),
            status
        )));
    }
    lines
}

fn render_projects(frame: &mut Frame, area: Rect, app: &App) {
    if app.projects.is_empty() {
        let message = vec![
            Line::from("No projects yet."),
            Line::from(""),
            hint_line("create one: vaulta project add Techverse --dir C:/work/techverse --tech rust,docker"),
        ];
        frame.render_widget(Paragraph::new(message).block(panel("Projects")), area);
        return;
    }
    let [list_area, detail_area] =
        Layout::horizontal([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(area);
    let current = app.current_project_name();
    let items: Vec<ListItem> = app
        .projects
        .iter()
        .map(|project| {
            let marker = if current.as_deref() == Some(project.name.as_str()) {
                "●"
            } else {
                " "
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!("{marker} "), Style::default().fg(SUCCESS)),
                Span::styled(project.name.clone(), Style::default().bold()),
            ]))
        })
        .collect();
    let list = List::new(items)
        .block(panel(&format!("Projects ({})", app.projects.len())))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(project) = app.selected_project() {
        let mut lines = vec![Line::from(Span::styled(
            project.name.clone(),
            Style::default().fg(ACCENT).bold(),
        ))];
        if !project.description.is_empty() {
            lines.push(Line::from(project.description.clone()));
        }
        if let Some(directory) = &project.directory {
            lines.push(Line::from(vec![
                Span::styled("directory ", Style::default().fg(DIM)),
                Span::raw(directory.clone()),
            ]));
        }
        if !project.technologies.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("tech      ", Style::default().fg(DIM)),
                Span::raw(project.technologies.join(", ")),
            ]));
        }
        if !project.tags.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("tags      ", Style::default().fg(DIM)),
                Span::raw(project.tags.join(", ")),
            ]));
        }
        lines.push(Line::from(""));
        lines.push(hint_line("Enter  set as current project"));
        lines.push(hint_line(
            "commands associated with a project are suggested first",
        ));
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel("Project"))
                .wrap(Wrap { trim: false }),
            detail_area,
        );
    }
}

fn render_technologies(frame: &mut Frame, area: Rect, app: &App) {
    let [tech_area, tag_area] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);
    let tech_items: Vec<ListItem> = app
        .technologies
        .iter()
        .map(|item| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:<20}", truncate(&item.name, 20)),
                    Style::default().bold(),
                ),
                Span::styled(item.count.to_string(), Style::default().fg(DIM)),
            ]))
        })
        .collect();
    let tech_list = List::new(tech_items)
        .block(panel("Technologies"))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(tech_list, tech_area, &mut state);

    let lines: Vec<Line> = if app.tags.is_empty() {
        vec![hint_line("no tags yet")]
    } else {
        app.tags
            .iter()
            .map(|tag| {
                Line::from(vec![
                    Span::styled(
                        format!("#{:<18}", truncate(&tag.name, 18)),
                        Style::default().fg(Color::LightCyan),
                    ),
                    Span::styled(tag.count.to_string(), Style::default().fg(DIM)),
                ])
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("Tags"))
            .wrap(Wrap { trim: true }),
        tag_area,
    );
}

fn capture_line(capture: &CapturedEntry) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            capture.executed_at.format("%H:%M").to_string(),
            Style::default().fg(DIM),
        ),
        Span::raw(" "),
        Span::styled(
            format!("{:<10}", capture.shell.as_str()),
            Style::default().fg(ACCENT),
        ),
        Span::raw(truncate(&capture.command, 52)),
        if capture.redacted {
            Span::styled("  [redacted]", Style::default().fg(WARNING))
        } else {
            Span::raw("")
        },
    ])
}

fn render_captures(frame: &mut Frame, area: Rect, app: &App) {
    if app.captures.is_empty() {
        let message = vec![
            Line::from("No captured commands."),
            Line::from(""),
            hint_line("capture is opt-in: vaulta capture enable, then vaulta init"),
            hint_line("s  ingest spool now · a  show all captures"),
        ];
        frame.render_widget(Paragraph::new(message).block(panel("Captured")), area);
        return;
    }
    let [list_area, detail_area] =
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let items: Vec<ListItem> = app
        .captures
        .iter()
        .map(|capture| ListItem::new(capture_line(capture)))
        .collect();
    let list = List::new(items)
        .block(panel(&format!(
            "Captured ({}){}",
            app.captures.len(),
            if app.captures_all {
                " · all"
            } else {
                " · new"
            }
        )))
        .highlight_style(Style::default().bg(Color::DarkGray).fg(Color::White).bold())
        .highlight_symbol("› ");
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, list_area, &mut state);

    if let Some(capture) = app.selected_capture() {
        let risk = vaulta_core::risk::classify(&capture.command).risk;
        let mut lines = vec![
            Line::from(Span::styled(
                capture.command.clone(),
                Style::default().fg(Color::LightCyan),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled("shell ", Style::default().fg(DIM)),
                Span::raw(capture.shell.to_string()),
            ]),
            Line::from(vec![
                Span::styled("risk  ", Style::default().fg(DIM)),
                Span::styled(risk.to_string(), risk_style(risk)),
            ]),
            Line::from(vec![
                Span::styled("when  ", Style::default().fg(DIM)),
                Span::raw(capture.executed_at.to_string()),
            ]),
        ];
        if let Some(cwd) = &capture.cwd {
            lines.push(Line::from(vec![
                Span::styled("cwd   ", Style::default().fg(DIM)),
                Span::raw(cwd.clone()),
            ]));
        }
        if capture.redacted {
            lines.push(Line::from(Span::styled(
                "secrets were redacted before storage (best effort)",
                Style::default().fg(WARNING),
            )));
        }
        lines.push(Line::from(""));
        lines.push(hint_line("p  promote · i  ignore · d  delete"));
        frame.render_widget(
            Paragraph::new(lines)
                .block(panel("Capture"))
                .wrap(Wrap { trim: false }),
            detail_area,
        );
    }
}

fn render_settings(frame: &mut Frame, area: Rect, app: &App) {
    let config = app.vaulta.config();
    let paths = app.vaulta.paths();
    let current = app
        .current_project_name()
        .unwrap_or_else(|| "none".to_string());
    let lines = vec![
        Line::from(Span::styled(
            "Configuration",
            Style::default().fg(ACCENT).bold(),
        )),
        Line::from(vec![
            Span::styled("file        ", Style::default().fg(DIM)),
            Span::raw(paths.config_path.display().to_string()),
        ]),
        Line::from(vec![
            Span::styled("database    ", Style::default().fg(DIM)),
            Span::raw(paths.db_path.display().to_string()),
        ]),
        Line::from(vec![
            Span::styled("data        ", Style::default().fg(DIM)),
            Span::raw(paths.data_dir.display().to_string()),
        ]),
        Line::from(vec![
            Span::styled("current prj ", Style::default().fg(DIM)),
            Span::raw(current),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Behaviour",
            Style::default().fg(ACCENT).bold(),
        )),
        Line::from(format!(
            "default shell        {}",
            config.general.default_shell
        )),
        Line::from(format!(
            "confirm execution    {}",
            config.general.confirm_execution
        )),
        Line::from(format!(
            "max search results   {}",
            config.search.max_results
        )),
        Line::from(format!(
            "fuzzy / intent       {} / {}",
            config.search.fuzzy_enabled, config.search.intent_enabled
        )),
        Line::from(format!(
            "semantic enabled     {} (no provider ships; lexical fallback)",
            config.search.semantic_enabled
        )),
        Line::from(format!("capture enabled      {}", app.capture_enabled)),
        Line::from(format!(
            "redact secrets       {}",
            config.capture.redact_secrets
        )),
        Line::from(format!(
            "exclude patterns     {}",
            config.capture.exclude_patterns.len()
        )),
        Line::from(format!("theme                {}", config.ui.theme)),
        Line::from(""),
        Line::from(Span::styled(
            "Device & sync",
            Style::default().fg(ACCENT).bold(),
        )),
        Line::from(format!(
            "device id             {}",
            app.vaulta.device_id().unwrap_or_default()
        )),
        Line::from(""),
        hint_line("edit settings with: vaulta config set <key> <value>"),
        hint_line("c  copy the configuration path"),
        hint_line("vaulta doctor checks database, hooks and clipboard"),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("Settings"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let status_style = if app.status_error {
        Style::default().fg(DANGER)
    } else {
        Style::default().fg(SUCCESS)
    };
    let status = if app.status.is_empty() {
        if let Some(current) = app.current_project_name() {
            format!("ready · project {current}")
        } else {
            "ready".to_string()
        }
    } else {
        app.status.clone()
    };
    let hints = if app.search_focus {
        "typing searches · Enter open · Esc clear · Ctrl+K palette"
    } else if app.running {
        "running in background · workflow steps may ask for confirmation"
    } else {
        "j/k move · Enter open · / search · n new · c copy · r run · f favorite · d delete · R run workflow · ? help · q quit"
    };
    let paragraph = Paragraph::new(vec![
        Line::from(Span::styled(status, status_style)),
        hint_line(hints),
    ]);
    frame.render_widget(paragraph, area);
}

fn centered(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(area);
    Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(vertical[1])[1]
}

fn render_modal(frame: &mut Frame, area: Rect, modal: &Modal) {
    match modal {
        Modal::Confirm(confirm) => {
            let popup = centered(area, 60, 32);
            frame.render_widget(Clear, popup);
            let mut lines: Vec<Line> = confirm
                .message
                .iter()
                .map(|line| Line::from(line.clone()))
                .collect();
            lines.push(Line::from(""));
            lines.push(hint_line("y / Enter  confirm      n / Esc  cancel"));
            frame.render_widget(
                Paragraph::new(lines)
                    .block(
                        Block::bordered()
                            .title(Span::styled(
                                format!(" {} ", confirm.title),
                                Style::default().fg(WARNING).bold(),
                            ))
                            .border_style(Style::default().fg(WARNING)),
                    )
                    .wrap(Wrap { trim: false }),
                popup,
            );
        }
        Modal::Input(input) => {
            let popup = centered(area, 66, 24);
            frame.render_widget(Clear, popup);
            let lines = vec![
                Line::from(Span::styled(input.prompt.clone(), Style::default().fg(DIM))),
                Line::from(""),
                Line::from(vec![
                    Span::styled(input.value.clone(), Style::default().fg(Color::LightCyan)),
                    Span::styled("▌", Style::default().fg(ACCENT)),
                ]),
                Line::from(""),
                hint_line("Enter  submit      Esc  cancel"),
            ];
            frame.render_widget(
                Paragraph::new(lines)
                    .block(
                        Block::bordered()
                            .title(Span::styled(
                                format!(" {} ", input.title),
                                Style::default().fg(ACCENT).bold(),
                            ))
                            .border_style(Style::default().fg(ACCENT)),
                    )
                    .wrap(Wrap { trim: false }),
                popup,
            );
        }
        Modal::Help => {
            let popup = centered(area, 78, 78);
            frame.render_widget(Clear, popup);
            let lines = help_lines();
            frame.render_widget(
                Paragraph::new(lines)
                    .block(
                        Block::bordered()
                            .title(Span::styled(
                                " Keyboard shortcuts ",
                                Style::default().fg(ACCENT).bold(),
                            ))
                            .border_style(Style::default().fg(ACCENT)),
                    )
                    .wrap(Wrap { trim: false }),
                popup,
            );
        }
        Modal::Output(output) => render_output(frame, area, output),
        Modal::WorkflowConfirm(confirm) => {
            let popup = centered(area, 66, 40);
            frame.render_widget(Clear, popup);
            let mut lines = vec![
                Line::from(Span::styled(
                    confirm.step_name.clone(),
                    Style::default().bold(),
                )),
                Line::from(Span::styled(
                    confirm.command.clone(),
                    Style::default().fg(Color::LightCyan),
                )),
                Line::from(""),
                Line::from(vec![
                    Span::styled("risk  ", Style::default().fg(DIM)),
                    Span::styled(confirm.risk.to_string(), risk_style(confirm.risk)),
                ]),
            ];
            for reason in confirm.reasons.iter().take(6) {
                lines.push(hint_line(format!("  - {reason}")));
            }
            lines.push(Line::from(""));
            lines.push(hint_line(
                "y / Enter  run this step      n / Esc  cancel workflow",
            ));
            frame.render_widget(
                Paragraph::new(lines)
                    .block(
                        Block::bordered()
                            .title(Span::styled(
                                " Confirm risky step ",
                                Style::default().fg(DANGER).bold(),
                            ))
                            .border_style(Style::default().fg(DANGER)),
                    )
                    .wrap(Wrap { trim: false }),
                popup,
            );
        }
    }
}

fn render_output(frame: &mut Frame, area: Rect, output: &OutputModal) {
    let popup = centered(area, 82, 72);
    frame.render_widget(Clear, popup);
    let lines: Vec<Line> = output
        .lines
        .iter()
        .map(|line| Line::from(line.clone()))
        .collect();
    let color = if output.success { SUCCESS } else { DANGER };
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::bordered()
                    .title(Span::styled(
                        format!(" {} ", output.title),
                        Style::default().fg(color).bold(),
                    ))
                    .border_style(Style::default().fg(color)),
            )
            .wrap(Wrap { trim: false })
            .scroll((output.scroll, 0)),
        popup,
    );
}

fn render_palette(frame: &mut Frame, area: Rect, app: &App) {
    let Some(palette) = app.palette.as_ref() else {
        return;
    };
    render_palette_inner(frame, area, palette);
}

fn render_palette_inner(frame: &mut Frame, area: Rect, palette: &Palette) {
    let popup = centered(area, 62, 62);
    frame.render_widget(Clear, popup);
    let filtered = palette.filtered();
    let mut lines = vec![
        Line::from(vec![
            Span::styled("› ", Style::default().fg(ACCENT)),
            Span::raw(palette.query.clone()),
            Span::styled("▌", Style::default().fg(ACCENT)),
        ]),
        Line::from(""),
    ];
    for (index, item) in filtered.iter().enumerate() {
        let style = if index == palette.selected {
            Style::default().fg(Color::Black).bg(ACCENT).bold()
        } else {
            Style::default()
        };
        lines.push(Line::from(vec![
            Span::styled(format!(" {:<34}", item.label), style),
            Span::styled(
                format!(" {:?}", item.action)
                    .replace("Screen(", "")
                    .replace(')', ""),
                Style::default().fg(DIM),
            ),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(hint_line(
        "type to filter · ↑/↓ choose · Enter run · Esc close",
    ));
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::bordered()
                    .title(Span::styled(
                        " Command palette ",
                        Style::default().fg(ACCENT).bold(),
                    ))
                    .border_style(Style::default().fg(ACCENT)),
            )
            .wrap(Wrap { trim: false }),
        popup,
    );
}

fn help_lines() -> Vec<Line<'static>> {
    let rows = [
        (
            "/",
            "focus search (type naturally, Enter opens the best match)",
        ),
        ("Ctrl+K", "command palette"),
        ("n", "new command"),
        ("e / E", "edit name / description"),
        ("d", "delete selected item (confirmation)"),
        ("f", "toggle favorite"),
        ("c", "copy selected command (or resolved template)"),
        ("r", "run selected command with risk confirmation"),
        ("R", "run selected workflow"),
        ("u", "use template: fill variables, resolve and copy"),
        ("p", "promote captured command"),
        ("i", "ignore captured command"),
        ("a", "toggle new/all captures"),
        ("s", "ingest shell spool now"),
        ("j / k", "move selection"),
        ("g / G", "first / last"),
        ("Tab / 1-9", "switch screen"),
        ("Enter", "open detail / activate"),
        ("Esc", "back / close / clear"),
        ("Ctrl+R", "reload data"),
        ("?", "this help"),
        ("q", "quit"),
    ];
    let mut lines = Vec::new();
    for (key, description) in rows {
        lines.push(Line::from(vec![
            Span::styled(format!("  {:<9}", key), Style::default().fg(ACCENT).bold()),
            Span::raw(description),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(hint_line(
        "Capture is opt-in. Vaulta never executes anything without confirmation.",
    ));
    lines
}

fn render_help_screen(frame: &mut Frame, area: Rect) {
    frame.render_widget(
        Paragraph::new(help_lines())
            .block(panel("Help"))
            .wrap(Wrap { trim: false }),
        area,
    );
}
