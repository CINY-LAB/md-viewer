import { describe, expect, it } from "vitest";
import { externalUrl, isRemoteImage, remoteImageLabel } from "./links";

describe("externalUrl", () => {
  it("http, https 링크만 돌려줌", () => {
    expect(externalUrl("https://example.com/a?b=1")).toBe("https://example.com/a?b=1");
    expect(externalUrl("http://example.com")).toBe("http://example.com/");
  });

  it("그 밖의 링크는 null", () => {
    for (const h of [null, "", "#fn1", "docs/a.md", "../a.md", "file:///C:/a.exe", "javascript:alert(1)", "mailto:a@b.c"]) {
      expect(externalUrl(h)).toBeNull();
    }
  });
});

describe("isRemoteImage", () => {
  it("원격 주소만 참", () => {
    expect(isRemoteImage("https://a.com/p.png")).toBe(true);
    expect(isRemoteImage("//a.com/p.png")).toBe(true);
    expect(isRemoteImage("file:///C:/p.png")).toBe(false);
    expect(isRemoteImage("img/p.png")).toBe(false);
    expect(isRemoteImage("C:/p.png")).toBe(false);
  });
});

describe("remoteImageLabel", () => {
  it("대체 문구가 없으면 주소를 보여 줌", () => {
    expect(remoteImageLabel("로고", "https://a.com/p.png")).toBe("[원격 이미지 표시 안 함: 로고]");
    expect(remoteImageLabel(" ", "https://a.com/p.png")).toBe("[원격 이미지 표시 안 함: https://a.com/p.png]");
  });
});
