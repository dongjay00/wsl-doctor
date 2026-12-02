# Spec: remedy — V1

Module id: `remedy` (see `spec/capability-map.md`)
Status: approved (2026-11-27); 0.2.0 보강 반영(`spec/SPEC-hardening.md`, 2026-12-02); 0.3.0 반영(`spec/capability-map.md` "V2 (0.3.0)", 2026-12-02)
Depends on: `probe`, `doctor` (with `spec/SPEC-doctor-fix-kinds.md` applied)
Inherits: Tech Stack, Project Structure, Commands, Code Style, Testing Strategy, Boundaries from the capability map.

## Objective
doctor가 찾은 문제 중 **WSL 안에서 안전하게 고칠 수 있는 것**을 고친다. 모든 수정은 같은 흐름을 따른다.

```
다시 진단 → 미리보기(무엇이 어떻게 바뀌는지) → 확인(y/N) → 백업 → 적용 → 확인(다시 진단) → 기록
```
그리고 `wsl-doctor undo`로 마지막 수정을 되돌린다.

이 모듈은 wsl-doctor에서 **시스템을 바꾸는 유일한 곳**이다. 그래서 목표는 "많이 고치기"가 아니라 "고친 것을 언제든 정확히 되돌릴 수 있고, 사용자가 동의하지 않은 변경은 하나도 없기"다.

사용자:
- **사람 (CLI):** `wsl-doctor fix <check-id> [--dry-run] [--memory <size>]`, `wsl-doctor undo [--dry-run]`
- **cockpit (TUI):** 같은 계획(Plan)·적용(apply)·되돌리기 API를 쓰고, 확인 UI와 sudo 프롬프트를 위한 TUI 일시 정지는 cockpit이 맡는다.

## V1 Fixes

| check id | 적용 조건 | 하는 일 | 되돌리기 | 권한 |
|---|---|---|---|---|
| `git-autocrlf` | `autocrlf-true` | 설정이 있는 범위(`git config --show-scope`)에서 `core.autocrlf`를 `input`으로 | 이전 값으로 복원 | `system` 범위면 sudo, 그 외 사용자 권한 |
| `page-cache` | `large-cache` | `sync` 후 `sudo sysctl vm.drop_caches=1` | 없음(되돌릴 상태가 없다). 기록에는 남김 | sudo |
| `wslconfig-memory` | `reclaim-disabled` | `.wslconfig`의 `[experimental] autoMemoryReclaim`을 `gradual`로 | 원래 파일 내용으로 복원 | 사용자 권한(`/mnt/c/Users/<name>/.wslconfig`) |
| `wslconfig-memory` | `no-memory-limit` + `--memory <size>` | `[wsl2] memory=<size>` 설정(섹션·파일이 없으면 만든다) | 원래 내용으로 복원(새로 만든 파일이면 삭제) | 사용자 권한 |
| `wslconfig-memory` | `reclaim-disabled` + `--memory <size>` | 위 두 가지를 한 번의 파일 편집으로(같은 파일이므로 Step 하나) — Task 7 결정 | 원래 내용으로 복원 | 사용자 권한 |
| `vhdx-bloat` | — | **고치지 않는다.** 문서화된 축소 방법이 없다는 안내만(`SPEC-doctor-fix-kinds.md`) | — | — |
| `mnt-c-repo` | — | 고치지 않는다(저장소 이동은 사용자 결정) | — | — |

`wslconfig-memory`는 `.wslconfig`를 다시 읽고 그 내용으로 다시 판정한다(점검 뒤 사용자가 바꾼 값 — 예: 새로 넣은 `memory` — 을 덮어쓰지 않는다). 다시 판정한 결과에 고칠 것이 없으면 "고칠 것 없음", 남은 것이 상한 없음뿐이면 `--memory`가 필요하다.

`git-autocrlf`는 값이 있는 파일이 그 범위에서 git이 쓰는 파일일 때만 고친다(`/review` O5, 2026-12-01 사용자 결정: 거부). 아니면 그 파일 경로와 함께 거부한다(`NotSupported`, 종료 코드 2):
- 값이 `[include]`로 불러온 파일에서 온다 — `--show-scope --show-origin --get`과 같은 질의에 `--no-includes`를 붙인 결과가 다르다.
- `global`인데 `~/.gitconfig`가 있고 값은 다른 파일(예: `~/.config/git/config`)에 있다 — `git config --global`은 `~/.gitconfig`에 쓴다. `GIT_CONFIG_GLOBAL`이 있으면 git은 그 파일만 읽고 쓰므로 이 검사를 하지 않는다. `HOME`이 없으면 거부한다.
- `system`인데 `GIT_CONFIG_SYSTEM`이나 `GIT_CONFIG_NOSYSTEM`이 설정돼 있거나, 값이 있는 파일이 `/etc/gitconfig`가 아니다 — 수정은 `sudo git config --system`으로 쓰는데, `sudo`는 이 환경 변수를 넘기지 않아 `/etc/gitconfig`에 쓴다(2026-12-01 사용자 결정: 거부). sudo가 다른 git(예: 소스 설치)을 써서 system 파일 위치가 다른 경우는 확인하지 못한다 — 알려진 한계. (0.2) `sudo git -C / config --system …`으로 실행해 root의 git이 현재 폴더의 저장소를 보지 않는다. 되돌리기·끊긴 수정 판정 때도 같은 환경 변수 확인을 하고(`GitSystemEnv`로 거부), 값은 `git config --file /etc/gitconfig --get`으로 읽는다.
- (0.2) 값이 있는 파일에 `core.autocrlf`가 둘 이상이면(`git -C <cwd> config --file <그 파일> -z --get-all`, local은 `--local`; 다시 읽지 못하면 `Unknown`) 미리보기 전에 파일 경로·횟수와 함께 거부한다. `git config <key> <value>`가 덮어쓰기를 거부해 `y` 뒤에 실패하기 때문이다.
그렇지 않으면 `undo`가 원래 없던 값을 `~/.gitconfig`·`/etc/gitconfig`에 남기거나, include가 이겨 수정이 먹지 않는다.

- `--memory` 없이 `no-memory-limit`을 고치려 하면 아무것도 바꾸지 않고 사용법을 안내한다. 값 형식은 양의 정수 + `MB`/`GB`(대소문자 무시, 예: `8GB`), 쓸 때는 단위를 대문자로 맞춘다(`8gb` → `8GB`). 0이나 그 밖의 값은 거부한다. (0.2) 범위는 1MB 이상 1TB(1048576MB) 이하. `--memory`가 적용되지 않았다는 안내의 현재 한도는 다시 읽은 파일에서 가져온다.
- `.wslconfig`를 바꾼 뒤에는 "Windows에서 `wsl --shutdown`을 실행해야 적용된다"고 안내한다. **직접 실행하지 않는다.**
- `page-cache`를 비운 뒤에는 "reclaim이 꺼져 있는 한 캐시는 다시 늘어난다 — `wsl-doctor fix wslconfig-memory`"를 안내한다.
- 해당 점검이 지금 고칠 상태가 아니면(예: 이미 Ok, Unknown) 아무것도 바꾸지 않고 그 이유를 말한다. Unknown이면 판단 근거가 없으므로 고치지 않는다.

## Commands (CLI)
```
wsl-doctor fix <check-id>                     # 미리보기 → 확인 → 적용
wsl-doctor fix <check-id> --dry-run           # 미리보기만, 아무것도 바꾸지 않음
wsl-doctor fix wslconfig-memory --memory 8GB  # 메모리 상한 지정
wsl-doctor undo                               # 마지막 수정의 미리보기 → 확인 → 되돌리기
wsl-doctor undo --dry-run
```
- **확인은 항상 터미널에서 받는다.** stdin이 터미널이 아니면 적용을 거부한다(`--dry-run`은 허용). V1에는 `--yes`가 없다. (0.2) stdin **과 stdout**이 모두 터미널이어야 묻는다(미리보기를 보고 답하게). `[y/N]`을 쓰기 직전에 터미널 입력 버퍼를 비운다(`tcflush`, 바이너리의 `Terminal.flush_input` 훅) — 미리 쳐 둔 키는 답이 아니다.
- 확인 프롬프트의 기본값은 No: `Apply? [y/N]`. `y`/`yes`(대소문자 무시)만 승인.
- 종료 코드: `0` 적용·되돌리기 성공 또는 고칠 것 없음, `1` 사용자가 거절, `2` 실패(적용 실패, 확인 불가, 터미널 아님, 잘못된 인자). 적용 후 다시 진단했는데 아직 고쳐지지 않았으면 `2`. 다시 진단한 결과가 Unknown이면(예: Windows 호출 멈춤) "적용했지만 다시 확인하지 못함(이유)"을 알리고 `0` — 적용은 끝났고, 확인만 못 했다.

## Public Interface (cockpit과의 계약)
```rust
/// 무엇을 바꿀지. 만들기만 하고 아무것도 바꾸지 않는다.
pub struct Plan {
    pub check_id: &'static str,
    pub steps: Vec<Step>,
    pub needs_sudo: bool,
    pub needs_wsl_restart: bool,   // .wslconfig 변경
    pub undoable: bool,
}
pub enum Step {
    SetGitConfig { scope: GitScope, repo: Option<PathBuf>, key: String, from: Option<String>, to: String },
    EditFile { path: PathBuf, before: Option<String>, after: String },   // before None = 새 파일
    DropCaches,
}
pub enum GitScope { System, Global, Local }

pub enum Refusal { NothingToFix, Unknown(String), NeedsValue(&'static str), NotSupported, InvalidValue(String) }

pub fn plan(check_id: &str, snapshot: &probe::StaticSnapshot, sys: &probe::System, options: &FixOptions)
    -> Result<Plan, Refusal>;
// sys: 적용·되돌리기 직전에 현재 상태가 Step의 이전 상태와 같은지 다시 읽는 데만 쓴다(읽기 전용).
pub fn apply(plan: &Plan, sys: &probe::System, exec: &dyn Executor, journal: &Journal) -> Result<Applied, RemedyError>;
// UndoPlan: 검증된 Step들(되돌리기는 각 Step의 반대 동작)과 건너뛴 되돌릴 수 없는 기록. (0.2) 필드는 crate 밖에서
// 읽기만 한다(id(), check_id(), steps(), skipped()) — plan_undo만 만들 수 있어 undo는 검증된 step만 실행한다.
// 되돌릴 것이 없으면 RemedyError::NothingToUndo, pending이면 Pending, 저널이 깨졌으면 CorruptJournal (Task 4)
// (0.2) sys: 파일 step의 경로를 지금 Windows 프로필로 확인. V1이 쓰지 않는 step이면 UntrustedJournal
pub fn plan_undo(journal: &Journal, sys: &probe::System) -> Result<UndoPlan, RemedyError>;
pub fn undo(plan: &UndoPlan, sys: &probe::System, exec: &dyn Executor, journal: &Journal) -> Result<Undone, RemedyError>;
pub enum Undone { Reverted, AlreadyReverted } // AlreadyReverted: 모든 step이 이미 바꾸기 전 상태라 실행 없이 기록만
// 끊긴(pending) 수정의 판정. 없으면 None. 판정할 수 없으면 RemedyError::Unresolved (리뷰 R1)
// Resolution { id, check_id, record: EventKind::Applied | EventKind::Failed }
pub fn plan_resolve(journal: &Journal, sys: &probe::System) -> Result<Option<Resolution>, RemedyError>;
pub fn resolve(resolution: &Resolution, sys: &probe::System, journal: &Journal) -> Result<(), RemedyError>; // 다시 판정해 같을 때만 이벤트 하나를 추가, 다르면 JudgmentChanged

/// 시스템을 바꾸는 모든 동작. 실제 구현과 테스트용 fake.
pub trait Executor {
    fn write_file_atomic(&self, path: &Path, contents: &str) -> io::Result<()>; // 같은 폴더 임시 파일 + rename
    // (0.2) 임시 파일 `.<name>.wsl-doctor-<pid>-<n>.tmp`를 create_new + O_NOFOLLOW + 0600으로 새로 만든다(이름이
    // 있으면 최대 8번 다음 이름). 바꾸는 파일이 이미 있으면 그 권한을 유지한다.
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn run_interactive(&self, program: &str, args: &[&str]) -> io::Result<ExitStatus>; // 터미널 상속(sudo 프롬프트용)
}
```
- `plan`은 읽기만 한다(probe의 `System`으로 `git config --show-scope` 등을 조회). 시스템을 바꾸는 건 `apply`/`undo`뿐이고, 둘 다 `Executor`를 통해서만 바꾼다.
- `Plan`의 사람용 미리보기(diff·명령 목록)는 `render` 함수가 `Lang`(doctor와 같은 언어 선택)으로 만든다. `Plan` 자체에는 문구가 없다.
- 셸을 거치지 않는다. 모든 명령은 인자 배열로 실행하고, 사용자·시스템에서 온 값을 셸 문자열에 넣지 않는다.

## Journal (기록과 되돌리기)
- 위치: `$XDG_STATE_HOME/wsl-doctor/`(없으면 `~/.local/state/wsl-doctor/`). (0.2) 상대 경로인 `XDG_STATE_HOME`·`HOME`은 무시한다.
- (0.2) 상태 폴더는 `O_PATH|O_DIRECTORY|O_NOFOLLOW`로 열어 그 fd를 `fstat`으로 확인한다: 링크, 디렉터리 아님, 다른 소유자(euid 기준), 그룹·기타 쓰기 권한이면 `UnsafeState`로 거부하고 아무것도 읽거나 쓰지 않는다. 저널은 그 fd에서 `openat`(`O_NOFOLLOW|O_NONBLOCK`)으로 열고 일반 파일만 받는다(FIFO·폴더 거부). 상위 폴더는 확인하지 않는다 — 알려진 한계.
- (0.2) **저널을 믿지 않는다.** `plan_undo`·`plan_resolve`는 저널에서 꺼낸 모든 step을 V1 수정이 만들 수 있는 것인지 확인한다(`validate.rs`): `SetGitConfig`는 `core.autocrlf`, `from`이 대소문자 무시 `true`, `to`가 `input`, local이면 절대 경로 `repo`(다른 범위는 `repo` 없음). `EditFile`은 지금 계산한 Windows 프로필의 `.wslconfig`(프로필을 모르면 거부)이고, 이후에는 저널의 표기 대신 계산한 경로를 쓴다. 같은 id의 `pending`이 둘 이상이어도 거부한다. (리뷰) 수정마다 모양도 고정한다: `git-autocrlf`는 `SetGitConfig` 하나, `wslconfig-memory`는 `EditFile` 하나(둘 다 `undoable: true`), `page-cache`는 `DropCaches` 하나(`undoable: false`). 로컬 중복 확인은 `--local --get-all`(하위 폴더에서도 저장소 파일). (0.3, hardening-2) `EditFile`은 내용도 확인한다(`fixes/wslconfig_memory.rs` `check_recorded_edit`): `before`·`after` 각각 64 KiB 이하, `before`(없으면 빈 파일)에 수정의 편집(`set_value`로 `autoMemoryReclaim=gradual`, `parse_memory`를 그대로 통과하는 `memory`)만 적용한 결과가 `after`와 바이트 단위로 같아야 한다 — `undo`는 파일이 `after`일 때만 실행하므로 조작된 저널로도 이 두 줄만 되돌릴 수 있다. (0.3 리뷰) 두 텍스트에 탭·줄 끝(LF, LF 앞의 CR) 말고 제어 문자가 있으면 거부한다 — 홀로 있는 CR로 값 안에 줄을 숨길 수 있었다. (0.3 /ship) 바뀌는 줄(`before`에만 있는 줄)의 값은 영숫자·`.`·공백·탭만 — WSL은 `\`+LF로 다음 줄을 이어 붙여, 되돌린 줄이 사용자의 다음 줄을 삼킬 수 있었다. 같은 `memory` 값으로 다시 쓴 줄(줄 끝 공백이 빠짐)도 받아들인다. `fix`(`plan`)도 끝에서 같은 검사를 불러, `undo`가 거부할 편집은 처음부터 하지 않는다(`NotSupported`). 저널은 4 MiB를 넘으면 읽지 않고 `JournalTooLarge`(경로·크기, 종료 코드 2). 미리보기는 파일 첫 줄 앞의 BOM 하나만 숨기고, 다른 BOM(뒤 줄 맨 앞 포함)은 `\u{feff}`로 보인다. 거부는 `UntrustedJournal`(이유와 저널 경로, 종료 코드 2), Executor 호출 0회. 모양이 맞는 조작 step은 미리보기 + `y` 뒤 실행될 수 있다 — 저널 서명은 미룸(`spec/SPEC-hardening.md` Out of Scope). 디렉터리는 0700, `journal.jsonl`은 0600(steps에 `.wslconfig` 내용이 들어갈 수 있어서 — Checkpoint A 후 결정, 기존 파일도 다음 기록 때 0600으로 바꾼다).
  - `journal.jsonl` — 추가만 하는 이벤트 로그. 한 줄에 이벤트 하나: `pending`(steps 포함) → `applied` / `failed` → `undone`. 한 수정의 현재 상태는 그 id의 마지막 이벤트다.
  - 변경 뒤 `applied`/`failed` 기록에 실패하면 두 사실을 함께 알린다: "적용했지만 기록하지 못함" 또는 "변경 실패(이유) + 기록하지 못함"(종료 코드 `2`). 저널에는 `pending`이 남으므로 다음 `fix`/`undo`가 그 수정의 상태를 다시 판정한다(`/review` O2, 2026-12-01).
  - **백업은 `pending` 이벤트 안의 steps다.** 각 Step이 바꾸기 전 상태(`from`, `before`)와 쓸 내용(`to`, `after`)을 들고 있으므로 별도 백업 파일을 두지 않는다(Task 3 결정: 저장 위치가 하나라 백업과 기록이 어긋날 수 없다).
- **`pending` 이벤트가 디스크에 저장된 뒤에만 적용한다.** 저장이 실패하면 아무것도 바꾸지 않는다.
- 마지막 이벤트가 `pending`인 수정이 있으면(적용 도중 끊김 — 예: sudo 비밀번호 프롬프트에서 Ctrl-C) 새 수정과 되돌리기를 하지 않는다. 대신 `fix`/`undo`는 먼저 그 수정의 현재 상태를 다시 읽어 판정한다(`/review` R1, 2026-11-30 결정):
  - `DropCaches`를 뺀 모든 step이 바꾸기 전 상태(`from`/`before`) 그대로 → 적용되지 않았다. `failed`로 기록할지 묻는다. `DropCaches`만 있는 수정도 되돌릴 상태가 없으므로 같다.
  - 모든 step이 쓴 내용(`to`/`after`) 그대로 → 적용됐다. `applied`로 기록할지 묻는다(이후 `undo` 가능).
  - 그 밖(일부만 바뀜, 그 사이 다른 값, 읽을 수 없음) → 기록하지 않고 거부한다. 수정 번호와 저널 경로를 알리고, 사람이 확인하게 한다.
  - 묻는 방식은 다른 변경과 같다: 터미널 + `y`. `--dry-run`이면 판정만 보여주고 기록하지 않는다. 기록한 뒤에는 원래 명령을 이어 하지 않고 다시 실행하라고 안내한다(종료 코드 0).
  - `y`를 받은 뒤 기록 직전에 다시 판정한다(재검토 2026-11-30). 그 사이 상태나 저널이 바뀌었으면(예: 다른 터미널에서 같은 수정이 끝남) 기록하지 않고 다시 실행하라고 알린다.
  - 이 판정은 `fix --dry-run`에서도 먼저 하므로, 저널이 깨져 있으면 미리보기 대신 저널 경로와 함께 실패한다(종료 코드 2).
- 저널에 읽을 수 없는 줄이 있으면 오류와 함께 저널 경로를 보여준다(추측해서 고치지 않는다).
- `undo`는 아직 되돌리지 않은 가장 최근 수정 하나를 되돌린다. `undoable = false`인 기록(`page-cache`)은 건너뛰고 그 이전 것을 대상으로 한다.
- 되돌린 뒤 `undone` 기록에 실패하면 실패(`2`)지만 "되돌렸지만 기록하지 못했다(저널 경로·이유)"고 따로 알린다 — 되돌리지 못한 것과 구별한다.
- 그렇게 기록이 빠진 수정은 다음 `undo`의 대상이 된다. 미리보기·확인(`y`)은 평소대로 하고, 확인 직후 모든 step의 현재 상태가 이미 바꾸기 전(`from`/`before`)이면 아무것도 실행하지 않고 `undone`만 기록한 뒤 "이미 되돌려져 있어 기록만 했다"고 알린다(종료 코드 0). 일부만 바꾸기 전이면 지금처럼 `Changed`로 거부한다(`/review` O1, 2026-12-01). "바꾸기 전" 판정은 엄격하다(재리뷰 R2·O-a): git 값은 그 범위의 파일이 직접 가진 값으로 본다(범위를 지정한 `git config --global` 등은 기본으로 include를 따라가지 않는다 — git 2.43으로 확인). 그리고 수정이 새로 만든 파일은 파일이 없고 **그 폴더가 있을 때만** 지워진 것으로 본다(`/mnt/c`가 안 보이면 판정하지 않는다).
- **되돌리기 전에 현재 상태가 우리가 쓴 그대로인지 확인한다.** 파일 내용이나 git 값이 그 사이 바뀌었으면 되돌리지 않고 멈춘다(사용자의 다른 변경을 덮어쓰지 않기 위해).

## `.wslconfig` 편집 규칙
- 줄 단위로 바꾼다: 대상 키의 줄만 값을 바꾸고, 나머지 줄·주석·순서는 그대로 둔다.
- 원래 줄바꿈(CRLF/LF)과 UTF-8 BOM을 유지한다. 새로 만드는 파일은 CRLF(Windows 파일)로 쓴다.
- 대상 섹션이 없으면 파일 끝에 섹션을 추가하고, 키가 여러 번 있으면 마지막 것(probe 파서가 쓰는 것)을 바꾼다.
- 편집 함수는 순수 함수(`&str` → `String`)로, fixture로 테스트한다.

## Tech Stack
capability map의 의존성만 쓴다. 터미널 판별은 `std::io::IsTerminal`. (0.2) 직접 의존성 `rustix`(remedy: `fs`, `process` — `O_NOFOLLOW`·`openat`·`fstat`·`geteuid`; 바이너리: `termios` — `tcflush`), `unsafe` 없이. 시각은 `std::time::SystemTime`(Unix 초). 새 의존성은 **Ask first**.

## Project Structure
```
crates/remedy/
  src/lib.rs        → 재수출
  src/plan.rs       → Plan, Step, Refusal, plan()
  src/fixes/*.rs    → 수정 하나당 파일 하나 (git_autocrlf, page_cache, wslconfig_memory)
  src/wslconfig_edit.rs → .wslconfig 텍스트 편집 (순수 함수)
  src/exec.rs       → Executor trait, RealExecutor
  src/testing.rs    → FakeExecutor (`testing` feature)
  src/journal.rs    → Journal, 백업, undo 대상 선택
  src/apply.rs      → apply(), undo()
  src/render.rs     → 미리보기 텍스트 (영어·한국어)
crates/wsl-doctor/src/main.rs → `fix`, `undo` 하위 명령
```

## Code Style
capability map을 따른다. 추가로:
```rust
// 바꾸기 전에 그 사이에 상태가 바뀌지 않았는지 확인하는 모양
let current = sys.fs.read_to_string(path).ok();
if current.as_deref() != step.before.as_deref() {
    return Err(RemedyError::Changed { path: path.to_owned() }); // 덮어쓰지 않는다
}
```

## Testing Strategy
- **편집·계획은 순수 함수 단위 테스트**: `.wslconfig` fixture(이 PC의 실제 파일, CRLF·BOM·섹션 없음·키 중복·주석), git scope별 계획, 거부 사유.
- **적용·되돌리기는 `FakeExecutor` + 임시 디렉터리(`tempfile`)**: 기록된 호출, 백업 파일, 저널 줄, "바뀐 상태면 되돌리지 않음", "백업 실패 시 아무것도 안 바꿈".
- **실제 시스템 테스트는 `--dry-run`만** `#[ignore]`로 자동화한다. 실제 적용은 **자동 테스트에서 하지 않는다**. 개발 중 실제 적용은 사람 승인 후 수동으로 하고 결과를 기록한다(capability map Ask first).
- CLI 종료 코드·터미널 아님 거부는 바이너리 테스트로(stdin을 파이프로 주면 거부).

## Boundaries (map 대비 추가분)
- **Always:** 적용 전에 미리보기와 터미널 확인 / 백업을 먼저 저장 / 적용 후 다시 진단해 결과 보고 / 되돌리기 전에 현재 상태가 우리가 쓴 그대로인지 확인 / 명령은 인자 배열로
- **Ask first:** 개발 중 실제 시스템에 처음 적용 / 새 수정 종류 추가 / 저널 형식 변경
- **Never:** 확인 없이 변경 / `wsl --shutdown`·vhdx 조작·Windows 관리자 작업 / `.wslconfig`·git 설정·`vm.drop_caches`·state 디렉터리 외의 곳에 쓰기 / 셸 문자열로 명령 실행 / 그 사이 바뀐 파일을 덮어쓰며 되돌리기

## Success Criteria
1. 수정 3종 각각에 대해 계획(steps·needs_sudo·needs_wsl_restart·undoable)이 테스트로 고정된다. git은 scope 3종, `.wslconfig`는 키 있음·없음·섹션 없음·파일 없음·CRLF·BOM·키 중복.
2. `.wslconfig` 편집은 대상 줄 외의 바이트를 바꾸지 않는다(이 PC의 실제 `.wslconfig` fixture로 diff 1줄 확인).
3. `--dry-run`, 확인 거절(`n`, 빈 입력), 터미널 아님에서 `Executor` 호출이 0회다.
4. 백업 저장 실패 시 `Executor`의 변경 호출이 0회다.
5. `apply` 후 `undo`를 하면 파일 내용·git 값이 원래와 바이트 단위로 같다(새로 만든 파일은 삭제됨). fake로 검증.
6. 그 사이 파일·값이 바뀌었으면 `undo`가 아무것도 바꾸지 않고 `Changed` 오류를 낸다.
7. `undo`는 `undoable = false` 기록을 건너뛴다. 되돌릴 것이 없으면 그렇게 말하고 종료 코드 0.
8. Unknown·Ok·vhdx-bloat·mnt-c-repo에 `fix`를 요청하면 아무것도 바꾸지 않고 이유를 보여준다.
9. 모든 명령 실행이 인자 배열이다(`sh -c` 없음, `grep`으로 확인).
10. 이 PC에서 사람 승인 후 수동으로: `wsl-doctor fix git-autocrlf --dry-run`(고칠 것 없음), 임시로 만든 `core.autocrlf=true`(global) → `fix` → `undo` 왕복, `.wslconfig`는 **`--dry-run`만**(실제 파일은 바꾸지 않음) — 결과를 기록한다.
11. clippy 경고 0, fmt 통과, 라이브러리 코드에 `unwrap()`/`expect()` 없음.
12. 끊긴 수정: 바꾸기 전 상태 그대로면 `failed`, 쓴 내용 그대로면 `applied`로 (확인 후) 기록하고, 그 밖이면 기록 없이 거부하며 저널 경로를 보여준다. 터미널 없음·거절·`--dry-run`·확인 사이 상태 변화면 저널이 바뀌지 않는다. `Executor` 호출은 어느 경우에도 0회다.

## Out of Scope (Deferred)
- vhdx 축소·sparse 전환 — 문서화된 방법 없음(`sparseVhd`는 새 VHD에만 적용). V2에서 Microsoft 문서가 생기면 재검토
- `--yes`(확인 건너뛰기) — 안전 우선. 스크립트 사용 요구가 생기면 V2
- 여러 단계 undo, undo 목록 선택 — V1은 마지막 하나
- 동시 실행 잠금(두 `fix`가 동시에) — V1은 단일 사용자 수동 실행을 가정
- `mnt-c-repo` 자동 이동
- Windows 쪽 스크립트 생성 — V1에서 필요한 수정이 없어짐
- `wsl --shutdown` 자동 실행 — capability map Never

## Decisions (2026-11-27, 승인 시 초안대로 확정)
- `autoMemoryReclaim=disabled`를 고칠 때 값을 `gradual`로 명시한다(줄을 지우지 않는다).
- `undo`가 되돌릴 수 없는 기록(`page-cache`)을 건너뛸 때 그 사실을 한 줄로 알린다.
- 성공 기준 10의 실제 git 설정 왕복 테스트는 그 시점에 다시 사람 승인을 받고 진행한다.

## Open Questions
- (없음)
