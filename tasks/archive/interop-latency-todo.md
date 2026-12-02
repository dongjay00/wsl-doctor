# interop-latency 할 일

Source spec: spec/SPEC-interop-latency.md · Plan: tasks/plan.md · 브랜치 `v0.3-interop-latency`

## Task 1: probe가 Windows 호출 시간을 기록 (spec A, SC 1–2, 4)
- [x] `static_snapshot`이 `cmd.exe`·`powershell.exe` 호출마다 프로그램·ms·시간 초과를 `StaticSnapshot.interop`에 기록(`wslpath` 제외)
- [x] 호출 횟수·순서가 그대로(FakeRunner 기록 비교), 시간은 주입(실제 대기 없음)
- [x] JSON `snapshot.interop` 추가, 기존 키 변화 없음

**Files:** `crates/probe/src/{snapshot.rs,sys.rs,lib.rs,testing.rs}`, doctor JSON 스냅샷

- `System`에 `clock`(실제: 시작 뒤 경과, 가짜: 0)과 `interop_log` 추가 — `System`의 `Box`가 `'static`이라 러너를 잠깐 감쌀 수 없어서. 기록은 모든 Windows 호출이 지나가는 `windows::run_ok`에서 `.exe` 프로그램만. `static_snapshot`은 시작 때 비우고 끝 필드에서 꺼냄
- `StaticSnapshot.interop: InteropCalls`. 다른 크레이트의 구조체 리터럴 4곳에 `interop: Default::default()`. JSON 스냅샷 두 개는 `interop` 키만 추가(줄 단위 확인)
- 처음 쓴 테스트의 약점 둘을 변이가 드러냄: (1) 가짜 시계가 "읽을 때마다" 흘러 읽는 순서를 못 가림 → 호출이 시간을 쓰는 테스트 러너(`Slow`)로, (2) 끝에서도 비우므로 "두 번째 스냅샷" 테스트가 시작 때 비우기를 못 가림 → 스냅샷 전에 같은 `System`으로 `windows_profile`을 부른 경우로. 변이 4개 모두 잡힘
- 이 PC: `cmd.exe` 107 ms, `powershell.exe` 544 ms

## Task 2: 새 점검 `interop-latency` (spec B, SC 1, 6)
- [x] `timed-out`(Info) / `slow`(Info, ≥ 1.5초) / `ok` / `not-used`, evidence 4개
- [x] 경계 1.5초 바로 아래·정확히, 영·한 문구, `all_checks()` 끝에 등록

**Files:** `crates/doctor/src/checks/{interop_latency.rs,mod.rs}`, `crates/doctor/src/render/catalog.rs`, `crates/doctor/src/lib.rs`

- `InteropLatency`(가장 느린 호출: 같은 시간이면 앞의 것), 근거 값 종류 `Millis`(`0.5s`)·`Count` 추가(JSON은 숫자 그대로). `all_checks()` 맨 끝
- "모든 점검이 Warn" 테스트 데이터에 시간 초과 호출을 넣고, 이 점검은 Info `timed-out`인지 따로 확인(설계상 Warn이 아님)
- 기존 스냅샷 변화 없음, 렌더 스냅샷 `interop_latency_lines_in_both_languages`(4 outcome × 영·한) 추가 — 처음 영어 근거 문구("… 0.5s of 2 calls")가 어색해 "slowest of 2 calls: …"로 고침
- 변이 5개 잡힘(1501 ms, 엄격 비교, 시간 초과 무시, 가장 빠른 것을 고름, Warn으로)
- 이 PC: `ok`, powershell.exe 0.5–0.7s, 요약 "1 warning, 0 info, 0 unknown, 6 ok"

## Task 3: `check` 종료 코드 3 (spec C, SC 3)
- [x] `Report::exit_code`: Warn 1, Unknown만 3, 그 밖 0
- [x] 도움말에 종료 코드, 바이너리 테스트

**Files:** `crates/doctor/src/report.rs`, `crates/wsl-doctor/src/main.rs`, `crates/wsl-doctor/tests/`

- `Report::exit_code`: Warn 1 → Unknown 3 → 0. `check --help` 끝에 종료 코드 0·1·2·3. doctor의 "WSL2 아님" 테스트는 0 → 3(의도된 변경), 실제 시스템 테스트(ignored)는 0·1·3 허용
- 바이너리 테스트 `tests/exit_code.rs`: `PATH`를 비우면 `git`이 없어 어느 기계에서나 Unknown이 생김 → 출력에 WARN이 있으면 1, 없으면 3(출력과 코드의 관계로 확인, 기계 상태에 기대지 않음). 이 PC에서는 3
- 그 과정에서 발견: 시작조차 못 한 Windows 프로그램(PATH에 없음)이 "0.0s에 제때 응답"으로 기록됨 → probe가 Spawn 오류는 기록하지 않음(테스트 추가), `not-used` 문구에 "Windows 프로그램을 찾지 못함" 추가
- 변이 3개 잡힘(Unknown 무시, Unknown이 Warn보다 앞섬, Spawn 오류 기록)

## Task 4: TUI 상태 줄에 Windows 지연 (spec D, SC 5)
- [x] ~~`DoctorDone`에 요약~~ → 보고서의 `interop-latency` 결과에서 바로 읽음(아래)
- [x] `checked 14:02:31 · Windows 0.5s`, 시간 초과면 `· Windows timed out`(강조), 호출 없으면 없음 — 영·한 스냅샷

**Files:** `crates/cockpit/src/{app.rs,runtime.rs,text.rs,view/chrome.rs}`

- 계획 변경: `DoctorDone`에 요약을 따로 싣지 않고, 상태 줄이 보고서의 `interop-latency` 결과(outcome, `slowest_ms`)를 읽음 — 같은 정보를 두 번 들고 다니지 않고 진단 스레드도 안 바뀜
- `checked 14:02:31 · Windows 0.5s` / `· Windows timed out`(Unknown과 같은 색, 테스트로 확인) / 호출 없음이면 없음. 처음 구현은 최소 크기(60열)에서 탭 이름을 덮어썼음("[2 Doct…") → 자리가 없으면 시간 초과만, 지연은 생략하는 짧은 형태로(스냅샷 `a_narrow_screen_keeps_the_tabs_and_the_timeout`)
- 기존 스냅샷 변화 없음(고정 보고서에 이 결과가 없으므로), 새 스냅샷 둘. 변이 5개 잡힘. pty TUI 테스트 통과

## Task 5: 측정 스크립트 (spec E)
- [x] `scripts/interop_latency.py`가 `cmd.exe /d /v:on /c …`
- 스크립트의 PowerShell 조회도 probe와 달랐음(UTF-8 설정·`BasePath` 없음) → 둘 다 probe와 같게, probe 테스트(`the_latency_script_runs_the_same_windows_commands`)가 두 명령이 스크립트에 그대로 있는지 확인. 실행 8회: cmd.exe 77 ms, powershell.exe 543 ms

### Checkpoint
- [x] SC 1–8, CI 초록(PR #6), 이 PC에서 `check`(영·한·JSON)

## Task 6: 문서·spec, PR
- [x] CHANGELOG `[Unreleased]`(새 점검, 종료 코드 3, JSON `interop`), README·가이드 종료 코드 표·점검 표·알려진 한계
- [x] `SPEC-probe.md`·`SPEC-doctor.md`·`SPEC-cockpit.md`, `SPEC-interop-latency.md` Status: implemented
- [ ] PR → CI → `main`
