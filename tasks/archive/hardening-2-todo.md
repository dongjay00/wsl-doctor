# hardening-2 할 일

Source spec: spec/SPEC-hardening-2.md · Plan: tasks/plan.md · 브랜치 `v0.3-hardening-2`

## Task 1: `.wslconfig` 단계 내용 검증 (spec B, SC 3–4)
- [x] `before`/`after` 각각 64 KiB 이하, 넘으면 `UntrustedJournal`
- [x] `after` == `before`에 수정의 편집만 적용한 결과(reclaim이 바뀌면 `gradual`, memory가 바뀌면 `parse_memory` 통과) — 아니면 `UntrustedJournal`
- [x] 실제 `apply`로 만든 저널(BOM·CRLF, 새 파일, reclaim만, memory만, 둘 다)은 통과
- [x] 다른 키, 줄 추가·삭제, `gradual` 아닌 reclaim, 잘못된 memory, 큰 내용은 `plan_undo`·`plan_resolve` 모두 거부, Executor 0회

**Files:** `crates/remedy/src/{validate.rs,fixes/wslconfig_memory.rs,undo.rs,resolve.rs}`

- `check_recorded_edit`(fixes/wslconfig_memory.rs): 64 KiB 상한, `before`에 수정의 편집(`set_value`로 reclaim=`gradual`, `parse_memory`를 그대로 통과하는 memory)을 다시 적용해 `after`와 바이트 비교. `validate.rs` 경로 확인 뒤 호출
- 실제 `plan`→`apply`로 만든 저널 6가지(CRLF reclaim, reclaim+memory, memory만, 새 파일, BOM+LF, LF) 모두 통과. 기존 테스트 픽스처 셋은 수정이 쓸 수 없는 `after`("y" 등)라 실제 편집으로 바꿈
- 변이: 호출 빼기·크기 상한·최종 비교·memory 검증 → 잡힘. `gradual` 검사 빼기, reclaim 값을 `after`에서 가져오기는 각각 살아남음(서로를 최종 비교가 덮음 — 의도된 이중 방어), 둘을 함께 빼면 잡힘

## Task 2: 저널 크기 상한 (spec C, SC 5)
- [x] 4 MiB 초과 → `JournalTooLarge { path, size }`, 종료 코드 2, `--dry-run`에서도
- [x] 읽기는 상한+1 바이트까지만, 테스트는 작은 상한 주입

**Files:** `crates/remedy/src/{journal.rs,error.rs,cli.rs}`

- `events()` → `events_up_to(MAX_JOURNAL)`, `take(limit + 1)`로 읽고 넘으면 `JournalTooLarge { path, size, limit }`. 처음엔 읽은 바이트 수(limit+1)를 크기로 알렸음 — 테스트가 우연히 limit = size−1이라 못 잡음 → 실제 크기(`metadata`)를 알리고 상한보다 훨씬 큰 파일로 테스트
- CLI: 4 MiB+1(빈 줄만 — 상한이 없으면 빈 저널로 읽혀 계속 진행) → `fix --dry-run`·`undo` 모두 종료 코드 2, 경로. 실제 바이너리로 5 MiB 확인
- 변이 4개 잡힘(상한 없음, 하나 차이, 크기를 읽은 바이트로, `events()`가 상한 없이)

## Task 3: 보이지 않는 문자 확장 (spec A1–2, SC 1)
- [x] Cf 전체(Unicode 15.0 표) + 한글 채움 문자 + 이형 선택자 → `\u{...}`
- [x] 범위마다 첫·끝·바깥 한 칸 테스트, 맨 앞 BOM 규칙 그대로

**Files:** `crates/doctor/src/render/text.rs`

- `INVISIBLE` 범위 표(26개, Cf 15.0 + 한글 채움 문자 + 이형 선택자) + 이진 탐색. 테스트는 spec 목록을 따로 적어 범위마다 첫·끝은 바뀌고 바깥 한 칸은 그대로인지, 코드 표가 그 목록과 같고 정렬됐는지 확인. 기존 테스트의 "바깥" 예 U+206A는 Cf라 U+2070으로 바꿈
- 변이 4개 잡힘(범위 하나 빼기, U+206F→2069, 이진 탐색 방향 뒤집기, 맨 앞 BOM 이스케이프). 셸 함수의 변이 집계가 빈칸으로 나오는 문제 → 파이썬 드라이버(`scratchpad/mut.py`)로 재실행

## Task 4: 미리보기의 줄 맨 앞 BOM (spec A3, SC 2)
- [x] 파일 첫 줄 BOM은 지금처럼 숨김, 둘째 줄부터는 `\u{feff}`(스냅샷)
- [x] `diff_lines`·trim/cap은 건드리지 않음, 작은 입력만

**Files:** `crates/remedy/src/render.rs`

- `show_line`: 파일 첫 줄(주소로 판별)은 BOM 하나만 빼고, 그 밖의 줄 맨 앞 BOM은 `\u{feff}`. 섹션 머리말 문맥 줄도 같은 규칙(전에는 BOM을 모두 지움). 0.2.0은 첫 줄의 BOM도 그대로(보이지 않는 문자로) 내보냈음 — 테스트로 확인
- 기존 스냅샷 변화 없음. `diff_lines`·trim/cap 손대지 않음, 작은 입력만
- 변이 4개 잡힘(첫 줄 판별 항상 거짓·항상 참, BOM 반복 처리 빼기, 첫 줄의 BOM을 모두 빼기)

## Task 5: TUI 프롬프트 입력 비우기 (spec D, SC 6)
- [x] `cockpit::run`에 비우기 훅, `PlainConsole::ask`가 묻기 직전에 호출
- [x] 바이너리가 `tcflush` 훅을 넘김
- [x] 가짜 훅으로 순서 테스트 — pty 테스트는 넣지 않음(아래)

**Files:** `crates/cockpit/src/{lib.rs,runtime.rs}`, `crates/wsl-doctor/src/main.rs`, `crates/wsl-doctor/tests/no_args.rs`

- `cockpit::run(lang, flush_input, flow)`, `PlainConsole`이 `ask_on`(입출력 주입 가능)으로 프롬프트 → 비우기 → 읽기. 바이너리는 remedy와 같은 `flush_stdin`(`tcflush`)을 넘김
- 변이 2개 잡힘(비우기 빼기, 프롬프트 전에 비우기). 기존 pty `u` 테스트 통과
- pty 테스트 미추가(SC 6 "가능하면"): crossterm은 대기 중인 키를 한 번에 자기 버퍼로 읽으므로, 실제로 터미널 큐에 남는 키를 만들려면 TUI가 넘긴 뒤 프롬프트 전의 짧은 틈에 입력해야 함 → 시간에 기대는 불안정한 테스트가 됨. 바이너리 쪽 연결(`flush_stdin` 전달)은 읽기로만 확인

## Task 6: 테스트 빈틈 (spec E, SC 7)
- [x] 원자적 쓰기의 쓰기·권한·이름 바꾸기 실패 → 임시 파일 없음(실패 주입)
- [x] CLI: 0777 상태 폴더로 `fix --dry-run`·`undo` → `EXIT_FAILED`, `not safe to use`, 미리보기 없음, Executor 0회

**Files:** `crates/remedy/src/{exec.rs,cli.rs}`

- `replace_via_temp(path, fill)`로 권한·쓰기·sync·rename을 한 사슬로, 실패하면 임시 파일 삭제. 테스트는 `fill`이 반쯤 쓰고 실패 → 원래 파일 그대로, 임시 파일 없음(rename 실패는 기존 테스트)
- CLI: 0777 상태 폴더로 `fix --dry-run`·`undo` → 종료 코드 2, `not safe to use`, 미리보기 없음, Executor 0회, 저널 안 만듦(기존 동작, 테스트만 추가)
- 변이: 임시 파일 정리 빼기·`fill` 실패 무시·0o022 검사 빼기 → 잡힘(마지막은 저널·CLI 테스트 둘 다 실패 — 파이썬 드라이버 집계가 1로 나와 손으로 재확인)

### Checkpoint A
- [x] SC 1–8, 테스트·clippy·fmt·CI 초록(PR #4), `check` 텍스트가 0.2.0 릴리스 바이너리와 바이트 단위로 같음(en·ko, 2회)

## Task 7: 문서·spec 반영, PR
- [x] CHANGELOG `[Unreleased]`, README·가이드(영·한)에서 바뀐 거부 조건
- [x] `SPEC-remedy.md`·`SPEC-doctor.md`·`SPEC-cockpit.md` 반영, `SPEC-hardening-2.md` Status: implemented
- [x] PR → CI → `main` 머지 (PR #4, `8c715bb`)
