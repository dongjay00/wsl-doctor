# live-graphs 할 일

Source spec: spec/SPEC-live-graphs.md · Plan: tasks/plan.md · 브랜치 `v0.3-live-graphs`

## Task 1: 최근 60개 기록 (spec A, SC 1, 5)
- [x] `App.history: LiveHistory { memory, cpu }`, `Event::Live`마다 더하고 60개를 넘으면 오래된 것부터 버림
- [x] 메모리 사용률은 게이지와 같은 계산(한 곳), CPU는 값이 있을 때만, Unavailable은 더하지 않음
- [x] 수집 경로·tick 그대로(기존 테스트)

**Files:** `crates/cockpit/src/{app.rs,live.rs}`, `crates/cockpit/src/view/live.rs`(계산 옮길 때)

- `live::LiveHistory`(`Vec<u8>` 둘, 최대 60), `App.history`, `update`의 `Event::Live`에서 더함
- `live::percent`: 게이지 라벨 `{:.0}%`는 반올림이 "짝수 쪽"(12.5 → 12)이라 `round()`(→ 13)를 쓰면 기존 스냅샷이 바뀜 → `round_ties_even`으로 같게 하고 게이지 라벨도 이 함수를 씀(스냅샷 변화 없음, 반올림 변이는 게이지 스냅샷까지 6개 실패)
- 변이 5개 잡힘(하나 차이, 새 것을 버림, 반올림 방식, 없는 CPU를 0으로, `update`에서 안 더함)

## Task 2: Live 탭에 그래프 두 줄 (spec B, SC 2–4, 6)
- [x] `Memory 1 min ▂▃… now 38% peak 52%`, `CPU 1 min …` — 눈금 0–100, 칸보다 길면 최근 것, 짧으면 왼쪽 빈칸, 기록 없음 `—`
- [x] 영·한 문구
- [x] 높이가 모자라면 숨김(경계 바로 아래·정확히), 최소 크기 화면은 0.2.0과 같음
- [x] 스냅샷: 가득 참, 몇 개뿐, CPU 없음 / 기존 스냅샷은 새 줄만

**Files:** `crates/cockpit/src/{view/live.rs,text.rs}`, 스냅샷

- 게이지 아래 `Memory 1 min`·`CPU 1 min` 두 줄(+빈 줄): `Sparkline` 눈금 0–100, 최신 값을 앞에 두고 오른쪽에서 왼쪽으로 그려 최신이 오른쪽 끝, 기록이 짧으면 왼쪽 빈칸, 없으면 `—`, `now N%  peak N%`(영·한)
- 한 줄 그래프에서 낮은 값(쉬는 CPU 5–12%)이 빈칸으로 보여 "기록 없음"과 구별이 안 됨 → 막대 집합의 빈 단계를 `▁`로(값 없는 칸은 그대로 빈칸). 테스트 추가
- 본문 높이 ≥ 14(게이지 5 + 빈 줄 + 그래프 3 + 프로세스 5)일 때만 — 최소 크기는 그대로. 경계: 터미널 17행 숨김, 18행 보임
- 테스트 도우미 `app_with`도 `update`처럼 그 tick을 기록에 넣음 → 기존 Live 스냅샷 셋은 그래프 줄이 끼고 아래 빈 줄이 밀려난 것뿐(diff 확인)
- 변이 5개 잡힘(경계, 방향, 눈금, 낮은 값 빈칸, 뒤집기 빼기). 실제 TUI(pty)에서 `Memory 1 min ▃ now 38%`, 첫 tick CPU `—` 확인

### Checkpoint
- [x] SC 1–6, CI 초록(PR #7), pty TUI 테스트

## Task 3: 문서·spec, PR
- [x] CHANGELOG `[Unreleased]`, README·가이드(영·한) Live 탭 설명
- [x] `SPEC-cockpit.md`(Live 탭, Deferred에서 제거), `SPEC-live-graphs.md` Status: implemented
- [x] PR → CI → `main` (PR #7)
