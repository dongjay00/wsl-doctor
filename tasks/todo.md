# Tasks: remedy — V1

Source spec: spec/SPEC-remedy.md (+ spec/SPEC-doctor-fix-kinds.md for Task 1)
Plan: tasks/plan.md

공통 Verification (모든 작업):
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings` (종료 코드를 직접 확인 — 파이프 금지)
- `cargo fmt --all -- --check`

**안전 규칙 (모든 작업):** 자동 테스트는 실제 파일·git 설정·sysctl을 바꾸지 않는다. 실제 적용은 Checkpoint A의 승인된 1회뿐이다.

---

## Phase 0: doctor delta

## Task 1: doctor fix 종류 변경

**Description:** `spec/SPEC-doctor-fix-kinds.md`대로 `vhdx-bloat`는 `Fix::None` + "문서화된 축소 방법 없음" 문구, `wslconfig-memory`는 `Fix::InWsl` + `wsl --shutdown` 안내 문구로 바꾸고, `Fix::WindowsScript`를 삭제한다.

**Acceptance criteria:**
- [x] 점검 테스트: vhdx-bloat Warn → `None`, wslconfig-memory Warn·Info → `InWsl` (delta Success Criteria 1)
- [x] `grep -rni 'windows_script\|WindowsScript'`가 code·tests·snapshots·README에서 0건 (delta 2)
- [x] 새 문구 영어·한국어, 카탈로그 완전성 테스트 통과, 다른 스냅샷은 fix 값·문구 외 변화 없음 (delta 3, 4) — JSON 스냅샷 diff는 `fix` 한 줄, 텍스트 스냅샷 변화 없음

**Verification:**
- [x] 공통 Verification (doctor 81, probe 99)
- [x] README Checks 표 "Fix" 열 갱신 (delta 5)

**Status:** ✅ done
- 문구 테스트 추가: vhdx-bloat 조치는 어느 언어에서도 `wsl-doctor fix`를 광고하지 않고 `wsl --export`(백업)를 언급, wslconfig-memory 조치는 `wsl --shutdown`을 안내.
- delta를 원래 spec에 반영(`SPEC-doctor.md` → V1.1), delta 상태 `implemented`.
- 실제 실행: vhdx-bloat Warn의 새 조치 문구, JSON `fix`는 전부 `none`(이 PC에서는 고칠 수 있는 Warn이 없음).

**Dependencies:** None

**Files likely touched:** `crates/doctor/src/finding.rs`, `checks/vhdx_bloat.rs`, `checks/wslconfig_memory.rs`, `render/catalog.rs`, snapshots, `README.md`

**Estimated scope:** Medium (작은 변경이 여러 파일)

---

## Phase 1: git-autocrlf로 전체 경로 관통

## Task 2: remedy 골격과 git-autocrlf 계획

**Description:** `crates/remedy`를 만들고 `Plan`, `Step`, `GitScope`, `Refusal`, `FixOptions`, `plan()`을 정의한다. `plan("git-autocrlf", …)`는 doctor로 다시 판정한 뒤, `git -C <cwd> config --show-scope --get core.autocrlf`로 범위를 알아내 `SetGitConfig { scope, repo, from, to: "input" }`을 만든다. 고칠 수 없는 경우는 `Refusal`.

**Acceptance criteria:**
- [x] scope 3종(system → needs_sudo, global, local → repo 경로) 계획 테스트 (Success Criteria 1 일부)
- [x] 거부: Ok → `NothingToFix`, Unknown → `Unknown(reason)`, `vhdx-bloat`·`mnt-c-repo` → `NotSupported`, 모르는 id → `NotSupported` (Success Criteria 8)
- [x] `plan()`은 `FakeRunner` 호출 기록상 읽기 명령만 부름

**Verification:** 공통 Verification ✅ (remedy 9, doctor 81, probe 99)

**Status:** ✅ done
- `git config --show-scope` 출력 형식을 실제로 확인(`-c`로 파일을 건드리지 않고): `<scope>\t<value>`, 미설정이면 exit 1.
- `worktree`·`command` scope는 `NotSupported`(V1이 바꾸는 범위는 system/global/local).
- scope 조회 결과가 더 이상 `true`가 아니면(스냅샷 이후 바뀜) `NothingToFix`.
- `page-cache`·`wslconfig-memory`는 Task 7·8 전까지 "not implemented yet" `NotSupported`로 정직하게 거부.

**Dependencies:** Task 1

**Files likely touched:** `Cargo.toml`(members), `crates/remedy/Cargo.toml`, `src/lib.rs`, `src/plan.rs`, `src/fixes/git_autocrlf.rs`

**Estimated scope:** Medium

## Task 3: Executor·Journal과 적용

**Description:** `Executor` trait(`write_file_atomic`, `remove_file`, `run_interactive`)과 `FakeExecutor`(`testing` feature, 호출 기록), `RealExecutor`를 만든다. `Journal`은 state 디렉터리(`$XDG_STATE_HOME/wsl-doctor` 또는 `~/.local/state/wsl-doctor`)에 백업을 쓰고 `journal.jsonl`에 pending → applied를 기록한다. `apply()`는 Step의 이전 상태를 다시 확인한 뒤 변경한다(git은 `run_interactive("git", [...])`, system 범위는 `sudo git ...`).

**Acceptance criteria:**
- [x] 적용 순서: 백업 저장 → pending 기록 → 변경 → applied. 백업 저장 실패 시 `Executor` 변경 호출 0회 (Success Criteria 4)
- [x] apply 직전 현재 값이 `from`과 다르면 `Changed`로 멈춤 (변경 0회) — 값이 사라진 경우도
- [x] pending 항목이 남아 있으면 새 apply를 거부하고 알림; state 디렉터리는 0700으로 생성

**Verification:** 공통 Verification (Journal은 `tempfile` 디렉터리로) ✅ (remedy 22, doctor 81, probe 99)

**Status:** ✅ done
- spec 변경(`3482c71`): apply/undo가 `&System`을 받아 적용 직전 현재 상태를 다시 읽음, 백업은 journal의 pending 이벤트 안의 steps(별도 backups/ 없음), journal은 추가만 하는 이벤트 로그, `Step.key`는 String.
- 명령 실패 시 `failed` 이벤트를 남겨 pending으로 남지 않게 함. `failed` 기록조차 실패하면 pending이 남아 다음 실행을 막는다(보수적).
- 변이 확인: 이전 상태 확인 건너뛰기 → 2개 테스트가 잡음, 변경을 pending 기록보다 먼저 → 3개 테스트가 잡음.
- `EditFile`·`DropCaches`의 apply는 Task 7·8 전까지 `NotImplemented`.

**Dependencies:** Task 2

**Files likely touched:** `src/exec.rs`, `src/testing.rs`, `src/journal.rs`, `src/apply.rs`, `crates/remedy/Cargo.toml`

**Estimated scope:** Medium

## Task 4: 되돌리기

**Description:** `plan_undo()`는 아직 되돌리지 않은 가장 최근의 `undoable` 기록을 고르고(되돌릴 수 없는 기록은 건너뛰며 그 사실을 반환), `undo()`는 현재 상태가 우리가 쓴 값과 같을 때만 이전 값으로 복원한다(git은 이전 값이 없었으면 `--unset`).

**Acceptance criteria:**
- [x] apply 후 undo → git 값이 원래와 같음(없던 값은 다시 없음) (Success Criteria 5, git 부분) — 원래 쓰인 대로(`TRUE`) 복원, 없던 값은 `--unset`
- [x] 그 사이 값이 바뀌었으면 undo가 변경 0회로 `Changed` (Success Criteria 6), 나중에 다시 되돌릴 수 있게 남음
- [x] 되돌릴 것이 없으면 `NothingToUndo`; 읽을 수 없는 저널 줄이 있으면 거부하고 줄 번호를 알림(journal에서 처리)

**Verification:** 공통 Verification ✅ (remedy 30, doctor 81, probe 99)

**Status:** ✅ done
- spec 변경: `plan_undo`는 `Result<UndoPlan, RemedyError>`(Pending·CorruptJournal도 알려야 해서), `RemedyError::NothingToUndo` 추가. `UndoPlan`은 원래 steps를 들고 undo가 반대 동작을 한다.
- 되돌릴 수 없는 더 새로운 기록(page-cache)은 건너뛰고 `skipped`로 반환 — CLI가 알린다(Task 5).
- 실패·되돌린 기록은 대상이 아님. `undoable` 값이 없는 기록은 보수적으로 되돌리지 않음.
- 변이: still-ours 확인 건너뛰기 → 잡음, 절대 건너뛰지 않기 → 잡음. 처음 만든 "undoable == Some(false)" 변이는 거의 같은 의미라 살아남았고, 차이 나는 경우(`undoable` 없음)를 테스트로 추가해 이제 잡음.

**Dependencies:** Task 3

**Files likely touched:** `src/journal.rs`, `src/apply.rs`, `src/plan.rs`

**Estimated scope:** Small–Medium

## Task 5: `wsl-doctor fix` / `undo` CLI

**Description:** 미리보기 렌더러(영어·한국어, doctor의 `Lang`)와 확인 함수(`y`/`yes`만 승인, 기본 No)를 `remedy`에 두고, 바이너리에 `fix <id> [--dry-run] [--memory <size>]`, `undo [--dry-run]`를 붙인다. stdin이 터미널이 아니면 적용 거부. 적용 후 다시 진단해 결과를 보여준다. 종료 코드는 spec대로.

**Acceptance criteria:**
- [x] `--dry-run`·거절(`n`, 빈 입력)·터미널 아님에서 `Executor` 호출 0회 (Success Criteria 3) — dry-run은 state 디렉터리도 만들지 않음
- [x] 미리보기 스냅샷(영어·한국어): 무엇이 어디서 어떻게 바뀌는지, sudo 필요 여부
- [x] 바이너리 테스트: `fix git-autocrlf --dry-run` 0, `fix vhdx-bloat` 2, 빈 저널 `undo` 0 — 모두 임시 `XDG_STATE_HOME`, state 생성 없음. "터미널 아님 → 거부 + 2"는 고칠 대상이 있어야 재현되므로 flow 단위 테스트로 검증(실제로 고칠 대상을 만들려면 시스템을 바꿔야 함)

**Verification:**
- [x] 공통 Verification (remedy 46, doctor 81, probe 99)
- [x] `cargo test --workspace --no-fail-fast -- --ignored --test-threads=1` (probe 11, 바이너리 7)

**Status:** ✅ done
- 흐름은 `remedy::cli`(입출력·터미널 여부·재진단을 주입)로, 바이너리는 실제 stdin/`IsTerminal`/stdout만 넘긴다.
- "고쳐졌다" = 다시 계획하면 `NothingToFix`. 적용했는데 아니면 exit 2.
- `Journal::at`(만들지 않고 읽기)과 `Journal::open`(적용 직전에만 생성) 분리.
- doctor의 `escape_control`을 공개해 미리보기의 경로·값에도 적용(spec Public Interface에 추가).
- 수동 확인(읽기 전용): `fix git-autocrlf --dry-run`·`fix wslconfig-memory --dry-run` → Nothing to fix(0), `fix mnt-c-repo`·`fix no-such` → 2, `undo --dry-run` → Nothing to undo(0), 한국어 출력 확인.

**Dependencies:** Task 4

**Files likely touched:** `src/render.rs`, `src/confirm.rs`, `crates/wsl-doctor/src/main.rs`, `crates/wsl-doctor/tests/real_system.rs`

**Estimated scope:** Medium

### Checkpoint A: 수정 1개 왕복 ✅ (2026-11-27)
- [x] 공통 Verification
- [x] **사람 승인 후** 실제 1회 (spec Success Criteria 10의 git 부분):
  - 전: `core.autocrlf` 어느 scope에도 없음(exit 1)
  - 에이전트가 `git config --global core.autocrlf true` → doctor가 Warn으로 감지
  - **사용자가 자기 터미널에서** `wsl-doctor fix git-autocrlf`(y) → `wsl-doctor undo`(y). 에이전트 셸은 터미널이 아니라 적용이 거부되므로(설계대로) 사람이 실행. `XDG_STATE_HOME`은 scratchpad 임시 폴더
  - 결과 값: undo 후 `global true`(fix 전 값으로 정확히 복원)
  - 저널(디렉터리 0700): `1 pending git-autocrlf [set_git_config global core.autocrlf true -> input]` → `1 applied` → `1 undone`
  - 에이전트가 `git config --global --unset core.autocrlf`로 테스트 전 상태 복원 → 다시 어느 scope에도 없음, doctor Ok
- [x] 사람 리뷰: 사용자가 실제 미리보기·확인 프롬프트를 보고 진행(추가 지적 없음)
- 관찰: `journal.jsonl` 파일 권한은 644(디렉터리가 0700이라 다른 사용자는 접근 불가). 파일도 0600으로 만들지는 후속 판단.

---

## Phase 2: 나머지 수정

## Task 6: `.wslconfig` 편집 함수

**Description:** `set_value(raw, section, key, value) -> String` 순수 함수. 대상 줄만 바꾸고(키 중복이면 마지막), 섹션이 없으면 끝에 추가, 원래 줄바꿈(CRLF/LF)과 BOM 유지, 빈 입력(파일 없음)이면 CRLF로 새로 만든다.

**Acceptance criteria:**
- [x] 이 PC의 실제 `.wslconfig` fixture에 `[experimental] autoMemoryReclaim=gradual`을 넣으면 diff가 추가된 줄(+섹션 헤더)뿐 (Success Criteria 2) — 기존 바이트는 그대로 앞부분, CRLF 두 줄만 추가
- [x] 키 있음·없음·섹션 없음·빈 입력·CRLF·LF·BOM·키 중복·주석 유지 테스트 (+ 마지막 줄 개행 없음, 다른 섹션의 같은 키, 들여쓰기·공백·키 철자 유지)
- [x] 결과를 probe의 `WslConfig::parse`로 다시 읽으면 의도한 값이 나옴

**Verification:** 공통 Verification ✅ (remedy 57, doctor 81, probe 99)

**Status:** ✅ done
- 섹션·키 인식은 probe 파서와 같은 규칙(trim 후 `[…]`, `=` 앞 키 대소문자 무시, 같은 키는 마지막).
- 변이: 첫 번째 중복 키를 바꾸게 → 잡음. "주석 줄 건너뛰기" 제거 → 살아남음: 주석 줄은 키 부분이 `#`/`;`로 시작해 어차피 일치할 수 없는 **죽은 코드**였으므로 테스트를 더하지 않고 코드를 지움.

**Dependencies:** Task 5

**Files likely touched:** `src/wslconfig_edit.rs`

**Estimated scope:** Small

## Task 7: wslconfig-memory 수정

**Description:** `reclaim-disabled` → `[experimental] autoMemoryReclaim=gradual`, `no-memory-limit` + `--memory` → `[wsl2] memory=<size>`. `EditFile { before, after }`로 계획하고, apply는 원자적 쓰기(파일 없으면 생성), undo는 원래 내용 복원(새 파일이면 삭제). `needs_wsl_restart = true`. `--memory` 값 검증(정수 + MB/GB).

**Acceptance criteria:**
- [x] 두 outcome의 계획, `--memory` 없음 → `NeedsValue`, 잘못된 값 → `InvalidValue`
- [x] fake + 임시 디렉터리로 apply → undo 왕복이 바이트 단위로 원래와 같음, 새로 만든 파일은 삭제 (Success Criteria 5)
- [x] 미리보기에 diff와 "Windows에서 `wsl --shutdown` 실행" 안내

**Verification:** 공통 Verification ✅ (remedy 74, doctor 81, probe 99)

**Status:** ✅ done
- 계획 시 `.wslconfig`를 다시 읽어(읽기 전용) `before`로 기록, apply/undo 직전에 파일 내용 전체를 비교. 파일이 그 사이 바뀌었으면 쓰지 않음(변이로 확인).
- `reclaim-disabled` + `--memory`는 한 번의 편집(spec 반영). `--memory`는 양의 정수 + MB/GB, 단위 대문자로 정규화, 0·앞자리 0·소수·공백·TB·셸 문자 거부.
- **실행해 보다 발견한 버그 수정:** `--memory lots`가 고칠 것 없는 상태에서 "Nothing to fix"(0)로 통과했다. 인자 검증을 판정보다 먼저 하고, 다른 점검에 `--memory`를 주면 거부하도록 바꿈(테스트 먼저). 이제 둘 다 exit 2.
- 미리보기: 파일 편집 아래에 `- 지워질 줄`/`+ 추가될 줄`(CR 제거, 이스케이프). 새 파일은 모든 줄이 `+`.
- 이 PC에서 dry-run(읽기 전용): wslconfig-memory는 고칠 것 없음, 실제 `.wslconfig`는 바이트 단위로 그대로.

**Dependencies:** Task 6

**Files likely touched:** `src/fixes/wslconfig_memory.rs`, `src/plan.rs`, `src/apply.rs`, `src/render.rs`

**Estimated scope:** Medium

## Task 8: page-cache 수정

**Description:** `large-cache` → `DropCaches`(`sync` 후 `sudo sysctl vm.drop_caches=1`), `undoable = false`. 적용 후 "reclaim이 꺼져 있는 한 다시 늘어난다" 안내. `plan_undo`는 이 기록을 건너뛰고 그 사실을 알린다.

**Acceptance criteria:**
- [x] 계획: needs_sudo, undoable false. fake 실행 기록이 `sync`, `sudo sysctl vm.drop_caches=1` (인자 배열)
- [x] undo가 page-cache 기록을 건너뛰고 이전 기록을 대상으로 함, 건너뛴 사실 안내 (Success Criteria 7)
- [x] 두 언어 미리보기·안내 문구

**Verification:** 공통 Verification ✅ (remedy 81, doctor 81, probe 99)

**Status:** ✅ done
- `sync`가 실패하면 `sysctl`을 실행하지 않음(변이로 확인). WSL 재시작 불필요.
- 적용 후 "reclaim이 꺼져 있으면 다시 늘어난다 → `wsl-doctor fix wslconfig-memory`" 안내(en/ko). 완료 문구에 undo 안내 없음.
- 손으로 고친 저널이 DropCaches를 undoable로 적어도 undo는 `CannotUndo`로 거부(아무것도 실행 안 함).
- undo의 "수정 #N(page-cache)는 되돌릴 수 없어 건너뜁니다" 출력을 CLI 테스트로 고정.
- 이 PC: `fix page-cache --dry-run`은 고칠 것 없음(캐시 약 26%). 한 번은 interop 멈춤으로 Unknown(exit 2)이 나왔고, 다시 실행하니 정상 — 알려진 3초 제한 동작.

**Dependencies:** Task 5

**Files likely touched:** `src/fixes/page_cache.rs`, `src/plan.rs`, `src/journal.rs`, `src/render.rs`

**Estimated scope:** Small–Medium

### Checkpoint B: 수정 3종
- [x] Success Criteria 1–8 (테스트 대응: 1 plan/wslconfig_edit/fixes, 2 `adding_a_section_to_the_real_file_…`, 3 cli dry-run·거절·터미널 아님, 4 `if_the_journal_cannot_be_written_nothing_is_changed`, 5 undo·wslconfig_memory 왕복, 6 `…changed…` 3종, 7 undo 건너뛰기·빈 저널, 8 plan Unknown·Ok·vhdx-bloat·mnt-c-repo)
  - 점검 중 발견: 계획의 "원자적 쓰기를 Linux 임시 디렉터리로 테스트"가 빠져 있었음 → `RealExecutor` 테스트 4개 추가(생성·교체 바이트 일치, rename 실패 시 대상 유지·임시 파일 없음, 삭제, 셸 없이 인자 그대로). rename 전 `sync_all` 추가.
- [x] 이 PC에서 `fix wslconfig-memory --dry-run`, `fix page-cache --dry-run`, `fix git-autocrlf --dry-run` → 모두 고칠 것 없음(0), `fix vhdx-bloat` → 거부(2), `undo --dry-run` → 되돌릴 것 없음(0). `.wslconfig` sha256 그대로, state 디렉터리 비어 있음.
- [x] drvfs(`/mnt/c`) 원자적 쓰기 실제 확인 여부 결정 → 사용자 결정: 확인. `crates/remedy/tests/drvfs.rs`(ignored) 1회 실행 통과(2026-11-30): %TEMP% 아래 새 폴더에서 BOM·CRLF 파일 생성·교체가 바이트 단위로 일치, 임시 파일 안 남음, 삭제·폴더 정리 확인. `.wslconfig` sha256 그대로.
- [x] 사람 리뷰 (2026-11-30 승인)

---

## Phase 3: 마무리

## Task 9: 남은 성공 기준, 실제 시스템 dry-run 테스트, README

**Description:** `sh -c` 없음 확인(Success Criteria 9), 실제 시스템 `#[ignore]` 테스트는 `--dry-run`만, README에 `fix`/`undo` 사용법·안전 장치·되돌리기 한계 추가. Checkpoint A의 실제 왕복 기록을 Success Criteria 10으로 정리.

**Acceptance criteria:**
- [x] `grep -rn '"sh"\|"-c"\|"bash"' crates/remedy/src crates/wsl-doctor/src` 0건 (테스트 제외)
- [x] 실제 시스템 dry-run 테스트 통과, 실제 파일 변경 없음(테스트 전후 `.wslconfig`·git 설정 비교)
- [x] README 갱신, 라이브러리 코드 `unwrap`/`expect` 없음 (Success Criteria 11 — workspace lint + clippy `-D warnings` 통과)

**Verification:**
- [x] 공통 Verification (remedy 85, doctor 81, probe 99)
- [x] `cargo test --workspace --no-fail-fast -- --ignored --test-threads=1` — 처음 두 번은 interop 멈춤으로 Windows 쪽 테스트가 실패(`interop_latency.py`: cmd.exe 140회 중 2회 10초). 세 번째 실행에서 probe 11, drvfs 1, real_system 9 모두 통과. 전후 `.wslconfig`·`~/.gitconfig` sha256 같음.

**Status:** ✅ done
- 새 실제 시스템 테스트: 수정 3종 + `--memory 4GB` + `undo`의 `--dry-run`이 파일을 바꾸지 않고 state를 만들지 않음, 터미널 없이 `y`를 넣어도 바뀌지 않음.
- 테스트 설계 수정: 비교할 경로를 테스트마다 한 번만 조회(전후에 따로 조회하면 interop 멈춤 한쪽만 걸려 목록이 달라짐). 프로필을 못 읽으면 "rerun once"로 실패.
- Success Criteria 10 기록: `fix git-autocrlf --dry-run` 고칠 것 없음(0). global `core.autocrlf=true` 임시 설정 → 사용자가 자기 터미널에서 `fix`(y) → `undo`(y) → 저널 pending→applied→undone, 값 `true` 복원 → `--unset`으로 원래(미설정) 상태 확인 (2026-11-27, Checkpoint A). `.wslconfig`는 `--dry-run`만, 바이트 그대로.
- 관찰(바꾸지 않음): 점검 결과가 ok일 때 `fix wslconfig-memory --memory 4GB`는 "고칠 것 없음"이며 `--memory`를 무시한다. spec대로(수정은 발견된 문제만 고침)지만, 이미 정한 상한을 바꾸는 용도로 오해할 수 있다 → `/review`에서 판단.

**Dependencies:** Task 7, Task 8

**Files likely touched:** `crates/wsl-doctor/tests/real_system.rs`, `README.md`, `tasks/todo.md`

**Estimated scope:** Small–Medium

### Checkpoint C: remedy 완료
- [x] Success Criteria 1–12 (12는 리뷰 R1로 추가)
- [x] Definition of Done → `/review` (2026-11-30, 독립 리뷰어, HEAD 12a6380): Request changes — Critical 0, Required 4

**Review 결과와 처리**
- R1 끊긴(pending) 수정을 풀 방법이 없음 → 사용자 결정 "자동 판정 + 확인". spec 먼저(`587e0c3`), `plan_resolve`/`resolve` + CLI 흐름. 바꾸기 전 그대로 → `failed`, 쓴 그대로 → `applied`, 그 밖 → 거부 + 저널 경로. 터미널·`y`·`--dry-run` 규칙 동일, Executor 호출 없음. 깨진 저널도 경로를 보여줌. 변이 4개 모두 잡힘.
- R2 reclaim만 고쳐도 "아직 문제 있음"(exit 2) → 고친 outcome이 사라졌는지로 판정, 남은 결과는 이름을 알림(`8faeeb1`). 재진단 Unknown은 성공으로 안 침(테스트 추가로 변이 잡힘).
- R3 `undo`의 터미널 확인 테스트 없음 → 추가(`d8ded92`), 변이 M5 잡힘.
- R4 실제 시스템 "터미널 없음" 테스트가 무의미하고 위험 → 테스트가 만든 임시 git 설정(`GIT_CONFIG_GLOBAL`)으로 교체, stdout 미캡처 버그도 수정(`32f5665`). 확인 제거 변이 잡힘(임시 파일만 바뀜).
- 열린 질문(ok일 때 `--memory` 무시) → 리뷰어 판단대로 동작 유지, "적용하지 않았다 + 현재 값 + 직접 편집" 안내(`87e64d9`).
- Nit: check_id 제어 문자 이스케이프(argv·저널 모두, 변이 3개 잡힘, `87e64d9`).

**재검토 (2026-11-30, 독립 리뷰어, HEAD 4cf27cc): Approve — Critical 0, Required 0.** 변이 26개 중 20개 잡힘. 선택 제안을 모두 반영:
- [x] `y` 뒤 기록 직전 재판정: `resolve(resolution, sys, journal)`. 다르면 `JudgmentChanged`, 기록하지 않음(다른 터미널에서 같은 수정이 끝난 경우)
- [x] 살아남은 변이 4개를 테스트로 잡음: M3(step 여러 개가 섞인 상태), M5(이전 수정이 있는 저널), M10(저널 쓰기 실패), M15(끊긴 수정 메시지의 check_id 이스케이프). 새 재판정을 지운 변이도 잡힘
- [x] README·spec: `--dry-run`도 저널을 먼저 읽음(깨졌으면 경로와 함께 종료 코드 2)
- [x] Nit: 저널 한 번만 파싱(`pending_in`), 문구 "it has not changed anything yet"
- M22(동작이 같은 변이)는 그대로 둠. M26은 O4로 남김

**후속(이번 범위 밖, 사용자 결정)**
- [ ] O1 undo 후 `undone` 기록 실패 시 이후 undo가 막힘 → 모든 step이 이미 before면 실행 없이 `undone` 기록, "되돌렸지만 기록 못 함"을 따로 보고
- [ ] O2 apply 후 `applied`/`failed` 기록 실패 보고가 부정확 → 두 오류를 담는 전용 variant
- [ ] O3 재진단 중 interop 멈춤 → "적용함, 재확인 못 함(이유)"로 안내
- [ ] O4 원자적 쓰기(inode 바뀜) 테스트, `undo()` 자체의 pending 확인 테스트(cockpit이 직접 호출)
- [ ] O5 git include·`~/.config/git/config`: `--show-origin`으로 원래 파일에 읽고 쓰기, include면 거부
- [ ] Nit: 미리보기 diff가 중복 줄·섹션 맥락을 못 보여줌, `NotImplemented("an empty command")` 이름, wslconfig 판정을 다시 읽은 파일로

---

## Carried over (from probe)
- [ ] `RealRunner` 타임아웃이 손자 프로세스 pipe에도 지켜지게 (reader 결과를 채널 + `recv_timeout`) — 출처: `tasks/archive/probe-todo.md` Review 절, spec/SPEC-probe.md Out of Scope. remedy 작업과 독립
