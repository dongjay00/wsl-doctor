# Implementation Plan: probe — V1

Source spec: spec/SPEC-probe.md

## Overview
`probe` crate를 만든다. 다른 모듈(`doctor`, `remedy`, `cockpit`)이 쓸 시스템 정보를 타입이 있는 스냅샷으로 제공하는 **읽기 전용** 라이브러리다. 시스템 접근(`Fs`, `CommandRunner`)은 trait으로 주입해서, 기본 테스트는 fake만 쓰고 실제 시스템은 `#[ignore]` 테스트에서만 읽는다.

## Architecture Decisions
- **수집 함수 하나 = 세로 조각 하나.** 각 작업은 "파서 + 수집 함수 + fixture 테스트 + 깨진 입력 테스트 + (필요하면) 실제 시스템 ignored 테스트"를 한 번에 끝낸다. 파서만 먼저 다 만들고 나중에 연결하는 식(가로 조각)은 하지 않는다.
- **첫 작업에서 아키텍처 전체를 한 번 관통한다.** workspace, `Fs` trait, `Probed<T>`, `ProbeError`, fake, 그리고 가장 단순한 `memory()`까지. 이후 작업은 이 패턴을 반복한다.
- **위험한 것부터.** 외부 명령 실행(타임아웃·kill·인코딩)과 PowerShell 레지스트리 조회(vhdx)를 앞쪽에 둔다. 여기서 막히면 spec을 고쳐야 하므로 일찍 알아야 한다.
- **fake는 `testing` feature로 공개.** 다음 모듈(`doctor`)의 테스트도 같은 fake를 쓴다.
- **fixture는 이 PC에서 실제 채취 후 익명화.** 사용자 이름 → `user`, 배포판 GUID → `{00000000-0000-0000-0000-000000000000}`.
- **모듈 파일 구성:** `src/lib.rs`(재수출·묶음 함수), `src/sys.rs`(trait·Real 구현), `src/testing.rs`(fake), `src/error.rs`(`ProbeError`, `Probed`), 수집 대상별 파일(`memory.rs`, `windows.rs`, `wslconfig.rs`, `git.rs`, `disk.rs`, `cpu.rs`, `process.rs`, `env.rs`).

## Dependency Graph
```
T1 workspace + Fs + Probed + fakes + memory
 ├── T2 CommandRunner (timeout, lossy UTF-8) + windows_profile
 │    ├── T3 wsl_env + vhdx (PowerShell 레지스트리)
 │    ├── T4 wslconfig (INI, 원문 보존)        ← windows_profile 경로 필요
 │    └── T5 git_settings + work_location
 ├── T6 root_disk (statvfs)
 │
 T7 static_snapshot 묶음 + Serialize + 실측 ≤3s   ← T1~T6
 │
 T8 cpu_sample + usage_since                       ← T1
 T9 top_processes                                  ← T1
 T10 live_snapshot 묶음 + 실측 ≤50ms               ← T8, T9
```
병렬 가능: T3·T4·T5·T6은 T2 이후 서로 독립. T8·T9는 T1 이후 독립. (단, 현재는 한 세션에서 순서대로 진행)

## Task List

### Phase 1: Foundation (아키텍처 관통 + 가장 위험한 외부 명령)
- [x] Task 1: workspace 골격과 `memory()` 세로 조각
- [x] Task 2: `CommandRunner`(타임아웃·lossy UTF-8)와 `windows_profile()`

### Checkpoint A: Foundation ✅ (2026-11-27)
- [x] `cargo test --workspace`, clippy, fmt 통과
- [x] `cargo test -p probe -- --ignored`로 실제 `memory()`, `windows_profile()` 성공
- [x] 사람 리뷰: trait 모양(`Fs`, `CommandRunner`, `Probed`) 승인. Windows 쪽 잔존 프로세스는 받아들이기로 결정(spec Out of Scope에 기록)

### Phase 2: Windows 쪽 정보 (가장 불확실한 부분)
- [x] Task 3: `wsl_env()`와 `vhdx()`
- [x] Task 4: `wslconfig()` INI 파서

### Checkpoint B: Windows 쪽 ✅ (2026-11-27)
- [x] 이 PC에서 vhdx 162.6GB, `.wslconfig`의 `memory=12GB` 등이 실측과 일치
- [x] WSL2가 아닐 때 Windows 명령을 호출하지 않는 것을 fake 호출 기록으로 확인

### Phase 3: 나머지 정적 정보 + doctor용 묶음
- [x] Task 5: `git_settings()`와 `work_location()`
- [x] Task 6: `root_disk()`
- [x] Task 7: `static_snapshot()` 묶음과 JSON 직렬화

### Checkpoint C: doctor가 쓸 준비 완료 ✅ (2026-11-27)
- [x] spec Success Criteria 1~4, 7 충족
- [x] 실제 시스템 `static_snapshot()` 3초 이내(388ms), 모든 항목 `Ok`
- [x] 사람 리뷰: JSON 모양 승인, PowerShell 타임아웃 3초 유지

### Phase 4: 실시간 정보 (cockpit용)
- [x] Task 8: `cpu_sample()`과 `usage_since()`
- [x] Task 9: `top_processes()`
- [x] Task 10: `live_snapshot()` 묶음

### Checkpoint D: probe 완료 ✅ (2026-11-27)
- [x] spec Success Criteria 1~9 전부 충족
- [x] `grep -rn 'unwrap()\|expect(' crates/probe/src` 결과가 테스트 코드(`#[cfg(test)]`)뿐
- [x] Definition of Done 확인 후 사람 리뷰 → `/review` (재리뷰 Approve)

## Risks and Mitigations
| Risk | Impact | Mitigation |
|------|--------|------------|
| `powershell.exe` 첫 실행(콜드 스타트)이 3초를 넘김 | Med | Task 3에서 콜드/웜 각각 실측. 넘으면 타임아웃 값 조정을 spec 변경으로 제안 |
| 타임아웃 후 자식 프로세스(`powershell.exe`)가 Windows 쪽에 남음 | Med | **확인됨 (Task 2, 2026-11-27):** WSL 쪽 interop 프로세스를 SIGKILL해도 Windows 쪽 `powershell.exe`는 계속 실행된다. Linux 쪽 자식은 kill+reap된다(테스트로 보장). Checkpoint A에서 **받아들이기로 결정** — V1의 Windows 명령은 짧은 조회뿐이라 스스로 끝난다 |
| 레지스트리 출력 형식이 배포판마다 다름(`\\?\` 접두어 등) | Med | 실측 출력(Ubuntu + docker-desktop) 두 형식을 fixture로 |
| `/proc/<pid>/status` 읽는 도중 프로세스 소멸 | Low | NotFound/ESRCH를 건너뛰는 fake 테스트(Task 9) |
| 실측 시간 테스트(≤3s, ≤50ms)가 부하 상황에서 흔들림 | Low | `#[ignore]` 실제 시스템 테스트로만 두고 기본 테스트에서 제외 |
| Windows interop 호출이 가끔 3초 넘게 멈춤 | Med | **Task 8에서 원인 재조사:** 동시 호출만의 문제가 아니다. 직렬 실험 140회 중 1회 `cmd.exe`가 3초 넘게 실제로 살아 있었다(`try_wait` = None). SIGCHLD 유실·벽시계 점프 가설은 기각(`wait-timeout`은 `Instant` 사용). 병렬은 빈도를 높일 뿐. 제품은 3초·재시도 없음 유지(재확인). 실제 시스템 테스트는 기준을 낮추지 않고 `timeout` 실패 시 1회 재실행, 그래도 timeout이면 `scripts/interop_latency.py`로 환경 확인(capability map Commands). **Task 9 이후 측정:** Task 9 직후 묶음 2회 연속 실패 → 직후 실험 140회 0건, 묶음 15회 0건 = 지연은 시간대에 몰려 발생, 메모리 압박 가설 기각 |
| `rustix` statvfs feature 이름/시그니처 착오 | Low | Task 6에서 공식 문서(docs.rs) 확인 후 구현 (source-driven) |

## Open Questions
- (없음 — spec의 질문은 승인 시 결정됨)
