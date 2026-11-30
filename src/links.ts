// 본문 링크와 원격 이미지 판단용 순수 함수 (T-0010). DOM 과 Tauri 에 의존하지 않아 vitest 로 바로 검사함.

// http://, https://, // 등 원격 주소 (file: 은 로컬로 취급)
const REMOTE = /^(?:[a-z][a-z0-9+.-]*:)?\/\//i;

export function isRemoteImage(src: string): boolean {
  return REMOTE.test(src) && !/^file:/i.test(src);
}

// 기본 브라우저로 열 수 있는 링크면 정리된 주소를, 아니면 null 을 돌려줌 (http, https 만)
export function externalUrl(href: string | null): string | null {
  if (!href) return null;
  try {
    const u = new URL(href);
    return u.protocol === "http:" || u.protocol === "https:" ? u.href : null;
  } catch {
    return null; // 상대경로, #각주 등
  }
}

// 원격 이미지 자리에 보여 줄 안내 문구 (CSP 로 원격 이미지는 표시하지 않음)
export function remoteImageLabel(alt: string, src: string): string {
  return `[원격 이미지 표시 안 함: ${alt.trim() || src}]`;
}
