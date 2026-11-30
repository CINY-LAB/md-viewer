// 세션 복원: 열려 있던 탭(경로, 모드, 스크롤)과 활성 탭을 앱 데이터 폴더의 session.json 에 저장하고 시작할 때 복원함.
// 경로를 믿지 않음: 저장할 때는 허용 목록에 있는 경로만 기록하고, 읽을 때는 Rust 가 다시 검사(canonicalize, 파일 여부,
// 확장자)한 뒤에만 허용 목록에 등록해서 프런트로 보낸다. 프런트의 localStorage 는 쓰지 않는다.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::fs_cmds::{ensure_text_ext, find_allowed, Allowed};
use crate::platform::display_path;

const MAX_TABS: usize = 50;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SessionTab {
    pub path: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub scroll: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SessionData {
    #[serde(default)]
    pub tabs: Vec<SessionTab>,
    #[serde(default)]
    pub active: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct RestoredTab {
    pub path: String,
    pub name: String,
    pub mode: String,
    pub scroll: f64,
}

#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Restored {
    pub tabs: Vec<RestoredTab>,
    pub active: Option<String>, // 복원된 탭 중 활성이었던 경로 (없어졌으면 첫 탭)
    pub skipped: Vec<String>,   // 못 연 파일 이름
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

// 저장된 세션을 다시 검사해 열 수 있는 탭만 허용 목록에 등록하고 돌려줌
pub fn sanitize_session(data: &SessionData, allowed: &mut HashSet<PathBuf>) -> Restored {
    let mut out = Restored::default();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for t in data.tabs.iter().take(MAX_TABS) {
        let raw = Path::new(&t.path);
        // 상대 경로는 어디 기준인지 알 수 없으므로 받지 않음
        let canon = if raw.is_absolute() { fs::canonicalize(raw).ok() } else { None };
        let ok = canon.as_ref().filter(|c| c.is_file() && ensure_text_ext(c).is_ok());
        let Some(c) = ok else {
            out.skipped.push(name_of(raw));
            continue;
        };
        if !seen.insert(c.clone()) {
            continue; // 같은 파일 중복
        }
        allowed.insert(c.clone());
        let scroll = if t.scroll.is_finite() && t.scroll > 0.0 { t.scroll } else { 0.0 };
        out.tabs.push(RestoredTab {
            path: display_path(c),
            name: name_of(c),
            mode: if t.mode == "edit" { "edit".into() } else { "view".into() },
            scroll,
        });
    }
    let want = data
        .active
        .as_ref()
        .and_then(|a| fs::canonicalize(a).ok())
        .map(|c| display_path(&c));
    out.active = want
        .filter(|w| out.tabs.iter().any(|t| &t.path == w))
        .or_else(|| out.tabs.first().map(|t| t.path.clone()));
    out
}

pub fn session_file(dir: &Path) -> PathBuf {
    dir.join("session.json")
}

pub fn load_session(dir: &Path) -> SessionData {
    fs::read_to_string(session_file(dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

// 임시 파일에 쓴 뒤 rename (쓰는 중 종료되어도 기존 세션이 깨지지 않음)
pub fn store_session(dir: &Path, data: &SessionData) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let file = session_file(dir);
    let tmp = dir.join("session.json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(data).unwrap_or_default())?;
    fs::rename(&tmp, file)
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

// 프런트가 지금 열린 탭을 알림. 허용 목록에 있는 경로만 저장하고, 저장하지 않은 새 파일(경로 없음)은 받지 않음
#[tauri::command]
pub fn save_session(
    app: AppHandle,
    tabs: Vec<SessionTab>,
    active: Option<String>,
    allowed: State<'_, Allowed>,
) -> Result<(), String> {
    let set = allowed.0.lock().map(|g| g.clone()).unwrap_or_default();
    let tabs: Vec<SessionTab> = tabs
        .into_iter()
        .take(MAX_TABS)
        .filter_map(|t| {
            find_allowed(&t.path, &set).map(|c| SessionTab {
                path: display_path(&c),
                mode: if t.mode == "edit" { "edit".into() } else { "view".into() },
                scroll: if t.scroll.is_finite() { t.scroll } else { 0.0 },
            })
        })
        .collect();
    let active = active.and_then(|a| find_allowed(&a, &set)).map(|c| display_path(&c));
    store_session(&data_dir(&app)?, &SessionData { tabs, active }).map_err(|e| format!("세션 저장 실패: {e}"))
}

// 시작할 때 한 번 호출: 저장된 세션을 Rust 에서 다시 검사해 허용 목록에 등록한 뒤 돌려줌
#[tauri::command]
pub fn restore_session(app: AppHandle, allowed: State<'_, Allowed>) -> Result<Restored, String> {
    let data = load_session(&data_dir(&app)?);
    let mut set = allowed.0.lock().map_err(|e| e.to_string())?;
    Ok(sanitize_session(&data, &mut set))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn setup() -> PathBuf {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("mdv-sess-{}-{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("한글 폴더")).unwrap();
        fs::canonicalize(&base).unwrap()
    }

    fn tab(p: &Path, mode: &str, scroll: f64) -> SessionTab {
        SessionTab { path: p.to_string_lossy().into_owned(), mode: mode.into(), scroll }
    }

    #[test]
    fn restores_existing_files_registers_them_and_keeps_mode_scroll() {
        let base = setup();
        let a = base.join("a.md");
        let b = base.join("한글 폴더").join("내 문서.txt");
        fs::write(&a, "x").unwrap();
        fs::write(&b, "y").unwrap();
        let data = SessionData { tabs: vec![tab(&a, "view", 120.5), tab(&b, "edit", 0.0)], active: Some(b.to_string_lossy().into_owned()) };
        let mut allowed = HashSet::new();
        let r = sanitize_session(&data, &mut allowed);
        assert_eq!(r.tabs.len(), 2);
        assert_eq!(r.tabs[0].scroll, 120.5);
        assert_eq!(r.tabs[1].mode, "edit");
        assert_eq!(r.tabs[1].name, "내 문서.txt");
        assert_eq!(r.active.as_deref(), Some(r.tabs[1].path.as_str()));
        assert!(r.skipped.is_empty());
        assert!(allowed.contains(&fs::canonicalize(&a).unwrap()) && allowed.contains(&fs::canonicalize(&b).unwrap()));
    }

    #[test]
    fn skips_missing_folder_bad_extension_and_relative_paths_without_registering() {
        let base = setup();
        let ok = base.join("ok.md");
        fs::write(&ok, "x").unwrap();
        fs::write(base.join("run.exe"), "x").unwrap();
        let data = SessionData {
            tabs: vec![
                tab(&base.join("gone.md"), "view", 0.0),
                tab(&base.join("한글 폴더"), "view", 0.0),
                tab(&base.join("run.exe"), "view", 0.0),
                SessionTab { path: "relative.md".into(), mode: "view".into(), scroll: 0.0 },
                tab(&ok, "view", 0.0),
            ],
            active: None,
        };
        let mut allowed = HashSet::new();
        let r = sanitize_session(&data, &mut allowed);
        assert_eq!(r.tabs.len(), 1);
        assert_eq!(r.skipped, vec!["gone.md", "한글 폴더", "run.exe", "relative.md"]);
        assert_eq!(allowed.len(), 1, "허용 목록에는 통과한 파일만 등록됨");
        assert_eq!(r.active.as_deref(), Some(r.tabs[0].path.as_str())); // 활성이 없으면 첫 탭
    }

    #[test]
    fn missing_active_falls_back_to_first_remaining_tab() {
        let base = setup();
        let a = base.join("a.md");
        let b = base.join("b.md");
        fs::write(&a, "x").unwrap();
        fs::write(&b, "x").unwrap();
        let gone = base.join("gone.md");
        let data = SessionData { tabs: vec![tab(&gone, "view", 0.0), tab(&a, "view", 0.0), tab(&b, "view", 0.0)], active: Some(gone.to_string_lossy().into_owned()) };
        let r = sanitize_session(&data, &mut HashSet::new());
        assert_eq!(r.tabs.len(), 2);
        assert_eq!(r.active.as_deref(), Some(r.tabs[0].path.as_str()));
    }

    #[test]
    fn all_missing_gives_empty_session() {
        let base = setup();
        let data = SessionData { tabs: vec![tab(&base.join("x.md"), "view", 0.0)], active: Some("x".into()) };
        let r = sanitize_session(&data, &mut HashSet::new());
        assert!(r.tabs.is_empty() && r.active.is_none() && r.skipped.len() == 1);
    }

    #[test]
    fn dedupes_same_file_and_sanitizes_scroll_and_mode() {
        let base = setup();
        let a = base.join("a.md");
        fs::write(&a, "x").unwrap();
        let data = SessionData { tabs: vec![tab(&a, "weird", f64::NAN), tab(&base.join("..").join(base.file_name().unwrap()).join("a.md"), "view", -5.0)], active: None };
        let r = sanitize_session(&data, &mut HashSet::new());
        assert_eq!(r.tabs.len(), 1);
        assert_eq!(r.tabs[0].mode, "view");
        assert_eq!(r.tabs[0].scroll, 0.0);
    }

    #[test]
    fn session_file_roundtrip_and_corrupt_file_is_empty() {
        let base = setup();
        let data = SessionData { tabs: vec![tab(&base.join("a.md"), "edit", 3.0)], active: Some("a".into()) };
        store_session(&base, &data).unwrap();
        assert_eq!(load_session(&base), data);
        assert!(!base.join("session.json.tmp").exists());
        fs::write(session_file(&base), "{ not json").unwrap();
        assert_eq!(load_session(&base), SessionData::default());
        assert_eq!(load_session(&base.join("none")), SessionData::default());
    }
}
