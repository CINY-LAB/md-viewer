import { describe, expect, it } from "vitest";
import { clampIndex, countLabel, findMatches, stepIndex } from "./find";

describe("findMatches", () => {
  it("대소문자를 구분하지 않고 모든 일치 위치를 돌려줌", () => {
    expect(findMatches("Hello hello HELLO", "hello")).toEqual([0, 6, 12]);
  });

  it("한글과 공백이 있는 검색어도 찾음", () => {
    expect(findMatches("가나 다라 가나 다라", "가나 다")).toEqual([0, 6]);
  });

  it("겹치는 일치는 세지 않음", () => {
    expect(findMatches("aaaa", "aa")).toEqual([0, 2]);
  });

  it("검색어가 비면 빈 목록", () => {
    expect(findMatches("abc", "")).toEqual([]);
  });

  it("일치가 없으면 빈 목록", () => {
    expect(findMatches("abc", "x")).toEqual([]);
  });

  it("정규식 특수문자를 글자 그대로 찾음", () => {
    expect(findMatches("a.b a*b (x)", ".")).toEqual([1]);
    expect(findMatches("a.b a*b (x)", "*")).toEqual([5]);
    expect(findMatches("a.b a*b (x)", "(x)")).toEqual([8]);
  });

  it("줄바꿈 뒤의 글자도 찾음", () => {
    expect(findMatches("one\ntwo\none", "one")).toEqual([0, 8]);
  });
});

describe("stepIndex / clampIndex", () => {
  it("다음은 끝에서 처음으로, 이전은 처음에서 끝으로 돌아감", () => {
    expect(stepIndex(0, 3, 1)).toBe(1);
    expect(stepIndex(2, 3, 1)).toBe(0);
    expect(stepIndex(0, 3, -1)).toBe(2);
    expect(stepIndex(1, 3, -1)).toBe(0);
  });

  it("일치가 없으면 0", () => {
    expect(stepIndex(5, 0, 1)).toBe(0);
    expect(clampIndex(3, 0)).toBe(0);
  });

  it("범위를 벗어난 번호를 맞춤", () => {
    expect(clampIndex(5, 3)).toBe(0);
    expect(clampIndex(-1, 3)).toBe(2);
    expect(clampIndex(1, 3)).toBe(1);
  });
});

describe("countLabel", () => {
  it("입력 없음, 일치 없음, 일치 있음", () => {
    expect(countLabel("", 0, 0)).toBe("");
    expect(countLabel("x", 0, 0)).toBe("없음");
    expect(countLabel("x", 2, 12)).toBe("3 / 12");
  });
});
