# Spec Delta: 0.2 — 보안 보강과 남은 리뷰 항목

Status: implemented (2026-12-02, 0.2.0) — 결과는 `SPEC-remedy.md`·`SPEC-probe.md`·`SPEC-cockpit.md`·`SPEC-doctor.md`에 반영
Version: 0.1.0 → 0.2.0 (거부하는 경우가 늘어나는 동작 변경이라 minor)
Changes: `spec/SPEC-remedy.md`, `spec/SPEC-probe.md`, `spec/SPEC-cockpit.md` (출시 후 이 delta의 결과를 각 spec에 반영)

## Objective
v0.1.0 `/ship` 리뷰(2026-12-01, `tasks/todo.md` "V0.2 후보")에서 미룬 항목을 처리한다. 중심은 **저널과 파일 쓰기를 믿을 수 없는 입력으로 다루는 것**이다. 지금은 같은 사용자 권한으로 저널을 고칠 수 있는 공격자가 있으면, 사용자가 `undo`에 `y`로 답하는 순간 임의 경로에 쓰거나 `sudo`로 임의의 git 키를 바꿀 수 있다(security-auditor Low). 사용자는 지금과 같다: WSL2 사용자, 수정은 미리보기 + `y`.

## Current Behavior
- 저널의 `pending` 이벤트에 든 step을 검증 없이 그대로 되돌린다(`plan_undo`, `plan_resolve`).
- 상태 폴더: 상대 경로 `XDG_STATE_HOME`도 받는다. 이미 있는 폴더의 소유자·권한을 보지 않는다. 저널 파일을 심볼릭 링크여도 따라가 연다.
- 원자적 쓰기의 임시 파일 이름이 고정(`.<name>.wsl-doctor-tmp`)이고, 있으면 따라가서 덮어쓴다.
- `[y/N]` 전에 미리 입력해 둔 글자가 답으로 읽힐 수 있다. stdin만 터미널이면 stdout이 리디렉션돼 미리보기를 못 봐도 묻는다.
- 그 밖: `sudo git config --system`이 현재 디렉터리에서 실행된다, `cmd.exe`가 AutoRun을 실행한다, 화면 이스케이프가 bidi 제어 문자(Cf)는 통과시킨다, `wslpath`에 `-`로 시작하는 값이 옵션으로 읽힐 수 있다, `--memory` 상한이 없다.
- 정확성: 같은 파일에 `core.autocrlf`가 두 번 있으면 미리보기 후 `y` 뒤에 git이 거부해 실패로 끝난다. system scope `undo`는 `GIT_CONFIG_SYSTEM`을 다시 확인하지 않는다.

## New Behavior

### A. 저널을 믿지 않는다 (remedy)
1. 저널에서 읽은 모든 step을 **V1 수정이 만들 수 있는 것**인지 확인한다. 아니면 그 수정은 되돌리거나 판정하지 않고, 이유와 저널 경로를 알리고 거부한다(종료 코드 2).
   - `SetGitConfig`: `key == "core.autocrlf"`, `to == "input"`, `from`은 대소문자 무시 `true`. local이면 `repo`가 절대 경로.
   - `EditFile`: `path`가 **지금** 계산한 Windows 프로필의 `.wslconfig`와 같다(프로필을 모르면 판정하지 않고 거부).
   - `DropCaches`: 그대로(되돌릴 수 없음, 지금처럼 건너뜀).
2. 미리보기에 저널에서 온 값은 모두 이스케이프한다(키는 0.1.0 출시 전에 이미 수정됨 — 테스트로 고정).

### B. 상태 폴더와 저널 파일 (remedy)
3. `XDG_STATE_HOME`이 절대 경로가 아니면 무시하고 `~/.local/state`를 쓴다(XDG 규칙).
4. 상태 폴더가 이미 있으면: 심볼릭 링크가 아니고, 소유자가 나이고, 그룹·기타 쓰기 권한이 없어야 한다. 아니면 그 경로와 이유를 알리고 멈춘다(아무것도 바꾸지 않음).
5. 저널 파일은 심볼릭 링크를 따라가지 않고 연다. 링크면 멈춘다.

### C. 원자적 쓰기 (remedy)
6. 임시 파일은 같은 폴더에 **새로**(`create_new`, 링크를 따라가지 않음) 만들고, 이름은 `.<name>.wsl-doctor-<pid>-<n>.tmp`처럼 겹치지 않게 한다. 이미 있으면 다른 이름으로 몇 번 다시 시도하고, 그래도 안 되면 실패(아무것도 바꾸지 않음).

### D. 확인 입력 (remedy, cockpit)
7. `[y/N]`을 묻기 직전에 터미널 입력 버퍼를 비운다. 미리 쳐 둔 글자는 답이 되지 않는다.
8. 바꾸는 명령(`fix`, `undo`, 끊긴 수정 기록)은 stdin **과 stdout**이 모두 터미널일 때만 묻는다. 아니면 지금의 "터미널이 필요" 거부와 같다. `--dry-run`은 그대로 어디서나 된다.

### E. 작은 보강 (remedy, probe, doctor)
9. `sudo git config --system`은 `git -C /`로 실행한다(저장소 탐색 없음).
10. `cmd.exe`는 `/d`로 실행한다(AutoRun 끄기).
11. 화면 이스케이프가 bidi 제어 문자(U+202A–202E, U+2066–2069)와 폭 없는 문자(U+200B–200F, U+FEFF 본문 중간)도 `\u{...}`로 바꾼다. 줄 첫 BOM 처리 규칙은 지금 그대로.
12. `wslpath`에 넘기는 값은 `X:\` 또는 `\\`로 시작해야 한다. 아니면 `Unavailable`.
13. `--memory`는 1MB 이상, 1TB(1048576MB) 이하.

### F. 정확성 (remedy)
14. `git-autocrlf` 계획 단계에서, 값이 있는 파일에 `core.autocrlf`가 둘 이상이면(`git config --file <그 파일> --get-all`) 거부하고 파일 경로를 알린다.
15. system scope의 되돌리기·판정 시점에도 계획 때와 같은 확인(`GIT_CONFIG_SYSTEM`/`NOSYSTEM` 없음)을 하고, 값은 `/etc/gitconfig`에서 읽는다.
16. `--memory`가 적용되지 않았다는 안내의 "현재 한도"는 다시 읽은 파일에서 가져온다.

### G. 테스트 보강과 불안정 요인 제거
17. 리뷰에서 살아남은 변이를 잡는 테스트: 죽은 진단 스레드(N), 메모리 입력 읽기 실패(C4), resume 실패, 한국어 진단 탭·결과 줄 스냅샷, tick 건너뛰기, probe 빈 입력 파서.
18. 불안정 요인: `pgrep -f "sleep 7.317"` 대신 자식 PID로 확인, pty 테스트의 고정 1초 대기를 "화면에 X가 나올 때까지" 대기로, root로 돌 때 권한 기반 테스트는 건너뛰고 그렇다고 출력.
19. LCS 표를 평평한 `Vec` 하나로.

## Success Criteria
1. 조작된 저널(임의 경로 `EditFile`, 다른 키·값 `SetGitConfig`, 상대 `repo`)로 `undo`·`undo --dry-run`·끊긴 수정 판정을 하면 아무것도 실행하지 않고 거부하며, Executor 호출 0회.
2. 상대 `XDG_STATE_HOME`은 무시된다. 링크인 상태 폴더, 남의 소유, 그룹·기타 쓰기 가능 폴더, 링크인 저널 파일은 모두 거부되고 아무것도 바뀌지 않는다.
3. 임시 파일 자리에 링크나 파일이 미리 있어도 그 대상은 바뀌지 않고, 원자적 쓰기는 다른 이름으로 성공하거나 아무것도 바꾸지 않고 실패한다.
4. 미리 쳐 둔 `y\n`은 `[y/N]`의 답이 되지 않는다(pty 테스트). stdout이 터미널이 아니면 `fix`/`undo`는 바꾸지 않는다.
5. E의 각 항목에 단위 테스트(실행 인자, 이스케이프 결과, 거부).
6. 중복 `core.autocrlf`는 미리보기 전에 거부된다. system scope undo는 `GIT_CONFIG_SYSTEM`이 있으면 거부한다.
7. G의 변이들이 테스트에 잡힌다(변이 실험으로 확인, 메모리 500MB 미만 실험만).
8. 0.1.0의 모든 기존 테스트·CI 통과. `check` 출력은 바이트 단위로 같다(이스케이프 확장에 걸리는 입력 제외).
9. README·사용 안내(영·한)·CHANGELOG에 바뀐 거부 조건과 0.2.0 기록.

## Boundaries (0.1.0 대비)
- **Always:** 저널·Windows·git에서 온 값은 쓰기 전에 검증, 화면에 내기 전에 이스케이프.
- **Ask first:** 새 직접 의존성(아래 Open Question 1).
- **Never:** 거부 조건을 넓히려고 기존 확인(미리보기, `y`, 직전 재확인)을 빼지 않는다. 저널 형식을 바꾸지 않는다(0.1.0 저널을 그대로 읽는다).

## Out of Scope (Deferred)
- 저널 서명·무결성 해시 — 같은 사용자 권한 공격자는 키도 읽을 수 있어 이득이 작음. 검증(A)으로 충분
- 여러 배포판, 새 점검 항목, Windows 호출 지연 표시, 메모리 그래프 — 다음 단계(V2 기능)

## Decisions (2026-12-01, 승인 시)
- remedy에 직접 의존성 `rustix` 추가(`fs`, `termios`) — `O_NOFOLLOW` 열기와 `tcflush`. 이미 `Cargo.lock`에 있는 1.1.6, `unsafe` 없이.
- A–G 모두 0.2.0에 넣는다.

## Open Questions
- (없음)

## 결과 (2026-12-02)
| SC | 확인 |
|---|---|
| 1 | `undo.rs`·`resolve.rs`·`cli.rs` 조작 저널 테스트(임의 경로·다른 키·값·상대 `repo`·중복 `pending`), Executor 호출 0회 — Task 1, 4b |
| 2 | `journal.rs` 테스트(상대 `XDG_STATE_HOME`·`HOME`, 링크·남의 소유·0777 폴더, 링크·FIFO 저널, 검사 뒤 경로 바꿔치기) — Task 2, 4b |
| 3 | `exec.rs` 테스트(미리 있는 링크·파일, 0600, 권한 유지) — Task 3, 4b |
| 4 | pty 테스트 `confirm.rs`(미리 친 `y`, stdout 파일) — Task 4, 8 |
| 5 | E 각 항목 단위 테스트 — Task 5 |
| 6 | 중복 `core.autocrlf`, system scope `GitSystemEnv` 테스트 — Task 6 |
| 7 | 변이 실험(모두 500MB 미만, 각 Task 기록은 `tasks/todo.md`) — Task 7, 8 |
| 8 | 기존 테스트·CI 통과, `check` 출력은 이스케이프 확장 대상 입력 외 동일 |
| 9 | README·사용 안내(영·한)·CHANGELOG 0.2.0 — Task 9 |

- 의존성은 Decisions와 달리 remedy에 `rustix`(`fs`, `process` — `geteuid`), 바이너리에 `rustix`(`termios`)로 나눴다(2026-12-01 승인).
- 리뷰(Checkpoint A, security-auditor)에서 나온 fd 기준 폴더 확인·`UndoPlan` 봉인 등은 Task 4b로 반영했다.
