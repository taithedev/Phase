use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use serde::{Deserialize, Serialize};
use std::{fs, process::Command, sync::{Arc, Mutex}, thread, time::{Duration, SystemTime, UNIX_EPOCH}};
use sysinfo::{ProcessesToUpdate, System};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    application_id: String,
    details: String,
    state: String,
    large_image: String,
    large_text: String,
    small_image: String,
    small_text: String,
    button_label: String,
    button_url: String,
    automatic_visual_studio: bool,
    show_project: bool,
    show_window_title: bool,
    show_elapsed: bool,
    theme: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            application_id: String::new(), details: "Working on a project".into(),
            state: "Made with Phase".into(), large_image: String::new(),
            large_text: "Phase".into(), small_image: String::new(), small_text: String::new(),
            button_label: String::new(), button_url: String::new(),
            automatic_visual_studio: true, show_project: true, show_window_title: false,
            show_elapsed: true, theme: "liquid".into(),
        }
    }
}
fn config_path() -> std::path::PathBuf {
    let mut path = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    path.push("Phase"); let _ = fs::create_dir_all(&path); path.join("settings.json")
}
fn save(s: &Settings) {
    if let Ok(json) = serde_json::to_string_pretty(s) { let _ = fs::write(config_path(), json); }
}
fn load() -> Settings {
    fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
#[derive(Default, Clone)]
struct Status { message: String, editor: String, project: String, live: bool }
fn detect_visual_studio(system: &mut System, show_project: bool, show_title: bool) -> Option<(String, String)> {
    system.refresh_processes(ProcessesToUpdate::All, true);
    let found = system.processes().values().any(|p| p.name().to_string_lossy().eq_ignore_ascii_case("devenv.exe"));
    if !found { return None; }
    // MainWindowTitle is obtained without inspecting files or reading project contents.
    let output = Command::new("powershell.exe").args([
        "-NoProfile", "-NonInteractive", "-Command",
        "Get-Process devenv -ErrorAction SilentlyContinue | Where-Object {$_.MainWindowTitle} | Select-Object -First 1 -ExpandProperty MainWindowTitle"
    ]).output().ok();
    let title = output.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let edition = if title.contains("2026") { "Visual Studio 2026" }
        else if title.contains("2022") { "Visual Studio 2022" }
        else { "Visual Studio" };
    let project = if show_project {
        title.split(" - ").next().unwrap_or("").trim().to_string()
    } else { String::new() };
    let project = if show_title && !title.is_empty() { title } else { project };
    Some((edition.to_string(), project))
}
fn worker(settings: Arc<Mutex<Settings>>, status: Arc<Mutex<Status>>) {
    let mut system = System::new();
    let mut client: Option<DiscordIpcClient> = None;
    let mut current_id = String::new();
    let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    loop {
        let s = settings.lock().unwrap().clone();
        if s.application_id != current_id {
            if let Some(mut old) = client.take() { let _ = old.close(); }
            current_id = s.application_id.clone();
            if !current_id.trim().is_empty() {
                let mut next = DiscordIpcClient::new(&current_id);
                match next.connect() {
                    Ok(_) => { client = Some(next); status.lock().unwrap().message = "Connected to Discord".into(); }
                    Err(e) => { status.lock().unwrap().message = format!("Discord unavailable: {e}"); }
                }
            }
        }
        let editor = if s.automatic_visual_studio {
            detect_visual_studio(&mut system, s.show_project, s.show_window_title)
        } else { None };
        let (details, state) = match &editor {
            Some((edition, project)) => (format!("Using {edition}"), if project.is_empty() { "Editing code".to_string() } else { project.clone() }),
            None => (s.details.clone(), s.state.clone()),
        };
        {
            let mut st = status.lock().unwrap();
            st.editor = editor.as_ref().map(|e| e.0.clone()).unwrap_or_default();
            st.project = editor.as_ref().map(|e| e.1.clone()).unwrap_or_default();
            st.live = client.is_some();
        }
        if client.is_none() && !current_id.is_empty() {
            let mut next = DiscordIpcClient::new(&current_id);
            if next.connect().is_ok() { client = Some(next); }
        }
        if let Some(c) = client.as_mut() {
            let mut a = activity::Activity::new().details(&details).state(&state);
            if s.show_elapsed { a = a.timestamps(activity::Timestamps::new().start(start)); }
            if !s.large_image.is_empty() {
                a = a.assets(activity::Assets::new().large_image(&s.large_image).large_text(&s.large_text));
            }
            if !s.button_label.is_empty() && s.button_url.starts_with("https://") {
                a = a.buttons(vec![activity::Button::new(&s.button_label, &s.button_url)]);
            }
            if let Err(e) = c.set_activity(a) {
                status.lock().unwrap().message = format!("Connection lost: {e}");
                client = None;
            }
        }
        thread::sleep(Duration::from_secs(5));
    }
}
fn main() -> Result<(), megui::Error> {
    let settings = Arc::new(Mutex::new(load()));
    let status = Arc::new(Mutex::new(Status::default()));
    {
        let s = settings.clone(); let st = status.clone();
        thread::spawn(move || worker(s, st));
    }
    let mut local = settings.lock().unwrap().clone();
    let mut tab = 0usize;
    megui::look_file(megui::user_file("Phase", "look.txt"));
    megui::run("Phase | Discord Rich Presence", 950, 720, |ui| {
        ui.theme(&local.theme);
        ui.background("aurora");
        ui.bloom(0.5, 0.3);
        ui.window("Phase", || ui.content(|| {
            ui.text_effect("PHASE", "shimmer", 28.0);
            ui.label("Discord Rich Presence Studio");
            let st = status.lock().unwrap().clone();
            ui.label(&format!("Status: {}", if st.message.is_empty() { "Waiting for Discord" } else { &st.message }));
            ui.segmented("Workspace", &mut tab, &["Presence", "Visual Studio", "Appearance"]);
            match tab {
                0 => {
                    ui.input("Discord Application ID", &mut local.application_id);
                    ui.input("Details", &mut local.details);
                    ui.input("State", &mut local.state);
                    ui.input("Large image asset key", &mut local.large_image);
                    ui.input("Large image tooltip", &mut local.large_text);
                    ui.input("Button label", &mut local.button_label);
                    ui.input("Button HTTPS URL", &mut local.button_url);
                    ui.toggle("Show elapsed time", &mut local.show_elapsed);
                    ui.card("Live preview", || {
                        ui.label(&local.details);
                        ui.label(&local.state);
                    });
                }
                1 => {
                    ui.toggle("Automatically detect Visual Studio", &mut local.automatic_visual_studio);
                    ui.toggle("Display project or solution", &mut local.show_project);
                    ui.toggle("Show full window title (may expose filenames)", &mut local.show_window_title);
                    ui.label("Supports Visual Studio 2022 and 2026.");
                    ui.label("Project detection uses the Visual Studio window title; some projects may not appear.");
                    ui.label(&format!("Detected editor: {}", if st.editor.is_empty() { "None" } else { &st.editor }));
                    ui.label(&format!("Detected project: {}", if st.project.is_empty() { "Hidden or unavailable" } else { &st.project }));
                }
                _ => {
                    ui.label("Customize Phase's appearance");
                    ui.look(&[]);
                    if ui.button("Liquid") { local.theme = "liquid".into(); }
                    if ui.button("Graphite") { local.theme = "graphite".into(); }
                    if ui.button("Frost") { local.theme = "frost".into(); }
                }
            }
            if ui.button("Save and apply") {
                save(&local);
                *settings.lock().unwrap() = local.clone();
            }
            ui.label("Keep Discord desktop running. Create an application at discord.com/developers/applications.");
        }));
    })
}
