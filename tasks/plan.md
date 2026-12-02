# Implementation Plan: live-graphs (0.3.0의 넷째 delta)

Source spec: spec/SPEC-live-graphs.md

## Overview
Live 탭에 메모리·CPU의 최근 60초 흐름을 스파크라인 두 줄로 보여 준다. 상태(T1, 순수한 `update`) → 그리기(T2, 스냅샷) → 문서·머지(T3). 브랜치 `v0.3-live-graphs`. 이 delta가 끝나면 V2 넷이 모두 `main`에 들어가고, `/review` → `/ship`으로 0.3.0.

이전 계획: `tasks/archive/interop-latency-{plan,todo}.md`.

## Architecture Decisions
- **기록은 `App`에, 순수하게.** `LiveHistory { memory, cpu }`(각각 최대 60개의 0–100 정수)를 `App`이 들고, `update`의 `Event::Live` 처리에서 더한다. 런타임·수집 경로는 바뀌지 않는다.
- **퍼센트는 게이지와 같은 계산.** 메모리 사용률·CPU 사용률은 게이지가 쓰는 함수(`view/live.rs`·`live.rs`의 기존 계산)를 재사용하거나 그쪽으로 옮겨 한 곳에서 계산한다 — 그래프와 게이지가 다른 숫자를 보이지 않게.
- **ratatui `Sparkline`, 눈금 0–100 고정.** 칸보다 기록이 길면 최근 것부터, 짧으면 왼쪽을 비운다(빈칸은 값이 없다는 뜻 — 0으로 그리지 않음).
- **작은 화면에서는 숨김.** 높이 조건 하나로 결정해 최소 크기(60×16) 화면은 0.2.0과 같다.

## Dependency Graph
```
T1 LiveHistory (app.rs, 순수)
 └─ T2 스파크라인 두 줄 (view/live.rs, text.rs, 스냅샷)
     (Checkpoint: SC 1–6, CI, pty TUI 테스트)
     └─ T3 문서·spec, PR → main
```

## Task List
- [ ] Task 1: 최근 60개 기록(`LiveHistory`)
- [ ] Task 2: Live 탭에 그래프 두 줄
### Checkpoint
- [ ] SC 1–6, CI, pty TUI 테스트
- [ ] Task 3: 문서·spec 반영, PR → `main`

## Risks and Mitigations
| Risk | Impact | Mitigation |
|---|---|---|
| 그래프와 게이지가 다른 퍼센트를 보임 | Med | 계산 한 곳, 같은 입력으로 같은 값 테스트 |
| 기존 Live 스냅샷이 크게 바뀜 | Med | 새 줄 외 변화 없음을 diff로 확인, 최소 크기 화면은 그대로 |
| 빈 기록을 0으로 그림(오해) | Low | 값이 없으면 더하지 않음, 기록 없음은 `—` |
| 터미널 폭에 따라 그래프 칸 계산이 깨짐(넘침·패닉) | Med | 좁은 폭·넓은 폭 스냅샷, 폭 0 근처 테스트 |

## Open Questions
- (없음)
