use chrono::Local;
use clap::Parser;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::{Backend, CrosstermBackend},
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io;
use std::io::IsTerminal;

use ferment::{
    compute_entropy, contamination_level, contamination_score, load_batch,
    microbial_stage, predict_peak_ripeness, save_batch, Batch, LogEntry,
};

#[derive(Parser, Debug)]
#[command(name = "ferment")]
#[command(about = "Fermentation tracker with entropy, phase transitions, and microbial succession")]
struct Cli {
    /// List all batches as JSON
    #[arg(long)]
    list: bool,

    /// Print summary for a batch
    #[arg(long, value_name = "NAME")]
    summary: Option<String>,

    /// Add a log entry to a batch
    #[arg(long, value_name = "NAME")]
    add_log: Option<String>,

    /// Temperature for new log (with --add-log)
    #[arg(long)]
    temperature: Option<f64>,

    /// pH for new log (with --add-log)
    #[arg(long)]
    ph: Option<f64>,

    /// Taste notes for new log (with --add-log)
    #[arg(long)]
    notes: Option<String>,

    /// Appearance for new log (with --add-log)
    #[arg(long, default_value = "normal")]
    appearance: String,

    /// Oxygen exposed for new log (with --add-log)
    #[arg(long)]
    oxygen: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Cli::parse();

    if std::io::stdin().is_terminal() && !args.list && args.summary.is_none() && args.add_log.is_none() {
        run_tui()?;
    } else {
        run_cli(args)?;
    }
    Ok(())
}

fn run_cli(args: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if args.list {
        let batches = ferment::list_batches()?;
        println!("{}", serde_json::to_string_pretty(&batches)?);
        return Ok(());
    }

    if let Some(name) = args.summary {
        let batch = load_batch(&name)?;
        print_summary(&batch);
        return Ok(());
    }

    if let Some(name) = args.add_log {
        let mut batch = load_batch(&name)?;
        let entry = LogEntry {
            date: Local::now().naive_local().date(),
            temperature: args.temperature.unwrap_or(20.0),
            ph: args.ph,
            taste_notes: args.notes.unwrap_or_default(),
            appearance: args.appearance,
            oxygen_exposed: args.oxygen,
        };
        batch.logs.push(entry);
        save_batch(&batch)?;
        println!("Log added to '{}'", name);
        return Ok(());
    }

    // Default non-TTY behavior: print help-like summary
    let batches = ferment::list_batches()?;
    if batches.is_empty() {
        println!("No batches found. Use the TUI (interactive terminal) to create batches.");
    } else {
        for b in batches {
            print_summary(&b);
            println!("---");
        }
    }
    Ok(())
}

fn print_summary(batch: &Batch) {
    let days = batch.days_elapsed();
    let notes: Vec<String> = batch.logs.iter().map(|l| l.taste_notes.clone()).collect();
    let entropy = compute_entropy(&notes);
    let peak = predict_peak_ripeness(batch);
    let stage = microbial_stage(days, batch.latest_ph());
    let temp = batch.latest_temp().unwrap_or(20.0);
    let oxy = batch.latest_oxygen_exposed();
    let cscore = contamination_score(temp, batch.latest_ph(), oxy);
    let level = contamination_level(cscore);

    let latest_notes = batch.logs.iter().map(|l| l.taste_notes.as_str()).last().unwrap_or("-");
    println!("Batch: {} ({})", batch.name, batch.batch_type);
    println!("  Days elapsed: {}", days);
    println!("  Entropy: {:.2}", entropy);
    println!("  Peak prediction: {}", peak);
    println!("  Microbial stage: {}", stage);
    println!("  Contamination: {} ({}%)", level, cscore);
    println!("  Latest notes: {}", latest_notes);
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum AppScreen {
    List,
    Detail,
    AddLog,
    NewBatch,
}

struct App {
    screen: AppScreen,
    batches: Vec<Batch>,
    selected: usize,
    detail_scroll: usize,
    // Add log form fields
    log_temp: String,
    log_ph: String,
    log_notes: String,
    log_appearance: String,
    log_oxygen: bool,
    form_field: usize,
    // New batch form fields
    new_name: String,
    new_type: String,
    new_field: usize,
    // Message toast
    message: Option<String>,
}

impl App {
    fn new() -> Result<Self, io::Error> {
        let batches = ferment::list_batches()?;
        Ok(App {
            screen: AppScreen::List,
            batches,
            selected: 0,
            detail_scroll: 0,
            log_temp: "20".to_string(),
            log_ph: "".to_string(),
            log_notes: "".to_string(),
            log_appearance: "normal".to_string(),
            log_oxygen: false,
            form_field: 0,
            new_name: "".to_string(),
            new_type: "kimchi".to_string(),
            new_field: 0,
            message: None,
        })
    }

    fn reload(&mut self) {
        if let Ok(batches) = ferment::list_batches() {
            self.batches = batches;
            if self.selected >= self.batches.len() {
                self.selected = self.batches.len().saturating_sub(1);
            }
        }
    }

    fn selected_batch(&self) -> Option<&Batch> {
        self.batches.get(self.selected)
    }

    fn selected_batch_mut(&mut self) -> Option<&mut Batch> {
        self.batches.get_mut(self.selected)
    }
}

fn run_tui() -> Result<(), Box<dyn std::error::Error>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new()?;
    let res = run_app(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    if let Err(err) = res {
        println!("{:?}", err);
    }
    Ok(())
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    let mut last_tick = std::time::Instant::now();
    let tick_rate = std::time::Duration::from_millis(250);

    loop {
        terminal.draw(|f| ui(f, app))?;

        let timeout = tick_rate
            .checked_sub(last_tick.elapsed())
            .unwrap_or_else(|| std::time::Duration::from_secs(0));

        if crossterm::event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                match app.screen {
                    AppScreen::List => match key.code {
                        KeyCode::Char('q') => return Ok(()),
                        KeyCode::Down => {
                            if !app.batches.is_empty() {
                                app.selected = (app.selected + 1) % app.batches.len();
                            }
                        }
                        KeyCode::Up => {
                            if !app.batches.is_empty() {
                                app.selected = app.selected.checked_sub(1).unwrap_or(app.batches.len() - 1);
                            }
                        }
                        KeyCode::Enter => {
                            if !app.batches.is_empty() {
                                app.screen = AppScreen::Detail;
                                app.detail_scroll = 0;
                            }
                        }
                        KeyCode::Char('a') => {
                            if !app.batches.is_empty() {
                                app.screen = AppScreen::AddLog;
                                app.form_field = 0;
                                app.log_temp = "20".to_string();
                                app.log_ph = "".to_string();
                                app.log_notes = "".to_string();
                                app.log_appearance = "normal".to_string();
                                app.log_oxygen = false;
                            }
                        }
                        KeyCode::Char('n') => {
                            app.screen = AppScreen::NewBatch;
                            app.new_field = 0;
                            app.new_name = "".to_string();
                            app.new_type = "kimchi".to_string();
                        }
                        _ => {}
                    },
                    AppScreen::Detail => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => app.screen = AppScreen::List,
                        KeyCode::Char('a') => {
                            app.screen = AppScreen::AddLog;
                            app.form_field = 0;
                            app.log_temp = "20".to_string();
                            app.log_ph = "".to_string();
                            app.log_notes = "".to_string();
                            app.log_appearance = "normal".to_string();
                            app.log_oxygen = false;
                        }
                        KeyCode::Down => app.detail_scroll += 1,
                        KeyCode::Up => app.detail_scroll = app.detail_scroll.saturating_sub(1),
                        _ => {}
                    },
                    AppScreen::AddLog => match key.code {
                        KeyCode::Esc => app.screen = AppScreen::Detail,
                        KeyCode::Tab => app.form_field = (app.form_field + 1) % 5,
                        KeyCode::BackTab => {
                            app.form_field = app.form_field.checked_sub(1).unwrap_or(4);
                        }
                        KeyCode::Enter => {
                            if let Ok(temp) = app.log_temp.parse::<f64>() {
                                let ph = if app.log_ph.is_empty() {
                                    None
                                } else {
                                    app.log_ph.parse::<f64>().ok()
                                };
                                let entry = LogEntry {
                                    date: Local::now().naive_local().date(),
                                    temperature: temp,
                                    ph,
                                    taste_notes: app.log_notes.clone(),
                                    appearance: app.log_appearance.clone(),
                                    oxygen_exposed: app.log_oxygen,
                                };
                                if let Some(batch) = app.selected_batch_mut() {
                                    batch.logs.push(entry);
                                    let _ = ferment::save_batch(batch);
                                    app.message = Some("Log saved!".to_string());
                                }
                                app.screen = AppScreen::Detail;
                            }
                        }
                        KeyCode::Char(c) => {
                            if c == ' ' {
                                if app.form_field == 4 {
                                    app.log_oxygen = !app.log_oxygen;
                                } else if app.form_field == 2 {
                                    app.log_notes.push(' ');
                                } else if app.form_field == 3 {
                                    app.log_appearance.push(' ');
                                }
                            } else {
                                match app.form_field {
                                    0 => app.log_temp.push(c),
                                    1 => app.log_ph.push(c),
                                    2 => app.log_notes.push(c),
                                    3 => app.log_appearance.push(c),
                                    _ => {}
                                }
                            }
                        }
                        KeyCode::Backspace => {
                            match app.form_field {
                                0 => { app.log_temp.pop(); }
                                1 => { app.log_ph.pop(); }
                                2 => { app.log_notes.pop(); }
                                3 => { app.log_appearance.pop(); }
                                _ => {}
                            }
                        }
                        _ => {}
                    },
                    AppScreen::NewBatch => match key.code {
                        KeyCode::Esc => app.screen = AppScreen::List,
                        KeyCode::Tab => app.new_field = (app.new_field + 1) % 2,
                        KeyCode::BackTab => {
                            app.new_field = app.new_field.checked_sub(1).unwrap_or(1);
                        }
                        KeyCode::Enter => {
                            if !app.new_name.is_empty() {
                                let batch = Batch {
                                    name: app.new_name.clone(),
                                    batch_type: app.new_type.clone(),
                                    start_date: Local::now().naive_local().date(),
                                    logs: vec![],
                                };
                                let _ = ferment::save_batch(&batch);
                                app.reload();
                                app.screen = AppScreen::List;
                                app.message = Some(format!("Created batch '{}'", app.new_name));
                            }
                        }
                        KeyCode::Char(c) => {
                            match app.new_field {
                                0 => app.new_name.push(c),
                                1 => app.new_type.push(c),
                                _ => {}
                            }
                        }
                        KeyCode::Backspace => {
                            match app.new_field {
                                0 => { app.new_name.pop(); }
                                1 => { app.new_type.pop(); }
                                _ => {}
                            }
                        }
                        _ => {}
                    },
                }
            }
        }

        if last_tick.elapsed() >= tick_rate {
            last_tick = std::time::Instant::now();
        }
    }
}

fn ui(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(f.size());

    match app.screen {
        AppScreen::List => draw_list(f, app, chunks[0]),
        AppScreen::Detail => draw_detail(f, app, chunks[0]),
        AppScreen::AddLog => draw_add_log(f, app, chunks[0]),
        AppScreen::NewBatch => draw_new_batch(f, app, chunks[0]),
    }

    let help = Paragraph::new("q:quit | ↓↑:nav | Enter:detail | a:add log | n:new batch")
        .style(Style::default().fg(Color::DarkGray));
    f.render_widget(help, chunks[1]);

    if let Some(ref msg) = app.message {
        let area = centered_rect(40, 20, f.size());
        f.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .style(Style::default().bg(Color::Black).fg(Color::Green));
        let text = Paragraph::new(msg.as_str())
            .block(block)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true });
        f.render_widget(text, area);
    }
}

fn draw_list(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .title(" Ferment Batches ")
        .borders(Borders::ALL);

    let items: Vec<ListItem> = app
        .batches
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let style = if i == app.selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            let line = Line::from(vec![
                Span::styled(format!("{} ({})", b.name, b.batch_type), style),
                Span::raw(format!(" — {} days", b.days_elapsed())),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items).block(block);
    f.render_widget(list, area);
}

fn draw_detail(f: &mut Frame, app: &App, area: Rect) {
    let batch = match app.selected_batch() {
        Some(b) => b,
        None => {
            let p = Paragraph::new("No batch selected").block(Block::default().borders(Borders::ALL));
            f.render_widget(p, area);
            return;
        }
    };

    let days = batch.days_elapsed();
    let notes: Vec<String> = batch.logs.iter().map(|l| l.taste_notes.clone()).collect();
    let entropy = compute_entropy(&notes);
    let peak = predict_peak_ripeness(batch);
    let stage = microbial_stage(days, batch.latest_ph());
    let temp = batch.latest_temp().unwrap_or(20.0);
    let oxy = batch.latest_oxygen_exposed();
    let cscore = contamination_score(temp, batch.latest_ph(), oxy);
    let level = contamination_level(cscore);

    let block = Block::default()
        .title(format!(" {} ", batch.name))
        .borders(Borders::ALL);

    let entropy_pct = (entropy / 4.0).min(1.0);
    let gauge = Gauge::default()
        .block(Block::default().title(" Flavor Complexity (Entropy) "))
        .gauge_style(Style::default().fg(Color::Magenta).bg(Color::Black))
        .ratio(entropy_pct)
        .label(format!("{:.2}", entropy));

    let text = vec![
        Line::from(vec![Span::raw(format!("Type: {}", batch.batch_type))]),
        Line::from(vec![Span::raw(format!("Start: {}", batch.start_date))]),
        Line::from(vec![Span::raw(format!("Days elapsed: {}", days))]),
        Line::from(vec![Span::raw("")]),
        Line::from(vec![Span::raw(format!("Peak prediction: {}", peak))]),
        Line::from(vec![Span::raw(format!("Microbial stage: {}", stage))]),
        Line::from(vec![Span::raw(format!(
            "Contamination risk: {} ({}%)",
            level, cscore
        ))]),
        Line::from(vec![Span::raw("")]),
        Line::from(vec![Span::raw("Logs:")]),
    ];

    let log_lines: Vec<Line> = batch
        .logs
        .iter()
        .map(|l| {
            Line::from(vec![Span::raw(format!(
                "  {} | {:.1}°C | pH {:<4} | {}",
                l.date,
                l.temperature,
                l.ph.map(|p| format!("{:.1}", p))
                    .unwrap_or_else(|| "-".to_string()),
                l.taste_notes
            ))])
        })
        .collect();

    let mut all_lines = text;
    all_lines.extend(log_lines);

    let inner = block.inner(area);
    f.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([Constraint::Length(3), Constraint::Min(0)])
        .split(inner);

    f.render_widget(gauge, chunks[0]);

    let paragraph = Paragraph::new(Text::from(all_lines))
        .scroll((app.detail_scroll as u16, 0))
        .wrap(Wrap { trim: true });
    f.render_widget(paragraph, chunks[1]);
}

fn draw_add_log(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default().title(" Add Log Entry ").borders(Borders::ALL);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let fields = vec![
        ("Temperature", app.log_temp.as_str(), app.form_field == 0),
        ("pH (optional)", app.log_ph.as_str(), app.form_field == 1),
        ("Taste notes", app.log_notes.as_str(), app.form_field == 2),
        ("Appearance", app.log_appearance.as_str(), app.form_field == 3),
        (
            "Oxygen exposed",
            if app.log_oxygen { "yes" } else { "no" },
            app.form_field == 4,
        ),
    ];

    let lines: Vec<Line> = fields
        .into_iter()
        .map(|(label, value, active)| {
            let style = if active {
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            Line::from(vec![
                Span::styled(format!("{:15}: ", label), style),
                Span::styled(value.to_string(), style),
            ])
        })
        .collect();

    let p = Paragraph::new(Text::from(lines)).wrap(Wrap { trim: true });
    f.render_widget(p, inner);
}

fn draw_new_batch(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default().title(" New Batch ").borders(Borders::ALL);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let fields = vec![
        ("Name", app.new_name.as_str(), app.new_field == 0),
        ("Type", app.new_type.as_str(), app.new_field == 1),
    ];

    let lines: Vec<Line> = fields
        .into_iter()
        .map(|(label, value, active)| {
            let style = if active {
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            Line::from(vec![
                Span::styled(format!("{:10}: ", label), style),
                Span::styled(value.to_string(), style),
            ])
        })
        .collect();

    let p = Paragraph::new(Text::from(lines)).wrap(Wrap { trim: true });
    f.render_widget(p, inner);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}
