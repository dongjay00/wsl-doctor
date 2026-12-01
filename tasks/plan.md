# Implementation Plan: cockpit — V1

Source spec: spec/SPEC-cockpit.md

## Overview
`crates/cockpit`(TUI)을 만들고 인자 없는 `wsl-doctor`에 붙인다. 먼저 doctor의 문구 채우기를 공개하고(Task 1), 빈 TUI가 뜨고 깨끗하게 닫히는 것부터 관통한 뒤(Task 2), Live 탭 → Doctor 탭 → 일시 정지 수정 흐름 순서로 얹는다. 시스템을 바꾸는 코드는 새로 만들지 않는다 — 변경은 remedy의 `run_fix`/`run_undo`뿐이다.

이전 계획: `tasks/archive/probe-*.md`, `tasks/archive/doctor-*.md`, `tasks/archive/remedy-*.md`.

## Architecture Decisions
- **터미널 복구를 첫 슬라이스에서.** 대체 화면·raw 모드 진입/복구, panic hook, `Screen` trait을 Task 2에서 만든다. 이게 깨지면 사용자의 터미널이 망가지므로 가장 먼저 검증한다.
- **상태(`App`)·그리기(`draw`)·실행(`runtime`) 분리.** `update(&mut App, Event) -> Vec<Effect>`와 `draw(frame, &App)`는 I/O가 없어서 단위 테스트·`TestBackend` 스냅샷으로 다 덮는다. `runtime`만 crossterm·스레드·probe·remedy를 만진다.
- **진단 스레드는 `System`을 스스로 만든다.** `probe::System`은 `Box<dyn Fs>` 등을 들고 있어 `Send`가 아니다. 스레드에는 `Fn() -> System + Send` 팩토리(실제는 `System::real`)를 넘긴다. 테스트는 fake 팩토리.
- **세대 번호로 오래된 진단 결과를 버린다.** 동시에 한 개만 돌리고, 일시 정지 중 도착한 결과도 버린다.
- **수정 흐름은 주입.** runtime은 `Suspend(Action)`을 받으면 `Screen::suspend` → 주입된 흐름 클로저(실제: 새 스냅샷 + `run_fix`/`run_undo`) → Enter 대기 → `Screen::resume`. 테스트는 fake `Screen` + 가짜 흐름으로 순서와 "실패해도 resume"을 검증.
- **스냅샷 테스트는 고정 크기(80×24 등)와 고정 데이터.** 시각(`checked 14:02:31`)은 App에 값으로 넣어 스냅샷이 흔들리지 않게 한다.

## Dependency Graph
```
T1 doctor: finding_text / summary_line 공개 (출력 바이트 동일)
T2 cockpit 골격: crate, 바이너리 no-args, Screen + 터미널 복구, 탭·키 안내·q, 작은 화면
 ├── T3 Live 탭 (tick, live_snapshot + root_disk, 게이지, Top 10)
 │    (Checkpoint A: 사람이 TUI 띄워 Live 확인)
 └── T4 Doctor 탭 (T1 필요: 진단 스레드, 목록·상세·요약, 선택, r, checking…)
      └── T5 f/u 일시 정지 흐름 (remedy run_fix/run_undo, 메모리 입력, Enter, 재진단)
           (Checkpoint B: 사람 — f 미리보기 후 N, u 되돌릴 것 없음)
           └── T6 마무리: SC 점검, en/ko·이스케이프 스냅샷 보강, README, doctor spec 반영
                (Checkpoint C → /review)
```

## Task List

### Phase 0: doctor 공개 함수
- [x] Task 1: `finding_text` / `summary_line` 공개

### Phase 1: 뜨고 닫히는 TUI
- [x] Task 2: cockpit 골격과 터미널 복구
- [x] Task 3: Live 탭

### Checkpoint A: Live
- [x] 자동 테스트·clippy·fmt
- [x] 사람: 이 PC에서 `wsl-doctor` → Live 갱신, 탭 전환, 창 크기 변경, `q`/Ctrl-C 후 터미널 정상

### Phase 2: Doctor와 수정
- [x] Task 4: Doctor 탭
- [x] Task 5: `f` / `u` 일시 정지 흐름

### Checkpoint B: 수정 흐름
- [x] Success Criteria 1–7
- [x] 사람: Doctor 탭 확인, `f`로 미리보기까지 간 뒤 `N` → 아무것도 안 바뀜(파일 sha256 전후 비교), `u` → 되돌릴 것 없음. 실제 적용(`y`)은 하지 않음

### Phase 3: 마무리
- [x] Task 6: 남은 성공 기준, README, doctor spec 반영

### Checkpoint C: cockpit 완료
- [x] Success Criteria 1–11
- [x] Definition of Done → `/review` (리뷰 지적 R1·O1·O2·N1–N3 반영)

## Risks and Mitigations
| Risk | Impact | Mitigation |
|------|--------|------------|
| 오류·패닉 후 터미널이 raw 모드/대체 화면에 남음 | High | Task 2에서 guard(Drop) + panic hook, fake `Screen`으로 "오류에도 resume/restore" 테스트, Checkpoint A에서 사람 확인 |
| 일시 정지 중 crossterm이 stdin을 계속 읽어 remedy의 `[y/N]` 입력을 가로챔 | High | 일시 정지 동안 이벤트 poll을 멈춤(입력 스레드 없이 메인 루프에서만 poll). 복귀 전 남은 이벤트를 비움. Checkpoint B에서 사람 확인 |
| UI 스레드가 `static_snapshot`(최대 ~3초, 가끔 10초)에 막힘 | Med | 진단 스레드 + 채널, SC 3 테스트(진단 완료 없이 키 처리) |
| `System`이 `Send`가 아님 | Med | 팩토리를 넘겨 스레드 안에서 생성 |
| ratatui 0.30 / crossterm 0.29 API가 예상과 다름 | Med | Task 2에서 먼저 확인(공식 문서·예제 기준). 다르면 spec이 아니라 구현을 맞추고, 범위가 바뀌면 묻기 |
| 스냅샷이 환경(시각, 터미널 크기)에 따라 흔들림 | Low | 고정 크기 `TestBackend`, 시각은 App 값 |
| TUI에서 실수로 실제 수정 적용 | High | cockpit은 remedy 흐름만 부르고 `y`는 사람이 터미널에 직접 입력. 자동 테스트는 가짜 흐름만. Checkpoint B에서도 `N`만 |

## Open Questions
- (없음)
