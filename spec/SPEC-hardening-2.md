# Spec Delta: hardening-2 — 0.2 리뷰에서 남은 보강

Status: implemented (2026-12-02, 0.3.0에 포함 예정) — 결과는 `SPEC-remedy.md`·`SPEC-doctor.md`·`SPEC-cockpit.md`에 반영
Version: 0.3.0의 첫 delta (V2 지도: `spec/capability-map.md` "V2 (0.3.0)")
Changes: `spec/SPEC-remedy.md`, `spec/SPEC-doctor.md`, `spec/SPEC-cockpit.md` (출시 후 반영)

## Objective
0.2.0 `/ship` 리뷰(2026-12-02, `tasks/todo.md` "/ship" 미룸 목록)에서 미룬 보강을 처리한다. 중심은 **0.2.0이 "남는 위험"으로 밝힌 것을 줄이는 것**이다: 조작된 저널의 `.wslconfig` 단계가 지금은 아무 내용이나 되돌릴 수 있다. 사용자와 확인 흐름(미리보기 + `y`)은 그대로다.

## Current Behavior (0.2.0)
- `escape_control`은 C0/C1/DEL, bidi(U+202A–202E, U+2066–2069), 폭 없는 문자(U+200B–200F), 맨 앞이 아닌 U+FEFF만 바꾼다. U+061C, U+2060–2064, 태그 문자(U+E0000–E007F), 한글 채움 문자(U+115F, U+1160, U+3164, U+FFA0) 등은 그대로 나간다(security-auditor Low #2, 실행으로 확인).
- remedy 미리보기는 diff의 각 줄을 따로 이스케이프하므로, `.wslconfig`의 **둘째 줄부터** 줄 맨 앞에 있는 BOM이 그대로 나간다.
- 저널의 `EditFile` 단계는 경로만 확인한다(`validate.rs`). `before`/`after` 내용과 크기는 제한이 없다 — 조작된 단계로 `undo`가 `kernel=` 같은 줄을 되살릴 수 있다(미리보기 + `y` 뒤).
- 저널을 크기 제한 없이 메모리로 읽는다(security-auditor Info #4).
- TUI가 터미널을 넘길 때 묻는 메모리 값·"Press Enter" 프롬프트는 미리 친 입력을 비우지 않는다(`[y/N]`은 비움).
- 테스트 빈틈: 원자적 쓰기 실패 시 임시 파일 정리(test-engineer gap 3), CLI 수준의 상태 폴더 거부(gap 4).

## New Behavior

### A. 보이지 않는 문자 (doctor `escape_control`)
1. 다음을 모두 `\u{...}`로 바꾼다: 유니코드 일반 범주 **Cf 전체**(아래 목록, 코드에 범위 표로 둔다 — 새 의존성 없이), 한글 채움 문자(U+115F, U+1160, U+3164, U+FFA0), 이형 선택자(U+FE00–FE0F, U+E0100–E01EF), U+180E.
   - Cf(Unicode 15.0 기준, Python `unicodedata`로 확인): U+00AD, U+0600–0605, U+061C, U+06DD, U+070F, U+0890–0891, U+08E2, U+180E, U+200B–200F, U+202A–202E, U+2060–2064, U+2066–206F, U+FEFF, U+FFF9–FFFB, U+110BD, U+110CD, U+13430–1343F, U+1BCA0–1BCA3, U+1D173–1D17A, U+E0001, U+E0020–E007F.
2. 맨 앞 BOM 규칙은 그대로(문자열 첫 바이트의 U+FEFF는 두고, 나머지는 바꾼다).
3. remedy 미리보기: **파일의 첫 줄**만 맨 앞 BOM을 두고(지금처럼 보여 주지 않음), 둘째 줄부터는 줄 맨 앞 BOM도 `\u{feff}`로 보인다.

### B. `.wslconfig` 단계는 수정이 쓰는 것만 (remedy `validate.rs`)
4. 저널의 `EditFile` 단계는 경로 확인(0.2.0)에 더해 다음을 만족해야 한다. 아니면 `UntrustedJournal`:
   - `before`(없으면 빈 파일)와 `after`가 각각 **64 KiB 이하**.
   - `after`가 `before`에 **수정이 하는 편집만** 적용한 결과와 바이트 단위로 같다: `after`의 `[experimental] autoMemoryReclaim`이 `before`와 다르면 그 값은 `gradual`이어야 하고 `set_value`로 적용, `after`의 `[wsl2] memory`가 `before`와 다르면 그 값은 `parse_memory`를 통과해야 하고 `set_value`로 적용. 두 편집 뒤 결과가 `after`와 다르면 거부.
5. 결과: `undo`는 현재 파일이 `after`와 같을 때만 실행하므로(0.2.0), 되돌린 결과(`before`)는 현재 파일과 **이 두 줄만** 다를 수 있다. 조작된 저널로 다른 줄을 되살릴 수 없다.

### C. 저널 크기 (remedy `journal.rs`)
6. 저널이 **4 MiB**보다 크면 읽지 않고 거부한다(`JournalTooLarge { path, size }`, 종료 코드 2, 경로를 알림). 정상 사용(수정 하나에 `.wslconfig` 64 KiB 이하)으로는 닿지 않는 크기. 읽기는 상한+1 바이트까지만 한다.

### D. TUI 프롬프트 (cockpit, 바이너리)
7. TUI가 터미널을 넘긴 뒤 묻는 모든 질문(메모리 값, "Press Enter to return…")도 묻기 직전에 입력 버퍼를 비운다. cockpit은 터미널을 직접 다루지 않으므로, 바이너리가 `cockpit::run`에 입력 비우기 훅(`tcflush`)을 넘긴다(remedy `Terminal.flush_input`과 같은 방식, cockpit에 새 의존성 없음).

### E. 테스트
8. 원자적 쓰기에서 쓰기·권한 설정·이름 바꾸기가 실패하면 임시 파일이 남지 않는다(실패를 주입하는 테스트).
9. CLI 수준: 0777 상태 폴더로 `fix --dry-run`과 `undo`를 부르면 `EXIT_FAILED`, 출력에 `not safe to use`, 미리보기 없음, Executor 호출 0회.

## Success Criteria
1. A의 각 범위에서 첫·끝 코드 포인트와 그 바로 바깥 한 칸이 테스트된다(바깥은 그대로). 한국어·일반 텍스트 출력은 바뀌지 않는다(`check` 텍스트가 0.2.0과 바이트 단위로 같다 — 이 PC에서 비교).
2. `.wslconfig` 둘째 줄 맨 앞 BOM이 미리보기에 `\u{feff}`로 보이고, 첫 줄 BOM은 지금처럼 보이지 않는다(스냅샷).
3. 0.1.0/0.2.0이 실제로 쓰는 `EditFile` 단계(BOM·CRLF 있는 파일, 파일 없음 → 새로 만듦, reclaim만, memory만, 둘 다)는 모두 받아들여진다(`apply`로 만든 저널을 그대로 `plan_undo`).
4. 다른 키를 바꾼 `after`, 다른 줄을 지운·더한 `after`, `gradual`이 아닌 reclaim, 잘못된 memory 값, 64 KiB를 넘는 `before`/`after`는 `plan_undo`·`plan_resolve`에서 `UntrustedJournal`, Executor 호출 0회.
5. 4 MiB를 넘는 저널은 `fix`·`undo`(그리고 `--dry-run`)에서 경로와 함께 거부되고, 4 MiB 이하는 지금처럼 읽힌다. 테스트는 작은 상한을 주입해 큰 파일을 만들지 않는다(메모리 제약).
6. TUI 메모리 값·Enter 프롬프트 전에 비우기 훅이 불린다(가짜 훅으로 순서 확인). 실제 pty 테스트: TUI에서 `u` 뒤 Enter 프롬프트가 나오기 전에 친 키가 Enter로 읽히지 않는다(가능하면, 표지 대기로).
7. E의 테스트 두 개가 있고, 해당 코드를 빼는 변이를 잡는다.
8. 0.2.0의 모든 기존 테스트·CI 통과. 저널 형식 그대로.

## Boundaries (0.2 대비)
- **Always:** 새 검증은 읽는 쪽(`plan_undo`·`plan_resolve`)에서, 거부는 아무것도 실행하기 전에.
- **Ask first:** 새 의존성(예: 유니코드 범주 crate — 대신 범위 표를 쓴다).
- **Never:** 저널 형식 변경, 기존 확인(미리보기, `y`, 직전 재확인) 제거, `render.rs`의 trim/cap 변경이나 큰 입력 실험.

## Out of Scope (Deferred)
- 저널 서명 — 0.2와 같은 이유
- `check --json`의 C1 문자 — JSON은 프로그램용, 바꾸면 출력 계약이 바뀜
- 터미널 폭이 다른 문자(전각 등)로 정렬을 흐트리는 것 — 보안 문제 아님

## Open Questions
- (없음 — 상한값 64 KiB·4 MiB는 제안값. 이 PC의 실제 `.wslconfig`는 수백 바이트)

## 결과 (2026-12-02)
| SC | 확인 |
|---|---|
| 1 | `text.rs` 범위 테스트(spec 목록을 따로 적어 첫·끝·바깥 한 칸, 코드 표와 일치·정렬), 0.2.0 릴리스 바이너리와 `check` 비교: en·ko 텍스트 바이트 단위로 같음, JSON은 실시간 숫자만 다름 — Task 3, Checkpoint A |
| 2 | `render.rs` `a_bom_is_hidden_only_at_the_start_of_the_file`, 기존 스냅샷 변화 없음 — Task 4 |
| 3 | `wslconfig_memory.rs` `every_edit_the_fix_writes_is_accepted_back_from_the_journal`(실제 plan→apply 6가지) — Task 1 |
| 4 | `undo.rs`·`resolve.rs` 조작 내용 7가지 거부 — Task 1 |
| 5 | `journal.rs`(상한 주입), `cli.rs` 4 MiB+1 저널, 실제 바이너리 5 MiB — Task 2 |
| 6 | `cockpit` `ask_on` 순서 테스트. pty 테스트는 넣지 않음(crossterm이 대기 키를 먼저 읽어 가서 시간에 기대는 테스트가 됨) — Task 5 |
| 7 | `exec.rs` 쓰기 실패, `cli.rs` 0777 상태 폴더 — Task 6 |
| 8 | 전체 테스트·pty 테스트·clippy·fmt·CI(PR #4) 통과, 저널 형식 그대로 |

- 변이 실험 기록은 `tasks/todo.md`(Task별). 살아남은 둘(`gradual` 검사, reclaim 값 출처)은 최종 비교가 덮는 이중 방어 — 함께 빼면 잡힘.
