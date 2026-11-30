# Implementation Plan: remedy — V1

Source spec: spec/SPEC-remedy.md
Also implements: spec/SPEC-doctor-fix-kinds.md (Task 1 — remedy depends on it)

## Overview
`crates/remedy`(수정 계획·적용·되돌리기·기록)를 만들고 `wsl-doctor fix <id>` / `wsl-doctor undo`를 붙인다. 먼저 doctor의 fix 종류를 delta spec대로 바꾼다. 시스템을 바꾸는 모든 동작은 `Executor`를 거치므로, 자동 테스트는 `FakeExecutor`와 임시 디렉터리만 쓴다.

이전 계획: `tasks/archive/probe-*.md`, `tasks/archive/doctor-*.md`.

## Architecture Decisions
- **`git-autocrlf` 수정 하나로 전체 경로를 먼저 관통한다.** 계획 → 미리보기 → 확인 → 백업·기록 → 적용 → 재진단 → undo까지 이 수정으로 끝낸 뒤(Phase 1), 같은 틀에 `.wslconfig`와 `page-cache`를 얹는다(Phase 2). 저널·백업·확인 흐름이 가장 위험한 부분이라 일찍 검증한다.
- **계획(`plan`)과 실행(`apply`/`undo`)을 분리한다.** `plan`은 읽기만 하고(probe의 `System`), 사람용 미리보기는 `Plan`을 렌더링해서 만든다. 그래서 `--dry-run`은 "plan + render"일 뿐이고 실행 코드에 닿지 않는다.
- **"그 사이 바뀌었으면 멈춤"을 Step에 내장한다.** `SetGitConfig { from, to }`, `EditFile { before, after }`처럼 Step이 기대하는 이전 상태를 들고 있어서, apply 직전과 undo 직전에 같은 비교를 한다.
- **백업 → 기록 → 변경 순서.** 저널 항목은 "pending"으로 먼저 쓰고, 변경이 끝나면 "applied"로 갱신한다. 중간에 끊기면 다음 실행에서 pending 항목을 보고 사용자에게 알린다(복구는 사람이 판단).
- **`remedy`는 probe의 `testing` feature를 dev-dependency로 쓴다.** `FakeRunner`로 `git config --show-scope` 조회를 흉내낸다.
- **CLI 확인 입력은 주입 가능하게.** 바이너리는 실제 stdin·`IsTerminal`을, 테스트는 문자열 입력을 쓴다(확인 로직은 `remedy` 쪽 순수 함수).

## Dependency Graph
```
T1 doctor delta (Fix kinds, WindowsScript 삭제, 문구)
 └── T2 remedy 골격 + Plan/Step/Refusal + git-autocrlf plan()
      └── T3 Executor/FakeExecutor + Journal + apply() (git)
           └── T4 undo (git) + "바뀌었으면 멈춤"
                └── T5 CLI fix/undo + 미리보기(en/ko) + 확인 + --dry-run + 종료 코드
                     (Checkpoint A: git 왕복 — 사람 승인 후 실제 1회)
                     ├── T6 .wslconfig 편집 순수 함수
                     │    └── T7 wslconfig-memory plan/apply/undo + --memory
                     └── T8 page-cache (DropCaches, undo 건너뛰기 안내)
                          (Checkpoint B)
                          └── T9 마무리: SC 점검, 실제 시스템 --dry-run 테스트, README
                               (Checkpoint C → /review)
```

## Task List

### Phase 0: doctor delta
- [x] Task 1: doctor fix 종류 변경 (`SPEC-doctor-fix-kinds.md`)

### Phase 1: git-autocrlf로 전체 경로 관통
- [x] Task 2: remedy 골격과 git-autocrlf 계획
- [x] Task 3: Executor·Journal과 적용
- [x] Task 4: 되돌리기
- [x] Task 5: `wsl-doctor fix` / `undo` CLI

### Checkpoint A: 수정 1개 왕복 ✅ (2026-11-27)
- [x] 자동 테스트: fake로 fix → undo 왕복이 바이트 단위로 원래와 같음
- [x] **사람 승인 후** 이 PC에서 실제 1회: global `core.autocrlf=true`를 임시로 설정 → `fix` → `undo` → 원래 상태(미설정) 확인 (fix·undo는 사용자가 자기 터미널에서 실행)
- [x] 사람 리뷰: 미리보기·확인 문구, 저널 모양

### Phase 2: 나머지 수정
- [x] Task 6: `.wslconfig` 편집 함수
- [x] Task 7: wslconfig-memory 수정
- [x] Task 8: page-cache 수정

### Checkpoint B: 수정 3종 ✅ (2026-11-30)
- [x] Success Criteria 1–8 충족
- [x] 이 PC에서 `fix wslconfig-memory --dry-run`, `fix page-cache --dry-run` 확인 (실제 적용 안 함)
- [x] drvfs 원자적 쓰기 1회 확인 (`crates/remedy/tests/drvfs.rs`)
- [x] 사람 리뷰

### Phase 3: 마무리
- [x] Task 9: 남은 성공 기준, 실제 시스템 dry-run 테스트, README

### Checkpoint C: remedy 완료 ✅ (2026-11-30)
- [x] Success Criteria 1–12
- [x] Definition of Done → `/review` (Required 4건 처리, Optional은 todo 후속)

## Risks and Mitigations
| Risk | Impact | Mitigation |
|------|--------|------------|
| 실제 파일·설정을 잘못 바꿈 | High | 자동 테스트는 fake·임시 디렉터리만. 실제 적용은 Checkpoint A의 git 1회만, 사람 승인 후. `.wslconfig`는 dry-run만 |
| 적용 중간에 끊겨 백업·기록·실제 상태가 어긋남 | High | 백업 → pending 기록 → 변경 → applied 순서. pending이 남아 있으면 다음 실행에서 알리고 새 수정을 막음 |
| `/mnt/c`(drvfs)에서 임시 파일 + rename이 기대대로 동작하지 않음 | Med | T7에서 원자적 쓰기를 Linux 임시 디렉터리로 테스트. drvfs에서의 실제 동작은 사람 승인 후 `/mnt/c` 아래 임시 폴더로 1회 확인할지 Checkpoint B에서 결정 |
| `git config --show-scope`가 없는 git | Low | git 2.26 미만이면 `NotSupported`로 거부(개발 PC는 2.43) |
| sudo 프롬프트가 자동 테스트를 멈춤 | Med | 자동 테스트는 `FakeExecutor`만 — 실제 `sudo`를 부르는 테스트 없음. `run_interactive`는 바이너리 수동 확인만 |
| 저널 파일이 깨짐 | Med | 한 줄 JSON. 읽을 수 없는 줄이 있으면 undo를 거부하고 위치를 알림(추측해서 되돌리지 않음) |
| 사용자가 이 도구 밖에서 같은 설정을 바꿈 | Med | Step의 이전 상태 비교로 apply·undo 모두 거부 (Success Criteria 6) |

## Open Questions
- (없음)
