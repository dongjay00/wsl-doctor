# Tasks: cockpit — V1

Source spec: spec/SPEC-cockpit.md
Plan: tasks/plan.md

공통 Verification (모든 작업):
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings` (종료 코드를 직접 확인 — 파이프 금지)
- `cargo fmt --all -- --check`

**안전 규칙 (모든 작업):** 자동 테스트는 실제 터미널·`/proc`·Windows·sudo를 건드리지 않는다(가짜 `Screen`, 가짜 흐름, FakeFs/FakeRunner). cockpit은 시스템을 직접 바꾸지 않는다. TUI에서 실제 적용(`y`)은 별도 승인 전까지 하지 않는다.

---

## Phase 0: doctor 공개 함수

## Task 1: `finding_text` / `summary_line` 공개

**Description:** `render_text` 안의 "한 결과의 문구 채우기"(요약·근거·조치, Unknown 이유)와 요약 줄을 공개 함수로 꺼내고, `render_text`가 그것을 쓰게 한다. cockpit Doctor 탭이 `check`와 같은 문구를 쓰기 위해서다.

**Acceptance criteria:**
- [x] `pub struct FindingText { summary, evidence: Option, action: Option }`, `pub fn finding_text(&Finding, Lang) -> FindingText`, `pub fn summary_line(&Report, Lang) -> String` (spec "doctor에 필요한 것")
- [x] Unknown → summary가 "could not check: <reason>"(이스케이프됨), 카탈로그에 없는 outcome → summary = outcome
- [x] 기존 `check` 텍스트 스냅샷이 바이트 단위로 그대로 (SC 9)

**Verification:**
- [x] 공통 Verification, 새 함수 단위 테스트(en/ko, Unknown, 근거 없는 메시지)

**Status:** ✅ done — `render_text`가 `finding_text`/`summary_line`을 쓰도록 바꿈. 기존 en/ko 텍스트 스냅샷 변화 없음. 테스트 4개 추가(doctor 85).

**Dependencies:** None

**Files likely touched:** `crates/doctor/src/render/text.rs`, `render/mod.rs`, `spec/SPEC-doctor.md`(인터페이스 줄)

**Estimated scope:** Small

---

## Phase 1: 뜨고 닫히는 TUI

## Task 2: cockpit 골격과 터미널 복구

**Description:** `crates/cockpit` crate(ratatui 0.30, crossterm 0.29)를 만들고, 인자 없는 `wsl-doctor`가 터미널이면 빈 탭 화면(윗줄 탭, 아랫줄 키 안내)을 띄우게 한다. `q`/`Esc`/`Ctrl-C`로 종료, 탭 전환, 60×16 미만 안내. 터미널 복구(guard + panic hook)와 `Screen` trait을 여기서 만든다.

**Acceptance criteria:**
- [x] `App` + `update(&mut App, Event) -> Vec<Effect>`: 탭 키(`1`/`2`/`Tab`/`Shift-Tab`), 종료 키 → `Quit` (단위 테스트)
- [x] `draw`: 탭 표시, 키 안내, 60×16 미만 "너무 작음" — en/ko `TestBackend` 스냅샷 (SC 7 일부)
- [x] 바이너리: 인자 없음 + stdin·stdout 터미널 → `cockpit::run`, 아니면 도움말(stderr) + 2. `check`/`fix`/`undo` 기존 테스트 그대로 (SC 1)
- [x] 정상 종료·오류 반환·패닉 모두 터미널 복구: guard/hook 경로를 fake `Screen`으로 테스트 (SC 6)

**Verification:**
- [x] 공통 Verification
- [x] 실제: `wsl-doctor < /dev/null` → 종료 코드 2, `wsl-doctor | cat` → 2
- [x] 수동: `wsl-doctor` 띄우고 `q` → 터미널 정상(`stty -a`로 raw 아님 확인)

**Status:** ✅ done
- crossterm은 ratatui 0.30.2가 다시 내보내는 `ratatui::crossterm`(0.29.0)을 쓴다 — 버전이 하나로 고정되고 직접 의존성이 필요 없다.
- 시작은 `ratatui::try_init`(raw 모드, 대체 화면, 복구 panic hook), 끝은 `Restore` guard(Drop → `Screen::suspend`). 초기화가 중간에 실패해도 `ratatui::restore`.
- 테스트: app 5, 키 해석 1, 루프 2, 복구(정상·오류·패닉) 1, 화면 스냅샷 3 + 크기 경계 2 (cockpit 14). 바이너리: 터미널 없음 → 도움말 + 2, stdin만 pty(`script`) → 도움말 + 2, `#[ignore]` pty에서 TUI 시작 → `q` → 0, 대체 화면 진입·나감 각 1회.
- 변이: Restore Drop 무력화, 터미널 확인 제거, stdout 확인 제거 → 모두 잡힘(마지막은 pty 테스트를 추가해서).
- 실제: `< /dev/null` → 2, `| cat` → 2, pty에서 `q` 후 `stty -a`에 `icanon`·`echo`(raw 해제 확인).
- 교훈: 변이 실험 뒤에는 바이너리를 다시 빌드한다(마지막 변이 빌드가 target에 남아 있었다).

**Dependencies:** None (T1과 독립)

**Files likely touched:** `Cargo.toml`, `crates/cockpit/{Cargo.toml,src/lib.rs,app.rs,view/chrome.rs,text.rs,runtime.rs}`, `crates/wsl-doctor/{Cargo.toml,src/main.rs}`, 통합 테스트

**Estimated scope:** Medium

## Task 3: Live 탭

**Description:** 1초 tick마다 `live_snapshot(&sys, prev, 10)` + `root_disk(&sys)`를 모아 Live 탭에 메모리·캐시·스왑 게이지, CPU, 디스크, Top 10을 그린다.

**Acceptance criteria:**
- [x] 정의대로 계산: 사용 = total − available, 캐시 = cached + buffers + sreclaimable(≥30% 표시), 스왑(0이면 "no swap"), CPU 첫 tick `—`, 게이지 70/90% 색 경계 (단위 테스트, 경계값 바로 아래·정확히·위)
- [x] `Unavailable` 항목은 그 자리에 이유, 나머지는 정상 표시 (스냅샷)
- [x] 프로세스 이름의 제어 문자 이스케이프 (스냅샷, SC 8 일부)
- [x] Live 갱신은 FakeRunner 호출 0회 (SC 2)
- [x] 높이가 모자라면 Top 목록이 들어가는 만큼만

**Verification:**
- [x] 공통 Verification, Live 스냅샷 en/ko(정상, 일부 Unavailable, 첫 tick, swap 없음)

**Status:** ✅ done
- 흐름: `TerminalEvents`가 1초마다 `Tick` → `update`가 `RefreshLive` → runtime이 `Services::live(prev)` → `Event::Live`. 시작할 때 첫 그리기 전에 한 번 수집. 밀린 tick은 몰아서 내지 않음(`key_wait`).
- 수집은 `cockpit::live::collect`(`live_snapshot` + `root_disk`), 계산(`memory_used`, `cache`, `swap_used`, `ratio`, `level`)은 순수 함수.
- 프로세스 목록은 ratatui `Table` — 한국어 머리글(`이름`, 폭 2)도 열이 맞는다. RSS는 MiB(GiB로는 작은 프로세스가 0.0).
- 테스트 +18 (cockpit 32): 수집 시 FakeRunner 0회(SC 2), 경계값(70/90%, 캐시 30%), prev 전달, 첫 그리기 전 수집, tick 대기, 스냅샷 en/ko·Unavailable, 첫 tick·스왑 없음, 이스케이프, 작은 화면.
- 변이 9개 모두 잡힘. 실제: pty에서 3.5초 실행 → 실제 GiB/MiB 값과 바뀌는 CPU %, `q` → 0.

**Dependencies:** Task 2

**Files likely touched:** `crates/cockpit/src/{app.rs,view/live.rs,runtime.rs,text.rs}`, snapshots

**Estimated scope:** Medium

### Checkpoint A: Live
- [x] 자동 테스트·clippy·fmt
- [x] 사람: 이 PC에서 `wsl-doctor` → Live 갱신, 탭 전환, 창 크기 변경, `q`/Ctrl-C 후 터미널 정상

---

## Phase 2: Doctor와 수정

## Task 4: Doctor 탭

**Description:** 진단 스레드(`System` 팩토리 → `static_snapshot` → `run_all`, 세대 번호, 동시에 하나)로 시작할 때와 `r`에 진단하고, Doctor 탭에 목록(DISPLAY_ORDER, `[f]` 표시)·상세(`finding_text`)·요약 줄(`summary_line`)·`checking…`/마지막 진단 시각을 그린다.

**Acceptance criteria:**
- [x] 진단 완료 이벤트가 오지 않아도 탭 전환·선택·종료가 처리됨 (SC 3)
- [x] `r`: 진단 중이면 무시, 아니면 `StartDoctor`. 오래된 세대 결과는 버림 (단위 테스트)
- [x] 선택 `↑↓`/`k j`, 끝에서 멈춤, 재진단 후 같은 check_id 선택 유지(없으면 첫 항목)
- [x] 스냅샷: 진단 전, 결과 5종 섞임, Unknown 선택, 재진단 중(이전 결과 + `checking…`), 좁은 화면(목록 위·상세 아래) — en/ko

**Verification:**
- [x] 공통 Verification

**Notes (구현):**
- 결과는 `Services::doctor_done()`을 매 루프 확인(최대 ~250ms 지연). 스레드가 답 없이 죽으면 "the checks stopped unexpectedly" 오류로 끝나 `checking…`에 갇히지 않음.
- 진단 시각은 진단 스레드에서 `date +%H:%M:%S`로 얻음(std에 시간대 없음, 새 의존성 피함). `HH:MM:SS` 형식만 받아들이고, 실패하면 `checked`만 표시.
- 안쪽 폭 100 이상이면 목록·상세 나란히(세로 구분선), 아니면 위아래. 선택 행에 `>` 표시(색 없이도 보이게).
- 알려진 한계: 진단 스레드가 panic하면 ratatui panic hook이 터미널을 복구해 버림(정상 경로에서 panic 없음). → Task 6에서 해결.

**Dependencies:** Task 1, Task 2

**Files likely touched:** `crates/cockpit/src/{app.rs,view/doctor.rs,runtime.rs,text.rs}`, snapshots

**Estimated scope:** Medium

## Task 5: `f` / `u` 일시 정지 흐름

**Description:** `f`(조건 충족 시)와 `u`가 `Suspend(Action)`을 내고, runtime이 suspend → (fix면 새 `static_snapshot`, `no-memory-limit`이면 메모리 값 입력) → remedy `run_fix`/`run_undo`(실제 터미널) → "Press Enter to return…" → resume → 결과 줄(done/declined/failed) → 재진단을 한다.

**Acceptance criteria:**
- [x] `f` 조건: InWsl + Warn/Info + 진단 중 아님 → `Suspend(Fix)`, 그 밖 각 경우(고칠 수 없음/이미 괜찮음/확인 불가/진단 중)는 이유가 든 결과 줄만 (SC 4)
- [x] 순서: suspend → 흐름 → Enter 대기 → resume → `StartDoctor`, 흐름이 오류여도 resume (fake `Screen` + 가짜 흐름, SC 5)
- [x] 메모리 입력은 `no-memory-limit`에서만, 빈 값이면 remedy를 부르지 않음 (SC 5)
- [x] 일시 정지 중 도착한 진단 결과는 버림. 복귀 전 남은 터미널 이벤트를 비움
- [x] 흐름은 `run_fix`/`run_undo`만 부른다(`dry_run=false`, interactive는 실제 stdin 기준) — 우회 경로 없음

**Verification:**
- [x] 공통 Verification
- [x] 수동(Checkpoint B에서): `f` → 미리보기 → `N`, `u` → 되돌릴 것 없음

**Notes (구현):**
- 흐름은 `cockpit::run(lang, flow)`로 주입: 바이너리의 `run_fix_command`/`run_undo_command`(= `fix`/`undo` 명령과 같은 코드, `dry_run=false`).
- 메모리 입력을 "Checking…"(스냅샷 수집)보다 먼저 받음 — spec 순서 갱신.
- 복귀 후 전체 다시 그리기는 `Terminal::clear` 대신 새 `Terminal`(+ resume에서 화면 지움). `clear`는 커서 위치를 터미널에 물어서, 응답 없는 터미널(pty)에서 TUI가 오류로 끝났음 — 실제 실행에서 발견, `u_hands_the_terminal_to_undo_and_comes_back`(ignored pty 테스트)가 잡음.
- pty 테스트에 크기(`stty cols 100 rows 30`)를 줌. 크기 0이면 아무것도 안 그려져 "drew the title" 확인이 명령줄 글자로 통과하던 약한 검사였음.

**Dependencies:** Task 4

**Files likely touched:** `crates/cockpit/src/{app.rs,runtime.rs,text.rs}`, `crates/wsl-doctor/src/main.rs`(흐름 클로저 연결)

**Estimated scope:** Medium

### Checkpoint B: 수정 흐름
- [x] Success Criteria 1–7
- [x] 사람: Doctor 탭 확인, `f`로 미리보기까지 간 뒤 `N` → 아무것도 안 바뀜(`.wslconfig`·`~/.gitconfig` sha256 전후 비교), `u` → 되돌릴 것 없음. 실제 적용(`y`)은 하지 않음

---

## Phase 3: 마무리

## Task 6: 남은 성공 기준, README, doctor spec 반영

**Description:** SC 1–11을 테스트에 하나씩 대응시키고 빈 곳을 메운다(en/ko 스냅샷 완전성, 시스템 텍스트 이스케이프). README에 TUI 사용법·키·일시 정지 흐름을 쓰고, `SPEC-doctor.md`의 "인자 없으면 도움말"을 cockpit 규칙으로 고친다.

**Acceptance criteria:**
- [x] SC 1–11 각각에 대응 테스트 또는 사람 확인 기록 (아래 표)
- [x] README: Status, Usage(`wsl-doctor`), 키 표, 수정·되돌리기는 remedy 흐름을 그대로 쓴다는 설명, 크레이트 표에 cockpit
- [x] `SPEC-doctor.md` 인자 없음 줄 갱신, capability map 상태

**Verification:**
- [x] 공통 Verification, `cargo test --workspace -- --ignored --test-threads=1`(기존 실제 시스템 테스트 회귀 없음) — cockpit·no_args·remedy·doctor 통과. probe 실제 시스템 테스트 4개는 interop 멈춤으로 timeout(이 시점 `cmd.exe /c echo`가 10초 안에 안 끝남, probe 코드 변경 없음 — 알려진 한계)

**SC 대응:**
| SC | 근거 |
|---|---|
| 1 | `no_args.rs`(도움말·2, stdin만 터미널이면 도움말, pty에서 TUI 뜸·`q`), 기존 check/fix/undo 테스트 |
| 2 | `live::collecting_reads_proc_and_the_disk_but_runs_no_command`, `runtime::live_data_is_collected_before_the_first_draw_and_on_each_tick`, `the_key_wait_ends_when_the_tick_is_due` |
| 3 | `runtime::keys_are_handled_while_the_checks_never_finish`, `app::keys_work_while_a_run_has_not_finished` |
| 4 | `app::f_on_a_fixable_warning_suspends_for_its_fix`, `f_on_an_info_with_a_fix_suspends_too`, `f_says_why_when_there_is_nothing_it_can_run`, `f_waits_for_a_run_in_progress`, `f_without_results_says_so` |
| 5 | `runtime::f_steps_aside_runs_the_fix_and_checks_again`, `the_exit_code_becomes_the_outcome`, `a_missing_memory_limit_is_asked_for_and_passed_on`, `an_empty_memory_limit_runs_nothing`, `without_the_terminal_nothing_runs` |
| 6 | `runtime::the_terminal_is_restored_on_return_error_and_panic`, `a_panic_on_the_check_thread_leaves_the_terminal_hook_alone`, pty `q` 테스트, Checkpoint A(사람) |
| 7 | `chrome::a_small_terminal_shows_only_a_notice`, `the_minimum_size_shows_the_full_screen`, Checkpoint A(창 크기 변경) |
| 8 | 스냅샷 en/ko: Live, Doctor 6종, 작은 화면, 결과 줄. 이스케이프: `control_characters_in_process_names_are_escaped`, `an_unknown_finding_selected_shows_its_reason_escaped`, `a_failed_run_after_a_report_shows_the_escaped_reason_on_top` |
| 9 | doctor 기존 `check` 스냅샷 그대로(Task 1) |
| 10 | Checkpoint A·B(사람) |
| 11 | clippy 0, fmt 0, workspace lint(`unwrap_used`/`expect_used` warn, 테스트만 허용) |

**Notes (구현):**
- 한국어 줄바꿈이 오른쪽 테두리를 덮던 문제: ratatui 0.30.2 `WordWrapper`가 한 칸 남은 자리에 2칸 글자를 넣어 한 칸 넘침(`pending_word_overflow`가 새 글자 폭을 안 셈). 줄바꿈하는 모든 Paragraph를 한 칸 좁혀 그림(`view::wrapped`). `wrapped_korean_never_covers_the_right_border`(폭 60–130 전부)가 잡음. 기존 스냅샷 `mixed_results_side_by_side`(ko)에 이 결함이 찍혀 있었음 — 갱신.
- 진단 스레드 panic(Task 4의 알려진 한계): panic hook을 `without_check_panics`로 감싸 진단 스레드에서는 ratatui hook(터미널 복구 + 메시지 출력)을 건너뜀. 스레드는 `catch_unwind`로 panic 메시지를 "the checks stopped unexpectedly: …" 오류로 보냄.

**Dependencies:** Task 5

**Files likely touched:** `README.md`, `spec/SPEC-doctor.md`, `crates/cockpit/src/**` 테스트, snapshots

**Estimated scope:** Small–Medium

### Checkpoint C: cockpit 완료
- [x] Success Criteria 1–11
- [x] Definition of Done → `/review`

## Review (2026-12-01, 독립 리뷰어, `c77fe14..421f1f4`): Approve with one required change
- [x] R1 `f`/`u` 흐름 동안 커서가 숨겨져 있음(ratatui가 그릴 때 숨기고 `try_restore`는 안 켬) → `suspend`에서 `cursor::Show`. pty 테스트가 "TUI 나감 → 커서 보임 → 프롬프트" 순서 확인(수정 전 실패 확인)
- [x] O1 TUI 흐름이 `--dry-run`으로 바뀌어도 잡는 테스트 없음 → `tui_command(Request) -> Command`로 빼고 CLI와 같은 `run_command`로 실행, 단위 테스트(변이 2개 잡힘)
- [x] O2 `f`/`u` 복귀 시 버린 진단 스레드가 뒤에서 계속 돎 → 문서만: spec 진단 스레드 규칙, `DoctorThread` 주석(사용자 결정)
- [x] N1 Live의 "unavailable: 이유" 이스케이프 테스트 없음 → 게이지·프로세스 두 곳 테스트(변이 2개 잡힘)
- [x] N2 Live 탭에도 `↑↓`·`f` 안내 → 탭별 키 안내(사용자 결정), Live 스냅샷 4개는 안내 줄만 바뀜
- [x] N3 spec의 `run(env: RunEnv)` → `run(lang, flow)`
- FYI(조치 안 함): 오래된 `needs_memory`면 remedy가 거부(안전), `f`/`u` 직후 1ms 미만 타이핑이 프롬프트로 감(CLI와 같음), 프로세스 전체 panic hook

---

## Carried over (from remedy review — 사용자가 후속으로 미룸, `tasks/archive/remedy-todo.md` Checkpoint C)
- [x] O1 undo 후 `undone` 기록 실패 시 이후 undo가 막힘 → 모든 step이 이미 before면 실행 없이 `undone` 기록, "되돌렸지만 기록 못 함"을 따로 보고 — 완료(2026-12-01): `Undone::{Reverted, AlreadyReverted}`, `UndoneNotRecorded`. 변이 4개 잡힘
- [x] O2 apply 후 `applied`/`failed` 기록 실패 보고가 부정확 → 두 오류를 담는 전용 variant — 완료(2026-12-01): `AppliedNotRecorded`, `FailedNotRecorded`(변경 오류와 기록 오류 둘 다). 테스트는 변경 중에 저널을 읽기 전용으로 만드는 executor로 재현(수정 전 실패 확인)
- [x] O3 재진단 중 interop 멈춤 → "적용함, 재확인 못 함(이유)"로 안내, 종료 코드 0(사용자 결정, 2026-12-01). 변이 3개 잡힘
- [x] O4 원자적 쓰기(inode 바뀜) 테스트, `undo()` 자체의 pending 확인 테스트 — 완료(2026-12-01): 제자리 쓰기 변이, `undo()` pending 확인 제거 변이 둘 다 잡힘
- [x] O5 git include·`~/.config/git/config` — 완료(2026-12-01, 사용자 결정: 거부): `--show-scope --show-origin --get`과 `--no-includes` 결과가 다르면 include로 거부, global이면 `~/.gitconfig`가 있는데 값이 다른 파일에 있으면 거부(`GIT_CONFIG_GLOBAL`이면 검사 안 함, HOME 없으면 거부). 변이 4개 잡힘. 실제 git으로 임시 HOME 4가지 `--dry-run` 확인(일반·XDG만 → 미리보기, include·XDG+gitconfig → 거부, 파일·state 그대로). 키가 그 사이 사라졌으면 "고칠 것 없음"
- [x] Nit: 미리보기 diff가 중복 줄·섹션 맥락을 못 보여줌 — 줄 순서 diff(LCS) + 바뀐 줄 위에 `[section]`. 변이 3개 잡힘
- [x] Nit: `NotImplemented("an empty command")` → `EmptyCommand`(내부 오류)
- [x] Nit: wslconfig 판정을 다시 읽은 파일로 — 점검 뒤 사용자가 넣은 `memory`를 덮어쓰던 결함. 변이 잡힘

## Carried over (from probe)
- [x] `RealRunner` 타임아웃이 손자 프로세스 pipe에도 지켜지게 (reader 결과를 채널 + `recv_timeout`) — 출처: `tasks/archive/probe-todo.md` Review 절, spec/SPEC-probe.md Out of Scope — 완료(2026-12-01): 같은 기한으로 출력 대기(`recv_timeout`), 넘기면 `Timeout`. 테스트: `sh -c 'sleep 3 & echo'`가 500ms 제한에서 2초 안에 Timeout(수정 전 3.96초 후 Ok), 기한 무시 변이 잡힘

## Re-review of the deferred fixes (2026-12-01, 독립 리뷰어, `621e4dd..c636bea`): Request changes → 반영
- [x] R1 O5가 비ASCII·`"` 경로(git이 따옴표로 감쌈)에서 정상 경우를 거부 → `-z`로 질의. 실제 git으로 한글·따옴표 HOME 미리보기, include는 거부 확인
- [x] R2 O1 "이미 되돌림"이 `/mnt/c`가 안 보일 때 새로 만든 파일을 지워진 것으로 기록 → 폴더가 있을 때만. `EditFile` 분기 테스트 추가(리뷰어 변이 살아남았던 곳, 이제 잡힘)
- [x] O-a "이미 되돌림" git 판정을 `--no-includes`로 → **전제가 틀려 되돌림**(3차 리뷰): 범위를 지정한 `git config --global/--local/--system`은 기본으로 include를 따라가지 않음(git 2.43 임시 HOME 확인: `--global --get`=input, `--includes`=true). 원래 `current_git_value`가 이미 그 값. `direct_git_value`·가짜 테스트 삭제, 사실을 주석·spec에 기록. O5의 `--no-includes`는 범위 없는 질의라 필요함(그대로)
- [x] O-b 미리보기 diff 표 크기: 앞뒤 공통 줄 제외 + 2^20칸 넘으면 나열. ⚠ 처음 쓴 테스트(4만 줄)는 변이를 넣으면 표가 ~12.8GB가 되어 메모리를 다 써 세션이 끊김 → 3천 줄(최악 ~72MB)로 다시 써서 변이 2개 잡음
- [x] Nit BOM 뒤 `[wsl2]`도 섹션으로 인식, BOM은 출력 안 함
- [x] FYI probe 출력 대기 최소 50ms 여유(기한 직전 종료)
- [x] (이전부터 있던 문제) system scope: `GIT_CONFIG_SYSTEM`/`GIT_CONFIG_NOSYSTEM`이 있거나 값이 `/etc/gitconfig` 밖이면 거부(2026-12-01 사용자 결정 A). 변이 3개 잡힘, 실제 git `GIT_CONFIG_SYSTEM`+`--dry-run` 거부 확인. 알려진 한계: sudo가 다른 git(소스 설치)을 쓰는 경우는 못 잡음(README)

## 실제 시스템 테스트 (2026-12-01)
- [x] `cargo test --workspace -- --ignored --test-threads=1` — 사용자가 interop 회복 후 직접 실행, 모두 통과(HEAD `e498d7f`)

## Ship review (2026-12-01, `/ship`: code-reviewer · security-auditor · test-engineer, HEAD `80f3dde`) — GO after 2 fixes
- [x] (code-reviewer Required) undo 미리보기에서 삭제된 `[section]` 헤더가 맥락이 안 됨 → 추가·삭제 모두 맥락
- [x] (security Low) 미리보기의 git key 미이스케이프 → `escape_control`
- [x] (test-engineer) 살아남은 변이 A(진단 스레드 대체), B·H(stderr 수집) → 테스트 추가, 변이 잡힘

## V0.2 후보 (ship 리뷰에서 미룸) → `spec/SPEC-hardening.md`로 옮김(2026-12-01)
- [ ] (security Low) 저널 step 검증: V1 수정이 만들 수 있는 것만(`core.autocrlf`·`input`/`true`, 현재 `.wslconfig` 경로) — 조작된 저널이 undo로 임의 경로·sudo 임의 키를 바꾸는 것을 막기
- [ ] (security Low) 상태 폴더: 상대 `XDG_STATE_HOME` 무시, 기존 폴더 소유자·권한 확인, 저널을 `O_NOFOLLOW`로 열기
- [ ] (security Low) 원자적 쓰기 임시 파일: `create_new` + 임의 이름(+ `O_NOFOLLOW`)
- [ ] (security Info) `sudo git -C / config --system`, `[y/N]` 전 tty 입력 비우기, `cmd.exe /d`, Cf(bidi) 문자 이스케이프, `wslpath`에 `-`로 시작하는 값 거부, `--memory` 상한, stdout이 터미널 아닐 때 확인 요구
- [ ] (code-reviewer Optional) 같은 파일에 `core.autocrlf`가 여러 번 → 계획 단계에서 `--get-all`로 거부(지금은 `y` 뒤 git이 거부해 failed)
- [ ] (code-reviewer Optional) system scope undo 시점에도 `GIT_CONFIG_SYSTEM` 확인(또는 `--file /etc/gitconfig`로 읽기)
- [ ] (code-reviewer Nit) LCS 표를 평평한 Vec 하나로; `--memory` 안내의 현재 한도를 다시 읽은 파일에서
- [ ] (test-engineer) 남은 변이 N(죽은 스레드), C4(메모리 입력 읽기 실패) 테스트, resume 실패, 한국어 진단 탭·결과 줄 스냅샷, `TerminalEvents` tick 건너뛰기, probe 빈 입력 파서
- [ ] (test-engineer) 불안정 요인: pty 테스트 1초 고정 간격, `pgrep -f "sleep 7.317"`, root에서 권한 기반 테스트
