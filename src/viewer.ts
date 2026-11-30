import { invoke } from "@tauri-apps/api/core";
import { renderMarkdown } from "./render";
import { clampIndex, findMatches } from "./find";
import { externalUrl, isRemoteImage, remoteImageLabel } from "./links";

const el = () => document.getElementById("viewer") as HTMLElement;

export function showView(text: string, scroll = 0, docPath: string | null = null) {
  const v = el();
  v.innerHTML = renderMarkdown(text); // html:false 로 렌더된 결과만 넣음
  v.scrollTop = scroll;
  loadLocalImages(v, docPath);
}

// 로컬 이미지: 문서 폴더 기준 절대경로로 바꿔 Rust 에서 읽고 data URL 로 표시함 (CSP 는 data: 만 허용)
const imgCache = new Map<string, string>();

function loadLocalImages(root: HTMLElement, docPath: string | null) {
  root.querySelectorAll("img").forEach((img) => {
    const raw = img.getAttribute("src") ?? "";
    if (!raw || raw.startsWith("data:")) return;
    if (isRemoteImage(raw)) {
      // 원격 이미지는 CSP 로 막혀 깨진 아이콘이 뜨므로 안내 문구로 바꿈 (T-0010)
      const note = document.createElement("span");
      note.className = "img-remote";
      note.textContent = remoteImageLabel(img.getAttribute("alt") ?? "", raw);
      note.title = raw;
      img.replaceWith(note);
      return;
    }
    let src = raw;
    try {
      src = decodeURI(raw); // markdown-it 가 한글, 공백 등을 %인코딩함
    } catch {
      /* 잘못된 인코딩이면 원문 사용 */
    }
    const key = `${docPath ?? ""}|${src}`;
    img.removeAttribute("src"); // 웹뷰 기준으로 찾다가 깨진 아이콘이 뜨지 않게 함
    const hit = imgCache.get(key);
    if (hit) {
      img.src = hit;
      return;
    }
    invoke<string>("read_image", { doc: docPath, src })
      .then((url) => {
        if (imgCache.size > 200) imgCache.clear();
        imgCache.set(key, url);
        img.src = url;
      })
      .catch((e) => {
        img.title = `이미지를 표시할 수 없음: ${src} (${e})`;
      });
  });
}

export const viewScroll = () => el().scrollTop;

// 보기 모드 찾기: 렌더된 글자 중 일치하는 부분을 mark 로 감싸 강조하고 현재 일치는 진하게 함. 일치 개수를 돌려줌.
// 글자 노드 안에서만 찾음 (굵게 등으로 나뉜 경계를 넘는 일치는 찾지 못함). 다시 호출하면 이전 강조를 먼저 지움.
export function applyFindView(query: string, current: number, reveal: boolean): number {
  const root = el();
  root.querySelectorAll("mark.find-hit").forEach((m) => m.replaceWith(document.createTextNode(m.textContent ?? "")));
  root.normalize();
  if (!query) return 0;
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) nodes.push(walker.currentNode as Text);
  const marks: HTMLElement[] = [];
  for (const node of nodes) {
    const hits = findMatches(node.data, query);
    let head = node;
    for (let i = hits.length - 1; i >= 0; i--) {
      const mid = head.splitText(hits[i]); // head 는 앞쪽 조각으로 남아 다음(더 앞의) 일치를 계속 자름
      mid.splitText(query.length);
      const mark = document.createElement("mark");
      mark.className = "find-hit";
      mid.replaceWith(mark);
      mark.append(mid);
      marks.unshift(mark);
    }
  }
  const idx = clampIndex(current, marks.length);
  marks[idx]?.classList.add("find-cur");
  if (reveal) marks[idx]?.scrollIntoView({ block: "center" });
  return marks.length;
}

// 본문 링크는 앱 안에서 이동하지 않도록 막고 http(s) 링크만 기본 브라우저로 열며, 체크박스 클릭은 줄 번호로 알린다. 스크롤은 세션 저장용으로 알린다.
export function initViewer(onCheckbox: (line: number) => void, onScroll: () => void) {
  el().addEventListener("click", (e) => {
    const target = e.target as HTMLElement;
    const a = target.closest("a");
    if (a) {
      e.preventDefault();
      const url = externalUrl(a.getAttribute("href"));
      if (url) invoke("open_url", { url }).catch((err) => console.error(err));
    }
    if (target instanceof HTMLInputElement && target.classList.contains("task-list-item-checkbox")) {
      e.preventDefault(); // 화면 상태는 다시 렌더링해서 맞춘다
      const line = Number(target.dataset.line);
      if (Number.isInteger(line)) onCheckbox(line);
    }
  });
  el().addEventListener("scroll", onScroll, { passive: true });
}
