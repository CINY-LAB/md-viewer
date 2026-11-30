// 문서 안 찾기용 순수 함수 (DOM 에 의존하지 않아 단위 테스트가 쉬움)

// 대소문자를 구분하지 않기 위한 변환. 길이가 달라지는 문자가 있으면 원문 그대로 비교함 (위치가 어긋나지 않게)
const fold = (s: string) => {
  const l = s.toLowerCase();
  return l.length === s.length ? l : s;
};

// text 안에서 query 와 일치하는 시작 위치 목록 (겹치지 않게, 대소문자 무시). query 가 비면 빈 목록
export function findMatches(text: string, query: string): number[] {
  if (!query) return [];
  const t = fold(text);
  const q = fold(query);
  const out: number[] = [];
  for (let i = t.indexOf(q); i >= 0; i = t.indexOf(q, i + q.length)) out.push(i);
  return out;
}

// 현재 일치 번호를 범위 안으로 맞춤. 없으면 0
export function clampIndex(cur: number, total: number): number {
  if (total <= 0) return 0;
  if (cur < 0) return total - 1;
  return cur >= total ? 0 : cur;
}

// 다음(1) / 이전(-1) 일치 번호. 끝에서 다음을 누르면 처음으로, 처음에서 이전을 누르면 끝으로 돌아감
export function stepIndex(cur: number, total: number, dir: 1 | -1): number {
  if (total <= 0) return 0;
  return (cur + dir + total) % total;
}

// 개수 표시 문구: 입력이 없으면 비움, 일치가 없으면 "없음", 있으면 "3 / 12"
export function countLabel(query: string, index: number, total: number): string {
  if (!query) return "";
  return total ? `${index + 1} / ${total}` : "없음";
}
