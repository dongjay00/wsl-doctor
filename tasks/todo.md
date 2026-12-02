# interop-latency 할 일

Source spec: spec/SPEC-interop-latency.md · Plan: tasks/plan.md · 브랜치 `v0.3-interop-latency`

## Task 1: probe가 Windows 호출 시간을 기록 (spec A, SC 1–2, 4)
- [ ] `static_snapshot`이 `cmd.exe`·`powershell.exe` 호출마다 프로그램·ms·시간 초과를 `StaticSnapshot.interop`에 기록(`wslpath` 제외)
- [ ] 호출 횟수·순서가 그대로(FakeRunner 기록 비교), 시간은 주입(실제 대기 없음)
- [ ] JSON `snapshot.interop` 추가, 기존 키 변화 없음

**Files:** `crates/probe/src/{snapshot.rs,sys.rs,lib.rs,testing.rs}`, doctor JSON 스냅샷

## Task 2: 새 점검 `interop-latency` (spec B, SC 1, 6)
- [ ] `timed-out`(Info) / `slow`(Info, ≥ 1.5초) / `ok` / `not-used`, evidence 4개
- [ ] 경계 1.5초 바로 아래·정확히, 영·한 문구, `all_checks()` 끝에 등록

**Files:** `crates/doctor/src/checks/{interop_latency.rs,mod.rs}`, `crates/doctor/src/render/catalog.rs`, `crates/doctor/src/lib.rs`

## Task 3: `check` 종료 코드 3 (spec C, SC 3)
- [ ] `Report::exit_code`: Warn 1, Unknown만 3, 그 밖 0
- [ ] 도움말에 종료 코드, 바이너리 테스트

**Files:** `crates/doctor/src/report.rs`, `crates/wsl-doctor/src/main.rs`, `crates/wsl-doctor/tests/`

## Task 4: TUI 상태 줄에 Windows 지연 (spec D, SC 5)
- [ ] `DoctorDone`에 가장 느린 Windows 호출 시간·시간 초과 여부
- [ ] `checked 14:02:31 · Windows 0.5s`, 시간 초과면 `· Windows timed out`(강조), 호출 없으면 없음 — 영·한 스냅샷

**Files:** `crates/cockpit/src/{app.rs,runtime.rs,text.rs,view/chrome.rs}`

## Task 5: 측정 스크립트 (spec E)
- [ ] `scripts/interop_latency.py`가 `cmd.exe /d /v:on /c …`

### Checkpoint
- [ ] SC 1–8, CI 초록, 이 PC에서 `check`(영·한·JSON)

## Task 6: 문서·spec, PR
- [ ] CHANGELOG `[Unreleased]`(새 점검, 종료 코드 3, JSON `interop`), README·가이드 종료 코드 표·점검 표·알려진 한계
- [ ] `SPEC-probe.md`·`SPEC-doctor.md`·`SPEC-cockpit.md`, `SPEC-interop-latency.md` Status: implemented
- [ ] PR → CI → `main`
