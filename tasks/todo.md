# swap-check 할 일

Source spec: spec/SPEC-swap-check.md · Plan: tasks/plan.md · 브랜치 `v0.3-swap-check`

## Task 1: `swap-usage` 판정과 문구 (SC 1–4)
- [x] `memory-pressure`(Warn) / `swap-in-use`(Info) / `ok` / `unknown`, evidence 5개 항상
- [x] 경계: 스왑 25% 아래·정확히·위, 512 MiB 아래·정확히, MemAvailable 10% 아래·정확히
- [x] 스왑 0, `swap_free > swap_total`에서 패닉 없이 `ok`
- [x] 영·한 문구(카탈로그 완전성 테스트), `assert_declared`

**Files:** `crates/doctor/src/checks/{swap_usage.rs,mod.rs}`, `crates/doctor/src/render/catalog.rs`, `crates/doctor/src/lib.rs`

- `SwapUsage`(정수 비교, `saturating_sub`), 문구는 영·한 3개 outcome. 아직 `all_checks()`에 없으므로 카탈로그 테스트의 점검 목록에 임시로 더함(Task 2에서 뺌)
- 테스트 8개: 경계(25% 아래·정확히·위, 512 MiB 아래·정확히, 사용 가능 10% 아래·정확히·위), Severity·fix 없음, evidence 5개, 스왑 0·free > total·메모리 0, Unavailable, 이 PC(2026-12-02 값) ok
- 변이 7개 잡힘(512 MiB 미만/초과, 하한 빼기, 24%, 11%, 비교를 엄격하게, wrapping 뺄셈, Info를 Warn으로)

## Task 2: 점검 목록에 등록 (SC 5)
- [x] `all_checks()`에서 `page-cache` 다음
- [x] doctor·cockpit 스냅샷과 `SHOWN` 갱신 — 새 줄 외 변화 없음 확인 (아래: 바뀐 스냅샷 없음)
- [x] remedy 등 다른 크레이트 테스트 통과

**Files:** `crates/doctor/src/checks/mod.rs`, `crates/doctor/src/render/snapshots/*`, `crates/cockpit/src/{testing.rs,view/snapshots/*}`

- 순서를 고정하는 테스트(`the_checks_and_their_order`) → 등록 → 카탈로그 테스트의 임시 추가 제거
- 기존 스냅샷은 하나도 바뀌지 않음: doctor 텍스트·JSON 스냅샷과 cockpit의 `report()`/`SHOWN`은 모두 손으로 만든 보고서라 `all_checks`와 무관. 그래서 새 점검이 실제로 어떻게 보이는지 고정하는 스냅샷 `swap_usage_lines_in_both_languages`(세 outcome × 영·한)를 추가
- "모든 점검이 Warn인 스냅샷"(json.rs) 테스트 데이터에 스왑 압박을 넣음(스왑 4 GiB 중 3 GiB, 사용 가능 1 GiB → 0.5 GiB; 1 GiB는 정확히 10%라 압박이 아님)
- 이 PC: `check`(영·한·JSON)에 `swap-usage` ok, 스왑 0.0 / 8.0 GiB

### Checkpoint
- [ ] SC 1–7, CI 초록 — 이 PC의 `check`(영·한·JSON)는 Task 2에서 확인

## Task 3: 문서·spec 반영, PR
- [x] CHANGELOG `[Unreleased]`(새 점검, `check` 종료 코드 영향), README Checks 표·가이드(영·한) 점검 표
- [x] `SPEC-doctor.md`(점검 목록·Deferred에서 제거), `SPEC-cockpit.md`(바꿀 것 없음 — 고정 보고서), `SPEC-swap-check.md` Status: implemented
- [ ] PR → CI → `main` 머지
