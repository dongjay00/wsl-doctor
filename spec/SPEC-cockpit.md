# Spec: cockpit — V1

Module id: `cockpit` (see `spec/capability-map.md`)
Status: approved (2026-11-30); 0.2.0 보강 반영(`spec/SPEC-hardening.md`, 2026-12-02); 0.3.0 반영(`spec/capability-map.md` "V2 (0.3.0)", 2026-12-02)
Depends on: `probe`, `doctor`, `remedy`
Inherits: Tech Stack, Project Structure, Commands, Code Style, Testing Strategy, Boundaries from the capability map.

## Objective
`wsl-doctor`를 인자 없이 실행하면 뜨는 **TUI 조종석**. 터미널을 떠나지 않고 "지금 WSL이 무엇을 얼마나 쓰는지"(Live 탭)와 "무엇이 문제이고 어떻게 고치는지"(Doctor 탭)를 한 화면에서 보고, 고칠 수 있는 항목은 그 자리에서 고치고 되돌린다.

이 모듈은 **새 판정도, 새 변경 경로도 만들지 않는다.** 수집은 probe, 판정과 문구는 doctor, 변경은 remedy의 CLI 흐름(미리보기 → `[y/N]` → 기록 → 적용 → 재진단)을 그대로 쓴다. cockpit의 일은 보여주기, 키 입력, 그리고 수정·되돌리기 동안 TUI를 잠시 내려놓는 것이다.

사용자: WSL2에서 개발하며 "왜 느리지/메모리를 왜 이렇게 먹지?"가 궁금한 개발자.

### 사용자 결정 (2026-11-30)
- **수정 방식:** `f`를 누르면 TUI를 일시 정지(일반 화면으로 복귀)하고 remedy의 기존 `fix` 흐름을 터미널에서 그대로 실행한다. 끝나면 "Enter를 누르면 돌아갑니다" → TUI 복귀 → Doctor 재진단. TUI 안 확인 대화상자는 만들지 않는다(확인 경로를 하나로 유지). (0.3, hardening-2) TUI가 넘긴 동안 묻는 메모리 값·"Press Enter" 질문도 프롬프트를 보인 뒤 읽기 직전에 입력 버퍼를 비운다 — `cockpit::run(lang, flush_input, flow)`에 바이너리가 `tcflush` 훅을 넘긴다.
- **되돌리기:** `u` 키로 같은 방식의 `undo` 흐름.
- **Doctor 재진단 시점:** 시작할 때, `r`을 눌렀을 때, 수정·되돌리기 후. 백그라운드 스레드에서 돌리고 화면은 계속 반응한다. 주기적 자동 재진단은 하지 않는다(Windows 호출 비용).
- **실행:** `wsl-doctor`(인자 없음)는 stdin과 stdout이 모두 터미널이면 TUI, 아니면 도움말을 stderr로 내고 종료 코드 2. `check`/`fix`/`undo`는 그대로. (`SPEC-doctor.md`의 "인자 없이 실행하면 도움말"을 이 spec이 대체한다 — cockpit 출시 후 doctor spec에 반영.)

## Screens

### 공통
```
 wsl-doctor   [1 Live]  2 Doctor                       checking…
┌──────────────────────────────────────────────────────────────┐
│ (탭 내용)                                                     │
└──────────────────────────────────────────────────────────────┘
 1/2/Tab 탭  ↑↓ 선택  f 고치기  u 되돌리기  r 다시 진단  q 종료
```
- 맨 윗줄: 이름, 탭, 오른쪽에 Doctor 진단 상태(`checking…` / 마지막 진단 시각 `checked 14:02:31` / 실패 이유). (0.3, interop-latency) 진단 시각 뒤에 보고서의 `interop-latency` 결과로 `· Windows 0.5s`(가장 느린 호출) 또는 `· Windows timed out`(Unknown 색), Windows 호출이 없었으면 없음. 탭 옆에 자리가 모자라면(60열) 시간 초과만 보이고 지연은 생략해 탭 이름을 지킨다.
- 맨 아랫줄: 현재 탭에서 쓸 수 있는 키(Live: `1/2/Tab`·`u`·`r`·`q`, Doctor: 여기에 `↑↓`·`f`), 또는 마지막 동작의 한 줄 결과(예: `f: vhdx-bloat has no fix — see the action text`). 결과 줄은 다음 키 입력까지 보인다.
- 언어: `check`와 같은 규칙(`LC_ALL` → `LC_MESSAGES` → `LANG`, `ko`로 시작하면 한국어). 모든 화면 문구에 en/ko.
- 색: 심각도별(Warn 노랑, Info 파랑, Unknown 회색, Ok 초록), 게이지는 70% 이상 노랑·90% 이상 빨강. 색이 없어도 라벨(`WARN` 등)과 숫자로 읽을 수 있어야 한다.
- 터미널이 **60×16보다 작으면** 내용 대신 "터미널이 너무 작습니다 (최소 60×16)"만 표시한다. 크기 변경에 바로 따라간다.
- 시스템에서 온 텍스트(프로세스 이름, 경로, unknown 이유 등)는 `doctor::render::escape_control`을 거쳐 그린다.

### Live 탭 (1초마다 갱신)
- **Memory 게이지:** 사용 = `total − available`. 옆에 `used / total`(GiB)과 %.
- **Cache 게이지:** `cached + buffers + sreclaimable` ÷ total (doctor `page-cache`와 같은 정의). 30% 이상이면 옆에 `≥30%` 표시.
- **Swap 게이지:** `swap_total − swap_free` ÷ swap_total. swap_total이 0이면 "no swap".
- **CPU:** 지난 갱신 이후 사용률 %. 첫 갱신은 `—`.
- **Disk (/):** `used / total`과 %.
- **Top processes:** RSS 내림차순 10개 — `PID  NAME  RSS`. 높이가 모자라면 들어가는 만큼만.
- 항목이 `Unavailable`이면 그 자리에 `unavailable: <reason>`. 다른 항목은 계속 갱신한다.
- 수집: `probe::live_snapshot(&sys, prev, 10)` + `probe::root_disk(&sys)`. **Windows 명령을 부르지 않는다.**
- (0.3, `spec/SPEC-live-graphs.md`) **그래프:** `App.history`(`live::LiveHistory`)가 최근 60 tick의 메모리·CPU %를 든다(값 없는 tick은 더하지 않음, 메모리에만). 게이지 아래 `Memory 1 min`·`CPU 1 min` 스파크라인(눈금 0–100, 최신이 오른쪽, 짧으면 왼쪽 빈칸, 없으면 `—`, 낮은 값도 `▁`)과 `now N%  peak N%`. 퍼센트는 게이지 라벨과 같은 함수(`live::percent`, 짝수 쪽 반올림). 본문 높이 ≥ 14일 때만(최소 크기 화면은 그대로).

### Doctor 탭
- 왼쪽(또는 좁으면 위): 결과 목록, `Severity::DISPLAY_ORDER` 순서. 한 줄 = `라벨  check_id  요약`. 고칠 수 있는 항목에는 `[f]` 표시.
- 오른쪽(또는 아래): 선택한 항목의 요약·근거·조치 전체 문구(`check`의 텍스트 출력과 같은 내용), Unknown이면 이유.
- 아래 요약 줄: `1 warning, 0 info, 0 unknown, 4 ok` (check와 같은 문구).
- 첫 진단이 끝나기 전에는 `checking…`만 표시. 재진단 중에는 이전 결과를 그대로 보여주고 윗줄에 `checking…`.
- **`f`가 켜지는 조건:** 선택한 항목이 `fix == InWsl`이고 severity가 Warn 또는 Info이며, 진단 중이 아닐 때. 그 밖이면 아무것도 하지 않고 결과 줄에 이유(고칠 수 없음 / 이미 괜찮음 / 확인 불가 / 진단 중).

## Fix / Undo (일시 정지 흐름)
```
f (또는 u) → TUI 내려놓기(대체 화면 나가기, raw 모드 해제)
  → [wslconfig-memory의 no-memory-limit이면] "Memory limit for WSL (e.g. 8GB; empty to cancel): " 입력
  → "Checking…" → static_snapshot 새로 수집 (fix만; 미리보기는 지금 상태 기준. 입력을 먼저 받아 기다린 뒤 묻지 않게)
  → remedy::cli::run_fix / run_undo (실제 터미널: stdin·stdout, interactive = true)
  → "Press Enter to return to wsl-doctor…" 대기
  → TUI 복구 → 결과 줄에 종료 코드 요약(done / declined / failed) → Doctor 재진단 시작
```
- 확인·미리보기·sudo·저널·끊긴 수정 처리는 전부 remedy가 한다. cockpit은 `--dry-run`·`--yes` 같은 우회를 만들지 않는다.
- `--memory` 입력이 비어 있으면 아무것도 실행하지 않고 "취소" 후 Enter 대기. 형식 검사는 remedy가 한다(잘못된 값은 remedy의 거부 문구).
- `u`는 어느 탭에서도, 선택과 상관없이 "가장 최근 수정"을 되돌린다(remedy 규칙 그대로).
- 일시 정지 중에는 Live 갱신과 키 처리를 멈춘다. 진행 중이던 백그라운드 진단 결과는 버린다(수정 후 다시 진단하므로).
- **터미널 복구 보장:** 정상 종료, 오류, 패닉, 수정 흐름 중 오류 어느 경우에도 raw 모드와 대체 화면을 원래대로 돌려놓는다(panic hook 포함).

## Keys
| 키 | 동작 |
|---|---|
| `1`, `2`, `Tab`, `Shift-Tab` | 탭 전환 |
| `↑`/`↓`, `k`/`j` | Doctor 목록 선택 (끝에서 멈춤, 순환 없음) |
| `f` | 선택 항목 고치기 (Doctor 탭) |
| `u` | 마지막 수정 되돌리기 |
| `r` | Doctor 다시 진단 (진단 중이면 무시) |
| `q`, `Esc`, `Ctrl-C` | 종료 (종료 코드 0) |

## Architecture
```
crates/cockpit/src/
  lib.rs       → pub fn run(lang: Lang, flow: &mut dyn FnMut(Request) -> i32) -> io::Result<i32>
                 (Request::Fix { check_id, memory } | Request::Undo — flow는 바이너리의 fix/undo 명령, dry_run 없음)
  app.rs       → App 상태 + update(&mut App, Event) -> Vec<Effect>   (순수, I/O 없음)
  view/        → fn draw(frame, &App)  (live.rs, doctor.rs, chrome.rs)   (순수, TestBackend로 테스트)
  text.rs      → 화면 문구 en/ko
  runtime.rs   → crossterm 이벤트 루프, 1초 tick, 진단 스레드, Effect 실행, 일시 정지
```
- **상태와 그리기는 순수하게.** `update`는 키·tick·진단 완료 이벤트를 받아 상태를 바꾸고 할 일(`Effect`)을 돌려준다.
- **`Effect`:** `RefreshLive`, `StartDoctor`, `Suspend(Action::Fix { check_id, needs_memory } | Action::Undo)`, `Quit`. `runtime`만 이것을 실행한다.
- **진단 스레드:** `StartDoctor`마다 스레드 하나가 `static_snapshot` → `doctor::run_all`을 돌리고 채널로 `(generation, Report)`를 보낸다. 세대 번호가 지금 것이 아니면 버린다. 진단 중에는 새 진단을 시작하지 않는다(`r`, `f`는 기다림). 예외: `f`/`u` 흐름에서 돌아오면 진행 중이던 진단을 버리고 새로 시작한다 — 버린 스레드는 뒤에서 끝까지 돌 수 있지만(읽기 전용, probe 명령은 타임아웃 있음) 결과는 쓰이지 않는다.
- **일시 정지 경계:** `trait Screen { fn suspend(&mut self) -> io::Result<()>; fn resume(&mut self) -> io::Result<()>; }`. 실제 구현은 crossterm, 테스트는 호출 기록 fake. 수정 흐름 자체(`run_fix`/`run_undo`)는 클로저로 주입해 테스트에서 가짜로 바꾼다.

### doctor에 필요한 것 (cockpit Task 1)
`render_text`가 안에서 하는 "한 결과의 문구 채우기"를 공개한다. 출력은 지금과 바이트 단위로 같아야 한다.
```rust
pub struct FindingText { pub summary: String, pub evidence: Option<String>, pub action: Option<String> }
pub fn finding_text(finding: &Finding, lang: Lang) -> FindingText; // Unknown이면 summary = "확인할 수 없음: <reason>" 문구
pub fn summary_line(report: &Report, lang: Lang) -> String;
```

### 바이너리
- `Cli`의 `command`를 `Option`으로 바꾸고 `arg_required_else_help`를 뺀다. `None`이면 터미널 확인 후 `cockpit::run`, 아니면 도움말(stderr) + 2.
- `Cargo.toml` workspace members에 `crates/cockpit` 추가. 의존성 `ratatui 0.30`, `crossterm 0.29`(capability map에 승인됨).

## Testing Strategy
- **`app.rs`:** 키·tick·진단 이벤트별 상태 전이와 `Effect`를 단위 테스트(탭 전환, 선택 경계, `f`가 켜지는/꺼지는 조건 전부, 진단 중 `r` 무시, 오래된 세대 결과 버림, 종료 키).
- **`view/`:** ratatui `TestBackend` + `insta` 스냅샷 — Live(정상, 일부 Unavailable, 첫 tick CPU `—`, swap 없음), Doctor(진단 전, 결과 5종 섞임, Unknown 선택, 진단 중), 작은 터미널, en/ko 각각. 제어 문자가 든 프로세스 이름이 이스케이프되는지.
- **`runtime.rs`:** fake `Screen` + 가짜 수정 클로저로 일시 정지 순서(suspend → 흐름 → Enter 대기 → resume → StartDoctor)와, 흐름이 오류를 내도 resume이 불리는지 확인. Live 갱신이 FakeRunner를 0회 부르는지. (0.2) 답 없이 끝난 진단 스레드는 오류로 끝남, 메모리 입력 읽기 실패는 취소, resume 실패는 그 오류로 루프 종료, 밀린 tick은 몰아 내지 않음(`TerminalEvents::wait`).
- (0.2) **pty 테스트(`#[ignore]`, CI에서 실행):** 키마다 화면에 표지가 나올 때까지 기다린 뒤 입력하고(상한 있음), 끝은 종료를 기다린다 — 고정 대기 없음.
- **실제 시스템(`#[ignore]`):** 없음 — TUI는 사람이 확인한다(Checkpoint).
- 기본 `cargo test`는 실제 터미널·`/proc`·Windows·sudo를 건드리지 않는다.

## Boundaries (capability map에 더해)
- **Always:** 화면을 바꾸는 코드에는 스냅샷 테스트 / 터미널 복구 경로를 먼저 구현 / 시스템 텍스트는 이스케이프
- **Ask first:** TUI에서 실제 `f`로 수정을 **적용**(`y`)하는 첫 확인 — 그 전까지 사람 확인은 미리보기 후 `N`만 / 새 의존성(ratatui·crossterm 외)
- **Never:** cockpit 안에서 시스템을 직접 바꾸기(변경은 remedy 흐름만) / remedy 확인 단계를 건너뛰는 경로 / UI 스레드에서 `static_snapshot` 호출 / `wsl --shutdown`

## Success Criteria
1. `wsl-doctor`가 터미널에서 TUI로 뜨고, 터미널이 아니면(`wsl-doctor < /dev/null`, `| cat`) 도움말과 종료 코드 2. `check`/`fix`/`undo` 동작과 출력은 그대로(기존 테스트 통과).
2. Live 탭이 1초마다 메모리·캐시·스왑·CPU·디스크·Top 10을 갱신하고, 갱신에 외부 명령이 0회(FakeRunner 기록).
3. Doctor 진단은 UI 스레드 밖에서 돈다: 진단이 끝나지 않은 동안에도 탭 전환·선택·종료 키가 처리된다(테스트: 진단 완료 이벤트 없이 키 이벤트 처리).
4. `f`는 InWsl + Warn/Info + 진단 중 아님에서만 `Suspend(Fix)`를 내고, 그 밖의 각 경우는 이유가 든 결과 줄만 바꾼다.
5. 일시 정지 흐름: suspend → (fix면 새 스냅샷) → remedy 흐름 → Enter 대기 → resume → 재진단, 그리고 흐름이 실패해도 resume. `no-memory-limit`에서만 메모리 값을 묻고, 빈 값은 아무것도 실행하지 않는다.
6. 정상 종료·오류·패닉 후 터미널이 원래 상태(raw 모드 꺼짐, 대체 화면 나감).
7. 60×16 미만에서는 "너무 작음" 안내만, 크기를 키우면 바로 정상 화면.
8. Live·Doctor·작은 화면 스냅샷이 en/ko 모두 있고, 시스템 텍스트의 제어 문자가 화면에 그대로 나가지 않는다.
9. `doctor::finding_text`/`summary_line` 공개 후 `check` 텍스트 출력이 바이트 단위로 같다(기존 스냅샷 그대로).
10. 사람 확인(Checkpoint): 이 PC에서 TUI를 띄워 두 탭을 보고, `f`로 미리보기까지 간 뒤 `N` → 아무것도 안 바뀜, `u`는 "되돌릴 것 없음" 확인. 실제 적용은 별도 승인 후.
11. clippy 경고 0, fmt 통과, 라이브러리 코드에 `unwrap`/`expect` 없음.

## Out of Scope (Deferred)
- TUI 안 미리보기·확인 대화상자 — 확인 경로를 둘로 만들지 않기 위해(사용자 결정)
- 주기적 Doctor 자동 재진단 — Windows 호출 비용, `r`로 충분
- 마우스, 테마·설정 파일, 키 재지정
- 프로세스 정렬 바꾸기·종료(kill) — 조종석이 시스템을 바꾸는 경로가 늘어남
- ~~메모리·CPU 시간 그래프(히스토리)~~ — 0.3에서 구현(`spec/SPEC-live-graphs.md`)
- ~~Windows interop 지연 표시~~ — 0.3에서 구현(`spec/SPEC-interop-latency.md`)

## Open Questions
- (없음 — 위 사용자 결정으로 정리. Top N=10, 최소 60×16, 게이지 70/90% 색 경계는 제안값이며 리뷰에서 바꿀 수 있음)
