// OS 전용 코드는 이 폴더에만 둔다. 나머지 모듈은 아래 함수만 호출한다.
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::display_path;

#[cfg(not(windows))]
pub fn display_path(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}

// 외부 링크를 OS 기본 프로그램(브라우저)으로 엶. http(s) 만 받고 셸을 거치지 않음 (T-0010)
pub fn is_web_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() > 8
        && !url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"')
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !is_web_url(&url) {
        return Err("http(s) 주소만 열 수 있음".to_string());
    }
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(&url).spawn().map(|_| ()).map_err(|e| format!("브라우저를 열 수 없음: {e}"))
}

#[cfg(test)]
mod tests {
    use super::is_web_url;

    #[test]
    fn web_url_accepts_only_http_and_https() {
        assert!(is_web_url("https://example.com/a?b=1"));
        assert!(is_web_url("http://example.com"));
        assert!(!is_web_url("file:///C:/a.exe"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("https://"));
        assert!(!is_web_url("https://a.com/x y"));
        assert!(!is_web_url("https://a.com/\"x"));
    }
}
