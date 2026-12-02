# Spec Delta: interop-latency — Windows 호출이 멈출 때 결과가 불완전함을 알리기

Status: implemented (2026-12-02, 0.3.0에 포함 예정) — 결과는 `SPEC-probe.md`·`SPEC-doctor.md`·`SPEC-cockpit.md`에 반영
Version: 0.3.0의 셋째 delta (V2 지도: `spec/capability-map.md` "V2 (0.3.0)")
Changes: `spec/SPEC-probe.md`, `spec/SPEC-doctor.md`, `spec/SPEC-cockpit.md`, README·가이드 (출시 후 반영)

## Objective
WSL에서 Windows를 부르는 호출(`cmd.exe`, `powershell.exe`)은 가끔 몇 초씩 멈춘다. 그러면 `vhdx-bloat`, `wslconfig-memory`, `page-cache`가 Unknown이 되고 **실제 경고가 가려져 `check`가 0으로 끝난다**(V1부터의 알려진 한계, `SPEC-doctor.md` Decisions "Checkpoint B"). 사용자와 스크립트가 "결과가 불완전하다"는 것과 "왜"(Windows가 느렸음)를 알게 한다.

사용자: `wsl-doctor check`를 사람이 보거나 스크립트(CI·cron)에서 종료 코드로 쓰는 사람, TUI 사용자.

## Current Behavior
- `check` 종료 코드: Warn이 하나라도 있으면 1, 아니면 0. Unknown은 무시(`Report::exit_code`). wsl-doctor 자체 실패는 2.
- 사람은 요약 줄의 "N unknown"으로만 알 수 있다. JSON에는 `summary.unknown`.
- probe는 Windows 호출의 걸린 시간을 남기지 않는다. 시간 초과는 `ProbeError::Timeout` → 해당 항목 `Unavailable("… timeout after 2s")`.
- 실측(2026-12-02, `scripts/interop_latency.py` 24회): `cmd.exe` 중앙값 63 ms(최대 79), `powershell.exe` 532 ms(최대 626), `wslpath` 1 ms. 멈춤은 2–10초(이전 측정: 140회 중 1회).
- `scripts/interop_latency.py`는 아직 `cmd.exe /v:on`(0.2의 `/d` 없음).

## New Behavior

### A. probe: Windows 호출 시간 기록
1. `static_snapshot`이 Windows 쪽 호출(`cmd.exe`, `powershell.exe`)마다 프로그램 이름, 걸린 시간(ms), 시간 초과 여부를 기록한다. 기록은 러너를 감싸서 하므로 **호출을 새로 하지 않는다**. `wslpath`는 Linux 쪽 실행이라 기록하지 않는다.
2. `StaticSnapshot`에 `interop: InteropCalls { calls: Vec<InteropCall> }`가 생긴다(Windows 호출을 안 했으면 빈 목록). JSON의 `snapshot`에도 `interop`가 추가된다(기존 키는 그대로 — 추가만).

### B. doctor: 새 점검 `interop-latency`
| outcome | Severity | 조건 |
|---|---|---|
| `timed-out` | Info | Windows 호출 중 하나라도 시간 초과 — 그래서 일부 결과가 Unknown |
| `slow` | Info | 시간 초과는 없지만 가장 느린 호출 ≥ 1.5초 |
| `ok` | Ok | 그 밖(모두 1.5초 미만) |
| `not-used` | Ok | Windows 호출이 없었음(WSL2 아님, interop 꺼짐) |

- evidence(`timed-out`·`slow`·`ok`에 항상): `slowest_program`, `slowest_ms`, `calls`, `timeouts`. `not-used`는 evidence 없음.
- Severity가 Info인 이유: 사용자가 고칠 문제가 아니라 **결과를 믿을 수 있는지에 대한 정보**다. 불완전함은 종료 코드(C)로 알린다.
- 문구: `timed-out` → 요약 "Windows가 응답하지 않아 일부 점검을 못 했습니다", 조치 "잠시 뒤 다시 실행하세요(`r`)". `slow` → 요약 "Windows 응답이 느립니다. 결과는 완전하지만 다음 실행에서 시간 초과가 날 수 있습니다"(조치 없음 — 할 일이 없어서; 구현 때 요약으로 옮김).
- 점검 순서: 맨 끝(`vhdx-bloat` 다음) — 다른 결과를 설명하는 점검.

### C. `check` 종료 코드: "결과 불완전"
3. Warn이 있으면 지금처럼 **1**. Warn이 없고 **Unknown이 하나라도 있으면 3**("확인하지 못한 것이 있음"). 둘 다 없으면 0. wsl-doctor 자체 실패는 2 그대로.
4. 요약 줄과 JSON은 그대로(`summary.unknown`이 이미 있음). 도움말(`--help`)과 README·가이드의 종료 코드 표에 3을 추가한다.

### D. TUI: 지연 표시
5. Doctor 탭 오른쪽 위 상태 "checked 14:02:31" 뒤에 가장 느린 Windows 호출 시간을 붙인다: `checked 14:02:31 · Windows 0.5s`. 시간 초과가 있었으면 `· Windows timed out`으로 바꾸고 강조색(Unknown과 같은 색). Windows 호출이 없었으면 붙이지 않는다.
6. 그 밖의 화면은 그대로(점검 목록에 `interop-latency` 줄이 하나 는다).

### E. 측정 스크립트
7. `scripts/interop_latency.py`가 probe와 같은 `cmd.exe /d /v:on /c …`를 쓴다.

## Success Criteria
1. 가짜 러너로: 시간 초과 1회 → `interop` 기록에 `timed_out: true`, 점검 `timed-out`(Info). 1.5초 바로 아래·정확히 → `ok`·`slow`. Windows 호출 0회 → `not-used`. 시간은 주입한 시계로 재서 테스트가 실제로 기다리지 않는다.
2. 기록 때문에 Windows 호출 횟수가 늘지 않는다(FakeRunner 호출 기록이 0.2와 같음). `wslpath`는 기록되지 않는다.
3. 종료 코드: Warn+Unknown → 1, Unknown만 → 3, Info·Ok만 → 0(`Report::exit_code` 단위 테스트, 바이너리 테스트로 2·3 확인).
4. JSON: `snapshot.interop`이 추가되고 다른 키·값 모양은 그대로(기존 JSON 스냅샷에서 추가 외 변화 없음).
5. TUI 스냅샷: Doctor 탭 상태에 `· Windows 0.5s`, 시간 초과일 때 `· Windows timed out`(영·한), Windows 호출 없음이면 없음.
6. 영·한 문구, 카탈로그 완전성, `assert_declared`.
7. 이 PC: `check`에 `interop-latency`가 나오고(보통 `ok`, `slowest_ms` 수백), 종료 코드는 지금처럼 1(vhdx 경고). 멈춤을 일부러 만들지 않는다.
8. 테스트·clippy·fmt·CI 통과.

## Boundaries
- **Always:** 측정은 이미 하는 호출로만, 점검은 스냅샷의 순수 함수.
- **Ask first:** 종료 코드 규칙을 위와 다르게 바꾸기, 새 의존성.
- **Never:** 재시도로 멈춤을 숨기기(0.1 Decision: 재시도 없음 유지), Windows 쪽 프로세스를 죽이기, 일부러 interop을 멈추게 하는 실험.

## Out of Scope (Deferred)
- 시간 초과 시 자동 재시도 — 0.1에서 하지 않기로 결정(멈춤이 몇 초씩 이어져 재시도가 실행 시간만 늘림)
- 호출 시간 이력·통계 — 결과 이력 기능과 함께
- 타임아웃 값 설정 — 실측을 더 모은 뒤

## Decisions (2026-12-02)
- 종료 코드 3은 **기본** 동작이다(옵션 없음): Warn이 없고 Unknown이 있으면 3. 0.3.0 CHANGELOG에 동작 변경으로 적는다.
- `interop-latency`의 `timed-out`·`slow`는 **Info**. 불완전함은 종료 코드 3이 알린다.

## Open Questions
- (없음)

## 결과 (2026-12-02)
| SC | 확인 |
|---|---|
| 1 | probe `windows_calls_are_timed_without_adding_any`(호출이 700 ms를 쓰는 테스트 러너), `a_windows_call_that_times_out_is_recorded_as_such`, doctor 경계 1499·1500·1501 ms, `not-used` |
| 2 | 같은 테스트의 FakeRunner 호출 수, `wslpath`·`git` 미기록, 시작 못 한 프로그램 미기록 |
| 3 | `Report::exit_code` 단위 테스트, 바이너리 `tests/exit_code.rs`(PATH 비움 → WARN 있으면 1, 없으면 3), `check --help` |
| 4 | JSON 스냅샷 둘은 `interop` 추가만 |
| 5 | cockpit 스냅샷 `the_status_shows_the_windows_delay`(영·한 5가지), `a_narrow_screen_keeps_the_tabs_and_the_timeout`, 색 테스트 |
| 6 | 카탈로그 완전성, `assert_declared`, 렌더 스냅샷 `interop_latency_lines_in_both_languages` |
| 7 | 이 PC: `interop-latency` ok(powershell.exe 0.5–0.7s), 종료 코드 1(vhdx). PATH를 비우면 3 |
| 8 | 테스트·pty·clippy·fmt·CI(PR #6) |

- 계획에서 바뀐 것: TUI는 `DoctorDone`에 요약을 따로 싣지 않고 보고서의 `interop-latency` 결과를 읽는다. 측정 스크립트는 PowerShell 조회도 probe와 달라 함께 맞췄다.
