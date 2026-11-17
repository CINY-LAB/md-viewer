// 부팅과 화면 연결
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { actionOf } from "./keys";
import { activate, activeTab, addNewTab, allTabs, closeTab, findByPath, hasUnsaved, isDirty, subscribe, touch, type Tab } from "./tabs";
import { toggleCheckbox } from "./render";
import { initOpenEvents, openFileDialog, restoreSession, type Opened } from "./open";
import { applyFindView, initViewer, showView, viewScroll } from "./viewer";
import { focusEditor, getEditorSelection, initEditor, setEditorDark, setEditorFind, setEditorText, setEditorWrap } from "./editor";
import { applyCss, isDark, loadSettings, onSystemThemeChange, saveSettings } from "./settings";
import { clampIndex, countLabel, stepIndex } from "./find";
import { closeConfirmMessage, externalMessage } from "./messages";

const $ = (id: string) => document.getElementById(id) as HTMLElement;

let shownId: number | null = null; // 지금 화면에 그려진 탭
let refreshing = false;
let settings = loadSettings();

function status(msg: string) {
  $("status").textContent = msg;
}
const fail = (e: unknown) => status(String(e));

async function openFile() {
  try {
    await openFileDialog();
  } catch (e) {
    fail(e);
  }
}

function newFile() {
  addNewTab();
  focusEditor();
}

// 탭 하나를 저장함. 저장하면 true, 새 파일의 저장 대화상자에서 취소하거나 실패하면 false
async function saveTab(t: Tab): Promise<boolean> {
  if (!isDirty(t)) return true;
  try {
    if (t.path === null) {
      // 새 파일: 저장 대화상자(Rust)에서 경로를 고른다. 확장자가 없으면 .md 가 붙음.
      const f = await invoke<Opened | null>("save_file_as", { content: t.text, suggested: `${t.name}.md` });
      if (!f) return false;
      t.path = f.path;
      t.name = f.name;
    } else {
      await invoke("write_file", { path: t.path, content: t.text });
    }
    t.saved = t.text;
    t.ext = null;
    touch();
    status(`저장함: ${t.name}`);
    return true;
  } catch (e) {
    fail(e);
    return false;
  }
}
const save = async () => {
  const t = activeTab();
  if (t) await saveTab(t);
};

function setMode(mode: "view" | "edit") {
  const t = activeTab();
  if (!t || t.mode === mode) return;
  t.mode = mode;
  touch();
  if (mode === "edit") focusEditor();
}
const toggleEdit = () => {
  const t = activeTab();
  if (t) setMode(t.mode === "edit" ? "view" : "edit");
};

// 보기 모드에서 체크박스를 눌렀을 때: 그 줄의 [ ] / [x] 만 바꾼다.
// 수정 중인 내용이 없던 파일은 바로 저장하고, 수정 중이면 저장하지 않고 수정됨 표시만 한다.
// 저장 전에 디스크 내용을 다시 읽어 밖에서 바뀌었으면 덮어쓰지 않고 새 내용으로 바꾼 뒤 다시 누르게 안내함.
async function onCheckbox(line: number) {
  const t = activeTab();
  if (!t) return;
  const next = toggleCheckbox(t.text, line);
  if (next === null) return status("체크박스를 바꾸지 못함 (해당 줄을 찾을 수 없음)");
  const wasDirty = isDirty(t);
  if (!wasDirty && t.path) {
    try {
      const disk = await invoke<string>("read_file", { path: t.path });
      if (disk !== t.saved) {
        t.text = t.saved = disk;
        t.ext = null;
        touch();
        return status(`다른 프로그램이 바꾼 내용을 다시 읽음: ${t.name}. 체크박스를 다시 눌러 주세요`);
      }
    } catch (e) {
      return fail(e);
    }
  }
  t.text = next;
  touch();
  if (wasDirty) return status("수정됨 (저장 전)");
  try {
    await invoke("write_file", { path: t.path, content: t.text });
    t.saved = t.text;
    touch();
    status(`저장함: ${t.name}`);
  } catch (e) {
    fail(e);
  }
}

// ---------- 탭 닫기 확인창 (I1) ----------
type CloseChoice = "save" | "discard" | "cancel";
let confirming = false;
// 저장 / 저장 안 함 / 취소. Enter = 저장(기본), Esc = 취소
function askClose(name: string): Promise<CloseChoice> {
  if (confirming) return Promise.resolve("cancel");
  confirming = true;
  const box = $("confirm");
  $("cfMsg").textContent = closeConfirmMessage(name);
  box.hidden = false;
  ($("cfSave") as HTMLButtonElement).focus();
  return new Promise((resolve) => {
    const done = (c: CloseChoice) => {
      box.hidden = true;
      box.onkeydown = null;
      confirming = false;
      resolve(c);
    };
    $("cfSave").onclick = () => done("save");
    $("cfDiscard").onclick = () => done("discard");
    $("cfCancel").onclick = () => done("cancel");
    box.onkeydown = (e) => {
      e.stopPropagation();
      if (e.key === "Escape") { e.preventDefault(); done("cancel"); }
      else if (e.key === "Enter" && !(e.target instanceof HTMLButtonElement && e.target.id !== "cfSave")) { e.preventDefault(); done("save"); }
    };
  });
}

// 탭 닫기: 수정 중이면 확인창. 저장이 실패하거나 저장 대화상자에서 취소하면 닫기도 취소함
async function closeTabFlow(id: number) {
  const t = allTabs().find((x) => x.id === id);
  if (!t) return;
  if (isDirty(t)) {
    const c = await askClose(t.name);
    if (c === "cancel") return;
    if (c === "save" && !(await saveTab(t))) return;
  }
  closeTab(id);
}

// ---------- 외부 변경 (I4) ----------
// Rust 가 열린 파일을 1초마다 확인해 mdv-file-changed 로 알림. 자기 저장은 Rust 가 이미 빼고 알려 줌.
async function onFileChanged(path: string, kind: string) {
  const t = findByPath(path);
  if (!t) return;
  if (kind === "missing") {
    t.ext = "missing";
    touch();
    return;
  }
  let disk: string;
  try {
    disk = await invoke<string>("read_file", { path });
  } catch (e) {
    if (isDirty(t)) { t.ext = "changed"; touch(); }
    return fail(e);
  }
  if (disk === t.saved) { // 시각만 바뀌었거나 방금 한 자기 저장 (내용이 같음)
    if (t.ext) { t.ext = null; touch(); }
    return;
  }
  if (!isDirty(t)) { // 수정 없는 탭은 자동으로 다시 읽고 상태줄로만 안내
    t.text = t.saved = disk;
    t.ext = null;
    touch();
    status(`다시 읽음: ${t.name} (다른 프로그램이 바꿈)`);
  } else { // 수정 중인 탭은 내용을 건드리지 않고 알림 줄을 보임
    t.ext = "changed";
    touch();
  }
}

async function reloadTab(t: Tab) {
  if (!t.path) return;
  try {
    const disk = await invoke<string>("read_file", { path: t.path });
    t.text = t.saved = disk;
    t.ext = null;
    touch();
    status(`다시 읽음: ${t.name}`);
  } catch (e) {
    fail(e);
  }
}

function renderExtBar(t: Tab | null) {
  const bar = $("extbar");
  bar.hidden = !t || !t.ext;
  if (!t || !t.ext) return;
  $("extMsg").textContent = externalMessage(t.ext);
  $("extReload").hidden = t.ext === "missing";
  $("extKeep").hidden = t.ext === "missing";
}

// 열린 파일 경로를 Rust 에 알림 (허용 목록에 있는 것만 감시함). 목록이 바뀔 때만 보냄
let lastWatch = "";
let watchTimer = 0;
function syncWatch() {
  clearTimeout(watchTimer);
  watchTimer = window.setTimeout(() => {
    const paths = allTabs().flatMap((t) => (t.path ? [t.path] : []));
    const key = paths.join("\n");
    if (key === lastWatch) return;
    lastWatch = key;
    void invoke("watch_paths", { paths }).catch(fail);
  }, 200);
}

// ---------- 세션 복원 (I3) ----------
// 복원이 끝나기 전에는 저장하지 않음 (빈 상태가 저장된 세션을 지우지 않게). 저장하지 않은 새 파일은 포함하지 않음
let sessionReady = false;
let sessionTimer = 0;
function scheduleSession() {
  if (!sessionReady) return;
  clearTimeout(sessionTimer);
  sessionTimer = window.setTimeout(() => void saveSessionNow(), 500);
}
async function saveSessionNow() {
  if (!sessionReady) return;
  clearTimeout(sessionTimer);
  const cur = activeTab();
  const tabs = allTabs().flatMap((t) =>
    t.path ? [{ path: t.path, mode: t.mode, scroll: t === cur && t.mode === "view" ? viewScroll() : t.scroll }] : [],
  );
  try {
    await invoke("save_session", { tabs, active: cur?.path ?? null });
  } catch (e) {
    fail(e);
  }
}

// ---------- 문서 안 찾기 (I5) ----------
const find = { open: false, query: "", index: 0, total: 0 };
const findInput = () => $("findInput") as HTMLInputElement;

// 보기 모드는 렌더된 글자, 편집 모드는 편집기 안에서 찾고 개수 표시를 갱신함. reveal 이면 현재 일치로 스크롤함.
function refreshFind(reveal: boolean) {
  if (!find.open) return;
  const t = activeTab();
  if (!t) return closeFind();
  let total: number;
  if (t.mode === "view") {
    setEditorFind("", 0, false);
    total = applyFindView(find.query, find.index, reveal);
  } else {
    applyFindView("", 0, false);
    total = setEditorFind(find.query, find.index, reveal);
  }
  find.total = total;
  find.index = clampIndex(find.index, total);
  $("findCount").textContent = countLabel(find.query, find.index, total);
  findInput().classList.toggle("none", !!find.query && !total);
  ($("findPrev") as HTMLButtonElement).disabled = !total;
  ($("findNext") as HTMLButtonElement).disabled = !total;
}

function openFind() {
  const t = activeTab();
  if (!t) return;
  const sel = t.mode === "edit" ? getEditorSelection() : String(window.getSelection() ?? "");
  if (sel && !sel.includes("\n") && sel.length <= 100) {
    find.query = sel;
    find.index = 0;
    findInput().value = sel;
  }
  find.open = true;
  $("findbar").hidden = false;
  findInput().focus();
  findInput().select();
  refreshFind(!!find.query);
}

function closeFind() {
  const t = activeTab();
  find.open = false;
  $("findbar").hidden = true;
  applyFindView("", 0, false);
  setEditorFind("", 0, false);
  if (t?.mode === "edit") focusEditor();
}

function stepFind(dir: 1 | -1) {
  if (!find.total) return;
  find.index = stepIndex(find.index, find.total, dir);
  refreshFind(true);
}

function initFindBar() {
  const input = findInput();
  input.addEventListener("input", () => {
    find.query = input.value;
    find.index = 0;
    refreshFind(true);
  });
  input.addEventListener("keydown", (e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "f") { e.preventDefault(); e.stopPropagation(); openFind(); return; } // 입력칸으로 포커스, 전체 선택
    if (mod) return; // 저장, 탭 닫기 같은 다른 단축키는 전역 처리로 넘김
    e.stopPropagation();
    if (e.key === "Enter") { e.preventDefault(); stepFind(e.shiftKey ? -1 : 1); }
    else if (e.key === "Escape") { e.preventDefault(); closeFind(); }
  });
  $("findPrev").onclick = () => stepFind(-1);
  $("findNext").onclick = () => stepFind(1);
  $("findClose").onclick = closeFind;
}

function renderToolbar(t: Tab | null) {
  $("modeView").classList.toggle("on", !!t && t.mode === "view");
  $("modeEdit").classList.toggle("on", !!t && t.mode === "edit");
  ($("modeView") as HTMLButtonElement).disabled = !t;
  ($("modeEdit") as HTMLButtonElement).disabled = !t;
  ($("saveBtn") as HTMLButtonElement).disabled = !t || !isDirty(t);
  $("pathLine").textContent = !t ? "열린 파일 없음" : (t.path ?? "저장되지 않은 새 파일");
}

function renderTabs() {
  const bar = $("tabs");
  bar.replaceChildren();
  const cur = activeTab();
  for (const t of allTabs()) {
    const el = document.createElement("div");
    const pending = !!t.ext && t !== cur; // 뒤쪽 탭에 처리하지 않은 외부 변경이 있음
    el.className = "tab" + (t === cur ? " active" : "");
    el.title = pending ? "다른 프로그램이 바꿈" : (t.path ?? "저장되지 않은 새 파일");
    const label = document.createElement("span");
    label.textContent = (isDirty(t) ? "● " : "") + (pending ? "! " : "") + t.name + (t.mode === "edit" ? " (편집)" : "");
    const x = document.createElement("button");
    x.className = "tab-close";
    x.textContent = "×";
    x.onclick = (ev) => {
      ev.stopPropagation();
      void closeTabFlow(t.id);
    };
    el.append(label, x);
    el.onclick = () => activate(t.id);
    // 가운데버튼(휠 클릭) 닫기: × 와 같은 closeTabFlow. mousedown 은 자동 스크롤 커서가 뜨지 않게 막음
    el.onmousedown = (ev) => {
      if (ev.button === 1) ev.preventDefault();
    };
    el.onauxclick = (ev) => {
      if (ev.button !== 1) return;
      ev.preventDefault();
      ev.stopPropagation();
      void closeTabFlow(t.id);
    };
    bar.append(el);
  }
}

function renderContent() {
  const t: Tab | null = activeTab();
  const prev = allTabs().find((x) => x.id === shownId);
  if (prev && prev !== t && !$("viewer").hidden) prev.scroll = viewScroll();
  $("empty").hidden = !!t;
  $("viewer").hidden = !t || t.mode !== "view";
  $("editor").hidden = !t || t.mode !== "edit";
  if (t) {
    if (t.mode === "edit") setEditorText(t.text);
    else showView(t.text, shownId === t.id ? viewScroll() : t.scroll, t.path);
  }
  shownId = t?.id ?? null;
}

function refresh() {
  refreshing = true;
  try {
    renderToolbar(activeTab());
    renderTabs();
    renderExtBar(activeTab());
    renderContent();
  } finally {
    refreshing = false;
  }
  // 편집기 갱신 중에는 편집기를 다시 건드리면 안 되므로 끝난 뒤에 찾기 강조와 개수를 맞춤
  if (find.open) queueMicrotask(() => refreshFind(false));
  syncWatch();
  scheduleSession();
}

// ---------- 설정 ----------
function applySettings() {
  applyCss(settings);
  setEditorDark(isDark(settings));
  setEditorWrap(settings.wrap);
}
function initSettingsPanel() {
  const theme = $("setTheme") as HTMLSelectElement;
  const size = $("setSize") as HTMLSelectElement;
  const wrap = $("setWrap") as HTMLInputElement;
  theme.value = settings.theme;
  size.value = String(settings.fontSize);
  wrap.checked = settings.wrap;
  const change = () => {
    settings = { theme: theme.value as typeof settings.theme, fontSize: Number(size.value), wrap: wrap.checked };
    saveSettings(settings);
    applySettings();
  };
  theme.onchange = size.onchange = wrap.onchange = change;
  $("settingsBtn").onclick = () => ($("settingsPanel").hidden = !$("settingsPanel").hidden);
  onSystemThemeChange(() => {
    if (settings.theme === "system") applySettings();
  });
}

// ---------- 끌어 놓기 (I2) ----------
// 놓은 파일의 검사와 등록은 Rust 가 하고 mdv-open 으로 알려 줌. 여기서는 덮개만 보여 준다.
function initDropCover() {
  const cover = $("dropcover");
  void listen<{ state: string; supported?: boolean }>("mdv-drag", (e) => {
    if (e.payload.state === "enter") {
      cover.hidden = false;
      cover.classList.toggle("bad", !e.payload.supported);
      cover.textContent = e.payload.supported ? "여기에 놓으면 엶" : "열 수 없는 파일임 (md 파일만 엶)";
    } else {
      cover.hidden = true;
    }
  });
  // 파일이 편집기 본문에 들어가거나 브라우저가 파일을 열지 않게 기본 동작을 막음
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());
}

// ---------- 부팅 ----------
applyCss(settings);
initViewer((line) => void onCheckbox(line), scheduleSession);
initEditor(
  $("editor"),
  {
    onChange: (text) => {
      const t = activeTab();
      if (refreshing || !t || t.mode !== "edit") return;
      t.text = text;
      touch();
    },
    onSave: () => void save(),
    onToggle: toggleEdit,
    onFind: openFind,
  },
  { dark: isDark(settings), wrap: settings.wrap },
);
initSettingsPanel();
initFindBar();
initDropCover();
subscribe(refresh);

$("newBtn").onclick = newFile;
$("openBtn").onclick = () => void openFile();
$("saveBtn").onclick = () => void save();
$("modeView").onclick = () => setMode("view");
$("modeEdit").onclick = () => setMode("edit");
$("extReload").onclick = () => { const t = activeTab(); if (t) void reloadTab(t); };
$("extKeep").onclick = () => { const t = activeTab(); if (t) { t.ext = null; touch(); } };
$("extClose").onclick = () => { const t = activeTab(); if (t) { t.ext = null; touch(); } };

void listen<{ path: string; kind: string }>("mdv-file-changed", (e) => void onFileChanged(e.payload.path, e.payload.kind));

// 세션을 먼저 복원하고, 실행 인자(파일 연결/두 번째 실행)로 받은 파일은 그 뒤에 추가해 활성화한다.
async function boot() {
  try {
    await restoreSession(status);
  } catch (e) {
    fail(e);
  }
  sessionReady = true;
  try {
    await initOpenEvents(status);
  } catch (e) {
    fail(e);
  }
  scheduleSession();
}
void boot();

// 창 닫기: 세션을 먼저 저장하고, 저장하지 않은 내용이 있으면 Rust 확인창이 뜬다.
void listen("mdv-close-requested", () => {
  void saveSessionNow().finally(() => {
    void invoke("request_exit", { hasUnsaved: hasUnsaved() }).catch(fail);
  });
});

window.addEventListener("keydown", (e) => {
  if (e.defaultPrevented) return; // 에디터 안에서 이미 처리된 단축키
  if (!$("confirm").hidden) return; // 확인창이 떠 있으면 확인창이 키를 처리함
  const a = actionOf(e);
  if (!a) return;
  e.preventDefault();
  if (a === "openFile") void openFile();
  else if (a === "newFile") newFile();
  else if (a === "toggleEdit") toggleEdit();
  else if (a === "save") void save();
  else if (a === "find") openFind();
  else if (a === "closeTab") {
    const t = activeTab();
    if (t) void closeTabFlow(t.id);
  }
});
refresh();
