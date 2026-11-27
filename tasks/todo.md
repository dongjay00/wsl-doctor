# Tasks: doctor — V1

Source spec: spec/SPEC-doctor.md
Plan: tasks/plan.md

공통 Verification (모든 작업):
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all -- --check`

---

## Phase 1: 점검 1개로 모든 출력 경로 관통

## Task 1: doctor crate 골격과 `git-autocrlf` 점검

**Description:** `crates/doctor`를 workspace에 추가하고 spec의 Public Interface(`Severity`, `Fix`, `Evidence`, `EvidenceValue`, `Finding`, `Check`, `all_checks`, `run_all`, `Report::exit_code`)를 만든다. 첫 점검으로 `git-autocrlf`를 구현하고, 테스트용 "정상 기본 스냅샷" 빌더를 둔다.

**Acceptance criteria:**
- [x] `git-autocrlf`: `true`(대소문자 무시) → Warn/`autocrlf-true`/`Fix::InWsl`, `input`·`false`·미설정 → Ok, `git`이 `Unavailable` → Unknown + probe reason 그대로
- [x] `Report::exit_code`: Warn 1개 이상 → 1, Info·Unknown·Ok만 → 0
- [x] `run_all`은 `&StaticSnapshot`만 받고, 라이브러리 코드에 `probe::System`/`Fs`/`CommandRunner` 사용이 없다

**Verification:**
- [x] `cargo test -p doctor` (13 passed)
- [x] 라이브러리 코드(`#[cfg(test)]` 밖)에서 `System`/`CommandRunner`/`Fs`/`unwrap()`/`expect(` 0건 (스크립트로 확인)
- [x] 공통 Verification

**Status:** ✅ done
- evidence: `autocrlf`, `origin`은 값이 있을 때만 넣는다(없는 값을 문구로 만들지 않기 위해). 카탈로그 placeholder는 항상 있는 key만 쓰도록 Task 3 완전성 테스트에서 확인.
- `unavailable_reason()`은 여러 probe 항목을 보는 점검(Task 6·8)용으로 미리 공개.
- ⚠️ **Task 7에서 확인할 것:** `autoMemoryReclaim`이 `.wslconfig`의 `[wsl2]`인지 `[experimental]`인지 Microsoft 공식 문서로 확인. spec과 `healthy_snapshot()`은 현재 `[wsl2]` 가정.

**Dependencies:** None (probe 완료)

**Files likely touched:**
- `Cargo.toml` (workspace members)
- `crates/doctor/Cargo.toml`, `src/lib.rs`, `src/finding.rs`, `src/report.rs`
- `crates/doctor/src/checks/mod.rs`, `src/checks/git_autocrlf.rs`

**Estimated scope:** Medium

---

## Task 2: 영어 텍스트 렌더링과 `wsl-doctor check` 바이너리

**Description:** 카탈로그(`(check_id, outcome)` → 요약·조치 문구, `{key}` placeholder)와 텍스트 렌더러를 영어로 먼저 만든다. GiB·비율·퍼센트 표기, Warn → Info → Unknown → Ok 정렬, 요약 줄, Unknown의 `could not check: <reason>` 포함. `crates/wsl-doctor` 바이너리에 `check` 하위 명령을 만들어 실제 시스템에서 리포트를 출력하고 종료 코드를 돌려준다. 인자 없이 실행하면 도움말.

**Acceptance criteria:**
- [x] 고정 Report의 영어 텍스트가 insta 스냅샷과 일치 (정렬·요약 줄·Unknown 표기 포함)
- [x] 바이트 → GiB 표기(소수 첫째 자리), 비율 소수 둘째 자리, 퍼센트 정수 — 단위 테스트
- [x] `cargo run -p wsl-doctor -- check`가 이 PC에서 `git-autocrlf` 결과를 영어로 보여주고 종료 코드가 Report와 일치 (Ok, exit 0)

**Verification:**
- [x] `cargo test --workspace` (doctor 24, probe 99)
- [x] `./target/debug/wsl-doctor check; echo $?`
- [x] 공통 Verification

**Status:** ✅ done
- spec 변경: `EvidenceValue::Ratio(f64)` 추가(spec 예시의 vhdx 비율용). `Percent`는 0–100.
- placeholder 치환을 한 번에 훑는 방식으로 구현: evidence 값 안의 `{key}` 문자열이 다시 치환되지 않는다(테스트로 재현 후 수정).
- `git-autocrlf` Warn은 `origin` evidence를 항상 넣는다(없으면 `git config`). 카탈로그 템플릿은 항상 있는 key만 쓴다.
- 인자 없이 실행하면 clap 기본 동작으로 도움말 + exit 2.
- ⚠️ **Task 9에서 확인:** `>&-`(stdout 닫힘)로 실행하면 exit 0이었다. Rust std는 stdout의 EBADF 쓰기 오류를 무시한다. Task 9의 "stdout 쓰기 실패 → 2"는 EPIPE(`| head -c0` 등)와 EBADF를 나눠서 확인하고 spec 문구를 정한다.

**Dependencies:** Task 1

**Files likely touched:**
- `crates/doctor/src/render/{mod.rs,catalog.rs,text.rs}`
- `crates/wsl-doctor/Cargo.toml`, `crates/wsl-doctor/src/main.rs`
- `Cargo.toml` (members)

**Estimated scope:** Medium

---

## Task 3: 언어 감지와 한국어 문구

**Description:** `Lang::from_env_values(lc_all, lc_messages, lang)`를 구현하고, 카탈로그에 한국어를 추가한다. 카탈로그 완전성 테스트를 만든다: 모든 점검이 낼 수 있는 `(check_id, outcome)` × 두 언어에 문구가 있고, 문구의 placeholder가 그 outcome의 evidence key 안에 있는지. 바이너리는 실제 환경 변수로 언어를 고른다.

**Acceptance criteria:**
- [x] 언어 감지 테이블 테스트: `LC_ALL` 우선, 빈 값은 건너뜀, `ko`/`ko_KR.UTF-8` → Ko, `C`/`POSIX`/`en_US.UTF-8`/없음 → En (Success Criteria 4)
- [x] 카탈로그 완전성 테스트 통과, 한국어 텍스트 insta 스냅샷 (Success Criteria 3)
- [x] `LANG=ko_KR.UTF-8 cargo run -p wsl-doctor -- check`가 한국어로 출력

**Verification:**
- [x] `cargo test --workspace` (doctor 33, probe 99)
- [x] 실제 바이너리: `LANG` 비어 있음·`C`·`en_US.UTF-8` → 영어, `ko_KR.UTF-8` → 한국어, `LC_ALL=en_US` + `LANG=ko_KR` → 영어
- [x] 공통 Verification

**Status:** ✅ done
- `Check::outcomes()` 추가: 점검이 낼 수 있는 outcome과 항상 들어 있는 evidence key를 선언한다. 카탈로그 테스트는 이 선언을 기준으로 두 언어 문구와 placeholder를 검사하고, 점검 테스트의 `assert_declared`가 실제 결과가 선언과 맞는지 확인한다(선언이 실제와 어긋나는 것 방지).
- 변이 확인: 한국어 템플릿에 `{originx}` 오타 → `templates_only_use_evidence_the_outcome_always_has`가 잡음. 한국어 문구 누락은 RED 단계에서 `every_declared_outcome_has_text_in_every_language`가 잡음.
- 심각도 표시(`WARN`/`OK` 등)는 두 언어 모두 영어로 둔다. 근거·조치 머리말은 한국어로(`근거:`, `조치:`).

**Dependencies:** Task 2

**Files likely touched:**
- `crates/doctor/src/render/{lang.rs,catalog.rs,text.rs}`
- `crates/doctor/src/checks/mod.rs` (점검별 outcome·evidence key 목록 노출)
- `crates/wsl-doctor/src/main.rs`

**Estimated scope:** Medium

---

## Task 4: `--json` 출력

**Description:** spec의 JSON 모양(`findings`, `summary`, `snapshot`)으로 직렬화한다. 문구는 넣지 않는다. 바이너리에 `--json` 플래그.

**Acceptance criteria:**
- [x] 고정 Report + 스냅샷의 JSON이 insta 스냅샷과 일치 (evidence는 key → 값 객체, severity·fix는 snake_case)
- [x] 영어·한국어 설정에서 만든 JSON이 같다 (Success Criteria 5) — 아래 Status 참고
- [x] `wsl-doctor check --json`이 올바른 JSON (Python `json.load` 성공)

**Verification:**
- [x] `cargo test --workspace` (doctor 39, probe 99)
- [x] 실제 바이너리: `LANG` 기본·`ko_KR.UTF-8` 두 번 실행, `findings`·`summary` 동일, 한국어 실행 JSON에 한글 0자
- [x] 공통 Verification

**Status:** ✅ done
- 언어 무관은 구조로 보장: `render_json`은 `Lang`을 받지 않는다. 테스트는 JSON에 어떤 언어의 카탈로그 문구도 없음을 확인.
- "바이트 단위 동일"은 실제 바이너리 두 번 실행으로는 검증할 수 없다(실행마다 메모리 등 실측값이 바뀜). 그래서 `findings`·`summary`만 비교했다.
- insta 스냅샷은 원문 문자열로 찍는다(`serde_json::Value`를 거치면 key가 정렬돼 실제 순서가 안 보임). evidence key 순서 보존은 별도 테스트.
- `Report::count(severity)` 추가, 텍스트 렌더러도 이를 쓴다.

**Dependencies:** Task 2

**Files likely touched:**
- `crates/doctor/src/finding.rs`, `src/report.rs` (Serialize)
- `crates/doctor/src/render/json.rs`
- `crates/wsl-doctor/src/main.rs`

**Estimated scope:** Small–Medium

### Checkpoint A: 출력 경로 ✅
- [x] 공통 Verification 통과
- [x] 영어·한국어 텍스트, JSON이 이 PC에서 나온다
- [x] 사람 리뷰: 텍스트·JSON 모양 (추가 지적 없이 다음 `/build` 진행)

---

## Phase 2: 나머지 점검

각 점검 작업 공통: 판정 로직 + Ok/Info/Warn/Unknown 경로 + 기준값 경계(바로 아래·정확히·바로 위) 테스트 + 영어·한국어 문구. 카탈로그 완전성 테스트가 문구 누락을 잡는다.

## Task 5: `mnt-c-repo`

**Description:** `work_location`으로 판정. 저장소가 Windows 드라이브 위 → Warn/`repo-on-windows-drive`, 저장소 밖이지만 드라이브 위 → Info/`on-windows-drive`, 그 외 Ok. fix는 None.

**Acceptance criteria:**
- [x] 세 경로 테스트 (`work_location`은 실패하지 않으므로 Unknown 없음)
- [x] evidence에 cwd와 git root
- [x] 두 언어 문구, 완전성 테스트 통과

**Verification:** 공통 Verification ✅ (doctor 43, probe 99)

**Status:** ✅ done
- 실제 실행: 홈 디렉터리 → Ok, `/mnt/c/Users`(한국어) → Info, exit 0. Warn(Windows 드라이브 위 git 저장소)은 프로젝트 밖에 저장소를 만들어야 해서 실제로 재현하지 않고 fake 테스트로만 확인.
- `all_checks()` 순서를 spec V1 표 순서로: `mnt-c-repo`가 맨 앞.

**Dependencies:** Task 3, Task 4

**Files likely touched:** `crates/doctor/src/checks/{mod.rs,mnt_c_repo.rs}`, `src/render/catalog.rs`

**Estimated scope:** Small

## Task 6: `vhdx-bloat`

**Description:** `vhdx`와 `root_disk`로 판정. 여유(파일 − 사용) ≥ 20 GiB **그리고** 파일 ≥ 1.5 × 사용 → Warn/`bloated`/`Fix::WindowsScript`.

**Acceptance criteria:**
- [x] 20 GiB와 1.5배 각각의 경계 3지점 테스트, 두 조건 중 하나만 맞는 경우는 Ok
- [x] 둘 중 하나라도 `Unavailable` → Unknown (첫 번째 reason)
- [x] 두 언어 문구 (evidence: 파일 크기, 사용량, 여유, 비율), 완전성 테스트 통과

**Verification:** 공통 Verification ✅ (doctor 52, probe 99)

**Status:** ✅ done
- 1.5배 비교는 정수(`2 × file ≥ 3 × used`, u128)로 해서 경계에서 부동소수 오차가 없다. 비율 evidence는 표시용이며 사용량 0이면 `max(1)`로 유한값 유지.
- 경계 테스트는 한 조건을 경계에 둘 때 다른 조건이 확실히 충족되도록 잡았다. 변이(`>=`→`>`) 두 개 모두 해당 경계 테스트가 잡음.
- 실제 실행: **Warn** — 파일 151.5 GiB, 사용 92.0 GiB, 여유 59.5 GiB (1.65x), exit 1. 한국어 출력 확인.

**Dependencies:** Task 3, Task 4

**Files likely touched:** `crates/doctor/src/checks/{mod.rs,vhdx_bloat.rs}`, `src/render/catalog.rs`

**Estimated scope:** Small

## Task 7: `wslconfig-memory`

**Description:** ~~`[wsl2] autoMemoryReclaim`이 `gradual`/`dropcache`가 아니면 Warn~~ → **공식 문서 확인 후 변경(spec `a4db4b2`):** `[experimental]`(없으면 `[wsl2]`) `autoMemoryReclaim`이 `disabled`일 때만 Warn/`reclaim-disabled`. 아니면서 `[wsl2] memory`가 없으면 Info/`no-memory-limit`. 파일 없음(`Ok(None)`)은 Info. reclaim 판단을 `page-cache`가 재사용할 함수로 둔다. fix는 `WindowsScript`.

**Acceptance criteria:**
- [x] reclaim 값별(`disabled`, `Disabled`, `gradual`, `dropCache`, 알 수 없는 값, 빈 값, 없음) 테스트, `[experimental]`이 `[wsl2]`보다 우선, 파일 없음 → Info, `Unavailable` → Unknown
- [x] memory 상한 없음 → Info, 둘 다 괜찮음 → Ok, 이 PC의 실제 `.wslconfig` fixture → Ok
- [x] 두 언어 문구, 완전성 테스트 통과

**Verification:** 공통 Verification ✅ (doctor 61, probe 99)

**Status:** ✅ done
- 구현 전 공식 문서 확인(https://learn.microsoft.com/en-us/windows/wsl/wsl-config, 2026-10-16): 섹션은 `[experimental]`, 기본값 `dropCache`, 알 수 없는 값도 `dropCache`처럼 동작. spec의 `[wsl2]`·"없으면 꺼짐" 가정이 틀려서 사람 결정을 받아 spec부터 수정. 개발 PC WSL 2.7.10.0.
- `healthy_snapshot()`의 reclaim을 `[experimental]`로 옮김 → JSON 스냅샷의 embedded snapshot 부분만 바뀐 것을 diff로 확인하고 갱신.
- 실제 실행: `wslconfig-memory` Ok(`memory = 12GB`), Warn은 `vhdx-bloat`만, exit 1.
- 덤으로 관찰: `wsl.exe --version`의 한국어 라벨이 `���`로 깨짐 — Windows 명령 출력이 CP949라는 실증(probe 리뷰 R1 근거).

**Dependencies:** Task 3, Task 4

**Files likely touched:** `crates/doctor/src/checks/{mod.rs,wslconfig_memory.rs}`, `src/render/catalog.rs`

**Estimated scope:** Small

## Task 8: `page-cache`

**Description:** (Cached + Buffers + SReclaimable) ÷ MemTotal ≥ 30% 이고 reclaim이 **꺼져 있으면**(`reclaim_disabled`, 즉 명시적 `disabled`) Warn/`large-cache`/`Fix::InWsl`. `.wslconfig`가 `Unavailable`이면 reclaim 여부를 모르므로 Unknown.

**Acceptance criteria:**
- [x] 30% 경계 3지점 테스트(reclaim `disabled` 상태에서), 30% 이상이지만 reclaim 켜짐(설정 없음 포함) → Ok
- [x] `memory` 또는 `wslconfig`가 `Unavailable` → Unknown, `wslconfig`가 `Ok(None)`(파일 없음) → reclaim 켜짐(기본값)으로 판정 → Ok
- [x] 두 언어 문구 (evidence: 캐시 크기, 전체, 비율, reclaim 여부), 완전성 테스트 통과

**Verification:**
- [x] 공통 Verification (doctor 68, probe 99)
- [x] `wsl-doctor check; echo $?` — 이 PC 결과 기록 (아래)

**Status:** ✅ done
- 30% 비교는 정수(`cache × 100 ≥ total × 30`, u128). 변이 3개(`>=`→`>`, reclaim 조건 반전, SReclaimable 누락) 모두 테스트가 잡음.
- 이 PC: cache 4.45 GB / 12.5 GB = 35%, reclaim 켜짐(기본값) → Ok.
- ⚠️ 실제 실행 중 **interop 지연 구간** 발생: `scripts/interop_latency.py 40`에서 `cmd.exe` 2회가 10초 상한까지 멈춤(규칙상 환경 문제). 그동안 `windows_profile` 실패 → `wslconfig` Unavailable → `wslconfig-memory`·`page-cache` Unknown, `vhdx-bloat`도 Unknown이 될 수 있다. vhdx가 Unknown이면 Warn이 사라져 종료 코드가 0이 된다 → Checkpoint B에서 논의.

**Dependencies:** Task 7

**Files likely touched:** `crates/doctor/src/checks/{mod.rs,page_cache.rs}`, `src/render/catalog.rs`

**Estimated scope:** Small

### Checkpoint B: 점검 5개 ✅
- [x] Success Criteria 1, 3 충족
- [x] Success Criteria 6: 이 PC에서 vhdx-bloat만 Warn(파일 151.5 GiB, 사용 92.0 GiB, 1.65x), 나머지 Ok, 종료 코드 1 — interop 지연이 없는 연속 4회 실행에서 확인
- [x] 사람 리뷰: 실제 리포트. interop 지연 시 Unknown이 Warn을 가려 exit 0이 되는 문제는 **(A) 그대로 두고 README에 기록**으로 결정(spec Decisions, Deferred에 "결과 불완전" 종료 코드)

---

## Phase 3: 마무리

## Task 9: 남은 성공 기준과 README

**Description:** WSL2가 아닌 가짜 스냅샷 리포트(Success Criteria 7), 종료 코드 2(stdout 쓰기 실패) 경로, `run_all` + 렌더링 10ms 이내(Success Criteria 9) 측정, 바이너리 실제 시스템 `#[ignore]` 테스트(`CARGO_BIN_EXE_wsl-doctor`로 실행해 종료 코드·JSON 파싱 확인). 루트 `README.md`에 설치·사용법·점검 목록·종료 코드를 쓴다(probe에서 미뤘던 Definition of Done 항목).

**Acceptance criteria:**
- [x] WSL2 아님 → Windows 쪽 3개 점검 Unknown, 패닉 없음, 종료 코드는 다른 Warn 여부에 따름 (Success Criteria 7)
- [x] 출력 쓰기 실패(EPIPE, ENOSPC) → 종료 코드 2 + stderr 메시지, 패닉 없음. EBADF(`>&-`)는 Rust std가 출력을 버려서 리포트 종료 코드를 따름 — spec에 명시
- [x] 실제 시스템 바이너리 테스트 4개 통과, `run_all`+텍스트+JSON 렌더링 10ms 이내 테스트 (Success Criteria 9)
- [x] README: 사용법, `--json`, 언어 선택, 종료 코드, 점검 5개, Unknown과 interop 지연 한계, JSON 모양, 개발 명령

**Verification:**
- [x] `cargo test --workspace` (doctor 70, probe 99) 및 `cargo test --workspace -- --ignored --test-threads=1` (probe 11, 바이너리 4)
- [x] 공통 Verification (clippy는 `tail` 없이 종료 코드로 직접 확인)

**Status:** ✅ done
- 실측: EPIPE → 2 `Broken pipe`, `/dev/full` → 2 `No space left on device`, `>&-` → 리포트 종료 코드(처음 0이 나온 건 interop 지연으로 vhdx가 Unknown이었기 때문 — 정상 실행과 번갈아 돌려 확인).
- 변이 확인: 쓰기 실패 시 0을 돌려주게 바꾸면 `a_closed_pipe_exits_two_with_a_message`가 잡음.
- 통합 테스트 파일은 테스트 전용 crate라 `unwrap`/`expect` 허용(`#[test]` 밖 보조 함수 때문).
- ⚠️ `LICENSE` 파일 없음: Cargo.toml은 MIT지만 저작권자 이름이 필요해 임의로 만들지 않음. README에 미작성 사실 기록 → 사람 결정 필요.

**Dependencies:** Task 8

**Files likely touched:** `crates/doctor/src/lib.rs`(테스트), `crates/wsl-doctor/src/main.rs`, `crates/wsl-doctor/tests/real_system.rs`, `README.md`

**Estimated scope:** Medium

### Checkpoint C: doctor 완료
- [ ] spec Success Criteria 1–10 전부 충족
- [ ] 라이브러리 코드에 `unwrap()`/`expect()` 없음
- [ ] Definition of Done 확인 (README 포함)
- [ ] 사람 리뷰 → `/review`

---

## Carried over (from probe)
- [ ] `RealRunner` 타임아웃이 손자 프로세스 pipe에도 지켜지게 (reader 결과를 채널 + `recv_timeout`) — 출처: `tasks/archive/probe-todo.md` Review 절, spec/SPEC-probe.md Out of Scope. doctor 작업과 독립이므로 원하는 시점에 별도로 진행

---

## Review (2026-11-27, `/review`, ref `235c91b`)

독립 리뷰(새 `code-reviewer` 에이전트, 작업 맥락 없이 spec과 코드만 검토) 결과: **Request changes** (Critical 없음). 변이 실험 11개 중 9개 검출, 1개 생존(M6), 1개는 interop 지연 중이라 흔들림(M10).

| 지적 | 등급 | 처리 | 커밋 |
|---|---|---|---|
| spec이 실제 공개 API와 다름(`Check::outcomes`/`Outcome`, `unavailable_reason`, `Report::count`, render API), 예시의 `first_reason`은 없는 함수 | Required | spec을 먼저 수정 | `3f2cd59` |
| 시스템에서 온 텍스트(경로·설정 값·git origin·Unknown reason)가 터미널에 그대로 출력 → 제어 시퀀스 주입·레이아웃 깨짐 | Required | 텍스트 출력에서 `\n`·`\t`·C0/C1/DEL을 보이는 표기로 | `9a8bfb5` |
| Info↔Unknown 표시 순서를 지키는 테스트 없음(M6 생존) | Required | 샘플에 Info 추가, 순서 테스트. M6 재실험에서 잡힘 | `226364e` |
| 표시 순서를 다음 모듈이 다시 구현해야 함 | Optional | `Severity::DISPLAY_ORDER` 공개 | `226364e` |
| `.wslconfig`를 못 읽으면 캐시가 작아도 page-cache가 Unknown | Optional | 비율 먼저, 30% 미만은 Ok (spec 변경 승인) | `55b0a86` |
| `[wsl2] autoMemoryReclaim`도 읽음 — 문서에 근거 없음, 거짓 Warn 위험 (FYI) | FYI → 반영 | `[experimental]`만 읽기 (승인) | `5a0ab5f` |
| `memory=` 빈 값이 Ok | Optional | 상한 없음(Info)으로 | `5a0ab5f` |
| `starts_with("ko")`가 `kok_IN` 등도 한국어로 판정 | Optional | 로캘의 언어 부분이 정확히 `ko`일 때만 | `b05ecdd` |
| `std::env::var`가 비 UTF-8 값을 None으로 → 우선순위 어긋남 | Nit | `var_os` | `b05ecdd` |
| JSON 문구 없음 테스트가 Ok 리포트만 검사 | Nit | 모든 점검이 Warn인 스냅샷 추가, 템플릿 조각 검사. 변이(JSON에 텍스트 덧붙이기) 검출 | `e7a487a` |
| README의 vhdx 기준 문장이 "파일이 20 GiB"로 읽힘 | Nit | 문장 수정 | `e7a487a` |

FYI(기록만): page-cache Warn은 항상 wslconfig-memory Warn과 함께 나옴 → README에 기록. interop 지연 시 wslconfig Unknown 사유가 실제 원인(timeout) 대신 "Windows profile directory unavailable"로 나옴 → probe 쪽 개선 후보. 바이너리 종료 코드 매핑은 실제 시스템 테스트 하나뿐이라 지연 중에는 변이가 통과할 수 있음(`Report::exit_code`는 단위 테스트로 보호).

### Re-review (2026-11-27, ref `94aa7df`): **Approve**
원래 지적 전부 해결 확인, 변이 재실험 10개 모두 검출(M6 포함). 새 Nit 3건:
- [x] spec Public Interface에 `Finding` 빌더와 점검 타입 추가
- [x] evidence key는 outcome별로 선언된 것만 보장된다는 점을 spec·README에 명시
- [ ] (그대로 둠) 이스케이프한 `\n`과 원래 백슬래시가 구분되지 않음 — 표시 모호성일 뿐 주입 위험 아님
FYI(남김): bidi·zero-width 같은 Unicode 서식 문자(Cf)는 이스케이프 대상이 아님 → cockpit 출력 때 검토. `autoMemoryReclaim` 값 대소문자 무시는 WSL 소스로 확인 전.

### Checkpoint C: doctor 완료 ✅ (2026-11-27)
- spec Success Criteria 1–10 충족, 라이브러리 코드 `unwrap`/`expect` 없음, README·LICENSE(MIT, Jay Lee) 추가, 리뷰 Approve.
