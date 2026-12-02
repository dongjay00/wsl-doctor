# Implementation Plan: 0.2 — 보안 보강과 남은 리뷰 항목

Source spec: spec/SPEC-hardening.md

## Overview
v0.1.0 `/ship` 리뷰에서 미룬 항목을 0.2.0으로 낸다. 위험이 큰 것부터: 저널을 믿지 않기(T1) → 상태 폴더·저널 파일(T2) → 원자적 쓰기(T3) → 확인 입력(T4)까지가 보안 핵심이고, 여기서 독립 리뷰를 한 번 받는다(Checkpoint A). 그다음 작은 보강(T5), 정확성(T6), 테스트·불안정 요인(T7, T8), 마무리(T9). 저널 형식과 기존 안전장치(미리보기, `y`, 직전 재확인)는 그대로 둔다.

이전 계획: `tasks/archive/{probe,doctor,remedy,cockpit}-*.md`.

## Architecture Decisions
- **검증은 읽는 쪽 경계에서 한 번.** 저널에서 step을 꺼내는 곳(`plan_undo`, `plan_resolve`)이 `validate_step`을 거친다. `undo`/`resolve`/`render`는 검증된 값만 받는다. "V1 수정이 만들 수 있는 것"의 정의는 fix 모듈 옆에 둬서, 수정이 바뀌면 검증도 같이 바뀌게 한다.
- **`.wslconfig` 경로는 지금 계산한다.** 저널의 `EditFile.path`는 현재 Windows 프로필의 `.wslconfig`와 같아야 한다. 프로필을 모르면(interop 멈춤) 판정하지 않고 거부한다 — 안전한 쪽.
- **`rustix`는 remedy에만, 쓰는 곳은 두 군데.** `journal.rs`(`O_NOFOLLOW`로 열기, 폴더 `lstat`)와 `exec.rs`(임시 파일 `O_CREAT|O_EXCL|O_NOFOLLOW`). 입력 비우기(`tcflush`)는 실제 터미널을 아는 바이너리 쪽 `Terminal`에 훅으로 넣어, remedy의 흐름 코드는 테스트에서 가짜 훅을 받는다.
- **"터미널"의 정의를 한 곳에서.** `interactive = stdin && stdout이 터미널`을 바이너리의 `with_terminal`에서 계산한다. remedy는 지금처럼 `term.interactive`만 본다.
- **메모리 제약.** 변이 실험은 500MB 미만, 모든 테스트 실행에 timeout. render.rs의 diff 보호 장치를 빼는 변이는 하지 않는다(`tasks/archive/cockpit-todo.md`의 세션 중단 사고).

## Dependency Graph
```
T1 저널 step 검증 (A)                     ─┐
T2 상태 폴더·저널 파일 (B, rustix 추가)    ─┤
T3 원자적 쓰기 임시 파일 (C)               ─┤  (서로 독립, 위험 순서로)
T4 확인 입력: tcflush, stdout도 터미널 (D) ─┘
   (Checkpoint A: 보안 핵심 → 독립 리뷰)
T5 작은 보강 (E)            ─┐
T6 정확성 (F)               ─┤  (서로 독립)
T7 테스트 보강 (G17)         ─┤
T8 불안정 요인·LCS (G18, G19) ┘
   (Checkpoint B: 전체 통과, CI 초록)
T9 문서·버전 0.2.0·spec 반영
   (Checkpoint C → /review → /ship)
```

## Task List

### Phase 1: 보안 핵심
- [x] Task 1: 저널 step 검증
- [x] Task 2: 상태 폴더·저널 파일 보강
- [x] Task 3: 원자적 쓰기 임시 파일
- [x] Task 4: 확인 입력

### Checkpoint A: 보안 핵심
- [x] SC 1–4, 테스트·clippy·fmt·CI
- [x] 독립 리뷰(security-auditor) — 통과, Low 2 · Info 7
- [x] Task 4b: 리뷰 반영(fd 기준 폴더 확인, 상대 HOME, 중복 pending, 계산한 경로, UndoPlan 봉인, 임시 파일 권한·FIFO)

### Phase 2: 보강과 정리
- [x] Task 5: 작은 보강
- [x] Task 6: 정확성
- [x] Task 7: 테스트 보강
- [x] Task 8: 불안정 요인과 LCS

### Checkpoint B
- [x] SC 5–8, CI 초록

### Phase 3: 마무리
- [x] Task 9: 문서·버전·spec 반영

### Checkpoint C: 0.2.0
- [ ] SC 1–9
- [ ] `/review` → `/ship`

## Risks and Mitigations
| Risk | Impact | Mitigation |
|------|--------|------------|
| 검증이 정상 0.1.0 저널까지 거부 | High | 0.1.0이 실제로 쓰는 step 모양(3종)을 테스트 픽스처로 고정, 실제 저널 형식 그대로 읽기 테스트 |
| `.wslconfig` 경로 비교가 대소문자·경로 표기 차이로 어긋남 | Med | 저장할 때와 같은 계산(`windows_profile` + `.wslconfig`)으로 비교, 실제 시스템 `--dry-run`으로 확인 |
| 상태 폴더 소유자 검사가 정상 환경(예: 홈이 다른 마운트)에서 오탐 | Med | 소유자 = 현재 euid, 권한은 group/other **쓰기**만 거부. 이 PC에서 실제 확인 |
| `tcflush`가 pty에서 기대와 다르게 동작 | Med | pty 테스트로 "미리 친 y는 답이 아님"을 직접 확인 |
| stdout 터미널 요구로 TUI 흐름이 막힘 | Med | TUI는 일반 터미널을 넘겨주므로 stdout도 터미널 — 기존 pty 테스트(`u` 흐름)로 확인 |
| 메모리 큰 실험으로 세션 중단 | High | 위 메모리 제약 |

## Open Questions
- (없음 — spec Decisions 참고)
