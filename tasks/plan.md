# Implementation Plan: doctor — V1

Source spec: spec/SPEC-doctor.md

## Overview
`doctor` crate(점검 엔진 + 영어·한국어 렌더링)와 `wsl-doctor` 바이너리(`check [--json]`)를 만든다. 점검은 `probe::StaticSnapshot`만 받는 순수 함수라 시스템 없이 테스트한다. 바이너리만 `probe::System::real()`과 `static_snapshot()`을 부른다.

이전 모듈 계획은 `tasks/archive/probe-plan.md`, `tasks/archive/probe-todo.md`에 보관돼 있다.

## Architecture Decisions
- **첫 두 작업으로 한 점검을 끝까지 관통한다.** 가장 단순한 `git-autocrlf`로 Finding → Report → 영어 텍스트 → 바이너리 실행까지 먼저 연결한다. 이어서 한국어, JSON을 붙여 Checkpoint A에서 "점검 1개가 모든 출력 경로로 나온다"를 확인한 뒤, 나머지 점검 4개는 같은 패턴을 반복한다.
- **점검 하나 = 세로 조각 하나.** 각 점검 작업은 판정 로직 + 경계 테스트 + 영어·한국어 문구까지 포함한다. 문구를 나중에 몰아서 쓰지 않는다(카탈로그 완전성 테스트가 누락을 바로 잡는다).
- **테스트용 스냅샷 빌더.** `doctor`의 테스트 모듈에 "모든 항목이 정상인 기본 StaticSnapshot"을 만드는 함수를 두고, 각 테스트는 필요한 필드만 바꾼다. probe 타입의 필드는 모두 `pub`이라 추가 API가 필요 없다.
- **`wslconfig-memory`와 `page-cache`는 같은 판단("autoMemoryReclaim이 켜졌는가")을 쓴다.** `wslconfig-memory`를 먼저 만들고 그 판단을 작은 함수로 두어 `page-cache`가 재사용한다.
- **바이너리는 얇게.** 인자 파싱, 실제 시스템 수집, 출력, 종료 코드만 맡는다. 렌더링 로직은 `doctor` 라이브러리에 있어 단위 테스트한다.

## Dependency Graph
```
T1 doctor crate: Finding/Severity/Evidence/Fix, Check, Report + git-autocrlf
 └── T2 영어 렌더링 + 카탈로그 + wsl-doctor 바이너리 `check`
      ├── T3 Lang 감지 + 한국어 카탈로그 + 카탈로그 완전성 테스트
      └── T4 `--json` 출력 + 언어 무관 확인
           (Checkpoint A)
           ├── T5 mnt-c-repo
           ├── T6 vhdx-bloat
           └── T7 wslconfig-memory
                └── T8 page-cache (T7의 reclaim 판단 재사용)
                     (Checkpoint B)
                     └── T9 마무리: WSL2 아님, 종료 코드 2, 성능, 바이너리 실제 시스템 테스트, README
                          (Checkpoint C)
```
T5·T6·T7은 서로 독립(병렬 가능). 한 세션에서 순서대로 진행한다.

## Task List

### Phase 1: 점검 1개로 모든 출력 경로 관통
- [x] Task 1: doctor crate 골격과 `git-autocrlf` 점검
- [x] Task 2: 영어 텍스트 렌더링과 `wsl-doctor check` 바이너리
- [x] Task 3: 언어 감지와 한국어 문구
- [x] Task 4: `--json` 출력

### Checkpoint A: 출력 경로 ✅ (2026-11-27)
- [x] `wsl-doctor check`가 이 PC에서 영어로, `LANG=ko_KR.UTF-8`에서 한국어로 `git-autocrlf` 결과를 보여준다
- [x] `--json`이 두 언어에서 같다 (`findings`·`summary` 비교)
- [x] 사람 리뷰: 텍스트 모양과 JSON 모양

### Phase 2: 나머지 점검
- [x] Task 5: `mnt-c-repo`
- [x] Task 6: `vhdx-bloat`
- [x] Task 7: `wslconfig-memory`
- [x] Task 8: `page-cache`

### Checkpoint B: 점검 5개 ✅ (2026-11-27)
- [x] spec Success Criteria 1, 3, 6 충족 (이 PC: vhdx-bloat만 Warn, 종료 코드 1 — Task 7에서 spec 변경)
- [x] 사람 리뷰: 이 PC의 실제 리포트. Unknown이 Warn을 가리는 문제는 V1 유지 + README 기록

### Phase 3: 마무리
- [x] Task 9: 남은 성공 기준과 README

### Checkpoint C: doctor 완료 ✅ (2026-11-27)
- [x] spec Success Criteria 1~10 전부 충족
- [x] Definition of Done 확인 → `/review` (Request changes → 수정 → 재리뷰 Approve)

## Risks and Mitigations
| Risk | Impact | Mitigation |
|------|--------|------------|
| 카탈로그 placeholder 오타·번역 누락이 실행 중에만 드러남 | Med | T3에서 모든 `(check_id, outcome)` × 언어 × placeholder를 검사하는 완전성 테스트. 이후 점검 작업마다 자동으로 걸린다 |
| 실측값이 시간에 따라 바뀌어 SC6(이 PC 기대 결과)이 달라짐 | Low | Checkpoint B에서 그때의 실측값과 함께 기록. 기대가 달라지면 원인을 확인하고 spec에 적는다 |
| 실제 시스템 수집이 interop 지연으로 가끔 Unknown | Low | capability map의 실제 시스템 테스트 규칙(timeout 재실행 → `scripts/interop_latency.py`) 그대로 적용 |
| 한국어 문구의 폭(한글 2칸)으로 텍스트 정렬이 어긋남 | Low | V1은 check id 열만 고정 폭으로 맞추고 문구는 정렬하지 않는다. 스냅샷으로 모양 고정 |
| insta JSON 스냅샷에 probe 스냅샷 전체가 들어가 커짐 | Low | 고정된 가짜 스냅샷만 쓰고, 리뷰 시 해당 부분은 probe 스냅샷과 같다는 것만 확인 |

## Open Questions
- (없음)
