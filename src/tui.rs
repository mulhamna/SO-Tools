use super::{Error, Payload, demo::Demo, parse};
use ratatui::{
    Frame,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
            KeyModifiers,
        },
        execute,
    },
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    widgets::{Block, List, ListState, Paragraph, Wrap},
};
use serde::Deserialize;
use std::time::{Duration, Instant};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tui_input::{Input, InputRequest, backend::crossterm::EventHandler};

#[derive(Default, Deserialize)]
struct View {
    file: String,
    endpoint: String,
    #[serde(default)]
    health_url: String,
    payload: String,
    running: bool,
    state: PathBuf,
}

#[cfg(windows)]
fn action(name: &str, body: Option<&serde_json::Value>) -> Result<Vec<u8>, Error> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot kosong")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(shell)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "& ([ScriptBlock]::Create($env:SO_TOOLS_MENU))",
        ])
        .env("SO_TOOLS_MENU", include_str!("menu.ps1"))
        .env("SO_TOOLS_BINARY", std::env::current_exe()?)
        .env("SO_TOOLS_ACTION", name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x08000000)
        .spawn()?;
    if let (Some(mut input), Some(value)) = (child.stdin.take(), body) {
        input.write_all(&serde_json::to_vec(value)?)?;
    }
    let result = child.wait_with_output()?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr)
            .lines()
            .next()
            .unwrap_or("Operasi gagal")
            .to_owned()
            .into());
    }
    Ok(result.stdout)
}

#[cfg(windows)]
pub fn refresh_installed() -> Result<(), Error> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA kosong")?;
    if PathBuf::from(root)
        .join("SO-Tools/so-tools.exe")
        .try_exists()?
    {
        action("install", None)?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn action(_: &str, _: Option<&serde_json::Value>) -> Result<Vec<u8>, Error> {
    Err("Kontrol pengirim tersedia pada Windows.".into())
}

struct Browser {
    entries: Vec<PathBuf>,
    state: ListState,
    directory: PathBuf,
}

impl Browser {
    fn open(dir: &Path, select: Option<&Path>) -> io::Result<Self> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir()
                || path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("tsv"))
            {
                entries.push(path);
            }
        }
        entries.sort_by_cached_key(|p| {
            (
                !p.is_dir(),
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        });
        if let Some(parent) = dir.parent() {
            entries.insert(0, parent.to_owned());
        }
        let index = entries
            .iter()
            .position(|p| Some(p.as_path()) == select)
            .unwrap_or(0);
        Ok(Self {
            entries,
            state: ListState::default().with_selected(Some(index)),
            directory: dir.into(),
        })
    }
}

fn validate_url(url: &str) -> Result<(), Error> {
    let uri: ureq::http::Uri = url.parse().map_err(|_| "Periksa URL endpoint.")?;
    if uri.host().is_none()
        || uri.authority().is_some_and(|a| a.as_str().contains('@'))
        || url.contains('#')
        || !(uri.scheme_str() == Some("https")
            || uri.scheme_str() == Some("http")
                && matches!(uri.host(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err("Gunakan HTTPS atau HTTP loopback untuk uji lokal.".into());
    }
    Ok(())
}

fn check_health(url: &str) -> String {
    if let Err(e) = validate_url(url) {
        return e.to_string();
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    let start = Instant::now();
    match agent.get(url).call() {
        Ok(r) => format!(
            "{} · HTTP {} · {} ms",
            if r.status().is_success() {
                "Sehat"
            } else {
                "Gagal"
            },
            r.status().as_u16(),
            start.elapsed().as_millis()
        ),
        Err(e) => format!("Gagal · {e}"),
    }
}

const LABELS: [&str; 5] = [
    "File TSV · Enter untuk memilih",
    "URL endpoint",
    "Token Bearer",
    "Parameter JSON",
    "URL health check (opsional)",
];
const MENU: [&str; 6] = [
    "Pengirim",
    "Konfigurasi",
    "Health check",
    "Pasang",
    "Bantuan",
    "Keluar",
];
const DEMO_MENU: [&str; 5] = [
    "Pengirim",
    "Konfigurasi",
    "Health check",
    "Bantuan",
    "Keluar",
];

struct Ui {
    view: View,
    inputs: [Input; LABELS.len()],
    demo: bool,
    editing: bool,
    focus: usize,
    menu: usize,
    notice: String,
    browser: Option<Browser>,
    confirm: Option<bool>,
    requested: Option<bool>,
    stopping: bool,
    activity: Vec<String>,
    health_result: String,
    health_job: Option<std::sync::mpsc::Receiver<String>>,
}

impl Ui {
    fn edit(&mut self) {
        self.inputs = [
            self.view.file.clone().into(),
            self.view.endpoint.clone().into(),
            if self.demo {
                "demo".into()
            } else {
                Input::default()
            },
            self.view.payload.clone().into(),
            self.view.health_url.clone().into(),
        ];
        self.editing = true;
        self.focus = 0;
        self.notice.clear();
    }

    fn save(&mut self) -> Result<(), Error> {
        let [file, url, token, json, health_url] = self.inputs.each_ref().map(Input::value);
        if !Path::new(file).is_file() {
            return Err("Pilih file ekspor yang tersedia.".into());
        }
        validate_url(url)?;
        let health_url = health_url.trim();
        if !health_url.is_empty() {
            validate_url(health_url).map_err(|e| format!("URL health check: {e}"))?;
        }
        if token.trim().is_empty() {
            return Err("Isi token Bearer.".into());
        }
        let json = if json.trim().is_empty() { "{}" } else { json };
        serde_json::from_str::<Payload>(json)?.encode(&parse("id\tchip\tlokasi\twaktu")?)?;
        let changed = self.view.health_url != health_url;
        if !self.demo {
            action(
                "save",
                Some(
                    &serde_json::json!({"file":file,"endpoint":url,"token":token,"payload":json,"health_url":health_url}),
                ),
            )?;
        }
        if !self.demo {
            self.view = serde_json::from_slice(&action("status", None)?)?;
        }
        if changed {
            self.health_job = None;
            self.health_result.clear();
        }
        self.view.health_url = health_url.into();
        self.view.file = file.into();
        self.view.endpoint = url.into();
        self.view.payload = json.into();
        self.inputs[2] = Input::default();
        self.editing = false;
        self.notice = if self.demo {
            "Konfigurasi demo tersimpan untuk sesi ini."
        } else {
            "Konfigurasi tersimpan."
        }
        .into();
        Ok(())
    }

    fn menu_items(&self) -> &'static [&'static str] {
        if self.demo { &DEMO_MENU } else { &MENU }
    }

    fn key(&mut self, event: Event) -> Result<bool, Error> {
        if let Event::Paste(ref text) = event {
            if self.editing && self.browser.is_none() && self.focus < LABELS.len() {
                for c in text.chars().filter(|c| !c.is_control()) {
                    self.inputs[self.focus].handle(InputRequest::InsertChar(c));
                }
            }
            return Ok(false);
        }
        let Event::Key(key) = event else {
            return Ok(false);
        };
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        if let Some(target) = self.confirm {
            if key.kind == KeyEventKind::Press {
                match key.code {
                    KeyCode::Char('y' | 'Y') => {
                        self.requested = Some(target);
                        self.confirm = None;
                    }
                    KeyCode::Esc | KeyCode::Char('n' | 'N') => self.confirm = None,
                    _ => {}
                }
            }
            return Ok(false);
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.exit();
        }
        if let Some(browser) = &mut self.browser {
            match key.code {
                KeyCode::Esc => self.browser = None,
                KeyCode::Up => browser.state.select_previous(),
                KeyCode::Down => browser.state.select_next(),
                KeyCode::Enter => {
                    if let Some(path) = browser
                        .state
                        .selected()
                        .and_then(|i| browser.entries.get(i))
                    {
                        if path.is_dir() {
                            *browser = Browser::open(path, None)?;
                        } else {
                            self.inputs[0] = path.to_string_lossy().into_owned().into();
                            self.browser = None;
                            self.focus = 1;
                        }
                    }
                }
                _ => {}
            }
        } else if self.editing {
            match key.code {
                KeyCode::Esc => {
                    self.editing = false;
                    self.inputs[2] = Input::default();
                    self.notice.clear();
                }
                KeyCode::Tab | KeyCode::Down => self.focus = (self.focus + 1) % (LABELS.len() + 1),
                KeyCode::BackTab | KeyCode::Up => {
                    self.focus = (self.focus + LABELS.len()) % (LABELS.len() + 1)
                }
                KeyCode::Enter if self.focus == 0 => {
                    let path = Path::new(self.inputs[0].value());
                    let cwd = std::env::current_dir()?;
                    let dir = if path.is_dir() {
                        path
                    } else {
                        path.parent().filter(|p| p.is_dir()).unwrap_or(&cwd)
                    };
                    self.browser = Some(Browser::open(dir, Some(path))?);
                }
                KeyCode::Enter if self.focus == LABELS.len() => self.save()?,
                KeyCode::Enter => self.focus += 1,
                _ if self.focus < LABELS.len() => {
                    self.inputs[self.focus].handle_event(&event);
                }
                _ => {}
            }
        } else {
            let items = self.menu_items();
            match key.code {
                KeyCode::Up => self.menu = (self.menu + items.len() - 1) % items.len(),
                KeyCode::Down | KeyCode::Tab => self.menu = (self.menu + 1) % items.len(),
                KeyCode::Char('?') => {
                    if let Some(index) = items.iter().position(|item| *item == "Bantuan") {
                        self.menu = index;
                    }
                }
                KeyCode::Esc if items[self.menu] == "Bantuan" => self.menu = 0,
                KeyCode::Esc => return self.exit(),
                KeyCode::Char(' ') if !self.stopping => self.confirm = Some(!self.view.running),
                KeyCode::Enter => match items[self.menu] {
                    "Keluar" => return self.exit(),
                    "Pengirim" => {
                        if !self.stopping {
                            self.confirm = Some(!self.view.running);
                        }
                    }
                    "Konfigurasi" if self.view.running => {
                        return Err("Nonaktifkan pengirim terlebih dahulu.".into());
                    }
                    "Konfigurasi" => self.edit(),
                    "Health check"
                        if self.health_job.is_none() && !self.view.health_url.is_empty() =>
                    {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let url = self.view.health_url.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(check_health(&url));
                        });
                        self.health_job = Some(rx);
                    }
                    "Pasang" => {
                        action("install", None)?;
                        self.notice = "Pemasangan selesai.".into();
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        Ok(false)
    }

    fn exit(&self) -> Result<bool, Error> {
        if self.demo && self.view.running {
            return Err("Konfirmasikan OFF sebelum keluar dari demo.".into());
        }
        Ok(true)
    }

    fn toggle(&mut self, demo: Option<&mut Demo>, target: bool) -> Result<(), Error> {
        if let Some(demo) = demo {
            let running = demo.tick()?;
            if target != running {
                if target {
                    demo.start(&self.view.file, &self.view.endpoint, &self.view.payload)?;
                } else {
                    demo.stop()?;
                }
            }
            self.view.running = demo.tick()?;
        } else {
            self.view = serde_json::from_slice(&action("status", None)?)?;
            if target != self.view.running {
                action(if target { "start" } else { "request-stop" }, None)?;
                self.view = serde_json::from_slice(&action("status", None)?)?;
            }
        }
        self.stopping = !target && self.view.running;
        self.notice.clear();
        Ok(())
    }

    fn refresh(&mut self, demo: Option<&mut Demo>) -> Result<(), Error> {
        if let Some(demo) = demo {
            self.view.running = false;
            self.view.running = demo.tick()?;
        }
        #[cfg(windows)]
        if !self.demo {
            let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA kosong")?;
            let lock = PathBuf::from(root).join("SO-Tools/worker.lock");
            self.view.running = match fs::File::open(lock) {
                Ok(_) => false,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) if e.raw_os_error() == Some(32) => true,
                Err(e) => return Err(e.into()),
            };
        }
        if let Some(rx) = &self.health_job {
            match rx.try_recv() {
                Ok(result) => {
                    self.health_result = result;
                    self.health_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.health_result = "Pemeriksaan terhenti.".into();
                    self.health_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.stopping &= self.view.running;
        if self.view.state.is_file() {
            let db = rusqlite::Connection::open_with_flags(
                &self.view.state,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            db.busy_timeout(Duration::from_millis(50))?;
            if db.table_exists(None, "activity")? {
                let mut stmt=db.prepare("SELECT substr(stamp,12),passing,location,status FROM activity ORDER BY seq DESC LIMIT 30")?;
                self.activity = stmt
                    .query_map([], |r| {
                        Ok(format!(
                            "{}   {}   {}   {}",
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?
                        ))
                    })?
                    .collect::<Result<_, _>>()?;
            } else {
                self.activity.clear();
            }
        } else {
            self.activity.clear();
        }
        Ok(())
    }

    fn draw_menu(&self, frame: &mut Frame, area: Rect) -> Rect {
        let items = self.menu_items();
        let [menu, content] = if area.width >= 68 {
            Layout::horizontal([Constraint::Length(27), Constraint::Min(1)]).areas(area)
        } else if self.editing {
            return area;
        } else {
            Layout::vertical([
                Constraint::Length(items.len() as u16 + 2),
                Constraint::Min(1),
            ])
            .areas(area)
        };
        let toggle = if self.stopping {
            "Pengirim [Menghentikan]"
        } else if self.view.running {
            "Pengirim [ON]"
        } else {
            "Pengirim [OFF]"
        };
        let labels = items
            .iter()
            .map(|&item| if item == "Pengirim" { toggle } else { item });
        let selected = if self.editing {
            Style::default().bold()
        } else {
            Style::default().cyan().bold()
        };
        frame.render_stateful_widget(
            List::new(labels)
                .block(Block::bordered().title("Menu"))
                .highlight_symbol("› ")
                .highlight_style(selected),
            menu,
            &mut ListState::default().with_selected(Some(self.menu)),
        );
        content
    }

    fn draw(&mut self, f: &mut Frame) {
        let [head, body, feedback, help] = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .areas(f.area());
        let status = if self.demo {
            "Demo lokal"
        } else if self.view.running {
            "Pengirim aktif"
        } else {
            "Pengirim nonaktif"
        };
        f.render_widget(
            Paragraph::new(format!(
                " SO-Tools v{}   /   {status}",
                env!("CARGO_PKG_VERSION")
            ))
            .bold()
            .cyan(),
            head,
        );
        let body = self.draw_menu(f, body);
        let hint = if let Some(browser) = &mut self.browser {
            let labels = browser.entries.iter().map(|p| {
                if Some(p.as_path()) == browser.directory.parent() {
                    "../".to_owned()
                } else {
                    format!(
                        "{}{}",
                        p.file_name().unwrap_or_default().to_string_lossy(),
                        if p.is_dir() { "/" } else { "" }
                    )
                }
            });
            f.render_stateful_widget(
                List::new(labels)
                    .block(Block::bordered().title(browser.directory.display().to_string()))
                    .highlight_symbol("> ")
                    .highlight_style(Style::default().cyan().bold()),
                body,
                &mut browser.state,
            );
            "↑ ↓ Pilih   Enter Buka   Esc Kembali"
        } else if self.editing {
            let rows = Layout::vertical([Constraint::Ratio(1, LABELS.len() as u32); LABELS.len()])
                .split(Rect {
                    height: body.height.saturating_sub(1).min(3 * LABELS.len() as u16),
                    ..body
                });
            for (i, row) in rows.iter().enumerate() {
                let input = &self.inputs[i];
                let width = row.width.saturating_sub(3) as usize;
                let (value, cursor) = if i == 2 {
                    ("*".repeat(input.value().chars().count()), input.cursor())
                } else {
                    (input.value().into(), input.visual_cursor())
                };
                let scroll = cursor.saturating_sub(width);
                let style = if self.focus == i {
                    Style::default().fg(Color::Cyan)
                } else {
                    Style::default()
                };
                f.render_widget(
                    Paragraph::new(value)
                        .scroll((0, scroll as u16))
                        .block(Block::bordered().title(LABELS[i]).border_style(style)),
                    *row,
                );
                if self.focus == i && row.height >= 3 && row.width >= 3 {
                    f.set_cursor_position((row.x + 1 + (cursor - scroll) as u16, row.y + 1));
                }
            }
            let button = Rect::new(body.x, rows[LABELS.len() - 1].bottom(), body.width, 1);
            let label = Paragraph::new(" [ Simpan ] ");
            f.render_widget(
                if self.focus == LABELS.len() {
                    label.reversed()
                } else {
                    label
                },
                button,
            );
            "Tab / Shift+Tab Pindah   Enter Pilih   Esc Batal"
        } else if self.menu_items()[self.menu] == "Bantuan" {
            let guide = concat!(
                "↑ ↓ / Tab   Pilih menu.\n",
                "Enter   Buka menu atau pilih file TSV.\n",
                "Spasi   Aktifkan atau hentikan pengirim.\n",
                "Y   Konfirmasi. N / Esc   Batalkan.\n",
                "Konfigurasi   Isi endpoint, token, dan JSON saat pengirim OFF.\n",
                "Health check   Tekan Enter untuk memeriksa layanan.",
            );
            f.render_widget(
                Paragraph::new(guide)
                    .wrap(Wrap { trim: false })
                    .block(Block::bordered().title("Bantuan")),
                body,
            );
            "Esc Kembali   ↑ ↓ Pilih menu"
        } else if self.menu_items()[self.menu] == "Health check" {
            let status = if self.view.health_url.is_empty() {
                "Isi URL health check di Konfigurasi."
            } else if self.health_job.is_some() {
                "Memeriksa…"
            } else if self.health_result.is_empty() {
                "Tekan Enter untuk memeriksa."
            } else {
                &self.health_result
            };
            f.render_widget(
                Paragraph::new(format!("{}\n{}", self.view.health_url, status))
                    .wrap(Wrap { trim: false })
                    .block(Block::bordered().title("Health check")),
                body,
            );
            "↑ ↓ Pilih   Enter Periksa"
        } else {
            let rows = if self.activity.is_empty() {
                vec!["Menunggu pembacaan TSV…"]
            } else {
                self.activity.iter().map(String::as_str).collect()
            };
            f.render_widget(
                List::new(rows).block(Block::bordered().title("Aktivitas langsung · UTC")),
                body,
            );
            "? Bantuan   Spasi ON/OFF   ↑ ↓ Pilih   Enter Buka   Esc Keluar"
        };
        f.render_widget(
            Paragraph::new(match self.confirm {
                Some(true) => "Aktifkan pengiriman?  Y = Ya   N / Esc = Batal",
                Some(false) => "Hentikan pengiriman?  Y = Ya   N / Esc = Batal",
                None => self.notice.as_str(),
            })
            .wrap(Wrap { trim: false })
            .yellow(),
            feedback,
        );
        f.render_widget(Paragraph::new(hint), help);
    }
}

pub fn run(demo: bool) -> Result<(), Error> {
    use std::io::IsTerminal;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Buka TUI melalui terminal interaktif.".into());
    }
    let mut runtime = if demo { Some(Demo::new()?) } else { None };
    let view = if let Some(d) = &runtime {
        View {
            file: d.file.to_string_lossy().into_owned(),
            endpoint: d.endpoint.clone(),
            health_url: d.endpoint.trim_end_matches("/demo").to_owned() + "/health",
            payload: "{}".into(),
            running: false,
            state: d.state(),
        }
    } else {
        serde_json::from_slice(&action("status", None)?)?
    };
    let mut ui = Ui {
        view,
        inputs: Default::default(),
        demo,
        editing: false,
        focus: 0,
        menu: 0,
        notice: String::new(),
        browser: None,
        confirm: None,
        requested: None,
        stopping: false,
        activity: vec![],
        health_result: String::new(),
        health_job: None,
    };

    let mut term = ratatui::try_init()?;
    let result = (|| -> Result<(), Error> {
        execute!(io::stdout(), EnableBracketedPaste)?;
        let mut next = Instant::now();
        loop {
            if Instant::now() >= next {
                if let Err(e) = ui.refresh(runtime.as_mut()) {
                    ui.notice = e.to_string();
                }
                next = Instant::now() + Duration::from_millis(350);
            }
            term.draw(|f| ui.draw(f))?;
            if event::poll(next.saturating_duration_since(Instant::now()))? {
                match ui.key(event::read()?) {
                    Ok(true) => break,
                    Err(e) => ui.notice = e.to_string(),
                    _ => {}
                }
                if let Some(target) = ui.requested.take() {
                    if let Err(e) = ui.toggle(runtime.as_mut(), target) {
                        ui.notice = e.to_string();
                    }
                    next = Instant::now();
                }
            }
        }
        Ok(())
    })();
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyEvent;

    #[test]
    fn health_check_reports_http_status_without_starting_sender() -> Result<(), Error> {
        let demo = Demo::new()?;
        let url = demo.endpoint.replace("/demo", "/health");
        assert!(check_health(&url).starts_with("Sehat · HTTP 200 · "));
        assert!(check_health(&demo.endpoint).starts_with("Gagal · HTTP 400 · "));
        Ok(())
    }

    #[test]
    fn menu_and_activity_fit_wide_and_narrow_terminals() -> Result<(), Error> {
        use ratatui::{Terminal, backend::TestBackend};
        let mut ui = Ui {
            view: View::default(),
            inputs: Default::default(),
            demo: true,
            editing: false,
            focus: 0,
            menu: 0,
            notice: String::new(),
            browser: None,
            confirm: None,
            requested: None,
            stopping: false,
            activity: vec![],
            health_result: String::new(),
            health_job: None,
        };
        for (width, side_by_side) in [(80, true), (48, false)] {
            let mut terminal = Terminal::new(TestBackend::new(width, 24))?;
            terminal.draw(|f| ui.draw(f))?;
            let buffer = terminal.backend().buffer();
            let lines: Vec<String> = (0..24)
                .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect())
                .collect();
            let menu = lines.iter().position(|row| row.contains("Menu")).unwrap();
            let activity = lines
                .iter()
                .position(|row| row.contains("Aktivitas langsung"))
                .unwrap();
            assert_eq!(menu == activity, side_by_side);
            assert!(lines.iter().any(|row| row.contains("Pengirim [OFF]")));
            assert!(lines[0].contains(concat!("SO-Tools v", env!("CARGO_PKG_VERSION"))));
            let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
            ui.key(key(KeyCode::Char('?')))?;
            assert_eq!(ui.menu_items()[ui.menu], "Bantuan");
            ui.key(key(KeyCode::Enter))?;
            terminal.draw(|f| ui.draw(f))?;
            let guide_visible = terminal
                .backend()
                .buffer()
                .content()
                .chunks(width as usize)
                .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
                .any(|line| line.contains("pilih file TSV"));
            assert!(guide_visible);
            assert!(!ui.key(key(KeyCode::Esc))?);
            assert_eq!(ui.menu, 0);
        }
        Ok(())
    }

    #[test]
    fn picker_and_form_keep_draft_after_invalid_json_and_discard_on_escape() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("demo.tsv");
        fs::write(&file, "")?;
        let mut ui = Ui {
            view: View {
                file: file.to_string_lossy().into_owned(),
                endpoint: "http://localhost/test".into(),
                health_url: String::new(),
                payload: "{}".into(),
                running: false,
                state: PathBuf::new(),
            },
            inputs: Default::default(),
            demo: true,
            editing: false,
            focus: 0,
            menu: 1,
            notice: String::new(),
            browser: None,
            confirm: None,
            requested: None,
            stopping: false,
            activity: vec![],
            health_result: String::new(),
            health_job: None,
        };
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        for running in [false, true] {
            ui.view.running = running;
            ui.key(key(KeyCode::Char(' ')))?;
            assert_eq!(ui.confirm, Some(!running));
            ui.key(key(KeyCode::Enter))?;
            assert!(ui.requested.is_none());
            ui.key(key(KeyCode::Esc))?;
            assert_eq!(ui.confirm, None);
            assert!(ui.requested.is_none());
            ui.key(key(KeyCode::Char(' ')))?;
            ui.key(key(KeyCode::Char('y')))?;
            assert_eq!(ui.requested.take(), Some(!running));
            assert_eq!(ui.view.running, running);
        }
        ui.view.running = false;
        ui.key(key(KeyCode::Enter))?;
        ui.key(key(KeyCode::Enter))?;
        let browser = ui.browser.as_ref().unwrap();
        assert_eq!(browser.entries[browser.state.selected().unwrap()], file);
        ui.key(key(KeyCode::Enter))?;
        assert_eq!(ui.focus, 1);
        ui.inputs[3] = "invalid".into();
        ui.focus = LABELS.len();
        assert!(ui.key(key(KeyCode::Enter)).is_err());
        assert!(ui.editing);
        assert_eq!(ui.inputs[3].value(), "invalid");
        ui.inputs[3] = r#"{"extra":{"device_id":"finish"}}"#.into();
        ui.key(key(KeyCode::Enter))?;
        assert!(!ui.editing);
        let saved = ui.view.payload.clone();
        ui.key(key(KeyCode::Enter))?;
        ui.inputs[3] = "{}".into();
        ui.key(key(KeyCode::Esc))?;
        assert_eq!(ui.view.payload, saved);
        Ok(())
    }
}
