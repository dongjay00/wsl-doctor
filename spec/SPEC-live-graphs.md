# Spec Delta: live-graphs — Live 탭에 메모리·CPU의 최근 흐름

Status: implemented (2026-12-02, 0.3.0에 포함 예정) — 결과는 `SPEC-cockpit.md`(Live 탭)에 반영
Version: 0.3.0의 넷째(마지막) delta (V2 지도: `spec/capability-map.md` "V2 (0.3.0)")
Changes: `spec/SPEC-cockpit.md` (Live 탭), README·가이드 (출시 후 반영)

## Objective
Live 탭은 지금 값만 보여 준다. 메모리가 서서히 차는지, CPU가 튀었다 내려왔는지는 화면을 계속 보고 있어야 안다. 최근 1분의 흐름을 작은 그래프(스파크라인)로 보여 준다. `SPEC-cockpit.md` Deferred의 "메모리·CPU 시간 그래프(히스토리)"를 구현한다.

사용자: TUI(`wsl-doctor`)를 띄워 두고 보는 사람.

## Current Behavior
- Live 데이터는 1초마다 `Event::Live`로 와서 `app.live`를 **덮어쓴다**. 지난 값은 남지 않는다.
- Live 탭: 게이지 5줄(Memory, Cache, Swap, CPU, Disk) → 빈 줄 → 메모리 Top 10 프로세스.
- 최소 크기 60×16에서 본문 안쪽 높이는 약 12줄(게이지 5 + 빈 줄 1 + 프로세스 6).
- CPU 사용률은 첫 tick에는 없다(`—`, 비교할 이전 표본이 없음).

## New Behavior

### A. 기록 (cockpit `app.rs`, 순수)
1. `App`이 최근 **60개**(1초 간격이니 약 1분)의 메모리 사용률과 CPU 사용률을 들고 있다(`LiveHistory`). `Event::Live`를 받을 때마다 하나씩 더하고, 60개를 넘으면 가장 오래된 것을 버린다.
   - 메모리 사용률 = (total − available) / total, 게이지와 같은 정의. 정수 퍼센트(0–100).
   - CPU 사용률: 그 tick에 값이 있을 때만(첫 tick·Unavailable이면 더하지 않음 — 빈 값을 0으로 그리지 않는다). 메모리도 Unavailable이면 더하지 않는다.
2. 기록은 메모리에만 있다(TUI가 떠 있는 동안). 파일에 쓰지 않는다. 새 의존성 없음.

### B. 그리기 (cockpit `view/live.rs`)
3. 게이지 아래 빈 줄 다음에 두 줄을 더한다:
   ```
   Memory 1 min  ▂▂▃▃▄▄▅▅▆▆▇▇█▇▆   now 38%  peak 52%
   CPU 1 min     ▁▁▁▇▁▁▂▁▁▁▁▃▁▁▁   now 12%  peak 71%
   ```
   - ratatui 기본 `Sparkline`(이미 쓰는 ratatui 0.30, 새 의존성 없음), 세로 눈금은 **0–100% 고정**(값이 작을 때 크게 튀어 보이지 않게).
   - 그래프 칸이 기록보다 좁으면 최근 것부터 칸만큼, 넓으면 왼쪽을 비운다.
   - 오른쪽 숫자: 지금 값과 기록 중 최댓값. 기록이 없으면(첫 tick의 CPU 등) 그래프 대신 `—`.
   - 라벨·숫자는 영·한(`메모리 1분`, `CPU 1분`, `지금`, `최고`).
4. **작은 터미널:** 본문 안쪽 높이가 그래프를 넣고도 프로세스를 3개 이상 보여 줄 만큼(그래프 2줄 + 빈 줄 1)이 안 되면 그래프를 숨긴다 — 최소 크기에서는 지금과 같은 화면.
5. Doctor 탭·다른 줄은 그대로.

## Success Criteria
1. 기록: 60개까지 쌓이고 61번째에 가장 오래된 것이 빠진다. 첫 tick CPU·Unavailable 값은 더해지지 않는다. 퍼센트 계산은 게이지와 같은 값(같은 함수를 쓰거나 같은 테스트 입력에서 같은 결과).
2. 스냅샷(영·한, 80×24): 기록이 가득 찬 화면, 기록이 몇 개뿐인 화면(왼쪽 빈칸), CPU 기록 없음(`—`).
3. 최소 크기(60×16)의 Live 탭은 0.2.0과 같다(그래프 숨김). 경계: 그래프가 보이기 시작하는 높이의 바로 아래·정확히.
4. 기존 Live 탭 스냅샷은 새 두 줄(+빈 줄) 말고 바뀌지 않는다(diff를 줄 단위로 확인).
5. 수집 경로는 그대로: Live 갱신이 명령을 실행하지 않음(기존 테스트), tick 간격 그대로.
6. 테스트·clippy·fmt·CI 통과. 실제 TUI는 pty 테스트(`1 Live` 표지)가 그대로 통과.

## Boundaries
- **Always:** 화면 변경은 스냅샷으로, 상태 변경은 `update`(순수)에서.
- **Ask first:** 기록 길이·배치를 위와 다르게, 새 의존성.
- **Never:** 기록을 디스크에 남기기, Live 수집에 새 명령·파일 읽기 추가.

## Out of Scope (Deferred)
- Swap·Cache·Disk 그래프, 프로세스별 추이 — 화면이 좁음
- 기록 길이 설정, 확대/축소 — 설정 파일이 없음
- `check` 실행 간 이력 비교(결과 이력) — 디스크에 남겨야 해서 별도 기능

## Decisions (2026-12-02)
- 기록 길이는 60초(60개).
- 그래프는 게이지 아래 두 줄(작은 터미널에서는 숨김).

## Open Questions
- (없음)

## 결과 (2026-12-02)
| SC | 확인 |
|---|---|
| 1 | `live.rs` `history_tests`(60개 유지, 값 없는 tick, 게이지와 같은 퍼센트·반올림), `app.rs` `live_data_is_added_to_the_history` |
| 2 | 스냅샷 `graphs_of_the_last_minute`(가득 참·몇 개·CPU 없음 × 영·한), `a_low_value_still_shows_and_missing_history_stays_blank` |
| 3 | `graphs_show_only_with_room_for_three_processes`(16·17행 숨김, 18행 보임) |
| 4 | 기존 Live 스냅샷 셋은 그래프 줄이 끼고 아래 빈 줄이 밀린 것뿐 |
| 5 | 수집 경로 그대로(기존 테스트) |
| 6 | 테스트·clippy·fmt·pty TUI 테스트·CI(PR #7), 실제 TUI에서 `Memory 1 min ▃ now 38%` |

- spec에 없던 결정: 한 줄 그래프에서 낮은 값이 빈칸이 되어 "기록 없음"과 구별되지 않아, 값이 있으면 최소 `▁`로 그린다. 퍼센트 반올림은 게이지 라벨(`{:.0}`)과 같게 짝수 쪽.
