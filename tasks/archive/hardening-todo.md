# Tasks: 0.2 — 보안 보강과 남은 리뷰 항목

Source spec: spec/SPEC-hardening.md · Plan: tasks/plan.md

**공통 Verification (모든 Task):** `cargo test --workspace`(timeout), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, 바뀐 조건마다 변이 실험(500MB 미만), 커밋 뒤 바이너리 재빌드. 실제 `fix`/`undo`는 하지 않음(임시 HOME·`--dry-run`만).

---

## Phase 1: 보안 핵심

## Task 1: 저널 step 검증

**Description:** 저널에서 읽은 step이 V1 수정이 만들 수 있는 것인지 `plan_undo`·`plan_resolve`에서 확인한다. 아니면 이유와 저널 경로로 거부(종료 코드 2), Executor 호출 없음.

**Acceptance criteria:**
- [x] `SetGitConfig`: key `core.autocrlf`, to `input`, from 대소문자 무시 `true`, local이면 `repo` 절대 경로 — 아니면 거부
- [x] `EditFile`: path == 지금 계산한 `<프로필>/.wslconfig`, 프로필 모르면 거부
- [x] 0.1.0이 실제로 쓰는 세 모양은 그대로 통과(픽스처), `undo`·`undo --dry-run`·끊긴 수정 판정 모두 적용 (SC 1)
- [x] 미리보기의 저널 값 이스케이프를 테스트로 고정

**Files:** `crates/remedy/src/{undo.rs,resolve.rs,error.rs}`, 새 `crates/remedy/src/validate.rs`(또는 fixes 옆), `cli.rs` 테스트

**Estimated scope:** Medium

**Notes (구현):**
- `validate.rs`의 `check_steps`를 `plan_undo`(선택된 수정)와 `plan_resolve`(끊긴 수정)에서 부름. `plan_undo`에 `sys` 인자 추가. 파일 step이 있을 때만 Windows 프로필을 물음(git만이면 interop 호출 없음 — 테스트).
- 오류 `UntrustedJournal { id, reason, journal }`: 이유와 저널 경로, "nothing was run".
- 0.1.0이 디스크에 쓰는 JSON 그대로(git 3범위·대소문자, 파일 새로 만듦·편집)를 픽스처로 고정.
- 기존 테스트 둘이 V1이 안 쓰는 모양(`from: None`, `core.other`)이라 바꿈: unset은 `undo()`에 직접 계획을 넘겨 시험, 일부만 되돌아간 경우는 git+파일 두 step으로.
- 테스트용 `FakeRunner::with_windows_profile`(probe testing) — `PROFILE_QUERY` 상수를 공유해 Task 5의 `cmd.exe /d` 변경 때 한 곳만 바뀜.
- 변이 9개 모두 잡힘(키, to, from, 상대 repo, local 아닌 repo, 경로, 프로필 모름, 두 호출 지점). 실제 바이너리 `undo --dry-run` + 조작된 저널(임시 상태 폴더) → 거부, 종료 2, 저널 그대로.

## Task 2: 상태 폴더·저널 파일 보강

**Description:** 상대 `XDG_STATE_HOME` 무시. 이미 있는 상태 폴더가 링크·남의 소유·group/other 쓰기 가능이면 거부. 저널 파일은 `O_NOFOLLOW`로 열고 링크면 거부. remedy에 `rustix` 직접 의존성.

**Acceptance criteria:**
- [x] `state_dir(Some("rel/path"), Some(home))` → `home/.local/state/wsl-doctor`
- [x] 링크 폴더, 0o777 폴더, 링크 저널 → 거부, 링크 대상 그대로 (SC 2)
- [x] 정상 폴더(0700, 내 소유)와 0.1.0이 만든 저널은 그대로 동작

**Files:** `crates/remedy/{Cargo.toml,src/journal.rs,src/error.rs}`

**Estimated scope:** Small–Medium

**Notes (구현):**
- `check_dir(dir, euid)`: 링크·디렉터리 아님·남의 소유·group/other 쓰기 가능 → `UnsafeState`(경로·이유, "nothing was changed"). `open`(만들기 전·후), `events`, `append` 모두에서. 없는 폴더는 통과(읽을 것 없음).
- 저널 파일은 읽기·쓰기 모두 `O_NOFOLLOW`. `ELOOP`은 `UnsafeState`("symbolic link")로.
- `O_NOFOLLOW` 변환을 컴파일 시간 상수로(처음 쓴 `unwrap_or(i32::MAX)`는 변환 실패 시 모든 플래그를 켜는 위험한 폴백이라 바꿈).
- `rustix`(fs, process) 직접 의존성: `--offline` 빌드 통과, `Cargo.lock`은 remedy 의존 목록 한 줄만 바뀜.
- 변이 7개 모두 잡힘. 링크 폴더 변이는 처음엔 살아남음("디렉터리 아님" 검사가 대신 거부) → 이유 문구까지 확인하게 테스트 보강.
- 이 PC는 아직 실제 상태 폴더가 없음(`~/.local/state`는 755, 내 소유) — 만들 때 0700으로 생겨 검사 통과.

## Task 3: 원자적 쓰기 임시 파일

**Description:** 임시 파일을 `create_new` + `O_NOFOLLOW`로, 이름 `.<name>.wsl-doctor-<pid>-<n>.tmp`, 이미 있으면 몇 번 다른 이름으로 재시도.

**Acceptance criteria:**
- [x] 임시 이름 자리에 링크·파일을 미리 둬도 그 대상은 안 바뀜, 쓰기는 다른 이름으로 성공 (SC 3)
- [x] 실패 시 임시 파일 남지 않음, 기존 inode 교체 테스트 그대로 통과

**Files:** `crates/remedy/src/exec.rs`

**Estimated scope:** Small

**Notes (구현):**
- `create_temp`: `.<name>.wsl-doctor-<pid>-<n>.tmp`를 `create_new` + `O_NOFOLLOW`로, 이미 있으면 다음 이름(최대 8번), 다 차 있으면 `AlreadyExists`로 아무것도 안 바꿈. `NO_FOLLOW` 상수는 `no_follow.rs`로 옮겨 저널과 공유.
- 변이: create(따라감)·첫 충돌에서 멈춤 → 잡힘. `O_NOFOLLOW`만 뺀 변이는 살아남음 — `create_new`(`O_CREAT|O_EXCL`)가 POSIX상 이미 링크를 따라가지 않으므로 예상대로(이중 방어, spec대로 유지).
- 실제 drvfs(Windows `%TEMP%`의 새 폴더) 원자적 쓰기 테스트 통과.

## Task 4: 확인 입력

**Description:** `[y/N]` 직전에 입력 버퍼를 비우는 훅(`Terminal`에, 바이너리가 `tcflush`로 채움). 바꾸는 흐름은 stdin·stdout 모두 터미널일 때만.

**Acceptance criteria:**
- [x] 흐름이 묻기 직전 훅을 부른다(가짜 훅으로 순서 테스트), 모든 확인 지점(fix, undo, 끊긴 수정 기록)
- [x] pty에서 미리 친 `y\n`은 답이 되지 않음 (SC 4)
- [x] stdout이 파일이면 바꾸지 않고 "터미널 필요"(기존 문구), `--dry-run`은 그대로
- [x] TUI `u` 흐름 pty 테스트 그대로 통과

**Files:** `crates/remedy/src/cli.rs`, `crates/wsl-doctor/{src/main.rs,tests/no_args.rs 또는 새 pty 테스트}`

**Estimated scope:** Medium

**Notes (구현):**
- `Terminal.flush_input: &mut dyn FnMut()`를 `confirm`이 질문을 쓴 직후·답을 읽기 직전에 부름. 바이너리는 `rustix::termios::tcflush(stdin, IFlush)`(wsl-doctor 크레이트에 rustix `termios` 직접 의존성 — 승인된 rustix 범위, `--offline` 빌드, Cargo.lock 한 줄).
- `interactive = stdin && stdout이 터미널`(`with_terminal`).
- 단위 테스트: 미리 큐에 있던 `y`는 버려짐(거절), 질문 뒤에 친 `y`는 답(적용) — 비우기가 읽기 "전"임을 고정.
- pty 테스트(`tests/confirm.rs`, CI에도 추가): `sleep 2` 동안 `y`를 쳐서 입력 큐에 남긴 뒤 질문 후 `n` → 종료 1, 임시 git 설정 그대로. stdout을 파일로 → 묻지 않고 종료 2. pty 헬퍼는 `tests/common`으로 옮김.
- 변이 3개 모두 잡힘: tcflush 제거(pty — 미리 친 y가 실제로 적용됨, 임시 파일만), stdin만 확인(pty), confirm의 비우기 제거(단위+pty). TUI `u` pty 테스트 그대로 통과.

### Checkpoint A: 보안 핵심
- [x] SC 1–4, 공통 Verification, CI 초록(PR #3: fmt·clippy·test(pty 포함)·audit·release-build)
- [x] 독립 리뷰(security-auditor, HEAD `b06321f`): **통과** — Critical/High/Medium 0, Low 2, Info 7. v0.1.0 Low 4건 모두 해결 확인(조작된 저널로 쓰기·sudo에 닿는 경로를 실제 바이너리 `--dry-run`·임시 설정으로 시도 → 모두 실행 전 거부)

## Task 4b: Checkpoint A 리뷰 반영 (spec B·A 보강)
- [x] (Low) 상태 폴더를 경로가 아니라 **파일 디스크립터**로 확인하고 그 fd 기준으로 저널을 연다(`open(dir, DIRECTORY|NOFOLLOW)` → `fstat` → `openat`) — 검사와 열기 사이 바꿔치기 차단
- [x] (Low) 상대 `HOME`도 무시(절대 경로만) → 상태 폴더 없음 안내
- [x] (Info) 같은 id의 `pending`이 둘이면 `UntrustedJournal`(0.1.0은 안 씀; 지금 resolve는 첫째, undo는 마지막을 봄)
- [x] (Info) 검증 뒤 undo 계획의 `.wslconfig` 경로를 저널 표기 대신 **계산한 경로**로(미리보기도 정규 표기)
- [x] (Info) `UndoPlan`을 `plan_undo`만 만들 수 있게(필드 비공개) 또는 `undo()`에서 다시 검증
- [x] (Info) 임시 파일 `.mode(0o600)`, 저널은 일반 파일만(FIFO면 거부, `O_NONBLOCK`로 열고 확인)

**Files:** `crates/remedy/src/{journal.rs,undo.rs,resolve.rs,validate.rs,exec.rs}`, `crates/wsl-doctor/src/main.rs`(HOME)

**Task 9에 추가할 문서:** 새로 거부되는 경우(`sudo -E`로 사용자 HOME, drvfs 위 상태 폴더 0777, stdout을 `tee`/`less`로), 남는 위험(모양이 맞는 조작 step은 미리보기+`y` 뒤 실행될 수 있음 — 서명은 spec에서 미룸)

---

## Phase 2: 보강과 정리

## Task 5: 작은 보강 (spec E)
- [x] `sudo git -C / config --system …`(apply·undo 둘 다, 실행 인자 테스트)
- [x] `cmd.exe /d /v:on /c …`
- [x] 이스케이프: bidi(U+202A–202E, U+2066–2069)·폭 없는 문자(U+200B–200F, 중간 U+FEFF) → `\u{…}`, 줄 첫 BOM 규칙 그대로
- [x] `wslpath` 값은 `X:\` 또는 `\\`로 시작
- [x] `--memory` 1MB–1TB

**Files:** `crates/remedy/src/apply.rs`, `crates/probe/src/{windows.rs,vhdx.rs}`, `crates/doctor/src/render/text.rs`, `crates/remedy/src/fixes/wslconfig_memory.rs`

## Task 6: 정확성 (spec F)
- [x] 중복 `core.autocrlf` → 미리보기 전 거부(`--file <origin> --get-all`)
- [x] system scope 되돌리기·판정 시점에 `GIT_CONFIG_SYSTEM`/`NOSYSTEM` 확인, `/etc/gitconfig`에서 읽기
- [x] `--memory` 미적용 안내의 현재 한도를 다시 읽은 파일에서

**Files:** `crates/remedy/src/{fixes/git_autocrlf.rs,undo.rs,apply.rs,cli.rs}`

## Task 7: 테스트 보강 (spec G17)
- [x] 죽은 진단 스레드(N), 메모리 입력 읽기 실패(C4), resume 실패
- [x] 한국어 진단 탭(결과 있음)·결과 줄 스냅샷 — 이미 있음(`621e4dd`의 `both`·`a_notice_replaces_the_key_hints`가 en/ko 모두 고정), 추가 없음
- [x] tick 건너뛰기(순수 함수로 빼서)
- [x] probe 빈 입력 파서(`/proc/<pid>/status`, `VmRSS` 단위 없음, 빈 lxss JSON)

**Files:** `crates/cockpit/src/{runtime.rs,view/doctor.rs,view/chrome.rs}`, `crates/probe/src/{process.rs,vhdx.rs}`

- 변이 5개 모두 잡힘: N(끊긴 채널을 "진행 중"으로 — 기존 테스트는 `catch_unwind` 안의 패닉이라 못 잡았음, `clock` 패닉으로 채널만 끊기게 해 잡음), C4(읽기 실패에 값 지어내기), resume 오류 무시, 밀린 tick 몰아 내기(`wait`로 빼서), `kB` 단위 검사 빼기

## Task 8: 불안정 요인과 LCS (spec G18, G19)
- [x] `pgrep -f` 대신 자식 PID로 확인
- [x] pty 테스트: 고정 1초 대신 화면에 표지가 나올 때까지 대기(상한 있음)
- [x] root로 돌면 권한 기반 테스트 건너뛰고 출력
- [x] LCS 표를 평평한 `Vec` 하나로(작은 입력으로만 검증)

**Files:** `crates/probe/src/sys.rs`, `crates/wsl-doctor/tests/no_args.rs`, `crates/remedy/src/{journal.rs,apply.rs,undo.rs,render.rs}` 테스트

- 자식 PID: `sh -c 'echo $$ > 파일; exec sleep 7'`로 PID를 받아 `/proc/<pid>/stat`에 `(sleep)`이 없는지 확인(좀비도 잡음). 변이: kill 빼기·wait 빼기 → 둘 다 잡힘
- pty: 단계마다 표지(`1 Live`, `Press Enter to return`, `Apply? [y/N]` 등)가 나올 때까지 대기(상한 8초, `script -f`로 즉시 기록), 끝은 고정 1초 대신 종료 대기. 5회 연속 통과, TUI 테스트 4초대 → 0.1초. `tcflush` 빼기 변이 여전히 잡힘
- root: `unshare -r`(사용자 네임스페이스의 root)로 실제 재현 — 권한 기반 테스트 5개 실패 → `permissions_do_not_bind`로 건너뛰고 stderr에 이유 출력, 다른 크레이트는 root로도 모두 통과
- LCS: 표를 `Vec` 하나로(`at(i, j) = i * (m + 1) + j`). 작은 입력의 정확한 결과를 고정하는 테스트 추가. 열 우선 변이는 살아남음(그것도 올바른 배치라 정상), 행 폭 `m` 변이는 처음엔 살아남아 작은 입력 탐색으로 찾은 `[a,a,a]→[a,b]` 사례를 넣어 잡음. 큰 입력·trim/cap 변이는 하지 않음(메모리 제약)

### Checkpoint B
- [x] SC 5–8, CI 초록 (`b9105c1`)

---

## Phase 3: 마무리

## Task 9: 문서·버전·spec 반영
- [x] 버전 0.2.0(모든 크레이트), `CHANGELOG.md` 0.2.0
- [x] README·`docs/guide.{en,ko}.md`: 새 거부 조건, 상태 폴더 규칙, 확인 입력
- [x] `SPEC-remedy.md`·`SPEC-probe.md`·`SPEC-cockpit.md`에 결과 반영, `SPEC-hardening.md` Status: implemented

- SC 8: v0.1.0 태그를 임시 worktree에서 빌드해 같은 시점에 비교 — `check` 텍스트(en·ko) 바이트 단위로 같음, `--json`은 실시간 메모리 숫자만 다름(구조·문구 같음)
- 문서에 새로 거부되는 경우(`sudo -E`, drvfs 상태 폴더, `tee`/`less`)와 남는 위험(모양이 맞는 조작 step, 상위 폴더 미검사) 기록

### /review (code-reviewer, 2026-12-02) — REQUEST CHANGES → 반영
- [x] (Required) 하위 폴더에서 중복 `core.autocrlf` 검사가 빠짐(origin `.git/config`가 루트 기준) → local은 `--local --get-all`, 다시 읽지 못하면 `Unknown`. 단위 테스트 + 실제 git 하위 폴더 테스트(`confirm.rs`, CI의 ignored 실행에 포함)
- [x] (Optional 1) 수정 종류마다 step 모양 고정(`check_shape`: git 하나·파일 하나·캐시 하나, `undoable` 포함). 여러 step을 다루는 판정·되돌리기 테스트는 내부 함수(`judge_steps`, 직접 만든 `UndoPlan`)로 옮김. 변이 4개 잡힘(`undoable` 조건 2개는 처음 살아남아 끊긴 수정 테스트 추가)
- [x] (Optional 4) wslconfig 되돌리기에 Windows 프로필이 필요하다는 안내(README·가이드 영/한)
- [x] (Nits) `Terminal.interactive`·`with_terminal` 주석, "기본 설정에서" `/mnt/c` 0777, `exec.rs` `O_EXCL`/`O_NOFOLLOW` 주석
- 미룸(V2 후보): cockpit 프롬프트(메모리 값·Enter)의 입력 비우기 — 바뀌는 것은 remedy `[y/N]`(비움)을 거쳐야 함 / 보이지 않는 문자 확장(U+061C, U+2060–2064, U+180E, 줄마다의 BOM) — spec 범위 변경

### /ship (2026-12-02) — GO, 세 리뷰어 모두 출시 의견(Critical·Required·High·Medium 0)
- code-reviewer: 출시. security-auditor: Low 3 · Info 5, `cargo audit` 0건. test-engineer: 직접 변이 45개 중 40개 잡힘
- [x] interop 멈춤을 조작 저널로 보고하던 것 → `CannotCheckNow`("cannot check fix #N right now … try again"), 저널 조작 경고와 분리
- [x] CHANGELOG: 이스케이프 범위를 정확히, 알려진 한계에 system 범위 조작 step·나머지 보이지 않는 문자·TUI 프롬프트 추가, `--memory` 상한을 `1048576MB`(`1024GB`)로 표기(안내 문구도)
- [x] 살아남은 변이 잡기: 한 글자 뒤 BOM, 드라이브 없는 `\Users` 경로
- [x] 사소한 것: `no_follow.rs` 주석, check id 없는 기록의 메시지, `check_shape`에 여러 step 처리를 남긴 이유, pty 대기 상한 20초(전체 25초), 시간 초과 테스트는 `/proc/<pid>`가 없음을 확인
- [x] `cargo clean` 후 깨끗한 빌드로 전체 테스트·pty 3회·clippy·fmt 통과(변이 실험 중 남은 빌드 배제)
- 미룸(V2): 보이지 않는 문자 확장(Cf 전체 등), `.wslconfig` 되돌리기를 바뀐 키로 제한·크기 상한, TUI 프롬프트 입력 비우기, 저널 크기 상한, `check --json`의 C1 문자, 쓰기 실패 시 임시 파일 정리 테스트, CLI 수준 unsafe-state 테스트

### Checkpoint C: 0.2.0
- [x] SC 1–9 → `/review` → `/ship`
