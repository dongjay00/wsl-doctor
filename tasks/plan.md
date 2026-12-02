# Implementation Plan: swap-check (0.3.0의 둘째 delta)

Source spec: spec/SPEC-swap-check.md

## Overview
새 읽기 전용 점검 `swap-usage`를 doctor에 더한다. 판정과 문구(T1) → 점검 목록에 등록하고 바뀌는 스냅샷 정리(T2) → 문서·머지(T3). probe는 바꾸지 않는다(`MemInfo`에 `swap_total`·`swap_free`·`available`·`total`이 이미 있음). 브랜치 `v0.3-swap-check`.

이전 계획: `tasks/archive/hardening-2-{plan,todo}.md`.

## Architecture Decisions
- **기존 점검과 같은 모양.** `checks/swap_usage.rs`에 `SwapUsage: Check`(순수 함수), outcomes·evidence 선언, `render/catalog.rs`에 영·한 문구. `page-cache`처럼 비율은 정수 비교(`u128`).
- **등록은 따로.** T1은 점검을 만들고 직접 테스트만 한다. `all_checks()`에 넣으면 doctor·cockpit 스냅샷과 고정된 목록(`cockpit/src/testing.rs` `SHOWN`)이 바뀌므로 T2에서 한꺼번에, 새 줄 말고는 바뀌지 않음을 확인하며.
- **위치는 `page-cache` 다음**(메모리 점검끼리). 출력 정렬은 Severity 순 그대로.

## Dependency Graph
```
T1 판정 + 문구 (doctor)
 └─ T2 all_checks 등록, 스냅샷·고정 목록 갱신 (doctor, cockpit, remedy 테스트)
     (Checkpoint: SC 1–7, 이 PC에서 check)
     └─ T3 문서·spec 반영, PR → main
```

## Task List
- [ ] Task 1: `swap-usage` 판정과 문구
- [ ] Task 2: 점검 목록에 등록, 스냅샷 갱신
### Checkpoint
- [ ] SC 1–7, CI, 이 PC에서 `check`에 `swap-usage`가 보임
- [ ] Task 3: 문서·spec 반영, PR → `main`

## Risks and Mitigations
| Risk | Impact | Mitigation |
|---|---|---|
| 경계 계산 실수(퍼센트·바이트) | Med | 경계마다 바로 아래·정확히·위 테스트, 정수 비교 |
| 스냅샷 갱신에 다른 점검의 변화가 섞임 | Med | 스냅샷 diff를 줄 단위로 읽고 새 줄 외 변화 없음을 확인(SC 5) |
| 이 점검 때문에 `check` 종료 코드가 바뀜 | Low | 의도된 변경, CHANGELOG에 기록 |
| 압박 상태를 실제로 만들고 싶어짐 | High | 금지(메모리 제약) — 판정은 fixture로만 |

## Open Questions
- (없음)
