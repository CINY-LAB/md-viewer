// 외부 변경 감시: 프런트가 알려 준 "열린 파일"만 1초마다 확인함 (수정 시각 + 크기).
// 경로는 허용 목록에 있는 것만 받고, 자기 저장(write_file, save_file_as)은 쓰기 직후 기록해 변경으로 보지 않는다.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::fs_cmds::{find_allowed, Allowed};
use crate::platform::display_path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub mtime_ms: u128,
    pub len: u64,
}

pub fn stamp_of(p: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() {
        return None;
    }
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some(Stamp { mtime_ms: t, len: m.len() })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Modified, // 다른 프로그램이 바꿈
    Missing,  // 삭제되었거나 옮겨짐
    Restored, // 사라졌다가 다시 생김
}

#[derive(Default)]
pub struct WatchInner {
    stamps: HashMap<PathBuf, Option<Stamp>>,
}

impl WatchInner {
    // 감시 대상을 바꿈: 빠진 경로는 지우고, 새 경로는 지금 상태를 기준으로 시작함(처음 보는 파일을 변경으로 오인하지 않음)
    pub fn set_paths(&mut self, paths: Vec<PathBuf>, stat: impl Fn(&Path) -> Option<Stamp>) {
        self.stamps.retain(|k, _| paths.contains(k));
        for p in paths {
            let s = stat(&p);
            self.stamps.entry(p).or_insert(s);
        }
    }

    // 자기 저장 직후 호출: 지금 상태를 기준으로 삼아 변경으로 보지 않게 함
    pub fn note(&mut self, p: &Path, s: Option<Stamp>) {
        if let Some(e) = self.stamps.get_mut(p) {
            *e = s;
        }
    }

    // 이전 기록과 비교해 바뀐 파일을 돌려주고 기록을 갱신함 (같은 변경은 한 번만 알림)
    pub fn poll(&mut self, stat: impl Fn(&Path) -> Option<Stamp>) -> Vec<(PathBuf, Change)> {
        let mut out = Vec::new();
        for (p, prev) in self.stamps.iter_mut() {
            let now = stat(p);
            match (*prev, now) {
                (Some(a), Some(b)) if a != b => out.push((p.clone(), Change::Modified)),
                (Some(_), None) => out.push((p.clone(), Change::Missing)),
                (None, Some(_)) => out.push((p.clone(), Change::Restored)),
                _ => {}
            }
            *prev = now;
        }
        out
    }
}

#[derive(Default)]
pub struct Watch(pub Mutex<WatchInner>);

impl Watch {
    // 쓰기를 마친 파일의 현재 상태를 기록함
    pub fn note_written(&self, p: &Path) {
        if let Ok(mut g) = self.0.lock() {
            g.note(p, stamp_of(p));
        }
    }
}

#[derive(Serialize, Clone)]
struct FileChanged {
    path: String,
    kind: &'static str,
}

// 열린 파일 경로 목록을 알림. 허용 목록에 없는 경로는 무시함 (프런트가 경로를 등록하는 길이 아님)
#[tauri::command]
pub fn watch_paths(paths: Vec<String>, allowed: State<'_, Allowed>, watch: State<'_, Watch>) {
    let set = allowed.0.lock().map(|g| g.clone()).unwrap_or_default();
    let list: Vec<PathBuf> = paths.iter().filter_map(|p| find_allowed(p, &set)).collect();
    if let Ok(mut g) = watch.0.lock() {
        g.set_paths(list, stamp_of);
    }
}

pub fn spawn_poller(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(1000));
        let changes = {
            let w = app.state::<Watch>();
            let mut g = w.0.lock().unwrap_or_else(|e| e.into_inner());
            g.poll(stamp_of)
        };
        for (p, c) in changes {
            let kind = match c {
                Change::Modified => "modified",
                Change::Missing => "missing",
                Change::Restored => "restored",
            };
            let _ = app.emit("mdv-file-changed", FileChanged { path: display_path(&p), kind });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    // 파일 시스템 대신 쓰는 가짜 상태
    struct Fake(RefCell<HashMap<PathBuf, Option<Stamp>>>);
    impl Fake {
        fn set(&self, p: &Path, s: Option<Stamp>) {
            self.0.borrow_mut().insert(p.to_path_buf(), s);
        }
        fn stat(&self, p: &Path) -> Option<Stamp> {
            self.0.borrow().get(p).copied().flatten()
        }
    }
    fn st(m: u128, l: u64) -> Option<Stamp> {
        Some(Stamp { mtime_ms: m, len: l })
    }

    #[test]
    fn detects_modification_once() {
        let fake = Fake(RefCell::new(HashMap::new()));
        let p = PathBuf::from("/a.md");
        fake.set(&p, st(1, 10));
        let mut w = WatchInner::default();
        w.set_paths(vec![p.clone()], |x| fake.stat(x));
        assert!(w.poll(|x| fake.stat(x)).is_empty());
        fake.set(&p, st(2, 12));
        assert_eq!(w.poll(|x| fake.stat(x)), vec![(p.clone(), Change::Modified)]);
        assert!(w.poll(|x| fake.stat(x)).is_empty()); // 같은 변경은 다시 알리지 않음
    }

    #[test]
    fn same_size_but_new_mtime_is_modified() {
        let fake = Fake(RefCell::new(HashMap::new()));
        let p = PathBuf::from("/a.md");
        fake.set(&p, st(1, 10));
        let mut w = WatchInner::default();
        w.set_paths(vec![p.clone()], |x| fake.stat(x));
        fake.set(&p, st(5, 10));
        assert_eq!(w.poll(|x| fake.stat(x)).len(), 1);
    }

    #[test]
    fn own_save_is_ignored() {
        let fake = Fake(RefCell::new(HashMap::new()));
        let p = PathBuf::from("/a.md");
        fake.set(&p, st(1, 10));
        let mut w = WatchInner::default();
        w.set_paths(vec![p.clone()], |x| fake.stat(x));
        // 우리가 저장해서 상태가 바뀜 -> 저장 직후 note
        fake.set(&p, st(9, 30));
        w.note(&p, fake.stat(&p));
        assert!(w.poll(|x| fake.stat(x)).is_empty());
        // 그 뒤에 다른 프로그램이 바꾸면 알림
        fake.set(&p, st(10, 31));
        assert_eq!(w.poll(|x| fake.stat(x)).len(), 1);
    }

    #[test]
    fn detects_missing_then_restored() {
        let fake = Fake(RefCell::new(HashMap::new()));
        let p = PathBuf::from("/a.md");
        fake.set(&p, st(1, 10));
        let mut w = WatchInner::default();
        w.set_paths(vec![p.clone()], |x| fake.stat(x));
        fake.set(&p, None);
        assert_eq!(w.poll(|x| fake.stat(x)), vec![(p.clone(), Change::Missing)]);
        assert!(w.poll(|x| fake.stat(x)).is_empty()); // 없는 채로는 반복 알림 없음
        fake.set(&p, st(3, 5));
        assert_eq!(w.poll(|x| fake.stat(x)), vec![(p.clone(), Change::Restored)]);
    }

    #[test]
    fn only_watches_given_paths_and_starts_from_current_state() {
        let fake = Fake(RefCell::new(HashMap::new()));
        let a = PathBuf::from("/a.md");
        let b = PathBuf::from("/b.md");
        fake.set(&a, st(1, 1));
        fake.set(&b, st(1, 1));
        let mut w = WatchInner::default();
        w.set_paths(vec![a.clone()], |x| fake.stat(x));
        fake.set(&b, st(2, 2)); // 감시하지 않는 파일의 변경은 무시
        assert!(w.poll(|x| fake.stat(x)).is_empty());
        // 나중에 b 를 열면 그 시점 상태가 기준
        w.set_paths(vec![a.clone(), b.clone()], |x| fake.stat(x));
        assert!(w.poll(|x| fake.stat(x)).is_empty());
        // 목록에서 빠지면 더 이상 감시하지 않음
        w.set_paths(vec![b.clone()], |x| fake.stat(x));
        fake.set(&a, st(9, 9));
        assert!(w.poll(|x| fake.stat(x)).is_empty());
    }

    #[test]
    fn stamp_of_real_file_changes_when_content_changes() {
        let dir = std::env::temp_dir().join(format!("mdv-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.md");
        std::fs::write(&f, "one").unwrap();
        let s1 = stamp_of(&f).unwrap();
        std::fs::write(&f, "one two three").unwrap();
        assert_ne!(stamp_of(&f).unwrap(), s1);
        std::fs::remove_file(&f).unwrap();
        assert!(stamp_of(&f).is_none());
        assert!(stamp_of(&dir).is_none()); // 폴더는 파일이 아님
    }
}
