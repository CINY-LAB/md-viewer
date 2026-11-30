import { EditorView, Decoration, keymap } from "@codemirror/view";
import { Compartment, EditorState, Prec, RangeSetBuilder, StateEffect, StateField, type TransactionSpec } from "@codemirror/state";
import { basicSetup } from "codemirror";
import { markdown } from "@codemirror/lang-markdown";
import { oneDark } from "@codemirror/theme-one-dark";
import { KEYS } from "./keys";
import { clampIndex, findMatches } from "./find";

const themeSlot = new Compartment();
const wrapSlot = new Compartment();

// 편집기 안 찾기: 검색어와 현재 일치 번호를 상태로 두고 일치 부분을 장식으로 강조함
const setFind = StateEffect.define<{ query: string; current: number }>();
const findField = StateField.define<{ query: string; current: number }>({
  create: () => ({ query: "", current: 0 }),
  update(v, tr) {
    for (const e of tr.effects) if (e.is(setFind)) return e.value;
    return v;
  },
});
const findDecos = EditorView.decorations.compute([findField, "doc"], (state) => {
  const { query, current } = state.field(findField);
  const b = new RangeSetBuilder<Decoration>();
  if (query) {
    findMatches(state.doc.toString(), query).forEach((from, i) => {
      b.add(from, from + query.length, Decoration.mark({ class: i === current ? "cm-find-hit cm-find-cur" : "cm-find-hit" }));
    });
  }
  return b.finish();
});

let view: EditorView | null = null;

export interface EditorHooks {
  onChange: (text: string) => void;
  onSave: () => void;
  onToggle: () => void;
  onFind: () => void;
}

// 한 개의 에디터를 만들어 두고 탭을 바꿀 때 내용만 교체한다.
export function initEditor(host: HTMLElement, hooks: EditorHooks, opts: { dark: boolean; wrap: boolean }) {
  view = new EditorView({
    parent: host,
    state: EditorState.create({
      doc: "",
      extensions: [
        basicSetup,
        markdown(),
        wrapSlot.of(opts.wrap ? EditorView.lineWrapping : []),
        themeSlot.of(opts.dark ? oneDark : []),
        findField,
        findDecos,
        // 기본 검색 패널(Mod-f)보다 우선하도록 높은 우선순위로 둠
        Prec.high(
          keymap.of([
            { key: KEYS.save, preventDefault: true, run: () => (hooks.onSave(), true) },
            { key: KEYS.toggleEdit, preventDefault: true, run: () => (hooks.onToggle(), true) },
            { key: KEYS.find, preventDefault: true, run: () => (hooks.onFind(), true) },
          ]),
        ),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) hooks.onChange(u.state.doc.toString());
        }),
      ],
    }),
  });
}

export function setEditorDark(dark: boolean) {
  view?.dispatch({ effects: themeSlot.reconfigure(dark ? oneDark : []) });
}

export function setEditorWrap(wrap: boolean) {
  view?.dispatch({ effects: wrapSlot.reconfigure(wrap ? EditorView.lineWrapping : []) });
}

export function setEditorText(text: string) {
  if (!view || view.state.doc.toString() === text) return;
  view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text }, selection: { anchor: 0 } });
}

export function focusEditor() {
  view?.focus();
}

// 편집기에서 선택한 글자 (찾기 입력칸에 채울 때 씀)
export function getEditorSelection(): string {
  if (!view) return "";
  const { from, to } = view.state.selection.main;
  return from === to ? "" : view.state.sliceDoc(from, to);
}

// 편집기 찾기 강조를 갱신하고 일치 개수를 돌려줌. reveal 이면 현재 일치를 선택 영역으로 잡고 화면 가운데로 스크롤함.
// 포커스는 옮기지 않아 찾기 입력칸에서 계속 입력할 수 있음. 검색어가 비면 강조를 지움.
export function setEditorFind(query: string, current: number, reveal: boolean): number {
  if (!view) return 0;
  const hits = findMatches(view.state.doc.toString(), query);
  const idx = clampIndex(current, hits.length);
  const spec: TransactionSpec = { effects: [setFind.of({ query, current: idx })] };
  if (reveal && hits.length) {
    spec.selection = { anchor: hits[idx], head: hits[idx] + query.length };
    spec.effects = [setFind.of({ query, current: idx }), EditorView.scrollIntoView(hits[idx], { y: "center" })];
  }
  view.dispatch(spec);
  return hits.length;
}
