//! Two-column TUI. Left: unique (client, comment) pairs. Right: the hovered
//! comment's segments + live timer. Bottom: running/paused state + messages.
//!
//! Keys: j/k move, o new comment, i new segment for hovered, space pause/resume,
//! d delete hovered comment (confirm), q quit (ends running segment).

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{Constraint, Layout},
    style::{Modifier, Style, Stylize},
    text::Line,
    widgets::{Block, List, ListItem, ListState, Paragraph},
};
use std::time::Duration;

use crate::db::{Filter, Store, Task};
use crate::time::{fmt_clock, fmt_datetime, now, whole_minutes};

type Key = (String, String); // (client, comment)

struct Group {
    client: String,
    comment: String,
    tasks: Vec<Task>,
}

impl Group {
    fn key(&self) -> Key {
        (self.client.clone(), self.comment.clone())
    }
    fn running(&self) -> Option<&Task> {
        self.tasks.iter().find(|t| t.elapsed.is_none())
    }
}

enum Mode {
    Normal,
    New {
        comment: String,
        client: String,
        on_client: bool,
    },
    ConfirmDelete,
}

struct App {
    store: Store,
    filter: Filter,
    offset: i64,
    groups: Vec<Group>,
    list: ListState,
    mode: Mode,
    paused: Option<Key>,
    status: String,
    quit: bool,
}

pub fn run(store: Store, filter: Filter, offset: i64) -> Result<()> {
    let recovered = store.recover_open()?;
    let mut app = App {
        store,
        filter,
        offset,
        groups: Vec::new(),
        list: ListState::default(),
        mode: Mode::Normal,
        paused: None,
        status: if recovered > 0 {
            format!("zeroed {recovered} segment(s) left open by a previous crash")
        } else {
            String::new()
        },
        quit: false,
    };
    app.reload(None)?;

    let mut term = ratatui::init();
    let res = app.event_loop(&mut term);
    ratatui::restore();
    // Closing the app always ends the running segment.
    let ended = app.store.end_active(now());
    res?;
    ended?;
    Ok(())
}

impl App {
    fn event_loop(&mut self, term: &mut DefaultTerminal) -> Result<()> {
        while !self.quit {
            term.draw(|f| self.draw(f))?;
            if event::poll(Duration::from_millis(250))? {
                if let Event::Key(k) = event::read()? {
                    if k.kind == KeyEventKind::Press {
                        if let Err(e) = self.on_key(k) {
                            self.status = format!("error: {e:#}");
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Re-query and regroup; keep selection on `select` (or the current key).
    fn reload(&mut self, select: Option<Key>) -> Result<()> {
        let keep = select.or_else(|| self.selected().map(Group::key));
        let mut groups: Vec<Group> = Vec::new();
        for t in self.store.list(&self.filter)? {
            match groups
                .iter_mut()
                .find(|g| g.client == t.client && g.comment == t.comment)
            {
                Some(g) => g.tasks.push(t),
                None => groups.push(Group {
                    client: t.client.clone(),
                    comment: t.comment.clone(),
                    tasks: vec![t],
                }),
            }
        }
        // Most recently worked first.
        groups.sort_by_key(|g| std::cmp::Reverse(g.tasks.iter().map(|t| t.start).max()));
        self.groups = groups;
        let idx = keep
            .and_then(|k| self.groups.iter().position(|g| g.key() == k))
            .or(if self.groups.is_empty() {
                None
            } else {
                Some(0)
            });
        self.list.select(idx);
        Ok(())
    }

    fn selected(&self) -> Option<&Group> {
        self.list.selected().and_then(|i| self.groups.get(i))
    }

    fn running(&self) -> Option<&Task> {
        self.groups.iter().find_map(Group::running)
    }

    fn start(&mut self, key: Key) -> Result<()> {
        self.store.start_task(&key.0, &key.1, now())?;
        self.paused = None;
        self.status.clear();
        self.reload(Some(key))
    }

    fn on_key(&mut self, k: KeyEvent) -> Result<()> {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.quit = true;
            return Ok(());
        }
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => self.on_normal(k),
            Mode::ConfirmDelete => {
                if k.code == KeyCode::Char('y') {
                    if let Some(g) = self.selected() {
                        let (client, comment) = g.key();
                        let n = self.store.remove_comment(&client, &comment)?;
                        if self.paused.as_ref() == Some(&(client, comment.clone())) {
                            self.paused = None;
                        }
                        self.status = format!("deleted {n} segment(s) of {comment}");
                        self.reload(None)?;
                    }
                } else {
                    self.status = "delete cancelled".into();
                }
                Ok(())
            }
            Mode::New {
                mut comment,
                mut client,
                mut on_client,
            } => {
                let client_locked = self.filter.client.is_some();
                match k.code {
                    KeyCode::Esc => return Ok(()),
                    KeyCode::Tab if !client_locked => on_client = !on_client,
                    KeyCode::Backspace => {
                        if on_client {
                            client.pop();
                        } else {
                            comment.pop();
                        }
                    }
                    KeyCode::Char(c) => {
                        if on_client {
                            client.push(c);
                        } else {
                            comment.push(c);
                        }
                    }
                    KeyCode::Enter => {
                        let (comment_t, client_t) = (comment.trim(), client.trim());
                        if comment_t.is_empty() {
                            on_client = false;
                        } else if client_t.is_empty() {
                            on_client = true;
                        } else {
                            return self.start((client_t.to_string(), comment_t.to_string()));
                        }
                    }
                    _ => {}
                }
                self.mode = Mode::New {
                    comment,
                    client,
                    on_client,
                };
                Ok(())
            }
        }
    }

    fn on_normal(&mut self, k: KeyEvent) -> Result<()> {
        let running = self.running().is_some();
        match k.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Char('j') | KeyCode::Down => {
                if !self.groups.is_empty() {
                    self.list.select_next();
                    let max = self.groups.len() - 1;
                    if self.list.selected().is_some_and(|i| i > max) {
                        self.list.select(Some(max));
                    }
                }
            }
            KeyCode::Char('k') | KeyCode::Up => self.list.select_previous(),
            KeyCode::Char('g') => {
                if !self.groups.is_empty() {
                    self.list.select_first();
                }
            }
            KeyCode::Char('G') => {
                if !self.groups.is_empty() {
                    self.list.select_last();
                }
            }
            KeyCode::Char('o') | KeyCode::Char('i') if running => {
                self.status = "pause (space) the running task first".into();
            }
            KeyCode::Char('o') => {
                self.mode = Mode::New {
                    comment: String::new(),
                    client: self.filter.client.clone().unwrap_or_default(),
                    on_client: false,
                };
            }
            KeyCode::Char('i') => {
                if let Some(key) = self.selected().map(Group::key) {
                    self.start(key)?;
                }
            }
            KeyCode::Char(' ') => {
                if let Some(t) = self.running() {
                    let key = (t.client.clone(), t.comment.clone());
                    self.store.end_active(now())?;
                    self.status = format!("paused {}", key.1);
                    self.paused = Some(key);
                    self.reload(None)?;
                } else if let Some(key) = self.paused.clone() {
                    self.start(key)?;
                } else {
                    self.status = "nothing paused; use i or o to start".into();
                }
            }
            KeyCode::Char('d') => match self.selected() {
                Some(g) if g.running().is_some() => {
                    self.status = "pause (space) before deleting the running task".into();
                }
                Some(g) => {
                    self.status = format!(
                        "delete all {} segment(s) of {}? (y/n)",
                        g.tasks.len(),
                        g.comment
                    );
                    self.mode = Mode::ConfirmDelete;
                }
                None => {}
            },
            _ => {}
        }
        Ok(())
    }

    fn draw(&mut self, f: &mut Frame) {
        let t = now();
        let [main, bar] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(35), Constraint::Percentage(65)])
                .areas(main);

        // Left: unique comments.
        let show_client = self.filter.client.is_none();
        let items: Vec<ListItem> = self
            .groups
            .iter()
            .map(|g| {
                let mark = if g.running().is_some() {
                    "● "
                } else if self.paused.as_ref() == Some(&g.key()) {
                    "‖ "
                } else {
                    "  "
                };
                let mut s = format!("{mark}{}", g.comment);
                if show_client {
                    s.push_str(&format!("  ({})", g.client));
                }
                ListItem::new(s)
            })
            .collect();
        let mut title = String::from(" tasks ");
        if let Some(c) = &self.filter.client {
            title = format!(" tasks · {c} ");
        }
        let list = List::new(items)
            .block(Block::bordered().title(title))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
        f.render_stateful_widget(list, left, &mut self.list);

        // Right: new-task form, or hovered comment detail.
        let detail: Vec<Line> = match &self.mode {
            Mode::New {
                comment,
                client,
                on_client,
            } => {
                let cur = |on: bool| if on { "▏" } else { "" };
                vec![
                    Line::from("New task  (enter: next/submit · tab: switch field · esc: cancel)"),
                    Line::from(""),
                    Line::from(format!("comment: {comment}{}", cur(!on_client))),
                    Line::from(format!(
                        "client:  {client}{}{}",
                        cur(*on_client),
                        if self.filter.client.is_some() {
                            "  (filtered)"
                        } else {
                            ""
                        }
                    )),
                ]
            }
            _ => match self.selected() {
                None => vec![Line::from("no tasks — press o to start one")],
                Some(g) => {
                    let rate = g.tasks.first().map(|t| t.rate).unwrap_or(0.0);
                    let total: i64 = g.tasks.iter().map(|x| x.secs(t)).sum();
                    let timer = match g.running() {
                        Some(r) => format!("{}  running", fmt_clock(r.secs(t))),
                        None => format!("{}  stopped", fmt_clock(0)),
                    };
                    let mut lines = vec![
                        Line::from(timer).bold(),
                        Line::from(""),
                        Line::from(format!("comment: {}", g.comment)),
                        Line::from(format!("client:  {} (${rate}/hr)", g.client)),
                        Line::from(format!(
                            "total:   {}  ({} min, ${:.2})",
                            fmt_clock(total),
                            whole_minutes(total),
                            whole_minutes(total) as f64 / 60.0 * rate
                        )),
                        Line::from(""),
                        Line::from("segments:").bold(),
                    ];
                    for x in g.tasks.iter().rev() {
                        let len = match x.elapsed {
                            Some(e) => format!("{} min", whole_minutes(e)),
                            None => "running".into(),
                        };
                        lines.push(Line::from(format!(
                            "  #{:<5} {}  {}",
                            x.id,
                            fmt_datetime(x.start, self.offset),
                            len
                        )));
                    }
                    lines
                }
            },
        };
        f.render_widget(
            Paragraph::new(detail).block(Block::bordered().title(" detail ")),
            right,
        );

        // Bottom bar.
        let state = match (self.running(), &self.paused) {
            (Some(r), _) => format!("● {} {}", r.comment, fmt_clock(r.secs(t))),
            (None, Some((_, c))) => format!("‖ {c} paused"),
            (None, None) => "idle".into(),
        };
        let hints = "g/j/k/G o i space d q";
        f.render_widget(
            Paragraph::new(format!(" {state} │ {} │ {hints}", self.status)),
            bar,
        );
    }
}
