# Tasks: probe — V1

Source spec: spec/SPEC-probe.md
Plan: tasks/plan.md

공통 Verification (모든 작업):
- `cargo test --workspace`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo fmt --all -- --check`

---

## Phase 1: Foundation

## Task 1: workspace 골격과 `memory()` 세로 조각

**Description:** Cargo workspace와 `crates/probe`를 만들고, 아키텍처의 뼈대(`Fs` trait, `RealFs`, `FakeFs`, `ProbeError`, `Probed<T>`)를 세운 뒤 `/proc/meminfo`를 읽는 `memory()`를 끝까지 연결한다. 이후 모든 작업이 따라 할 패턴을 확정하는 작업.

**Acceptance criteria:**
- [x] `parse_meminfo`가 실제 채취 fixture를 bytes 단위 `MemInfo`로 파싱 (total, available, free, cached, buffers, swap_total, swap_free, sreclaimable)
- [x] 빈 문자열·필수 키 누락·숫자 아닌 값·잘린 마지막 줄에서 패닉 없이 에러, `memory()`는 `Probed::Unavailable`
- [x] `FakeFs`가 `testing` feature로 공개되고, `memory()`가 `FakeFs`로 테스트됨

**Verification:**
- [x] `cargo test -p probe` (8 passed)
- [x] `cargo test -p probe -- --ignored memory` — 실제 `/proc/meminfo` 읽기 성공
- [x] 공통 Verification

**Status:** ✅ done — `Fs`는 이번 작업에 필요한 `read_to_string`만 두었다. `file_len`·`statvfs` 등은 해당 작업에서 추가.

**Dependencies:** None

**Files likely touched:**
- `Cargo.toml` (workspace, lint 설정)
- `crates/probe/Cargo.toml`
- `crates/probe/src/lib.rs`, `src/error.rs`, `src/sys.rs`, `src/testing.rs`
- `crates/probe/src/memory.rs`
- `crates/probe/tests/fixtures/meminfo.txt`

**Estimated scope:** Medium (골격 파일이 많지만 각 파일은 작음)

---

## Task 2: `CommandRunner`(타임아웃·lossy UTF-8)와 `windows_profile()`

**Description:** 외부 명령 실행 추상화를 만든다. `RealRunner`는 `wait-timeout`으로 타임아웃을 걸고, 넘기면 kill + wait. stdout은 lossy UTF-8. `FakeRunner`는 응답·에러·지연을 흉내내고 호출 기록을 남긴다. 이를 써서 `cmd.exe /c echo %USERPROFILE%` → `wslpath -u`로 `/mnt/c/Users/<name>`을 얻는 `windows_profile()`을 구현한다.

**Acceptance criteria:**
- [x] `FakeRunner`로 타임아웃을 흉내내면 `Probed::Unavailable { reason }`에 "timeout" 포함 (Success Criteria 3)
- [x] 잘못된 UTF-8 바이트(CP949 샘플)가 섞인 stdout에서도 패닉·에러 없이 문자열 반환
- [x] 실제 시스템에서 `windows_profile()`이 `/mnt/c/Users/...` 경로 반환, `sleep`을 300ms 타임아웃으로 실행하면 2초 안에 `Timeout` + 자식 프로세스 종료됨(`pgrep`으로 확인)

**Verification:**
- [x] `cargo test -p probe` (17 passed)
- [x] `cargo test -p probe -- --ignored` (memory, windows_profile 통과)
- [x] 공통 Verification

**Status:** ✅ done
- `RealRunner` 테스트(`sh`, `sleep` 실행)는 시스템 상태를 바꾸지 않고 결정적이라 기본 테스트에 포함했다.
- **발견:** 타임아웃으로 interop 프로세스를 kill해도 Windows 쪽 `powershell.exe`는 남는다(실측). plan.md Risks 참고, Checkpoint A에서 결정.

**Dependencies:** Task 1

**Files likely touched:**
- `crates/probe/src/sys.rs`, `src/testing.rs`
- `crates/probe/src/windows.rs`
- `crates/probe/Cargo.toml` (`wait-timeout`)

**Estimated scope:** Small–Medium

### Checkpoint A: Foundation ✅
- [x] 공통 Verification 통과
- [x] `cargo test -p probe -- --ignored` 전체 통과
- [x] 사람 리뷰: `Fs` / `CommandRunner` / `Probed` 모양 승인, Windows 쪽 잔존 프로세스는 받아들임

---

## Phase 2: Windows 쪽 정보

## Task 3: `wsl_env()`와 `vhdx()`

**Description:** `wsl_env()`는 `/proc/sys/kernel/osrelease`, WSLInterop 파일, `WSL_DISTRO_NAME`으로 WSL2 여부·interop·배포판 이름을 판별한다. `vhdx()`는 PowerShell로 `HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss`를 조회해 현재 배포판의 `BasePath`를 찾고(`\\?\` 접두어 처리), `ext4.vhdx` 크기를 읽는다. 가장 불확실한 작업이라 일찍 둔다.

**Acceptance criteria:**
- [x] 실측 PowerShell JSON(Ubuntu-24.04 + docker-desktop, 익명화)을 fixture로 파싱해 현재 배포판의 vhdx 경로를 고르고 `\\?\` 접두어를 처리
- [x] PowerShell 출력이 단일 객체(배포판 1개)일 때와 배열일 때 모두 처리, 일치하는 배포판이 없으면 `Unavailable`
- [x] WSL2가 아니면 `vhdx()`가 Windows 명령을 호출하지 않음 (FakeRunner 호출 기록 0회) — interop 꺼짐, 배포판 이름 없음도 동일

**Verification:**
- [x] `cargo test -p probe` (33 passed)
- [x] `cargo test -p probe -- --ignored` — 이 PC에서 162,636,234,752 bytes 반환. 연속 2회 실행 334ms / 335ms
- [x] 공통 Verification

**Status:** ✅ done
- spec 변경: `vhdx(&System, &WslEnv)`로 `WslEnv`를 인자로 받는다(같은 판별을 두 번 하지 않도록). 환경 변수 주입용 `Env` trait을 `System`에 추가.
- 측정 한계: 직전에 PowerShell을 실행한 뒤라 진짜 콜드 스타트(재부팅 직후)는 재지 못했다. 3초 타임아웃 대비 여유는 약 9배.

**Dependencies:** Task 2

**Files likely touched:**
- `crates/probe/src/env.rs`
- `crates/probe/src/windows.rs`
- `crates/probe/tests/fixtures/lxss.json`, `lxss_single.json`

**Estimated scope:** Medium

## Task 4: `wslconfig()` INI 파서

**Description:** `<profile>/.wslconfig`를 읽어 `WslConfig`로 파싱한다. 섹션·키 대소문자 무시, `#`/`;` 주석, 원문 보존(remedy가 diff를 만들 때 사용). 파일이 없으면 `Ok(None)`.

**Acceptance criteria:**
- [x] 실측 `.wslconfig` fixture에서 `[wsl2]`의 `memory`, `swap`, `networkingMode`를 대소문자 무관하게 조회, 원문 문자열 그대로 보존
- [x] 주석·빈 줄·섹션 없는 키·중복 키·`swapFile=C:\\temp\\...` 같은 백슬래시 값 처리
- [x] 파일 없음 → `Ok(None)`, 읽기 권한 없음 → `Unavailable`

**Verification:**
- [x] `cargo test -p probe` (45 passed)
- [x] `cargo test -p probe -- --ignored` — 이 PC에서 `autoMemoryReclaim = None` 확인
- [x] 공통 Verification

**Status:** ✅ done
- 파서 규칙: 중복 키는 마지막 값 사용, 값은 쓰인 그대로(백슬래시 이스케이프 해석 안 함), 줄 맨 앞의 `#`/`;`만 주석으로 취급(값 뒤 인라인 주석은 값의 일부), UTF-8 BOM 무시, CRLF 처리.
- fixture는 실제 `.wslconfig`를 그대로 복사(CRLF 유지, 개인정보 없음 확인).

**Dependencies:** Task 2 (`windows_profile` 경로)

**Files likely touched:**
- `crates/probe/src/wslconfig.rs`
- `crates/probe/tests/fixtures/wslconfig.ini`

**Estimated scope:** Small

### Checkpoint B: Windows 쪽 ✅
- [x] 공통 Verification 통과
- [x] vhdx 크기, `.wslconfig` 값이 사전 조사 실측과 일치
- [x] 사람 리뷰 (추가 지적 없이 다음 `/build` 진행)

---

## Phase 3: 나머지 정적 정보 + doctor용 묶음

## Task 5: `git_settings()`와 `work_location()`

**Description:** `git config --show-origin --get core.autocrlf` / `core.eol`로 줄바꿈 설정과 출처를 읽고, `git rev-parse --show-toplevel`과 경로 접두어로 현재 작업 위치가 `/mnt/<drive>/` 위인지 판별한다.

**Acceptance criteria:**
- [x] 설정 있음/없음(`git config` exit 1)/git 미설치(`Unavailable`)를 FakeRunner로 구분
- [x] `/mnt/c/...`, `/mnt/d/...`는 `on_windows_mount = true`, `/home/...`·`/mnt/wsl/...`은 false
- [x] git 저장소 밖이면 `git_root = None`

**Verification:**
- [x] `cargo test -p probe` (53 passed)
- [x] `cargo test -p probe -- --ignored` — 이 PC: autocrlf/eol 미설정, git_root = wsl-doctor, on_windows_mount = false
- [x] 공통 Verification

**Status:** ✅ done
- `work_location`은 `/mnt/<한 글자>`만 Windows 드라이브로 본다. automount root 커스텀은 spec Out of Scope에 추가.
- `git config`가 exit 1·0 이외(예: 설정 파일 손상)로 끝나면 stderr를 담아 `Unavailable`.

**Dependencies:** Task 2

**Files likely touched:**
- `crates/probe/src/git.rs`

**Estimated scope:** Small

## Task 6: `root_disk()`

**Description:** `Fs::statvfs`를 `rustix`로 구현하고 루트 파일시스템의 total/used/available을 bytes로 돌려준다. 구현 전 docs.rs에서 `rustix` 1.1의 statvfs API와 feature 이름을 확인한다.

**Acceptance criteria:**
- [x] `FakeFs`가 준 `FsStats`로 used = total − free 계산이 맞음 (블록 크기 반영)
- [x] statvfs 실패 시 `Unavailable`
- [x] 실제 시스템 값이 `df -B1 /`과 1% 이내로 일치 — 실측은 바이트 단위까지 동일

**Verification:**
- [x] `cargo test -p probe` (58 passed)
- [x] `cargo test -p probe -- --ignored` (7 passed)
- [x] 공통 Verification

**Status:** ✅ done
- docs 확인: rustix 1.1.6 소스에서 `rustix::fs::statvfs(path) -> io::Result<StatVfs>`, 필드 `f_frsize/f_blocks/f_bfree/f_bavail: u64`, feature `fs` 확인.
- `f_frsize`가 0이면 `f_bsize`로 대체. 블록 수가 어긋나도 `saturating_*`로 언더플로 없음.

**Dependencies:** Task 1

**Files likely touched:**
- `crates/probe/src/sys.rs`, `src/testing.rs`
- `crates/probe/src/disk.rs`
- `crates/probe/Cargo.toml` (`rustix`)

**Estimated scope:** Small

## Task 7: `static_snapshot()` 묶음과 JSON 직렬화

**Description:** doctor용 묶음 함수. `wsl_env`를 먼저 보고 WSL2일 때만 Windows 쪽 수집을 한다. 모든 스냅샷 타입에 `Serialize`를 붙이고 JSON 모양을 insta 스냅샷으로 고정한다.

**Acceptance criteria:**
- [x] WSL2가 아니면 `powershell.exe`/`cmd.exe` 호출 0회 (Success Criteria 4) — interop 꺼짐도 동일
- [x] 한 항목이 `Unavailable`이어도 나머지가 채워진 스냅샷 반환
- [x] 실제 시스템에서 모든 항목 `Ok`, 전체 3초 이내 (Success Criteria 7) — 388ms / 395ms

**Verification:**
- [x] `cargo test -p probe` (62 passed, insta JSON 스냅샷 포함)
- [x] `cargo test -p probe -- --ignored --test-threads=1` (8 passed)
- [x] 공통 Verification

**Status:** ✅ done
- 계획 변경: 스냅샷 테스트를 `tests/static_snapshot.rs` 대신 `src/snapshot.rs` 단위 테스트로 둠(fake를 쓰려면 통합 테스트에 `testing` feature 설정이 필요해서). 스냅샷 파일은 `src/snapshots/`.
- **발견 (디버깅):** 실제 시스템 테스트를 병렬로 돌리면 Windows interop 호출이 몰려 `powershell.exe`가 3초 타임아웃을 넘긴다(3회 중 3회 일부 실패). 단독 ~320ms, 직렬 8/8 통과. 앱은 순차 호출이므로 테스트 명령을 `--test-threads=1`로 변경(capability map). ⚠️ **Task 8에서 정정:** 직렬에서도 드물게 발생한다(아래 Task 8 발견 참고) — 병렬은 빈도를 높일 뿐 원인이 아니었다. **제품 타임아웃 값은 바꾸지 않음** → Checkpoint C에서 3초 유지로 결정.

**Dependencies:** Task 1–6

**Files likely touched:**
- `crates/probe/src/lib.rs`
- `crates/probe/tests/static_snapshot.rs`
- `crates/probe/tests/snapshots/*.snap`
- `crates/probe/Cargo.toml` (`serde`, dev: `insta`)

**Estimated scope:** Medium

### Checkpoint C: doctor가 쓸 준비 완료 ✅
- [x] Success Criteria 1–4, 7 충족
- [x] 사람 리뷰: JSON 모양 승인, PowerShell 타임아웃 3초 유지

---

## Phase 4: 실시간 정보 (cockpit용)

## Task 8: `cpu_sample()`과 `usage_since()`

**Description:** `/proc/stat` 첫 줄을 `CpuSample`로 파싱하고, 두 샘플 사이의 사용률(0.0–100.0)을 계산한다. 전체 합산만(코어별은 Deferred).

**Acceptance criteria:**
- [x] fixture 두 개(t0, t1)로 계산한 사용률이 손계산 값과 일치 (31/405 = 7.654%)
- [x] 카운터가 같으면 0.0, 카운터가 줄어든 이상한 입력에서도 0.0–100.0 범위 유지(패닉 없음)
- [x] 깨진 입력 → `Unavailable`

**Verification:**
- [x] `cargo test -p probe` (72 passed)
- [x] 공통 Verification

**Status:** ✅ done
- 실제 시스템 확인: 같은 2초 구간에서 `vmstat`과 비교 8%↔8.2%, 10%↔10.6%, 6%↔5.6%.
- 4필드만 있는 옛 커널 형식도 처리(iowait 등은 0).

**Dependencies:** Task 1

**Files likely touched:**
- `crates/probe/src/cpu.rs`
- `crates/probe/tests/fixtures/stat_t0.txt`, `stat_t1.txt`

**Estimated scope:** Small

## Task 9: `top_processes()`

**Description:** `/proc`의 숫자 디렉토리를 열거해 `/proc/<pid>/status`의 `Name`, `VmRSS`를 읽고 RSS 내림차순 Top N(기본 10)을 돌려준다. 커널 스레드(`VmRSS` 없음)는 제외.

**Acceptance criteria:**
- [x] 정렬·N개 자르기·`VmRSS` 없는 항목 제외가 fake로 검증됨
- [x] 읽는 도중 사라진 프로세스(NotFound)는 건너뛰고 나머지 반환 (Success Criteria 6)
- [x] 실제 시스템에서 10개 이하 반환, 첫 항목 RSS가 가장 큼 — `ps --sort=-rss`와 PID·RSS 일치

**Verification:**
- [x] `cargo test -p probe` (80 passed)
- [x] `cargo test -p probe -- --ignored real_system_top_processes`
- [x] 공통 Verification

**Status:** ✅ done (Task 9 범위)
- `Fs::read_dir_names` 추가. `FakeFs`는 등록된 경로에서 하위 이름을 계산한다.
- 같은 RSS는 PID 오름차순(출력 안정성). 숫자가 아닌 `/proc` 항목(`self`, `meminfo`)은 무시. `VmRSS` 파싱 실패 프로세스는 건너뜀.
- ⚠️ 실제 시스템 테스트 전체 실행은 **2회 연속 실패**(1회차 `vhdx` powershell 3s timeout, 재실행 `wslconfig`의 cmd.exe 2s timeout). Task 9와 무관한 Windows interop 테스트지만, 합의한 규칙상 진짜 실패로 보고 사람에게 보고함. 당시 WSL 메모리 여유 274MiB, 스왑 5.5/8GiB(가설: 메모리 압박 → interop 지연, 미확인).

**Dependencies:** Task 1

**Files likely touched:**
- `crates/probe/src/process.rs`
- `crates/probe/tests/fixtures/proc_status_*.txt`

**Estimated scope:** Small

## Task 10: `live_snapshot()` 묶음

**Description:** cockpit용 묶음 함수. memory + cpu(이전 샘플 있으면 사용률) + top_processes. 외부 명령을 쓰지 않는다.

**Acceptance criteria:**
- [x] FakeRunner 호출 기록 0회 (Success Criteria 5)
- [x] `prev = None`이면 CPU 사용률은 `None`, 이전 샘플이 있으면 값 존재
- [x] 실제 시스템에서 1회 수집 50ms 이내 (Success Criteria 8) — 디버그 빌드 약 5.2~6.0ms

**Verification:**
- [x] `cargo test -p probe` (84 passed)
- [x] `cargo test -p probe -- --ignored --test-threads=1` (11 passed)
- [x] 공통 Verification

**Status:** ✅ done
- `LiveSnapshot`에 이번 틱의 `cpu` 샘플을 담아 다음 호출의 `prev`로 넘기게 했다(spec의 "memory + cpu + top" 그대로). `CpuSample`에 `Serialize` 추가.
- 파일 위치: 계획의 `tests/live_snapshot.rs` 대신 `src/live.rs` 단위 테스트(Task 7과 같은 이유).

**Dependencies:** Task 8, Task 9

**Files likely touched:**
- `crates/probe/src/lib.rs`
- `crates/probe/tests/live_snapshot.rs`

**Estimated scope:** Small

### Checkpoint D: probe 완료 ✅
- [x] spec Success Criteria 1–9 전부 충족
- [x] 라이브러리 코드에 `unwrap()`/`expect()` 없음 (테스트 코드 제외)
- [x] Definition of Done 확인 (README는 doctor 바이너리 단계로 미룸)
- [x] 사람 리뷰 → `/review` (Request changes → 수정 → 재리뷰 Approve, 아래 Review 절)

---

## Review (2026-11-27, `/review`, ref `623e2cb`)

독립 리뷰(`code-reviewer` 에이전트, 작업 맥락 없이 spec과 코드만 검토) 결과: **Request changes**. 변이 실험 7개 중 5개 검출.

| 지적 | 등급 | 처리 | 커밋 |
|---|---|---|---|
| `windows_profile`: CP949 깨짐 → 틀린 경로가 `Ok` → `.wslconfig` 없음 오판, `%VAR%` 확장으로 `&` 뒤가 명령으로 실행 | Required | 지연 확장(`/v:on`, `!USERPROFILE!`) + 출력 검증 + 폴더 존재 확인 | `a14e38b`(spec), `374a3df` |
| spec ↔ 구현 불일치(`Fs::exists`, FakeRunner 지연) | Required | `exists` 구현·사용, 지연 흉내는 spec에서 제외 | `a14e38b`, `374a3df` |
| `RealRunner`: 손자 프로세스가 pipe를 쥐면 타임아웃 무시 | Optional | **후속 작업** — spec Out of Scope에 기록 | `a14e38b` |
| Lxss 항목의 null 필드가 전체 파싱 실패 유발 | Optional | 필드를 `Option`으로, 빠진 항목은 건너뜀 | `300a039` |
| `git_settings`가 cwd를 받지 않음 | Optional | `git_settings(&System, cwd)`, `git -C <cwd> config` | `29a21e6` |
| guest 제외·빈 `WSL_DISTRO_NAME` 필터를 테스트가 못 지킴 (살아남은 변이 2개) | Optional / Nit | 테스트 추가, 두 변이 모두 이제 검출됨을 재실험으로 확인 | `9e5b06f` |
| 극단값 산술 오버플로 panic, 낡은 주석, 에러 종류 | Nit | `checked_mul`/`saturating_*`, 주석 갱신, `UnexpectedOutput` | `815a025` |

FYI(조치 없음, doctor spec에서 검토): WSL2 판별이 osrelease 문자열에만 의존(커스텀 커널), `static_snapshot` 최악 시간 ≈15초(평소 0.36초), `Probed::Unavailable.reason`이 문자열뿐이라 doctor가 사유를 구분하기 어려움, `ProcInfo.name`은 신뢰할 수 없는 문자열(cockpit 출력 시 제어문자 처리).

### Follow-up
- [ ] `RealRunner` 타임아웃이 손자 프로세스 pipe에도 지켜지게 (reader 결과를 채널 + `recv_timeout`) — **doctor todo의 Carried over로 이관 (2026-11-27)**

## Re-review (2026-11-27, ref `e28546e`)

같은 리뷰어 에이전트의 재검토: **Approve**. 원래 지적 R1·R2·O4·O5·O6·Nit 모두 해결 확인, O3는 합의대로 보류. 변이 재실험에서 M1·M2 포함 6개 검출, 1개(M12)는 의미상 같은 변이.

| 새 지적 | 등급 | 처리 | 커밋 |
|---|---|---|---|
| 값에 `!`가 있으면 정상 프로필 경로도 거부 (지연 확장은 값 안의 `!`를 그대로 출력) | Optional | 정확히 `!USERPROFILE!`일 때만 거부, spec 문구 수정, `C:\Users\Hey!` 테스트 | `4261e1f` |
| `FakeFs::exists`가 NotFound로 등록한 경로·빈 경로를 존재한다고 답함 | Nit | 실제 `Path::exists`와 맞춤, 테스트 4개 | `8751d9a` |
| 프로필 폴더 없음이 `NotApplicable` | Nit | `UnexpectedOutput`(사유에 경로와 missing 유지) | `de650a2` |
