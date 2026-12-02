# Implementation Plan: hardening-2 (0.3.0의 첫 delta)

Source spec: spec/SPEC-hardening-2.md

## Overview
0.2.0이 남는 위험으로 밝힌 것을 줄인다. 가장 큰 것(조작된 `.wslconfig` 단계로 아무 줄이나 되살리기)부터: 내용 검증(T1) → 저널 크기(T2) → 화면 이스케이프(T3, T4) → TUI 프롬프트(T5) → 테스트 빈틈(T6) → 문서(T7). 브랜치 `v0.3-hardening-2`, 끝나면 PR로 `main`에 머지(출시는 V2 넷이 끝난 뒤 0.3.0 한 번).

이전 계획: `tasks/archive/hardening-{plan,todo}.md` (0.2), 그 전은 `tasks/archive/*`.

## Architecture Decisions
- **`.wslconfig` 검증은 "다시 만들어 비교".** 수정이 쓰는 편집(`set_value`로 reclaim=`gradual`, memory=`parse_memory` 통과 값)을 `before`에 그대로 적용해 `after`와 바이트 단위로 같은지 본다. 규칙을 따로 적지 않고 fix 코드(`fixes/wslconfig_memory.rs`, `wslconfig_edit.rs`)를 재사용하므로 수정이 바뀌면 검증도 같이 바뀐다.
- **저널 상한은 읽는 곳 한 군데.** `Journal::events`가 `take(limit + 1)`로 읽는다. 상한은 상수, 테스트는 상한을 주입하는 내부 함수로(큰 파일 금지).
- **Cf 범위는 코드에 정렬된 표로.** `escape_control`은 표를 이진 탐색(또는 짧은 `matches!`). 표는 Unicode 15.0 Cf와 같음을 테스트에서 경계로 확인(새 의존성 없음).
- **"파일 첫 줄"은 render가 안다.** `escape_control`은 지금처럼 문자열 첫 바이트의 BOM만 둔다. render는 파일 첫 줄이 아닌 줄에서 맨 앞 BOM을 따로 `\u{feff}`로 바꾼다. `diff_lines`/trim/cap은 건드리지 않는다.
- **cockpit은 터미널을 모른다.** 입력 비우기는 바이너리가 `cockpit::run`에 훅으로 넘기고, `PlainConsole::ask`가 묻기 직전에 부른다(remedy `Terminal.flush_input`과 같은 모양).
- **메모리 제약.** 변이 실험 500MB 미만, 모든 실행에 timeout, `render.rs` trim/cap 변이·큰 입력 금지.

## Dependency Graph
```
T1 .wslconfig 단계 내용 검증 (B)  ─┐
T2 저널 크기 상한 (C)              ─┤
T3 escape_control Cf 확장 (A1–2)   ─┤ (서로 독립, 위험 순서)
T4 미리보기 둘째 줄 이후 BOM (A3)  ─┤  ← T3 뒤가 자연스러움(같은 이스케이프 규칙)
T5 TUI 프롬프트 입력 비우기 (D)    ─┤
T6 테스트 빈틈 둘 (E)              ─┘
   (Checkpoint A: SC 1–8, CI)
T7 문서·spec 반영, PR 머지
```

## Task List
- [x] Task 1: `.wslconfig` 단계 내용 검증
- [x] Task 2: 저널 크기 상한
- [x] Task 3: 보이지 않는 문자 확장
- [x] Task 4: 미리보기의 줄 맨 앞 BOM
- [x] Task 5: TUI 프롬프트 입력 비우기
- [x] Task 6: 테스트 빈틈(원자적 쓰기 실패, CLI 상태 폴더 거부)

### Checkpoint A
- [x] SC 1–8, 테스트·clippy·fmt·CI, `check` 출력 0.2.0과 비교

- [x] Task 7: 문서·spec 반영, PR → `main`

## Risks and Mitigations
| Risk | Impact | Mitigation |
|---|---|---|
| 내용 검증이 0.1.0/0.2.0의 정상 저널을 거부 | High | 실제 `apply`로 만든 저널(BOM·CRLF, 새 파일, reclaim만·memory만·둘 다)을 그대로 `plan_undo` — SC 3 |
| `set_value`가 같은 입력에 다른 바이트를 낼 수 있음(멱등성) | Med | "다시 만들어 비교" 전에 `set_value` 결정성 테스트, 값이 이미 같으면 편집하지 않음 |
| Cf 표 오타 | Med | 범위마다 첫·끝·바깥 한 칸 테스트, Python `unicodedata`로 대조한 목록 |
| BOM 처리 변경이 기존 스냅샷을 바꿈 | Low | 첫 줄 BOM 스냅샷은 그대로여야 함(SC 2) |
| 메모리 큰 실험 | High | 상한 주입, render 큰 입력 금지 |

## Open Questions
- (없음)
