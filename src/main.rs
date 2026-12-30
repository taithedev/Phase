#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use megui::{ButtonStyle, Level, Presence};
use serde::{Deserialize, Serialize};
use std::{
    fs, path::PathBuf, sync::{mpsc, Arc, Mutex}, thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use sysinfo::{ProcessesToUpdate, System};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    enabled: bool,
    application_id: String,
    details: String,
    state: String,
    large_image: String,
    large_text: String,
    small_image: String,
    small_text: String,
    button_label: String,
    button_url: String,
    button2_label: String,
    button2_url: String,
    automatic_visual_studio: bool,
    vs2022_enabled: bool,
    vs2026_enabled: bool,
    vs2022_id: String,
    vs2026_id: String,
    vs2022_details: String,
    vs2026_details: String,
    vs2022_state: String,
    vs2026_state: String,
    show_project: bool,
    show_window_title: bool,
    show_elapsed: bool,
    theme: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            application_id: String::new(),
            details: "Working on a project".into(),
            state: "Made with Phase".into(),
            large_image: String::new(), large_text: "Phase".into(),
            small_image: String::new(), small_text: String::new(),
            button_label: String::new(), button_url: String::new(),
            button2_label: String::new(), button2_url: String::new(),
            automatic_visual_studio: true,
            vs2022_enabled: true, vs2026_enabled: true,
            vs2022_id: String::new(), vs2026_id: String::new(),
            vs2022_details: "Working in {editor}".into(),
            vs2026_details: "Working in {editor}".into(),
            vs2022_state: "{project} | {activity}".into(),
            vs2026_state: "{project} | {activity}".into(),
            show_project: false, show_window_title: false,
            show_elapsed: true, theme: "liquid".into(),
        }
    }
}
fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("Phase").join("settings.json")
}
fn save(s: &Settings) -> Result<(), String> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}
fn load() -> Settings {
    fs::read_to_string(config_path()).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}
fn valid_id(id: &str) -> bool {
    (17..=20).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit())
}
fn limit(text: &str, max: usize) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}
fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Editor {
    version: u16,
    project: String,
    title: String,
    activity: String,
    pid: u32,
}
impl Editor {
    fn name(&self) -> &'static str {
        match self.version { 2022 => "Visual Studio 2022", 2026 => "Visual Studio 2026", _ => "Visual Studio" }
    }
}
fn parse_editor(pid: u32, path: &str, title: &str) -> Editor {
    let path = path.to_ascii_lowercase().replace('/', "\\");
    let lower = title.to_ascii_lowercase();
    let version = if path.contains("\\2026\\") || lower.contains("visual studio 2026") { 2026 }
        else if path.contains("\\2022\\") || lower.contains("visual studio 2022") { 2022 }
        else { 0 };
    // Titles typically end with "- Microsoft Visual Studio". Do not treat arbitrary
    // window titles as solution names, and never read the contents of open files.
    let separator = lower.find(" - microsoft visual studio").or_else(|| lower.find(" - visual studio"));
    let mut project = separator.map(|at| title[..at].trim().to_string()).unwrap_or_default();
    for suffix in [" (Running)", " (Debugging)", " (Building)", " (Paused)"] {
        if project.ends_with(suffix) { project.truncate(project.len() - suffix.len()); }
    }
    if project.eq_ignore_ascii_case("start window") || project.eq_ignore_ascii_case("start page") {
        project.clear();
    }
    let activity = if lower.contains("(running)") || lower.contains("(debugging)") || lower.contains("(paused)") {
        "Debugging"
    } else if lower.contains("(building)") { "Building" } else { "In the IDE" };
    Editor { version, project: limit(&project, 128), title: limit(title, 128), activity: activity.into(), pid }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: unsafe extern "system" fn(Hwnd, isize) -> i32, data: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetWindowTextW(hwnd: Hwnd, buffer: *mut u16, length: i32) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn GetForegroundWindow() -> Hwnd;
    }
    #[derive(Debug)]
    pub struct Window { pub pid: u32, pub title: String, pub foreground: bool }
    unsafe extern "system" fn collect(hwnd: Hwnd, data: isize) -> i32 {
        if IsWindowVisible(hwnd) == 0 { return 1; }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut text = [0u16; 2048];
        let count = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        if count > 0 {
            let windows = &mut *(data as *mut Vec<Window>);
            windows.push(Window { pid, title: String::from_utf16_lossy(&text[..count as usize]),
                foreground: hwnd == GetForegroundWindow() });
        }
        1
    }
    pub fn windows() -> Vec<Window> {
        let mut result = Vec::<Window>::new();
        // The synchronous callback borrows result only during this call.
        unsafe { EnumWindows(collect, &mut result as *mut _ as isize); }
        result
    }
}
fn detect_editor(system: &mut System, last_pid: Option<u32>) -> Option<Editor> {
    system.refresh_processes(ProcessesToUpdate::All, true);
    #[cfg(target_os = "windows")]
    {
        let windows = windows::windows();
        let mut candidates = Vec::new();
        for (pid, process) in system.processes() {
            if !process.name().to_string_lossy().eq_ignore_ascii_case("devenv.exe") { continue; }
            let id = pid.as_u32();
            let path = process.exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let window = windows.iter().filter(|w| w.pid == id)
                .max_by_key(|w| (w.foreground, w.title.to_ascii_lowercase().contains("visual studio")));
            let title = window.map(|w| w.title.as_str()).unwrap_or("");
            let is_foreground = window.map(|w| w.foreground).unwrap_or(false);
            candidates.push((is_foreground, last_pid == Some(id), !title.is_empty(), id, parse_editor(id, &path, title)));
        }
        candidates.into_iter().max_by_key(|x| (x.0, x.1, x.2, x.3)).map(|x| x.4)
    }
    #[cfg(not(target_os = "windows"))]
    { let _ = last_pid; None }
}
fn eligible(s: &Settings, editor: &Editor) -> bool {
    s.automatic_visual_studio && match editor.version {
        2022 => s.vs2022_enabled, 2026 => s.vs2026_enabled,
        _ => s.vs2022_enabled || s.vs2026_enabled,
    }
}
fn render_template(text: &str, editor: &Editor, s: &Settings) -> String {
    let project = if s.show_project && !editor.project.is_empty() { editor.project.as_str() } else { "Working on a solution" };
    let title = if s.show_window_title && !editor.title.is_empty() { editor.title.as_str() } else { "Visual Studio" };
    limit(&text.replace("{editor}", editor.name()).replace("{project}", project)
        .replace("{activity}", &editor.activity).replace("{title}", title), 128)
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Payload {
    id: String, details: String, state: String,
    large_image: String, large_text: String, small_image: String, small_text: String,
    buttons: Vec<(String, String)>, elapsed: bool, context: String,
}
fn payload(s: &Settings, detected: Option<&Editor>) -> Payload {
    let editor = detected.filter(|e| eligible(s, e));
    let (id, details, state, context) = if let Some(e) = editor {
        let (id, details, state) = if e.version == 2026 {
            (&s.vs2026_id, &s.vs2026_details, &s.vs2026_state)
        } else { (&s.vs2022_id, &s.vs2022_details, &s.vs2022_state) };
        (if id.trim().is_empty() { s.application_id.trim().into() } else { id.trim().into() },
         render_template(details, e, s), render_template(state, e, s), format!("{}:{}", e.name(), e.pid))
    } else {
        (s.application_id.trim().into(), limit(&s.details, 128), limit(&s.state, 128), "manual".into())
    };
    let buttons = [(&s.button_label, &s.button_url), (&s.button2_label, &s.button2_url)]
        .into_iter().filter(|(label, url)| !label.trim().is_empty() && url.trim().starts_with("https://")
            && url.trim().len() <= 512 && !url.trim().chars().any(char::is_whitespace))
        .map(|(label, url)| (limit(label, 32), url.trim().to_string())).collect();
    Payload { id, details, state, large_image: limit(&s.large_image, 256),
        large_text: limit(&s.large_text, 128), small_image: limit(&s.small_image, 256),
        small_text: limit(&s.small_text, 128), buttons, elapsed: s.show_elapsed, context }
}
fn publish(client: &mut DiscordIpcClient, data: &Payload, start: i64) -> Result<(), String> {
    let mut a = activity::Activity::new();
    if !data.details.is_empty() { a = a.details(&data.details); }
    if !data.state.is_empty() { a = a.state(&data.state); }
    if data.elapsed { a = a.timestamps(activity::Timestamps::new().start(start)); }
    if !data.large_image.is_empty() || !data.small_image.is_empty() {
        let mut assets = activity::Assets::new();
        if !data.large_image.is_empty() { assets = assets.large_image(&data.large_image); }
        if !data.large_text.is_empty() { assets = assets.large_text(&data.large_text); }
        if !data.small_image.is_empty() { assets = assets.small_image(&data.small_image); }
        if !data.small_text.is_empty() { assets = assets.small_text(&data.small_text); }
        a = a.assets(assets);
    }
    if !data.buttons.is_empty() {
        a = a.buttons(data.buttons.iter().map(|(label, url)| activity::Button::new(label, url)).collect());
    }
    client.set_activity(a).map_err(|e| e.to_string())
}
fn disconnect(client: &mut Option<DiscordIpcClient>) {
    if let Some(mut c) = client.take() { let _ = c.clear_activity(); let _ = c.close(); }
}
#[derive(Default, Clone)]
struct Status { message: String, editor: Option<Editor>, live: bool, sent: Option<Payload> }
fn worker(settings: Arc<Mutex<Settings>>, status: Arc<Mutex<Status>>, stop: mpsc::Receiver<()>) {
    let mut system = System::new();
    let mut client: Option<DiscordIpcClient> = None;
    let mut connected_id = String::new();
    let mut last_pid = None;
    let mut last_sent: Option<Payload> = None;
    let mut last_publish = 0;
    let mut start = unix_now();
    loop {
        let s = settings.lock().unwrap().clone();
        let editor = if s.automatic_visual_studio { detect_editor(&mut system, last_pid) } else { None };
        last_pid = editor.as_ref().map(|e| e.pid);
        let data = payload(&s, editor.as_ref());
        let mut st = Status { editor, ..Status::default() };
        if !s.enabled || !valid_id(&data.id) {
            disconnect(&mut client);
            connected_id.clear();
            last_sent = None;
            st.message = if !s.enabled { "Presence paused".into() } else { "Enter a valid Discord application ID".into() };
        } else {
            if connected_id != data.id {
                disconnect(&mut client);
                connected_id = data.id.clone();
                last_sent = None;
            }
            if client.is_none() {
                match DiscordIpcClient::new(&data.id).and_then(|mut c| { c.connect()?; Ok(c) }) {
                    Ok(c) => { client = Some(c); last_sent = None; }
                    Err(e) => { st.message = format!("Waiting for Discord desktop: {e}"); }
                }
            }
            if let Some(c) = client.as_mut() {
                if last_sent.as_ref().map(|p| p.context.as_str()) != Some(data.context.as_str()) { start = unix_now(); }
                if last_sent.as_ref() != Some(&data) || unix_now() - last_publish >= 15 {
                    match publish(c, &data, start) {
                        Ok(()) => { last_sent = Some(data.clone()); last_publish = unix_now(); }
                        Err(e) => { st.message = format!("Discord connection lost: {e}"); }
                    }
                }
                if st.message.is_empty() {
                    st.message = "Activity sent to Discord".into();
                    st.live = true;
                    st.sent = last_sent.clone();
                } else {
                    disconnect(&mut client);
                    last_sent = None;
                }
            }
        }
        // Store only project/title information the user has opted to show in the UI.
        if let Some(e) = st.editor.as_mut() {
            if !s.show_project { e.project.clear(); }
            if !s.show_window_title { e.title.clear(); }
        }
        *status.lock().unwrap() = st;
        match stop.recv_timeout(Duration::from_secs(3)) {
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            _ => break,
        }
    }
    disconnect(&mut client);
}

#[derive(PartialEq)]
enum Page { Overview, Presence, VisualStudio, Assets, Appearance }
fn main() -> Result<(), megui::Error> {
    // A non-interactive check usable by the Windows build workflow.
    if std::env::args().any(|a| a == "--self-test") {
        assert!(valid_id("123456789012345678"));
        assert_eq!(parse_editor(1, r"C:\Visual Studio\2022\Common7\IDE\devenv.exe", "Phase - Microsoft Visual Studio").version, 2022);
        return Ok(());
    }
    let settings = Arc::new(Mutex::new(load()));
    let status = Arc::new(Mutex::new(Status::default()));
    let (stop_tx, stop_rx) = mpsc::channel();
    let join = {
        let s = settings.clone(); let st = status.clone();
        thread::spawn(move || worker(s, st, stop_rx))
    };
    let mut local = settings.lock().unwrap().clone();
    let mut page = Page::Overview;
    let mut notice = String::new();
    let mut profile = 0usize;
    megui::look_file(megui::user_file("Phase", "look.txt"));
    let result = megui::App::new("Phase", 1120, 790).system_frame().run(|ui| {
        ui.theme(&local.theme);
        ui.background("aurora");
        ui.bloom(0.26, 0.35);
        ui.window("Phase", || {
            ui.sidebar(|| {
                ui.brand("PHASE", "Discord Presence", "layers");
                ui.nav("Overview", "home", &mut page, Page::Overview);
                ui.nav("Custom presence", "edit", &mut page, Page::Presence);
                ui.nav("Visual Studio", "code", &mut page, Page::VisualStudio);
                ui.nav("Images & links", "image", &mut page, Page::Assets);
                ui.nav("Appearance", "settings", &mut page, Page::Appearance);
            });
            ui.content(|| {
                let st = status.lock().unwrap().clone();
                let active = settings.lock().unwrap().clone();
                let pending = active != local;
                let heading = match page { Page::Overview => "Overview", Page::Presence => "Custom presence",
                    Page::VisualStudio => "Visual Studio", Page::Assets => "Images and links", Page::Appearance => "Appearance" };
                ui.text_effect(heading, "shimmer", 26.0);
                match page {
                    Page::Overview => {
                        ui.card("Discord connection", "wifi", || {
                            if st.live { ui.person("Presence live", &st.message, Presence::Online); }
                            else { ui.alert(if active.enabled { "Connecting / waiting" } else { "Paused" },
                                if st.message.is_empty() { "Starting Phase" } else { &st.message }, Level::Info); }
                            ui.toggle("Enable sharing", &mut local.enabled);
                        });
                        ui.row(2, || {
                            ui.card("Current activity", "monitor", || {
                                let p = st.sent.as_ref();
                                let title = p.map(|d| d.details.as_str()).unwrap_or("No activity published");
                                let state = p.map(|d| d.state.as_str()).unwrap_or("Enable sharing to start");
                                ui.person(title, state, Presence::Online);
                                if let Some(d) = p {
                                    if d.elapsed { ui.alert("Session timer", "Elapsed time is enabled.", Level::Info); }
                                }
                            });
                            ui.card("Workspace detection", "code", || {
                                if let Some(e) = st.editor.as_ref() {
                                    ui.person(e.name(), &e.activity, Presence::Online);
                                    if !e.project.is_empty() { ui.alert("Solution", &e.project, Level::Info); }
                                } else { ui.alert("No editor detected", "Open Visual Studio to activate an IDE preset.", Level::Info); }
                                if ui.button("Manage IDE presets") { page = Page::VisualStudio; }
                            });
                        });
                        ui.card("Quick setup", "settings", || {
                            ui.input("Application ID", &mut local.application_id, "Discord Developer Portal client ID");
                            ui.alert("Setup", "Use a Discord application ID, not a bot token. Keep Discord desktop open.", Level::Info);
                            if ui.button("Edit your custom presence") { page = Page::Presence; }
                        });
                    }
                    Page::Presence => {
                        ui.card("Activity text", "edit", || {
                            ui.input("Application ID", &mut local.application_id, "17–20 digit application ID");
                            ui.input("Details", &mut local.details, "Working on a project");
                            ui.input("State", &mut local.state, "Made with Phase");
                            ui.toggle("Show elapsed time", &mut local.show_elapsed);
                        });
                        ui.card("Manual activity preview", "monitor", || {
                            ui.person(&local.details, &local.state, Presence::Online);
                            if local.show_elapsed { ui.alert("Timer", "Starts when this activity is published.", Level::Info); }
                            if ui.button("Use manual presence only") { local.automatic_visual_studio = false; }
                        });
                    }
                    Page::VisualStudio => {
                        ui.card("Automatic activity", "code", || {
                            ui.toggle("Detect Visual Studio", &mut local.automatic_visual_studio);
                            ui.toggle("Share solution name", &mut local.show_project);
                            ui.toggle("Share full window title (may include filenames)", &mut local.show_window_title);
                            ui.alert("Privacy", "Only enabled fields are shared. Phase reads window titles, not source files.", Level::Info);
                        });
                        ui.segmented("Visual Studio version", &mut profile, &["2022", "2026"]);
                        let s = &mut local;
                        if profile == 0 {
                            ui.card("Visual Studio 2022", "code", || {
                                ui.toggle("Enable 2022 preset", &mut s.vs2022_enabled);
                                ui.input("2022 application ID (optional)", &mut s.vs2022_id, "Uses your default application ID");
                                ui.input("2022 details template", &mut s.vs2022_details, "Working in {editor}");
                                ui.input("2022 state template", &mut s.vs2022_state, "{project} | {activity}");
                            });
                        } else {
                            ui.card("Visual Studio 2026", "code", || {
                                ui.toggle("Enable 2026 preset", &mut s.vs2026_enabled);
                                ui.input("2026 application ID (optional)", &mut s.vs2026_id, "Uses your default application ID");
                                ui.input("2026 details template", &mut s.vs2026_details, "Working in {editor}");
                                ui.input("2026 state template", &mut s.vs2026_state, "{project} | {activity}");
                            });
                        }
                        ui.alert("Template variables", "{editor}  {project}  {activity}  {title}", Level::Info);
                        let sample = parse_editor(0, if profile == 0 { r"C:\VS\2022\devenv.exe" } else { r"C:\VS\2026\devenv.exe" }, "Example Solution - Microsoft Visual Studio");
                        let rendered = payload(&local, Some(&sample));
                        ui.card("Preset preview", "monitor", || { ui.person(&rendered.details, &rendered.state, Presence::Online); });
                    }
                    Page::Assets => {
                        ui.row(2, || {
                            ui.card("Large image", "image", || {
                                ui.input("Large asset key", &mut local.large_image, "Uploaded asset key");
                                ui.input("Large tooltip", &mut local.large_text, "Phase");
                            });
                            ui.card("Small image", "image", || {
                                ui.input("Small asset key", &mut local.small_image, "Uploaded asset key");
                                ui.input("Small tooltip", &mut local.small_text, "Coding");
                            });
                        });
                        ui.card("Profile links", "link", || {
                            ui.input("Button 1 label", &mut local.button_label, "Visit project");
                            ui.input("Button 1 HTTPS URL", &mut local.button_url, "https://github.com/...");
                            ui.input("Button 2 label", &mut local.button2_label, "Website");
                            ui.input("Button 2 HTTPS URL", &mut local.button2_url, "https://...");
                            ui.alert("Assets", "Upload the keys to the Discord application whose ID is used. Up to two HTTPS links.", Level::Info);
                        });
                    }
                    Page::Appearance => {
                        ui.card("Theme presets", "palette", || {
                            ui.row(3, || {
                                if ui.button_styled("Liquid", ButtonStyle::Glass, "sparkles") { local.theme = "liquid".into(); }
                                if ui.button("Graphite") { local.theme = "graphite".into(); }
                                if ui.button("Frost") { local.theme = "frost".into(); }
                            });
                        });
                        ui.card("Customize interface", "sliders", || { ui.look(&[]); });
                    }
                }
                ui.card("Apply changes", "check", || {
                    if pending { ui.alert("Unsaved changes", "Apply to update your activity and save settings.", Level::Info); }
                    ui.row(3, || {
                        if ui.button_styled("Save & apply", ButtonStyle::Glass, "check") {
                            let ids_ok = [&local.application_id, &local.vs2022_id, &local.vs2026_id]
                                .into_iter().all(|id| id.trim().is_empty() || valid_id(id.trim()));
                            if !ids_ok { notice = "Application IDs must be 17–20 digits.".into(); }
                            else {
                                match save(&local) {
                                    Ok(()) => { *settings.lock().unwrap() = local.clone(); notice = "Settings saved and applied.".into(); }
                                    Err(e) => { notice = format!("Could not save settings: {e}"); }
                                }
                            }
                        }
                        if ui.button("Revert edits") { local = settings.lock().unwrap().clone(); notice = "Edits reverted.".into(); }
                        if ui.button("Pause now") {
                            local.enabled = false;
                            let mut s = settings.lock().unwrap();
                            s.enabled = false;
                            notice = match save(&s) { Ok(()) => "Presence paused.".into(), Err(e) => format!("Paused; save failed: {e}") };
                        }
                    });
                    if !notice.is_empty() { ui.alert("Phase", &notice, Level::Info); }
                });
            });
        });
    });
    let _ = stop_tx.send(());
    let _ = join.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn detects_versions_and_solution() {
        let a = parse_editor(9, r"C:\VS\2022\devenv.exe", "Phase (Running) - Microsoft Visual Studio");
        assert_eq!(a.version, 2022);
        assert_eq!(a.project, "Phase");
        assert_eq!(a.activity, "Debugging");
        assert_eq!(parse_editor(10, r"C:\VS\2026\devenv.exe", "Other - Microsoft Visual Studio").version, 2026);
    }
    #[test] fn hides_private_fields() {
        let s = Settings::default();
        let e = parse_editor(9, r"C:\VS\2022\devenv.exe", "Secret - Microsoft Visual Studio");
        let result = render_template("{project} {title}", &e, &s);
        assert!(!result.contains("Secret"));
        let mut sharing = s;
        sharing.show_project = true;
        assert_eq!(render_template("{project}", &e, &sharing), "Secret");
    }
    #[test] fn selects_preset_and_reverts_to_manual() {
        let mut s = Settings::default();
        s.application_id = "111111111111111111".into();
        s.vs2026_id = "222222222222222222".into();
        let e = parse_editor(9, r"C:\VS\2026\devenv.exe", "Project - Microsoft Visual Studio");
        assert_eq!(payload(&s, Some(&e)).id, s.vs2026_id);
        assert_eq!(payload(&s, None).id, s.application_id);
        s.vs2026_enabled = false;
        assert_eq!(payload(&s, Some(&e)).id, s.application_id);
    }
    #[test] fn validates_and_limits() {
        assert!(!valid_id("bad"));
        assert!(valid_id("123456789012345678"));
        assert_eq!(limit("abc\ndef", 5), "abcde");
        let mut s = Settings::default();
        s.button_label = "Click".into();
        s.button_url = "file:///secret".into();
        assert!(payload(&s, None).buttons.is_empty());
    }
}
