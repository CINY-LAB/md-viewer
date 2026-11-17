// 상태줄 안내 문구 (design-T-0012.md 문구 표). 순수 함수라 단위 테스트함

// 세션 복원 때 못 연 파일 안내
export function skippedMessage(names: string[]): string | null {
  return names.length ? `못 연 파일 ${names.length}개를 건너뜀: ${names.join(", ")}` : null;
}

// 파일 열기 요청(실행 인자, 끌어 놓기)에서 열지 못한 인자가 있을 때의 안내
export function openMessage(source: string, opened: number, errors: string[]): string | null {
  if (!errors.length) return null;
  if (source === "drop") {
    return opened > 0 ? `${opened}개를 열고 ${errors.length}개는 건너뜀: 열 수 없는 형식` : "열 수 없는 파일임 (md 파일만 엶)";
  }
  return errors.join(" / ");
}

// 외부 변경 알림 줄 문구
export function externalMessage(kind: "changed" | "missing"): string {
  return kind === "missing"
    ? "파일이 삭제되었거나 옮겨짐. 내용은 그대로 둠 (저장하면 같은 경로에 다시 만듦)"
    : "다른 프로그램이 이 파일을 바꿈. 내 수정 내용은 그대로 둠";
}

// 탭 닫기 확인창 본문
export function closeConfirmMessage(name: string): string {
  return `'${name}' 을(를) 닫기 전에 저장할까요?`;
}
