# Spec Delta: swap-check — 새 점검 `swap-usage`

Status: implemented (2026-12-02, 0.3.0에 포함 예정) — 결과는 `SPEC-doctor.md`(점검 표)에 반영
Version: 0.3.0의 둘째 delta (V2 지도: `spec/capability-map.md` "V2 (0.3.0)")
Changes: `spec/SPEC-doctor.md` (점검 목록·카탈로그), `spec/SPEC-cockpit.md` (Doctor 탭 스냅샷), README·가이드 (출시 후 반영)

## Objective
WSL이 메모리가 모자라 스왑을 쓰고 있으면 느려진다. 지금은 Live 탭에서 스왑 게이지를 봐야만 알 수 있다. `check`(그리고 Doctor 탭)가 이를 판정하고, 무엇을 하면 되는지 알려 준다. **읽기 전용 점검이고 자동 수정은 없다**(`SPEC-doctor.md` Deferred의 "스왑 사용량 점검 — V2 후보"를 구현).

사용자: WSL2 사용자. `wsl-doctor check`, Doctor 탭.

## Current Behavior
- probe의 `MemInfo`가 이미 `swap_total`, `swap_free`(`/proc/meminfo`)를 읽는다. doctor에는 스왑을 보는 점검이 없다.
- 관찰: probe 작성 때 이 PC에서 스왑 8 GiB 중 5.6 GiB 사용(2026-11-27). 2026-12-02 지금은 0 사용, MemAvailable 7.3 GiB / 11.7 GiB.

## New Behavior

### 판정 (doctor `checks/swap_usage.rs`, id `swap-usage`)
스왑에 무언가 있다는 것만으로는 문제가 아니다 — 압박이 지나간 뒤에도 Linux는 쓰지 않는 페이지를 스왑에 둔다. **스왑을 꽤 쓰고 있고, 지금 쓸 수 있는 메모리도 적을 때**가 느려지는 상태다.

| outcome | Severity | 조건 | fix |
|---|---|---|---|
| `memory-pressure` | Warn | 스왑 사용 ≥ 스왑 전체의 25% **그리고** ≥ 512 MiB, **그리고** MemAvailable < MemTotal의 10% | 없음(조치 문구) |
| `swap-in-use` | Info | 스왑 사용 ≥ 25% 그리고 ≥ 512 MiB, MemAvailable은 10% 이상 | 없음 |
| `ok` | Ok | 그 밖(스왑 없음 포함) | — |
| `unknown` | Unknown | `memory` 를 읽을 수 없음(probe 사유 그대로) | — |

- 비율 비교는 정수로(`page-cache`와 같이 경계에서 부동소수점 반올림 없음). 경계는 "이상(≥)"·"미만(<)" 그대로.
- 스왑 사용 = `swap_total − swap_free`(포화 뺄셈).
- **evidence**(모든 outcome에 항상): `swap_used`, `swap_total`, `swap_percent`, `memory_available`, `memory_total`. 스왑이 0이면 `swap_percent`는 0.
- 조치 문구(영·한, 카탈로그):
  - `memory-pressure`: WSL 메모리가 모자라 스왑을 쓰는 중 → 메모리를 많이 쓰는 프로그램을 닫거나(TUI Live 탭 Top 10), `.wslconfig`의 `[wsl2] memory`를 늘리고 Windows에서 `wsl --shutdown`. 
  - `swap-in-use`: 전에 메모리가 모자랐던 흔적. 지금은 여유가 있으니 문제 아님, 느려지면 위와 같이.
  - `ok`: 스왑 상태 정상. 근거 줄에 사용량/전체를 보여 주므로 스왑이 없으면 `0.0 GiB / 0.0 GiB`로 드러난다(구현 때 별도 문구 대신 이렇게 정함).
- 점검 순서: `all_checks()`에서 `page-cache` 다음(메모리 점검끼리). 출력 정렬(Warn→Info→Unknown→Ok)은 그대로.

### probe
- 바꾸지 않는다(`MemInfo`에 필요한 값이 다 있다). V2 지도의 "probe"는 확인 결과 변경 없음.

### 다른 곳에 미치는 것
- `check` 출력에 줄이 하나 는다. 이 점검이 Warn이면 `check`의 종료 코드가 1이 될 수 있다(0.3.0 minor 변경으로 CHANGELOG에 적는다).
- JSON: `findings`에 항목 하나 추가(기존 항목 모양은 그대로).
- Doctor 탭: 목록이 6줄. 기존 cockpit 스냅샷 중 Doctor 탭 것은 바뀐다(새 줄만).

## Success Criteria
1. 경계 테스트: 스왑 25% 바로 아래·정확히·위, 512 MiB 바로 아래·정확히, MemAvailable 10% 바로 아래·정확히 — 각각 기대한 outcome.
2. 스왑 0(전체 0)이면 `ok`, `swap_percent` 0, 패닉 없음. `swap_free > swap_total`인 이상한 입력도 패닉 없이 `ok`.
3. `memory` Unavailable이면 `unknown`과 그 사유.
4. 모든 outcome이 `Check::outcomes`에 선언된 evidence만 쓰고(`assert_declared`), 카탈로그에 영·한 문구가 모두 있다(기존 카탈로그 완전성 테스트 통과).
5. 다른 다섯 점검의 판정·evidence·JSON 모양은 그대로(기존 스냅샷에서 새 항목 외 변화 없음).
6. 이 PC에서 `wsl-doctor check`가 `swap-usage`를 보여 준다(지금은 `ok`일 것). 압박 상태는 실제로 만들지 않는다(메모리를 채우는 실험 금지 — 메모리 제약).
7. 테스트·clippy·fmt·CI 통과.

## Boundaries
- **Always:** 점검은 스냅샷의 순수 함수, 시스템을 건드리지 않음. 새 문구는 영·한 둘 다.
- **Ask first:** 기준값을 위 제안과 다르게 바꾸기, 자동 수정 추가.
- **Never:** 스왑을 끄거나(`swapoff`) 비우는 명령을 실행하거나 제안 문구에 넣지 않는다(시스템 상태 변경·데이터 위험). 메모리 압박을 일부러 만드는 실험.

## Out of Scope (Deferred)
- 자동 수정(예: `.wslconfig`의 `swap` 값 바꾸기) — 스왑 크기는 증상의 원인이 아님
- 스왑 사용 추이(시간에 따른 변화) — `live-graphs`/결과 이력과 함께
- `/proc/swaps`의 장치별 정보, `swappiness` 점검 — 이득 작음
- Windows 쪽 메모리(vmmem) 대조 — 관리자 권한

## Decisions (2026-12-02)
- 기준값은 제안대로: 스왑 사용 25% 이상 + 512 MiB 이상, MemAvailable 10% 미만이면 Warn(`memory-pressure`).
- 지금은 여유가 있는 예전 압박의 흔적은 Info(`swap-in-use`)로 알린다(종료 코드 영향 없음).

## Open Questions
- (없음)

## 결과 (2026-12-02)
| SC | 확인 |
|---|---|
| 1 | `checks/swap_usage.rs` 경계 테스트(25%·512 MiB·10%의 바로 아래·정확히·위) |
| 2 | `no_swap_or_odd_counts_are_ok`(스왑 0, free > total, 메모리 0) |
| 3 | `unreadable_memory_is_unknown_with_the_reason` |
| 4 | `assert_declared`, 카탈로그 완전성·플레이스홀더 테스트, 렌더 스냅샷 `swap_usage_lines_in_both_languages` |
| 5 | 기존 스냅샷 변화 없음(모두 손으로 만든 보고서), 다른 점검 테스트 그대로 |
| 6 | 이 PC에서 `check` 영·한·JSON: `swap-usage` ok, 스왑 0.0 / 8.0 GiB |
| 7 | 테스트·clippy·fmt, CI(PR) |

- 변이 7개 잡힘(`tasks/archive/swap-check-todo.md` Task 1). cockpit은 바꿀 것이 없었다(`report()` 고정 보고서, 점검은 카탈로그로 그려짐).
