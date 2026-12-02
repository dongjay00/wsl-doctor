# live-graphs 할 일

Source spec: spec/SPEC-live-graphs.md · Plan: tasks/plan.md · 브랜치 `v0.3-live-graphs`

## Task 1: 최근 60개 기록 (spec A, SC 1, 5)
- [ ] `App.history: LiveHistory { memory, cpu }`, `Event::Live`마다 더하고 60개를 넘으면 오래된 것부터 버림
- [ ] 메모리 사용률은 게이지와 같은 계산(한 곳), CPU는 값이 있을 때만, Unavailable은 더하지 않음
- [ ] 수집 경로·tick 그대로(기존 테스트)

**Files:** `crates/cockpit/src/{app.rs,live.rs}`, `crates/cockpit/src/view/live.rs`(계산 옮길 때)

## Task 2: Live 탭에 그래프 두 줄 (spec B, SC 2–4, 6)
- [ ] `Memory 1 min ▂▃… now 38% peak 52%`, `CPU 1 min …` — 눈금 0–100, 칸보다 길면 최근 것, 짧으면 왼쪽 빈칸, 기록 없음 `—`
- [ ] 영·한 문구
- [ ] 높이가 모자라면 숨김(경계 바로 아래·정확히), 최소 크기 화면은 0.2.0과 같음
- [ ] 스냅샷: 가득 참, 몇 개뿐, CPU 없음 / 기존 스냅샷은 새 줄만

**Files:** `crates/cockpit/src/{view/live.rs,text.rs}`, 스냅샷

### Checkpoint
- [ ] SC 1–6, CI 초록, pty TUI 테스트

## Task 3: 문서·spec, PR
- [ ] CHANGELOG `[Unreleased]`, README·가이드(영·한) Live 탭 설명
- [ ] `SPEC-cockpit.md`(Live 탭, Deferred에서 제거), `SPEC-live-graphs.md` Status: implemented
- [ ] PR → CI → `main`
