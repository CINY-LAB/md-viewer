import { describe, expect, it } from "vitest";
import { closeConfirmMessage, externalMessage, openMessage, skippedMessage } from "./messages";

describe("messages", () => {
  it("세션 복원: 못 연 파일이 없으면 안내 없음, 있으면 개수와 이름", () => {
    expect(skippedMessage([])).toBeNull();
    expect(skippedMessage(["a.md", "b.md"])).toBe("못 연 파일 2개를 건너뜀: a.md, b.md");
  });

  it("끌어 놓기: 오류가 없으면 안내 없음", () => {
    expect(openMessage("drop", 2, [])).toBeNull();
  });

  it("끌어 놓기: 지원하지 않는 파일만 놓으면 오류 문구", () => {
    expect(openMessage("drop", 0, ["무시함: a.png (...)"])).toBe("열 수 없는 파일임 (md 파일만 엶)");
  });

  it("끌어 놓기: 일부만 열리면 개수 요약", () => {
    expect(openMessage("drop", 2, ["x", "y", "z"])).toBe("2개를 열고 3개는 건너뜀: 열 수 없는 형식");
  });

  it("실행 인자: 무시한 인자 설명을 그대로 이어서 보여줌", () => {
    expect(openMessage("", 0, ["무시함: a (없는 경로)", "무시함: b (파일이 아님)"])).toBe("무시함: a (없는 경로) / 무시함: b (파일이 아님)");
  });

  it("외부 변경 알림과 닫기 확인 문구", () => {
    expect(externalMessage("changed")).toContain("다른 프로그램이 이 파일을 바꿈");
    expect(externalMessage("missing")).toContain("삭제되었거나 옮겨짐");
    expect(closeConfirmMessage("a.md")).toBe("'a.md' 을(를) 닫기 전에 저장할까요?");
  });
});
