# Spec: probe — V1

Module id: `probe` (see `spec/capability-map.md`)
Status: approved (2026-11-27); 0.2.0 보강 반영(`spec/SPEC-hardening.md`, 2026-12-02); 0.3.0 반영(`spec/capability-map.md` "V2 (0.3.0)", 2026-12-02)
Depends on: —
Inherits: Tech Stack, Project Structure, Commands, Code Style, Testing Strategy, Boundaries from the capability map.

## Objective
다른 모듈(`doctor`, `remedy`, `cockpit`)이 쓸 **시스템 정보를 타입이 있는 스냅샷으로** 제공한다. 이 모듈은 읽기만 한다 — 시스템 상태를 바꾸는 코드는 없다.

사용자는 이 모듈을 직접 보지 않는다. "사용자"는 다른 모듈이며, 이들이 요구하는 것은:
- `doctor`: 한 번 수집해서 판정할 정적 정보(메모리, 디스크, vhdx, `.wslconfig`, git 설정, cwd)
- `cockpit`: 1초 간격으로 다시 읽을 실시간 정보(메모리, CPU, 프로세스 Top N)
- 공통: 테스트에서 실제 시스템 없이 가짜 데이터를 꽂을 수 있을 것

### 사전 조사 (2026-11-27, 이 PC 실측)
| 항목 | 출처 | 실측값 |
|---|---|---|
| 메모리 | `/proc/meminfo` | 총 11.7GiB, available 4.6GiB, Cached 4.1GiB |
| 스왑 | `/proc/swaps` | 8GiB 중 5.6GiB 사용 |
| 루트 디스크 | statvfs(`/`) | 사용 98.1GB |
| vhdx 파일 | Windows 레지스트리 `Lxss\*\BasePath` + `ext4.vhdx` 크기 | 162.6GB (사용량보다 ~64GB 큼) |
| `.wslconfig` | `%USERPROFILE%\.wslconfig` | `memory`, `swap`, `networkingMode=mirrored` 있음, `autoMemoryReclaim` 없음 |
| WSL 판별 | `/proc/sys/fs/binfmt_misc/WSLInterop`, `uname -r` | interop enabled, `*-microsoft-standard-WSL2` |
| `powershell.exe` 레지스트리 조회 | 실측 | 0.41초 |
| `/proc/sys/vm/drop_caches` | 읽기 | Permission denied (쓰기는 root 전용, 읽을 필요 없음) |

→ V1 점검 중 최소 2개(vhdx 비대, `autoMemoryReclaim` 없음)가 이 PC에서 걸릴 것으로 보인다. "와, 이런 게 있었네" 가정이 부분적으로 확인됨.

## Public Interface (doctor/remedy/cockpit과의 계약)

### 시스템 접근 추상화
```rust
pub trait Fs {
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
    fn file_len(&self, path: &Path) -> io::Result<u64>;
    fn exists(&self, path: &Path) -> bool; // windows_profile 결과 검증용 (리뷰 후 구현)
    fn read_dir_names(&self, path: &Path) -> io::Result<Vec<String>>; // /proc/<pid> 열거용
    fn statvfs(&self, path: &Path) -> io::Result<FsStats>;
}

pub trait CommandRunner {
    /// 타임아웃을 넘기면 자식 프로세스를 kill하고 `ProbeError::Timeout`.
    /// 타임아웃은 출력 pipe가 닫힐 때까지를 포함한다: 자식은 끝났는데 손자 프로세스가
    /// pipe를 쥐고 있으면 기한에 `Timeout`(손자는 kill하지 않는다 — 읽기 전용 crate).
    /// 자식이 기한 직전에 끝났을 때를 위해 출력 대기에는 최소 50ms 여유를 둔다.
    fn run(&self, program: &str, args: &[&str], timeout: Duration) -> Result<CommandOutput, ProbeError>;
}

pub trait Env {
    fn var(&self, key: &str) -> Option<String>; // WSL_DISTRO_NAME 등 (Task 3에서 추가)
}

pub struct System { fs, runner, env } // Real* 구현, 또는 테스트용 fake
```
- 실제 구현: `RealFs`, `RealRunner`. fake 구현: `FakeFs`(경로 → 내용 맵), `FakeRunner`(명령+인자 → 출력 또는 즉시 타임아웃 맵, 호출 기록). 지연 흉내는 쓰는 곳이 없어 제외(리뷰 후 결정). fake는 `probe` crate의 `testing` feature로 다른 crate 테스트에도 제공.
- `CommandOutput`의 stdout은 **lossy UTF-8**로 디코드(Windows 명령의 CP949 등 깨진 바이트 때문에 실패하지 않도록). PowerShell 호출 시 `[Console]::OutputEncoding=[Text.Encoding]::UTF8`을 앞에 붙인다.

### 부분 실패 표현
```rust
pub enum Probed<T> {
    Ok(T),
    Unavailable { reason: String }, // 권한 없음, 명령 없음, 타임아웃, 파싱 실패
}
```
- 한 항목이 실패해도 스냅샷 전체는 실패하지 않는다. `doctor`는 `Unavailable` 항목을 "확인 불가"로 표시할 수 있어야 한다.

### 스냅샷 타입과 수집 함수
| 함수 | 반환 | 출처 | 비고 |
|---|---|---|---|
| `wsl_env(&System)` | `WslEnv { is_wsl2, interop_enabled, distro_name, kernel_release }` | `/proc/sys/kernel/osrelease`, WSLInterop 파일, `WSL_DISTRO_NAME` | WSL2가 아니면 나머지 Windows 쪽 수집을 건너뛴다 |
| `memory(&System)` | `Probed<MemInfo { total, available, free, cached, buffers, swap_total, swap_free, sreclaimable }>` (bytes) | `/proc/meminfo` | |
| `cpu_sample(&System)` | `Probed<CpuSample>` | `/proc/stat` 첫 줄 | `CpuSample::usage_since(&prev) -> f32` (0.0~100.0) |
| `top_processes(&System, n)` | `Probed<Vec<ProcInfo { pid, name, rss }>>` | `/proc/<pid>/status`의 `Name`, `VmRSS` | 읽는 도중 사라진 프로세스는 조용히 건너뜀. RSS 내림차순 |
| `root_disk(&System)` | `Probed<DiskUsage { total, used, available }>` | statvfs(`/`) | |
| `windows_profile(&System)` | `Probed<PathBuf>` (`/mnt/c/Users/<name>`) | `cmd.exe /d /v:on /c echo !USERPROFILE!` → `wslpath -u` → `Fs::exists`로 폴더 확인 | 실행당 1회, 타임아웃 2초. (0.2) `/d`로 레지스트리 AutoRun을 끈다. `wslpath`에는 `X:\`나 `\\`로 시작하는 값만 넘기고(옵션으로 읽힐 값 차단), 아니면 `Unavailable` — `vhdx`도 같다. 지연 확장(`!VAR!`)으로 값 안의 `&` 등 cmd 메타문자가 명령으로 해석되지 않게 한다. 결과에 `U+FFFD`(인코딩 깨짐)·줄바꿈이 있거나, 결과가 그대로 `!USERPROFILE!`(변수 없음)이거나, 변환된 폴더가 없으면 `Unavailable`. 값 안의 `!`는 지연 확장에서도 그대로 출력되므로 정상 경로로 받는다(재리뷰 후 수정) — 깨진 경로로 `.wslconfig`를 "없음"으로 오판하지 않기 위해 |
| `wslconfig(&System, &profile)` | `Probed<Option<WslConfig>>` | `<profile>/.wslconfig` | 없으면 `Ok(None)`. INI 파서: 섹션·키 대소문자 무시, `#`/`;` 주석, 원문 보존(remedy가 수정 diff 만들 때 필요) |
| `vhdx(&System, &WslEnv)` | `Probed<VhdxInfo { path, file_size }>` | PowerShell로 `HKCU:\...\Lxss` 조회 → 현재 `distro_name`과 일치하는 `BasePath` → `ext4.vhdx` 크기 | `\\?\` 접두어 처리, 타임아웃 3초. `WslEnv`를 인자로 받아 WSL2·interop·배포판 이름이 없으면 Windows 명령 없이 `Unavailable` |
| `git_settings(&System, cwd)` | `Probed<GitSettings { autocrlf: Option<String>, eol: Option<String>, origin: Option<String> }>` | `git -C <cwd> config --show-origin --get core.autocrlf` 등 | 저장소 로컬 설정을 `work_location`과 같은 cwd 기준으로 읽는다(리뷰 후 변경). git 미설치면 `Unavailable` |
| `work_location(&System, cwd)` | `WorkLocation { cwd, git_root: Option<PathBuf>, on_windows_mount: bool }` | `git rev-parse --show-toplevel`, 경로가 `/mnt/<drive>/`로 시작하는지 | |

묶음 함수:
- `static_snapshot(&System, cwd) -> StaticSnapshot` — doctor용, 위 전부(cpu·top 제외)
  - (0.3, interop-latency) `StaticSnapshot.interop: InteropCalls { calls: Vec<InteropCall { program, elapsed_ms, timed_out }> }` — 그 스냅샷의 Windows 호출(`cmd.exe`, `powershell.exe`)을 순서대로. 이미 하는 호출을 `windows::run_ok`에서 재므로 호출이 늘지 않는다. 시작하지 못한 프로그램(Spawn 오류)은 기록하지 않는다. `System`에 `clock`(테스트가 설정)과 `interop_log`가 있고, 스냅샷은 시작 때 기록을 비운다.
- `live_snapshot(&System, prev: Option<&CpuSample>, n) -> LiveSnapshot` — cockpit용, memory + cpu + top_processes. **Windows 명령을 호출하지 않는다.**

모든 스냅샷 타입은 `serde::Serialize`(doctor의 `--json` 출력용).

## Success Criteria
1. `/proc/meminfo`, `/proc/stat`, `/proc/<pid>/status`, `.wslconfig`, PowerShell JSON 출력 각각에 대해 **실제 채취 fixture(익명화)로 파싱 테스트**가 통과한다.
2. 각 파서에 깨진 입력 테스트가 있다: 빈 문자열, 필수 키 누락, 숫자 아닌 값, 잘린 마지막 줄 → 패닉 없이 에러 또는 `Unavailable`.
3. `FakeRunner`로 타임아웃을 흉내내면 `Probed::Unavailable { reason }`에 "timeout"이 포함되고, 전체 스냅샷 수집은 계속된다.
4. `wsl_env`가 WSL2가 아니라고 판단하면 `static_snapshot`은 `powershell.exe`/`cmd.exe`를 **한 번도 호출하지 않는다**(FakeRunner 호출 기록으로 검증).
5. `live_snapshot`은 외부 명령을 호출하지 않는다(FakeRunner 호출 기록 0회).
6. `top_processes` 중간에 프로세스가 사라지는 상황(`status` 읽기가 NotFound)을 fake로 재현해도 나머지 결과를 돌려준다.
7. `cargo test -p wsl-doctor-probe -- --ignored`를 이 PC에서 실행하면 실제 시스템에서 `static_snapshot`이 모든 항목을 `Ok`로 수집하고, `static_snapshot` 전체가 **3초 안에** 끝난다.
8. `live_snapshot` 1회 수집이 실제 시스템에서 **50ms 안에** 끝난다(1초 갱신 TUI가 버벅이지 않도록).
9. clippy 경고 0, `cargo fmt --check` 통과, 라이브러리 코드에 `unwrap()`/`expect()` 없음.

## Boundaries (map 대비 추가분)
- **Always:** 이 crate는 읽기 전용 — 파일 쓰기, 프로세스 kill(타임아웃 자식 제외), 설정 변경 코드를 넣지 않는다.
- **Never:** fixture에 실제 사용자 이름·GUID를 그대로 넣지 않는다(`user`, `{00000000-...}`로 치환).

## Out of Scope (Deferred)
- 디스크 I/O·네트워크 처리량 — Live 탭 V2 후보
- 코어별 CPU 사용률 — V1은 전체 합산만
- `/etc/wsl.conf`의 `[automount] root` 커스텀 경로 — V1의 `work_location`은 기본값 `/mnt/<drive>/`만 Windows 드라이브로 판별
- 타임아웃 시 Windows 쪽 잔존 프로세스 정리 — interop 프로세스를 kill해도 Windows 쪽 `powershell.exe`는 남는다(실측). V1이 부르는 Windows 명령은 짧은 조회뿐이라 스스로 끝나므로 받아들인다. 정리하려면 표식 + `taskkill.exe`가 필요해 복잡도가 크다
- Windows 쪽 vmmem 수치 — 관리자 권한 필요
- `/mnt/c` 아래 git 저장소 **전체 검색** — V1은 현재 cwd만 본다(검색은 느리고 범위가 모호)
- 여러 배포판 vhdx 동시 조회 — 현재 배포판만

## Decisions (2026-11-27)
- CPU 사용률은 V1에서 전체 합산 하나만 제공한다. 코어별은 Deferred.
- `top_processes`의 기본 N은 10.
- (Checkpoint A) `CommandRunner` 타임아웃은 Linux 쪽 자식만 kill·reap한다. Windows 쪽 잔존 프로세스는 받아들인다(Out of Scope 참고).
- (Checkpoint C) `StaticSnapshot` JSON 모양 승인: 크기는 bytes 숫자, `Probed`는 `status`+`value`/`reason`, `env`·`work_location`은 감싸지 않음, `.wslconfig`는 소문자 섹션→키→값(원문 제외).
- (Checkpoint C) PowerShell 타임아웃 3초 유지. interop이 몰려 넘기면 해당 항목만 `Unavailable(timeout)`으로 두고 재시도하지 않는다.
- (Task 8 재확인) interop 지연은 직렬에서도 드물게 발생한다(실험 140회 중 1회, 약 0.7%/호출 → `static_snapshot` 1회당 약 2%). 이 정보로 다시 검토한 뒤에도 3초·재시도 없음을 유지한다. 실제 시스템 테스트는 기준을 낮추지 않고, `timeout`으로 실패하면 한 번 재실행한다.

## Open Questions
- (없음)
