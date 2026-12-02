# Implementation Plan: interop-latency (0.3.0의 셋째 delta)

Source spec: spec/SPEC-interop-latency.md

## Overview
Windows 호출이 멈춰 결과가 불완전해지는 것을 알린다. 아래(probe 기록)부터 위(점검 → 종료 코드 → TUI)로: T1 probe가 Windows 호출 시간을 기록 → T2 새 점검 `interop-latency` → T3 `check` 종료 코드 3 → T4 TUI 상태 줄 → T5 측정 스크립트 `/d` → T6 문서·머지. 브랜치 `v0.3-interop-latency`.

이전 계획: `tasks/archive/swap-check-{plan,todo}.md`.

## Architecture Decisions
- **기록은 러너를 감싸서.** `static_snapshot` 안에서 `System.runner`를 기록용 러너로 감싸 `cmd.exe`·`powershell.exe` 호출의 프로그램·걸린 시간·시간 초과를 모은다. probe의 개별 함수(`windows_profile`, `vhdx`)는 바뀌지 않고, 호출 횟수도 그대로다.
- **시간은 주입한다.** 실제 기다림 없이 테스트하도록 시간을 재는 함수를 주입한다(실제: `Instant`, 테스트: 가짜 러너가 지연을 흉내 내는 가짜 시계). 구체적인 모양은 T1에서 기존 `System`/`FakeRunner` 구조에 맞춰 정한다.
- **`StaticSnapshot.interop`은 추가만.** JSON의 `snapshot`에 `interop` 키가 생기고 기존 키는 그대로. JSON 스냅샷 diff는 추가 외 변화가 없는지 줄 단위로 읽는다.
- **점검은 마지막 줄에.** 다른 결과를 설명하는 점검이라 `all_checks()` 끝(`vhdx-bloat` 다음).
- **종료 코드는 `Report` 한 곳.** `Report::exit_code`: Warn → 1, Unknown(Warn 없음) → 3, 그 밖 0. 바이너리의 실패 2는 그대로.
- **TUI는 `DoctorDone`에 요약을 싣는다.** 진단 스레드가 스냅샷의 `interop`에서 "가장 느린 시간 / 시간 초과 여부"를 뽑아 `DoctorDone`에 넣고, 상태 줄이 그린다(점검 결과를 다시 해석하지 않는다).
- **메모리·안전 제약 그대로.** 일부러 interop을 멈추게 하지 않는다, 모든 실행에 timeout.

## Dependency Graph
```
T1 probe 기록 (InteropCalls, JSON에 추가)
 ├─ T2 점검 interop-latency (doctor)
 │   └─ T3 종료 코드 3 (doctor Report, 바이너리 도움말)
 └─ T4 TUI 상태 줄 (cockpit, DoctorDone)
T5 측정 스크립트 /d (독립)
   (Checkpoint: SC 1–8, CI)
T6 문서·spec, PR → main
```

## Task List
- [x] Task 1: probe가 Windows 호출 시간을 기록
- [x] Task 2: 새 점검 `interop-latency`
- [x] Task 3: `check` 종료 코드 3
- [ ] Task 4: TUI 상태 줄에 Windows 지연
- [ ] Task 5: 측정 스크립트를 probe와 같은 명령으로
### Checkpoint
- [ ] SC 1–8, CI, 이 PC에서 `check`
- [ ] Task 6: 문서·spec 반영, PR → `main`

## Risks and Mitigations
| Risk | Impact | Mitigation |
|---|---|---|
| 기록 때문에 호출이 늘거나 순서가 바뀜 | High | FakeRunner 호출 기록을 0.2와 비교하는 테스트(SC 2) |
| 시간 재기가 테스트를 느리게/불안정하게 함 | Med | 시간 주입, 실제 대기 없음 |
| JSON 계약 변경 | Med | 추가만, 기존 스냅샷 diff 확인, CHANGELOG |
| 종료 코드 3이 스크립트를 깨뜨림 | Med | 사용자 결정(기본 3), CHANGELOG·도움말·문서에 명시 |
| 멈춤을 재현하고 싶어짐 | High | 금지 — 가짜 러너로만 |

## Open Questions
- (없음)
