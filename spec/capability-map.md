# Capability Map: wsl-doctor — V1

Source idea: `docs/ideas/wsl-doctor.md`
Status: approved (2026-11-27)

WSL2 리소스를 실시간으로 보여주고, 흔한 WSL 문제를 진단하고, 안전하게(미리보기 → 확인 → 백업 → 적용 → 되돌리기) 고쳐 주는 Rust TUI.

## Modules

| Module id | Responsibility | Depends on |
|---|---|---|
| `probe` | 시스템 정보 수집: `/proc`, 디스크, git 설정, `.wslconfig`, `powershell.exe`/`cmd.exe` 호출. 실제 시스템과 가짜 시스템을 바꿔 끼울 수 있는 추상화 제공 | — |
| `doctor` | `Check` trait, V1 점검 5개, 심각도, `wsl-doctor check [--json]` | probe |
| `remedy` | 수정 실행 엔진(미리보기·확인·백업·적용·되돌리기), `wsl-doctor fix <id>` / `undo`. Windows용 스크립트 생성은 V1에서 제외(필요한 수정이 없어짐 — `spec/SPEC-remedy.md`) | probe, doctor |
| `cockpit` | TUI(Live 탭, Doctor 탭, `f`/`u` 키로 TUI를 잠시 내려놓고 remedy 흐름 실행), `wsl-doctor` 기본 실행 | probe, doctor, remedy |

Build order: `probe` → `doctor` → `remedy` → `cockpit`

Progress (2026-12-01): `probe`, `doctor`, `remedy` 구현·리뷰 완료. `cockpit` 구현·리뷰 완료.

- `doctor`까지 끝나면 `wsl-doctor check --json`으로 진단 결과를 출시할 수 있다.
- 모듈 경계의 계약(타입, trait)은 제공하는 쪽 모듈의 spec에 정의한다.
- 모듈 id는 바꾸지 않는다. spec 파일 이름은 `spec/SPEC-<module-id>.md`.

## Shared Conventions (모든 모듈 spec이 상속)

### Tech Stack
- Rust stable 1.99, edition 2024, Cargo workspace
- 의존성(2026-11-27 crates.io 기준 최신): `ratatui 0.30`, `crossterm 0.29`, `clap 4.6`(derive), `serde 1.0` / `serde_json 1.0`, `thiserror 2.0`, `anyhow 1.0`(바이너리 crate 전용), `rustix 1.1`(statvfs 등), `wait-timeout 0.2`
- 개발 의존성: `insta 1.49`(스냅샷), `tempfile 3.27`
- 위 목록에 없는 의존성 추가는 **Ask first**

### Project Structure
```
wsl-doctor/
  Cargo.toml              → workspace 정의, 공통 lint 설정
  crates/
    probe/                → 모듈 probe (lib)
    doctor/               → 모듈 doctor (lib)
    remedy/               → 모듈 remedy (lib)
    cockpit/              → 모듈 cockpit (lib: TUI 화면/상태)
    wsl-doctor/           → 바이너리 (clap, 얇은 main). 각 모듈이 자기 하위 명령을 추가
  crates/*/tests/         → 통합 테스트
  crates/*/tests/fixtures → 실제 환경에서 채취한 샘플 (사용자 이름 등은 익명화)
  docs/ideas/             → 아이디어 one-pager
  spec/                   → capability map, 모듈 spec
  tasks/                  → plan.md, todo.md
```

### Commands
```
Build:        cargo build --workspace
Test:         cargo test --workspace
Real-system:  cargo test --workspace -- --ignored --test-threads=1
              # 실제 WSL에서만, 읽기 전용. 직렬 실행(병렬은 interop 지연 빈도를 높인다).
              # Windows interop은 직렬에서도 가끔(실험 140회 중 1회) 3초 넘게 멈춘다.
              # `timeout` 사유로 실패하면 한 번 다시 실행한다.
              # 다시 실행해도 `timeout`으로만 실패하면 바로 코드 실패로 보지 않고
              #   python3 -I scripts/interop_latency.py
              # 를 돌린다. 실험에서도 지연이 나오면 환경 문제(interop 지연 구간)로 기록하고
              # 잠시 뒤 다시 실행한다. 실험이 깨끗한데도 실패하면 진짜 실패다.
              # timeout 이외의 사유로 실패하면 언제나 진짜 실패다. 테스트 기준은 낮추지 않는다.
              # (Task 8 결정, Task 9 이후 보완: 지연은 시간대에 몰려서 발생)
Interop:      python3 -I scripts/interop_latency.py [runs]   # Windows interop 지연 측정
Lint:         cargo clippy --workspace --all-targets -- -D warnings
Format:       cargo fmt --all -- --check
Run:          cargo run -p wsl-doctor -- <args>
Snapshots:    cargo insta review                       # cargo-insta 설치 시
```

### Code Style
```rust
/// `/proc/meminfo` 원문을 파싱한다. 알 수 없는 키는 무시하고, 필수 키가 없으면 에러.
pub fn parse_meminfo(raw: &str) -> Result<MemInfo, ProbeError> {
    let mut fields = HashMap::new();
    for line in raw.lines() {
        let Some((key, rest)) = line.split_once(':') else { continue };
        let kib = rest.trim().trim_end_matches(" kB").parse::<u64>()
            .map_err(|_| ProbeError::parse("meminfo", line))?;
        fields.insert(key.trim(), kib * 1024);
    }
    Ok(MemInfo {
        total: required(&fields, "MemTotal")?,
        available: required(&fields, "MemAvailable")?,
        // ...
    })
}
```
- 파싱은 **순수 함수**(`&str` → `Result<T>`)로, I/O는 그 바깥에서. 파서는 fixture로 테스트한다.
- 바이트 단위는 항상 `u64` bytes로 통일(kB 변환은 파서에서 끝낸다).
- 라이브러리 crate의 에러는 `thiserror` enum, `unwrap()`/`expect()`는 테스트 코드에서만.
- 이름: 타입 `UpperCamelCase`, 함수/모듈 `snake_case`, check/fix id는 kebab-case 문자열(`mnt-c-repo`).
- `cargo fmt` 기본 설정, clippy 경고 0.

### Testing Strategy
- 단위 테스트: 각 파서·판정 로직. 실제 채취 fixture + 깨진 입력(빈 문자열, 잘린 줄, 이상한 단위) 반드시 포함.
- 시스템 접근은 trait(`probe` spec의 `Fs`, `CommandRunner`)으로 주입. 테스트는 fake 구현만 사용 — 기본 `cargo test`는 실제 `/proc`, `powershell.exe`, sudo를 건드리지 않는다.
- 실제 시스템 테스트는 `#[ignore]` + 읽기 전용. 상태를 바꾸는 테스트는 실제 시스템에서 자동 실행하지 않는다.
- TUI는 ratatui `TestBackend` + `insta` 스냅샷.

### Boundaries
- **Always:** 커밋 전 test·clippy·fmt 통과 / 시스템을 바꾸는 코드는 미리보기와 백업 경로를 먼저 구현 / 외부 명령은 타임아웃과 함께 실행 / spec과 다르게 가야 하면 spec 먼저 수정
- **Ask first:** 새 의존성 추가 / 수정(fix) 동작을 실제 시스템에서 처음 실행 / `~/.local/state/wsl-doctor/` 외 경로에 쓰기 / spec 범위 변경
- **Never:** `wsl --shutdown`·vhdx 압축·Windows 관리자 작업을 직접 실행 / 사용자 확인 없이 파일·설정 변경 / 테스트에서 실제 시스템 상태 변경 / 실패하는 테스트를 지우거나 `#[ignore]`로 숨기기 / fixture에 실제 사용자 이름·토큰 남기기

### Distribution (2026-12-03 추가)
- crates.io에 5개 crate를 배포한다(ADR-0008). 패키지 이름은 `wsl-doctor-<module-id>`(`wsl-doctor-probe`, `wsl-doctor-doctor`, `wsl-doctor-remedy`, `wsl-doctor-cockpit`)와 바이너리 `wsl-doctor`. `probe`·`doctor`·`remedy`·`cockpit`은 crates.io에서 이미 다른 사람이 쓰는 이름이다.
- 모듈 id, 디렉터리, 라이브러리 이름(`[lib] name`)은 그대로다. 코드는 `use probe::…`를 계속 쓴다. `cargo -p`에는 패키지 이름을 쓴다(`cargo test -p wsl-doctor-probe`).
- 다섯 crate는 버전을 함께 올리고, 의존 순서대로 배포한다: probe → doctor → remedy → cockpit → wsl-doctor. `cargo publish --workspace`가 이 순서를 따른다.
- 배포 전 확인: `cargo publish --workspace --dry-run --target x86_64-unknown-linux-gnu`(Linux에서. macOS에서는 바이너리 링크 단계만 실패한다). 실제 `cargo publish`는 되돌릴 수 없으므로(yank만 가능) 사람이 실행한다.
- 0.3.0 다음 버전부터는 GitHub Actions `Publish` workflow(`.github/workflows/publish.yml`)로 배포한다(ADR-0009). 사람이 태그를 지정해 수동 실행하고(`workflow_dispatch`만), `crates-io` 환경을 거치며, crates.io Trusted Publishing으로 인증한다(저장소에 토큰 없음). 태그는 `main`에 있어야 하고 다섯 crate의 버전과 같아야 한다. Linux에서 dry-run을 먼저 돌린다.
- 순서: 버전 올리기 PR 머지 → `v*` 태그 push(Release workflow가 정적 바이너리 첨부) → Publish workflow 실행.
- 사전 빌드한 정적 바이너리(GitHub release)는 그대로 유지한다.

## Out of Scope (Deferred, V2+)
- 웹 대시보드 — 엔진 분리 후 같은 엔진 위에 추가
- Windows 쪽 vmmem 수치 대조 — 관리자 권한 필요(사전 조사로 확인)
- 점검 플러그인 시스템 — `Check` trait으로 충분
- "Fix all" 일괄 수정 — 위험
- WSL1, 여러 배포판 동시 진단
- **Windows interop 응답 시간 점검 (doctor check 후보)** — 개발 중 직접 겪음: `cmd.exe`/`powershell.exe` 호출이 특정 시간대에 몰려 2~3초 넘게 멈춘다(`scripts/interop_latency.py`로 측정). V2에서 점검 항목으로 검토

## V2 (0.3.0) — 승인 2026-12-02
기존 모듈(probe, doctor, remedy, cockpit)을 바꾸는 delta spec 넷. 각각 spec → plan → build → `main` 머지, 넷이 끝나면 `/review` → `/ship`으로 0.3.0 한 번에 출시.

| Spec id | 내용 | 건드리는 모듈 | 의존 |
|---|---|---|---|
| `hardening-2` | 0.2 리뷰 남은 보강: 보이지 않는 문자, `.wslconfig` 되돌리기 제한·크기 상한, TUI 프롬프트 입력 비우기, 저널 크기 상한, 테스트 둘 | doctor, remedy, cockpit | — |
| `swap-check` | 새 점검 `swap-usage`(읽기 전용, 조치 문구만) | probe, doctor | — |
| `interop-latency` | "결과 불완전" 종료 코드, interop 응답 시간 측정, TUI 지연 표시 | probe, doctor, cockpit, 바이너리 | — |
| `live-graphs` | Live 탭 메모리·CPU 스파크라인 | cockpit | — |

순서: `hardening-2` → `swap-check` → `interop-latency` → `live-graphs`. 가정(승인됨): 0.3.0 한 번에 출시 / 종료 코드 추가는 minor / interop 측정은 이미 하는 호출로만 / 그래프 기록은 메모리에만(약 60초, ratatui `Sparkline`) / 저널 형식·안전 규칙 그대로.

출시 리뷰(`/ship`, 2026-12-02)에서 고친 것: 줄 끝 공백이 있는 `memory`에 같은 값을 다시 쓴 수정을 `undo`가 거부하던 것, `\`+LF 줄 이어쓰기로 내용 검사를 우회하던 것(`SPEC-remedy.md`), 시간 표시는 반올림 대신 내림. 다음으로 미룬 것(CHANGELOG "Known limitations"):
- `.wslconfig` 해석 차이 — 키가 두 번 있으면 WSL은 첫 값, wsl-doctor는 마지막 값을 읽고 고친다. 값 안의 `#`은 WSL에서 주석.
- 이스케이프 표를 Default_Ignorable_Code_Point·Zl/Zp까지 넓히기(U+034F, U+2065, U+2028 등).
- 저널 읽기 상한(`take(limit+1)`)을 읽기 함수 주입으로 테스트하기.
