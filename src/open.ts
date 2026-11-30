// 파일 열기 진입점. 열기 버튼, 명령줄 인자, 끌어 놓기, 두 번째 실행, 세션 복원, (macOS) 열기 이벤트가
// 모두 openTarget 하나로 들어온다.
// 경로를 허용 목록에 등록하는 일은 Rust(대화상자, 실행 인자, 드롭 이벤트, 저장된 세션 재검사)만 한다.
// 여기서는 이미 등록된 경로를 읽기만 요청하고, 프런트가 경로를 등록하는 명령은 없다.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { activate, addFileTab, findByPath } from "./tabs";
import { openMessage, skippedMessage } from "./messages";

export interface Opened {
  path: string;
  name: string;
}

interface OpenOpts {
  mode?: "view" | "edit";
  scroll?: number;
  activate?: boolean;
}

export async function openTarget(path: string, name?: string, opts: OpenOpts = {}): Promise<void> {
  const text = await invoke<string>("read_file", { path });
  const existed = !!findByPath(path);
  // 파일 이름은 표시용일 뿐이라 경로 구분자 둘 다 처리함 (권한 판단에는 쓰지 않음)
  const t = addFileTab(path, name ?? (path.split(/[\\/]/).pop() || path), text, opts.activate !== false);
  if (!existed) {
    if (opts.mode) t.mode = opts.mode;
    if (opts.scroll) t.scroll = opts.scroll;
  }
}

interface OpenBatch {
  files: Opened[];
  errors: string[];
  source: string; // "drop" 이면 끌어 놓기
}

// 실행 인자(파일 연결 더블클릭, 두 번째 실행)와 끌어 놓기로 들어온 파일을 연다.
// 먼저 mdv-open 수신을 등록하고 frontend_ready 로 그동안 쌓인 묶음을 받는다 (콜드 스타트 유실 방지).
// 묶음과 파일은 도착한 순서대로 하나씩 열어서, 여러 파일을 놓으면 마지막 파일이 활성화됨.
export async function initOpenEvents(onMessage: (msg: string) => void): Promise<void> {
  let chain: Promise<void> = Promise.resolve();
  const handle = (b: OpenBatch) => {
    chain = chain.then(async () => {
      let opened = 0;
      for (const f of b.files) {
        try {
          await openTarget(f.path, f.name);
          opened++;
        } catch (e) {
          onMessage(String(e));
        }
      }
      const msg = openMessage(b.source, opened, b.errors);
      if (msg) onMessage(msg);
    });
  };
  await listen<OpenBatch>("mdv-open", (e) => handle(e.payload));
  (await invoke<OpenBatch[]>("frontend_ready")).forEach(handle);
}

interface Restored {
  tabs: { path: string; name: string; mode: string; scroll: number }[];
  active: string | null;
  skipped: string[];
}

// 세션 복원: Rust 가 저장된 경로를 다시 검사해 등록한 탭만 돌려줌. 읽기에 실패한 파일은 건너뜀.
// 첫 탭은 바로 보여 주고(빈 화면 방지) 나머지를 이어서 추가한 뒤 활성 탭을 맞춤.
export async function restoreSession(onMessage: (msg: string) => void): Promise<void> {
  const r = await invoke<Restored>("restore_session");
  const skipped = [...r.skipped];
  let first = true;
  for (const t of r.tabs) {
    try {
      await openTarget(t.path, t.name, { mode: t.mode === "edit" ? "edit" : "view", scroll: t.scroll, activate: first });
      first = false;
    } catch {
      skipped.push(t.name);
    }
  }
  const target = findByPath(r.active);
  if (target) activate(target.id);
  const msg = skippedMessage(skipped);
  if (msg) onMessage(msg);
}

// 열기 대화상자(Rust)로 파일을 골라 연다. 취소하면 아무 일도 없음.
export async function openFileDialog(): Promise<void> {
  const f = await invoke<Opened | null>("open_file");
  if (f) await openTarget(f.path, f.name);
}
