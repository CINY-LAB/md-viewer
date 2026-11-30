// 파일 접근 명령. 사용자 정의 명령은 Tauri 권한 범위(scope)를 거치지 않으므로
// 허용 목록(정확히 일치하는 파일 경로)에 등록된 파일만 읽고 쓴다.
// 등록은 Rust 에서 띄운 열기/저장 대화상자의 결과로만 한다. 프런트가 경로를 등록하는 명령은 없다.
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::State;

use crate::platform::display_path;
use crate::watch::Watch;

const MAX_READ_BYTES: u64 = 10 * 1024 * 1024;
const TEXT_EXTS: [&str; 4] = ["md", "markdown", "mdx", "txt"];

#[derive(Default)]
pub struct Allowed(pub Mutex<HashSet<PathBuf>>);

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Opened {
    pub path: String,
    pub name: String,
}

pub(crate) fn has_text_ext(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| TEXT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub(crate) fn ensure_text_ext(p: &Path) -> Result<(), String> {
    if has_text_ext(p) {
        Ok(())
    } else {
        Err("허용되지 않는 확장자임 (md, markdown, mdx, txt만 가능)".to_string())
    }
}

// 저장 경로 정리: 확장자가 없으면 .md 를 붙이고, 허용 외 확장자는 거부한다.
pub fn normalize_save_path(p: &Path) -> Result<PathBuf, String> {
    let mut out = p.to_path_buf();
    if out.extension().is_none() {
        out.set_extension("md");
    }
    ensure_text_ext(&out)?;
    Ok(out)
}

// 경로를 실제 경로로 바꾼 뒤 허용 목록과 정확히 일치하는지 검사한다. 존재하지 않는 경로는 거부한다.
pub fn resolve_allowed(path: &str, allowed: &HashSet<PathBuf>) -> Result<PathBuf, String> {
    let canon = fs::canonicalize(path).map_err(|e| format!("경로를 열 수 없음: {e}"))?;
    if allowed.contains(&canon) {
        Ok(canon)
    } else {
        Err("허용되지 않은 파일임".to_string())
    }
}

// 허용 목록에 있는 경로를 찾음. 파일이 있으면 canonicalize 결과로, 사라졌으면(삭제/이동) 등록된 경로의 화면용 문자열과
// 정확히 같을 때만 인정함 (임의의 경로를 canonicalize 해서 존재 여부를 알아내지 않음)
pub fn find_allowed(path: &str, allowed: &HashSet<PathBuf>) -> Option<PathBuf> {
    if let Ok(c) = fs::canonicalize(path) {
        return allowed.contains(&c).then_some(c);
    }
    allowed.iter().find(|p| display_path(p) == path).cloned()
}

// 쓰기용 경로 확인: 사라진 파일도 허용 목록에 등록된 경로면 같은 경로에 다시 만들 수 있음
fn resolve_for_write(path: &str, allowed: &HashSet<PathBuf>) -> Result<PathBuf, String> {
    match resolve_allowed(path, allowed) {
        Ok(p) => Ok(p),
        Err(e) => match find_allowed(path, allowed) {
            Some(p) if !p.exists() => Ok(p),
            _ => Err(e),
        },
    }
}

pub fn read_file_impl(path: &str, allowed: &HashSet<PathBuf>) -> Result<String, String> {
    let p = resolve_allowed(path, allowed)?;
    ensure_text_ext(&p)?;
    let meta = fs::metadata(&p).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("파일이 아님".to_string());
    }
    if meta.len() > MAX_READ_BYTES {
        return Err("파일이 너무 큼 (10MB 초과)".to_string());
    }
    fs::read_to_string(&p).map_err(|e| format!("텍스트로 읽을 수 없음: {e}"))
}

// 임시 파일에 쓴 뒤 rename 한다. 쓰는 중 종료되어도 원본이 손상되지 않는다.
fn atomic_write(p: &Path, content: &str) -> Result<(), String> {
    let mut tmp_name = p.file_name().ok_or("파일 이름 없음")?.to_os_string();
    tmp_name.push(".mdv-tmp");
    let tmp = p.with_file_name(tmp_name);
    let result = fs::write(&tmp, content).and_then(|_| fs::rename(&tmp, p));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("저장 실패: {e}"))
}

// 쓴 파일의 실제 경로를 돌려줌 (자기 저장을 외부 변경 감시에서 빼기 위함)
pub fn write_file_impl(path: &str, content: &str, allowed: &HashSet<PathBuf>) -> Result<PathBuf, String> {
    let p = resolve_for_write(path, allowed)?;
    ensure_text_ext(&p)?;
    if p.exists() && !p.is_file() {
        return Err("기존 파일만 저장할 수 있음".to_string());
    }
    atomic_write(&p, content)?;
    Ok(p)
}

pub(crate) fn register(state: &State<'_, Allowed>, canon: &Path) -> Result<Opened, String> {
    let name = canon
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    state.0.lock().map_err(|e| e.to_string())?.insert(canon.to_path_buf());
    Ok(Opened { path: display_path(canon), name })
}

fn allowed_of(state: &State<'_, Allowed>) -> HashSet<PathBuf> {
    state.0.lock().map(|g| g.clone()).unwrap_or_default()
}

// 열기 대화상자를 Rust 에서 띄우고, 사용자가 고른 파일만 허용 목록에 등록한다.
#[tauri::command]
pub async fn open_file(
    app: tauri::AppHandle,
    state: State<'_, Allowed>,
) -> Result<Option<Opened>, String> {
    use tauri_plugin_dialog::DialogExt;
    let Some(picked) = app
        .dialog()
        .file()
        .add_filter("Markdown / 텍스트", &TEXT_EXTS)
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(|e| e.to_string())?;
    let canon = fs::canonicalize(&path).map_err(|e| e.to_string())?;
    ensure_text_ext(&canon)?;
    if !canon.is_file() {
        return Err("파일이 아님".to_string());
    }
    register(&state, &canon).map(Some)
}

// 저장 대화상자를 Rust 에서 띄우고, 고른 경로에 내용을 쓴 뒤 허용 목록에 등록한다.
#[tauri::command]
pub async fn save_file_as(
    app: tauri::AppHandle,
    content: String,
    suggested: Option<String>,
    state: State<'_, Allowed>,
    watch: State<'_, Watch>,
) -> Result<Option<Opened>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut dlg = app.dialog().file().add_filter("Markdown / 텍스트", &TEXT_EXTS);
    if let Some(name) = suggested {
        dlg = dlg.set_file_name(name);
    }
    let Some(picked) = dlg.blocking_save_file() else {
        return Ok(None);
    };
    let chosen = picked.into_path().map_err(|e| e.to_string())?;
    // 이미 있는 파일(심볼릭 링크 포함)이면 실제 대상 기준으로 확장자를 검사한다.
    let target = if chosen.exists() {
        fs::canonicalize(&chosen).map_err(|e| e.to_string())?
    } else {
        chosen
    };
    let target = normalize_save_path(&target)?;
    atomic_write(&target, &content)?;
    let canon = fs::canonicalize(&target).map_err(|e| e.to_string())?;
    watch.note_written(&canon);
    register(&state, &canon).map(Some)
}

#[tauri::command]
pub fn read_file(path: String, state: State<'_, Allowed>) -> Result<String, String> {
    read_file_impl(&path, &allowed_of(&state))
}

// ---------- 이미지 (T-0008) ----------
const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

fn image_mime(p: &Path) -> Option<&'static str> {
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

// 이미지 경로를 절대경로로 바꾼다. 상대경로는 문서(허용 목록에 있는 md 파일)의 폴더 기준.
// 저장 전 새 파일(doc 없음)은 절대경로만 받는다.
pub fn resolve_image_path(doc: Option<&str>, src: &str, allowed: &HashSet<PathBuf>) -> Result<PathBuf, String> {
    // file:///C:/a.png -> C:/a.png, file:///home/a.png -> /home/a.png
    let src = match src.strip_prefix("file://") {
        Some(rest) if rest.as_bytes().get(2) == Some(&b':') => &rest[1..],
        Some(rest) => rest,
        None => src,
    };
    let raw = Path::new(src);
    if raw.is_absolute() {
        return Ok(raw.to_path_buf());
    }
    let doc = doc.ok_or("저장 전 문서는 상대경로 이미지를 표시할 수 없음")?;
    let base = resolve_allowed(doc, allowed)?;
    let dir = base.parent().ok_or("문서 폴더를 찾을 수 없음")?;
    // 상대경로는 문서 폴더 안만 허용함 (`..` 이탈, `\a.png`, `C:a.png` 차단). 절대경로는 위에서 별도 허용함 (T-0010)
    let joined = lexical_normalize(&dir.join(raw));
    if !joined.starts_with(dir) {
        return Err("문서 폴더 밖 이미지는 상대경로로 표시할 수 없음".to_string());
    }
    Ok(joined)
}

// 파일 시스템을 보지 않고 `.`, `..` 만 정리함
fn lexical_normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn read_image_impl(doc: Option<&str>, src: &str, allowed: &HashSet<PathBuf>) -> Result<String, String> {
    let p = resolve_image_path(doc, src, allowed)?;
    let mime = image_mime(&p).ok_or("이미지 확장자가 아님")?;
    let meta = fs::metadata(&p).map_err(|e| format!("이미지를 열 수 없음: {e}"))?;
    if !meta.is_file() {
        return Err("파일이 아님".to_string());
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("이미지가 너무 큼 (20MB 초과)".to_string());
    }
    let bytes = fs::read(&p).map_err(|e| format!("이미지를 읽을 수 없음: {e}"))?;
    Ok(format!("data:{mime};base64,{}", base64(&bytes)))
}

#[tauri::command]
pub fn read_image(doc: Option<String>, src: String, state: State<'_, Allowed>) -> Result<String, String> {
    read_image_impl(doc.as_deref(), &src, &allowed_of(&state))
}

#[tauri::command]
pub fn write_file(path: String, content: String, state: State<'_, Allowed>, watch: State<'_, Watch>) -> Result<(), String> {
    let p = write_file_impl(&path, &content, &allowed_of(&state))?;
    watch.note_written(&p); // 자기 저장은 외부 변경으로 보지 않음
    Ok(())
}

// 창 닫기 요청 처리. 저장하지 않은 내용이 있으면 Rust 확인창으로 묻고, 승인하면 종료한다.
#[tauri::command]
pub async fn request_exit(app: tauri::AppHandle, has_unsaved: bool) -> Result<(), String> {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    if has_unsaved {
        let ok = app
            .dialog()
            .message("저장하지 않은 내용이 있음. 저장하지 않고 종료할까요?")
            .title("mdv")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom("종료".into(), "취소".into()))
            .blocking_show();
        if !ok {
            return Ok(());
        }
    }
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    // 테스트마다 고유한 임시 폴더를 만든다. 반환값은 (폴더, 허용 목록).
    fn setup() -> (PathBuf, HashSet<PathBuf>) {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let base = std::env::temp_dir().join(format!("mdv-test-{}-{}", std::process::id(), n));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        (fs::canonicalize(&base).unwrap(), HashSet::new())
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    // 파일을 만들고 허용 목록에 넣는다 (실제로는 대화상자 결과만 이 경로로 들어온다).
    fn add(base: &Path, allowed: &mut HashSet<PathBuf>, name: &str, body: &str) -> PathBuf {
        let p = base.join(name);
        fs::write(&p, body).unwrap();
        let c = fs::canonicalize(&p).unwrap();
        allowed.insert(c.clone());
        c
    }

    #[test]
    fn allows_registered_file() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "a.md", "x");
        assert_eq!(resolve_allowed(&s(&f), &al).unwrap(), f);
    }

    #[test]
    fn rejects_unregistered_file() {
        let (base, al) = setup();
        fs::write(base.join("a.md"), "x").unwrap();
        assert!(resolve_allowed(&s(&base.join("a.md")), &al).is_err());
    }

    #[test]
    fn rejects_other_file_in_same_folder() {
        let (base, mut al) = setup();
        add(&base, &mut al, "a.md", "x");
        fs::write(base.join("b.md"), "secret").unwrap();
        assert!(read_file_impl(&s(&base.join("b.md")), &al).is_err());
    }

    #[test]
    fn dotdot_path_resolves_to_exact_file_only() {
        let (base, mut al) = setup();
        add(&base, &mut al, "a.md", "x");
        fs::write(base.join("b.md"), "secret").unwrap();
        let ok = base.join("sub/../a.md");
        let bad = base.join("sub/../b.md");
        assert!(resolve_allowed(&s(&ok), &al).is_ok());
        assert!(resolve_allowed(&s(&bad), &al).is_err());
    }

    #[test]
    fn rejects_missing_path_and_empty_list() {
        let (base, al) = setup();
        assert!(resolve_allowed(&s(&base.join("none.md")), &al).is_err());
        assert!(resolve_allowed(&s(&base), &al).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_to_unregistered_file() {
        let (base, mut al) = setup();
        add(&base, &mut al, "a.md", "x");
        fs::write(base.join("secret.md"), "s").unwrap();
        std::os::unix::fs::symlink(base.join("secret.md"), base.join("link.md")).unwrap();
        assert!(resolve_allowed(&s(&base.join("link.md")), &al).is_err());
    }

    #[test]
    fn read_rechecks_extension() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "run.exe", "x");
        assert!(read_file_impl(&s(&f), &al).is_err());
    }

    #[test]
    fn write_replaces_content_and_leaves_no_temp() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "a.md", "old");
        write_file_impl(&s(&f), "new", &al).unwrap();
        assert_eq!(read_file_impl(&s(&f), &al).unwrap(), "new");
        assert!(!base.join("a.md.mdv-tmp").exists());
    }

    #[test]
    fn write_rejects_unregistered_and_disallowed_extension() {
        let (base, mut al) = setup();
        fs::write(base.join("o.md"), "old").unwrap();
        assert!(write_file_impl(&s(&base.join("o.md")), "x", &al).is_err());
        assert_eq!(fs::read_to_string(base.join("o.md")).unwrap(), "old");
        let exe = add(&base, &mut al, "run.exe", "old");
        assert!(write_file_impl(&s(&exe), "x", &al).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
    }

    #[test]
    fn write_rejects_new_files() {
        let (base, mut al) = setup();
        add(&base, &mut al, "a.md", "x");
        assert!(write_file_impl(&s(&base.join("new.md")), "x", &al).is_err());
    }

    #[test]
    fn save_path_gets_default_extension() {
        assert_eq!(normalize_save_path(Path::new("notes")).unwrap(), PathBuf::from("notes.md"));
        assert_eq!(normalize_save_path(Path::new("a.TXT")).unwrap(), PathBuf::from("a.TXT"));
        assert_eq!(normalize_save_path(Path::new("a.markdown")).unwrap(), PathBuf::from("a.markdown"));
    }

    #[test]
    fn save_path_rejects_other_extensions() {
        assert!(normalize_save_path(Path::new("evil.exe")).is_err());
        assert!(normalize_save_path(Path::new("a.md.bat")).is_err());
    }

    #[test]
    fn atomic_write_creates_new_file_without_temp() {
        let (base, _) = setup();
        let p = base.join("fresh.md");
        atomic_write(&p, "hello").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "hello");
        assert!(!base.join("fresh.md.mdv-tmp").exists());
    }

    #[test]
    fn find_allowed_accepts_registered_even_after_deletion_but_not_others() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "a.md", "x");
        fs::write(base.join("other.md"), "x").unwrap();
        assert_eq!(find_allowed(&s(&f), &al), Some(f.clone()));
        assert_eq!(find_allowed(&s(&base.join("other.md")), &al), None);
        fs::remove_file(&f).unwrap();
        // 사라진 뒤에도 등록된 경로(화면용 문자열)와 같으면 찾음, 등록되지 않은 없는 경로는 못 찾음
        assert_eq!(find_allowed(&display_path(&f), &al), Some(f.clone()));
        assert_eq!(find_allowed(&s(&base.join("nothing.md")), &al), None);
    }

    #[test]
    fn write_recreates_registered_file_that_was_deleted_but_not_unregistered_ones() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "a.md", "old");
        fs::remove_file(&f).unwrap();
        let written = write_file_impl(&display_path(&f), "new", &al).unwrap();
        assert_eq!(fs::read_to_string(&written).unwrap(), "new");
        assert!(write_file_impl(&s(&base.join("never.md")), "x", &al).is_err());
        assert!(!base.join("never.md").exists());
    }

    #[test]
    fn write_returns_real_path_for_self_save_tracking() {
        let (base, mut al) = setup();
        let f = add(&base, &mut al, "a.md", "old");
        assert_eq!(write_file_impl(&s(&f), "new", &al).unwrap(), f);
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn relative_image_resolves_from_doc_folder() {
        let dir = std::env::temp_dir().join(format!("mdv-img-{}", std::process::id()));
        fs::create_dir_all(dir.join("img")).unwrap();
        let doc = dir.join("a.md");
        fs::write(&doc, "x").unwrap();
        fs::write(dir.join("img").join("p.png"), [1u8, 2, 3]).unwrap();
        let mut allowed = HashSet::new();
        allowed.insert(fs::canonicalize(&doc).unwrap());
        let url = read_image_impl(Some(doc.to_str().unwrap()), "img/p.png", &allowed).unwrap();
        assert_eq!(url, "data:image/png;base64,AQID");
        // 절대경로
        let abs = dir.join("img").join("p.png");
        assert!(read_image_impl(None, abs.to_str().unwrap(), &allowed).is_ok());
        let file_url = format!("file:///{}", abs.to_str().unwrap().replace('\\', "/").trim_start_matches('/'));
        assert!(read_image_impl(None, &file_url, &allowed).is_ok());
        // ../ 상대경로
        let sub = dir.join("img").join("b.md");
        fs::write(&sub, "x").unwrap();
        allowed.insert(fs::canonicalize(&sub).unwrap());
        assert!(read_image_impl(Some(sub.to_str().unwrap()), "../img/p.png", &allowed).is_ok());
        // 문서 폴더 밖으로 나가는 상대경로는 거부 (T-0010)
        fs::write(dir.join("x.png"), [1u8]).unwrap();
        assert!(read_image_impl(Some(sub.to_str().unwrap()), "../x.png", &allowed).is_err());
        assert!(read_image_impl(Some(doc.to_str().unwrap()), "img/../../x.png", &allowed).is_err());
        assert!(read_image_impl(Some(doc.to_str().unwrap()), "./img/../x.png", &allowed).is_ok());
        // 없는 파일은 오류로 돌려줌 (앱은 alt 유지)
        assert!(read_image_impl(Some(doc.to_str().unwrap()), "img/none.png", &allowed).is_err());
        // 저장 전 문서의 상대경로, 이미지가 아닌 확장자는 거부
        assert!(read_image_impl(None, "img/p.png", &allowed).is_err());
        assert!(read_image_impl(Some(doc.to_str().unwrap()), "a.md", &allowed).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
