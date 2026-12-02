# Spec: doctor — V1.1

Module id: `doctor` (see `spec/capability-map.md`)
Status: implemented (2026-11-27); 0.3.0 반영(`spec/capability-map.md` "V2 (0.3.0)", 2026-12-02)
Depends on: `probe`
Inherits: Tech Stack, Project Structure, Commands, Code Style, Testing Strategy, Boundaries from the capability map.

## Objective
`probe`가 모은 `StaticSnapshot`을 보고 **흔한 WSL2 문제 5가지를 판정**하고, 사람이 읽을 수 있는 리포트와 기계가 읽을 수 있는 JSON으로 보여준다.

사용자:
- **사람 (CLI):** `wsl-doctor check`를 실행해 "무엇이 문제이고, 근거가 뭐고, 어떻게 고치면 되는지"를 한눈에 본다. 터미널 언어 설정(`LANG` 등)에 따라 영어 또는 한국어로 나온다.
- **스크립트·CI:** `wsl-doctor check --json`의 출력과 종료 코드를 쓴다.
- **다음 모듈:** `remedy`는 각 결과의 `fix` 종류를 보고 수정 방법을 고른다. `cockpit`은 같은 결과를 Doctor 탭에 보여주고, 고칠 수 있는 항목에서 `f` 키를 켠다.

이 PC에서 기대하는 결과(2026-11-27 실측 기준): `vhdx-bloat`만 Warn, 나머지는 Ok → 종료 코드 1. (처음에는 `page-cache`·`wslconfig-memory`도 Warn으로 예상했으나, 공식 문서 확인 결과 `autoMemoryReclaim`의 기본값이 켜짐이라 바뀌었다 — 아래 Decisions.)

## Tech Stack
capability map의 의존성만 쓴다: `probe`(path), `serde`/`serde_json`, `clap 4.6`(derive, 바이너리 crate), `anyhow`(바이너리 crate 전용), dev: `insta`.
새 의존성(예: 로캘 감지 crate, `assert_cmd`)은 **Ask first** — 로캘은 환경 변수로 직접 판별한다.

## Commands
capability map의 Commands에 더해:
```
Run (human):  cargo run -p wsl-doctor -- check
Run (JSON):   cargo run -p wsl-doctor -- check --json
Run (Korean): LANG=ko_KR.UTF-8 cargo run -p wsl-doctor -- check
```

## Project Structure
```
crates/doctor/
  src/lib.rs            → 재수출, run_all
  src/finding.rs        → Severity, Finding, Evidence, Fix
  src/checks/mod.rs     → Check trait, all_checks()
  src/checks/<id>.rs    → 점검 하나당 파일 하나 (mnt_c_repo, page_cache, wslconfig_memory, git_autocrlf, vhdx_bloat)
  src/report.rs         → Report(결과 목록, 요약, 종료 코드)
  src/render/lang.rs    → Lang(En/Ko) 감지
  src/render/catalog.rs → (check id, outcome) → 영어/한국어 문구
  src/render/text.rs    → 사람용 텍스트 렌더링 (GiB 표기 등)
crates/wsl-doctor/
  src/main.rs           → clap, `check [--json]`. 인자 없이 실행하면 터미널(stdin·stdout 모두)에서는 cockpit TUI, 아니면 도움말과 종료 코드 2 (`spec/SPEC-cockpit.md`)
```

## Public Interface (remedy/cockpit과의 계약)

```rust
pub enum Severity { Ok, Info, Warn, Unknown }
impl Severity { pub const DISPLAY_ORDER: [Severity; 4]; } // [Warn, Info, Unknown, Ok] — text·cockpit 공용 표시 순서 (리뷰 후 공개)

pub enum Fix { None, InWsl }     // remedy가 할 수 있는 수정 종류. doctor는 수정하지 않는다 (WindowsScript는 SPEC-doctor-fix-kinds에서 삭제)

pub struct Evidence { pub key: &'static str, pub value: EvidenceValue }
pub enum EvidenceValue { Bytes(u64), Percent(f64), Ratio(f64), Text(String), Bool(bool) } // Percent는 0–100, Ratio는 배수(1.66 = 1.66배) — Task 2에서 Ratio 추가

pub struct Finding {
    pub check_id: &'static str,   // kebab-case, 바뀌지 않음 (예: "vhdx-bloat")
    pub severity: Severity,
    pub outcome: &'static str,    // 문구 카탈로그 키 (예: "bloated", "ok", "unknown")
    pub evidence: Vec<Evidence>,  // 문구의 {placeholder}와 JSON에 쓰이는 근거
    pub fix: Fix,
    pub unknown_reason: Option<String>, // Unknown일 때 probe의 reason 그대로
}

pub trait Check {
    fn id(&self) -> &'static str;
    /// 낼 수 있는 outcome("unknown" 제외)과 그때 항상 들어 있는 evidence key. 카탈로그 문구는 이 key만 쓴다.
    fn outcomes(&self) -> &'static [Outcome];
    fn run(&self, snapshot: &probe::StaticSnapshot) -> Finding; // 순수 함수: 시스템 접근 없음
}
pub struct Outcome { pub name: &'static str, pub evidence: &'static [&'static str] }

/// Unavailable이면 그 reason. 여러 probe 항목을 보는 점검이 첫 번째 사유를 고를 때 쓴다.
pub fn unavailable_reason<T>(probed: &Probed<T>) -> Option<&str>;

impl Finding {  // 점검이 결과를 만드는 빌더
    pub fn new(check_id: &'static str, severity: Severity) -> Self;   // outcome "ok", evidence 없음, Fix::None
    pub fn unknown(check_id: &'static str, reason: &str) -> Self;     // Severity::Unknown, outcome "unknown"
    pub fn outcome(self, outcome: &'static str) -> Self;
    pub fn evidence(self, key: &'static str, value: EvidenceValue) -> Self; // 추가한 순서를 유지
    pub fn fix(self, fix: Fix) -> Self;
}

// 점검 타입 (all_checks()의 순서와 같음)
pub struct MntCRepo; pub struct PageCache; pub struct WslconfigMemory; pub struct GitAutocrlf; pub struct VhdxBloat;

// evidence 계약: 항상 들어 있는 key는 그 outcome에 대해 Check::outcomes()가 선언한 것뿐이다.
// 그 밖의 key(예: page-cache `ok`의 reclaim_enabled)는 있을 수도 없을 수도 있다.

pub fn all_checks() -> Vec<Box<dyn Check>>;
pub fn run_all(snapshot: &probe::StaticSnapshot) -> Report;

pub struct Report { pub findings: Vec<Finding> }
impl Report {
    pub fn exit_code(&self) -> i32;              // Warn 1개 이상 → 1, 아니면 0
    pub fn count(&self, severity: Severity) -> usize;
}

// render 모듈 (cockpit도 사용)
pub enum Lang { En, Ko }  // Lang::ALL, Lang::from_env_values(lc_all, lc_messages, lang)
pub struct Message { pub summary: &'static str, pub evidence: Option<&'static str>, pub action: Option<&'static str> }
pub fn message(check_id: &str, outcome: &str, lang: Lang) -> Option<Message>;
pub fn format_value(value: &EvidenceValue) -> String;   // 사람용 표기 (GiB, %, x). 제어 문자는 보이는 표기로 바꾼다
pub fn escape_control(text: &str) -> Cow<'_, str>;      // 시스템에서 온 텍스트의 제어 문자를 \n, \x1b 같은 표기로 (remedy 미리보기도 사용)
pub fn render_text(report: &Report, lang: Lang) -> String;
pub struct FindingText { pub summary: String, pub evidence: Option<String>, pub action: Option<String> } // cockpit Task 1
pub fn finding_text(finding: &Finding, lang: Lang) -> FindingText; // render_text와 같은 문구. Unknown → "could not check: <reason>", 카탈로그 없음 → outcome
pub fn summary_line(report: &Report, lang: Lang) -> String;       // render_text의 마지막 줄
pub fn render_json(report: &Report, snapshot: &probe::StaticSnapshot) -> serde_json::Result<String>;
```

- **점검은 `StaticSnapshot`만 본다.** 파일을 읽거나 명령을 실행하지 않는다. 그래서 가짜 스냅샷만으로 모든 경우를 테스트할 수 있다.
- **필요한 probe 항목이 `Unavailable`이면** 그 점검은 `Severity::Unknown`, `outcome = "unknown"`, `unknown_reason`에 probe의 reason을 그대로 담는다. 판정을 추측하지 않는다.
- 문구는 `Finding`에 들어가지 않는다. `render`가 `(check_id, outcome)`과 `Lang`으로 카탈로그에서 찾아 `{key}`를 evidence 값으로 채운다.

## V1 Checks

| check id | 쓰는 probe 항목 | 판정 | outcome | fix |
|---|---|---|---|---|
| `mnt-c-repo` | `work_location` | cwd가 `/mnt/<drive>/` 위이고 git 저장소 안 → **Warn** / Windows 드라이브 위지만 저장소 밖 → **Info** / 그 외 → Ok | `repo-on-windows-drive` / `on-windows-drive` / `ok` | None (저장소를 옮기는 건 사람이 결정) |
| `interop-latency` (0.3, `spec/SPEC-interop-latency.md`) | `interop` | 시간 초과된 Windows 호출 있음 → **Info** `timed-out` / 가장 느린 호출 ≥ 1.5초 → **Info** `slow` / 그 밖 → Ok / 호출 없음 → Ok `not-used`. 맨 끝에 실행 | `timed-out` / `slow` / `ok` / `not-used` | None |
| `swap-usage` (0.3, `spec/SPEC-swap-check.md`) | `memory` | 스왑 사용(`swap_total − swap_free`) ≥ 스왑의 25% 그리고 ≥ 512 MiB, MemAvailable < MemTotal의 10% → **Warn** / 스왑 조건만 → **Info** / 그 밖(스왑 없음 포함) → Ok. 정수 비교 | `memory-pressure` / `swap-in-use` / `ok` | None (조치 문구) |
| `page-cache` | `memory`, `wslconfig` | (Cached + Buffers + SReclaimable) ÷ MemTotal **≥ 30%** 이고 reclaim이 **꺼져 있음**(아래 정의) → **Warn** / 30% 이상이지만 reclaim이 켜져 있음 → Ok / 30% 미만 → Ok (이때는 `wslconfig`가 없어도 Ok) | `large-cache` / `ok` | InWsl (캐시 회수) |
| `wslconfig-memory` | `wslconfig` | reclaim이 **꺼져 있음**(`disabled`) → **Warn** / 그건 아니지만 `[wsl2] memory`(상한)가 없거나 빈 값 → **Info** (기본값은 Windows 메모리의 50%) / 그 외 → Ok / `.wslconfig` 파일 없음 → Info(상한 없음, reclaim은 기본값으로 켜짐) | `reclaim-disabled` / `no-memory-limit` / `ok` | InWsl (`.wslconfig` 직접 편집, 적용은 `wsl --shutdown` 후) — SPEC-doctor-fix-kinds |
| `git-autocrlf` | `git` | `core.autocrlf = true` → **Warn** (WSL에서 체크아웃 시 CRLF로 바뀌어 셸 스크립트 등이 깨짐) / `input`·`false`·미설정 → Ok | `autocrlf-true` / `ok` | InWsl (`git config` 수정) |
| `vhdx-bloat` | `vhdx`, `root_disk` | (vhdx 파일 크기 − 루트 디스크 사용량) **≥ 20 GiB** 이고 파일 크기 **≥ 1.5 ×** 사용량 → **Warn** / 그 외 → Ok | `bloated` / `ok` | None (문서화된 축소 방법 없음) — SPEC-doctor-fix-kinds |

- **reclaim 꺼짐의 정의:** `[experimental] autoMemoryReclaim`의 값이 `disabled`(대소문자 무시)일 때만 꺼짐. `[wsl2]`에 있는 같은 키는 읽지 않는다(문서에 근거가 없고, WSL이 무시하는 키로 거짓 Warn을 내지 않기 위해 — 리뷰 후 변경). 값의 대소문자 규칙은 문서에 없어 무시하고 비교한다. 설정이 없거나 그 밖의 값이면 켜짐 — 공식 문서상 기본값은 `dropCache`이고, 알 수 없는 값도 `dropCache`처럼 동작한다.
- `page-cache`는 캐시 비율을 먼저 본다. 30% 미만이면 `.wslconfig` 없이도 Ok. 30% 이상인데 `.wslconfig`를 확인할 수 없으면(`Unavailable`) reclaim 여부를 모르므로 **Unknown**(리뷰 후 변경: 확실히 Ok인 경우까지 Unknown으로 두지 않는다).
- 경계값: 30%·20 GiB·1.5배는 "이상"(≥)이 Warn이다. 각 경계에서 바로 아래·정확히·바로 위를 테스트한다.
- WSL2가 아니면 Windows 쪽 항목이 `Unavailable`이므로 `wslconfig-memory`, `vhdx-bloat`는 Unknown이 된다. `page-cache`는 캐시가 30% 이상일 때만 Unknown이다(리뷰 후 변경).

## Rendering

### 언어 선택
`LC_ALL` → `LC_MESSAGES` → `LANG` 순서로 처음 나오는 비어 있지 않은 값을 본다. 그 값이 `ko`이거나 `ko_`·`ko.`·`ko@`로 시작하면 한국어, 그 밖(없음, `C`, `POSIX`, `en_US.UTF-8`, `kok_IN` 등)은 영어. 바이너리는 UTF-8이 아닌 값도 비어 있지 않은 값으로 취급한다(`var_os`).
- 판별 함수는 환경 변수 값을 인자로 받는 순수 함수다 (`Lang::from_env_values(lc_all, lc_messages, lang)`).

### 사람용 텍스트 (`wsl-doctor check`)
결과마다 한 줄 요약 + 근거 수치 + 권장 조치. Warn → Info → Unknown → Ok 순서로 보여주고, 마지막에 요약 한 줄.
```
WARN  vhdx-bloat        The WSL disk file is 60.0 GiB larger than the space in use.
      evidence: file 151.5 GiB, used 91.5 GiB (1.66x)
      action:   Compact the virtual disk (wsl-doctor fix vhdx-bloat).
OK    git-autocrlf      core.autocrlf is not set to true.

3 warnings, 0 info, 0 unknown, 2 ok
```
- 크기는 GiB 소수 첫째 자리, 비율은 소수 둘째 자리, 퍼센트는 정수.
- Unknown은 요약 문구 대신 `could not check: <reason>`(한국어: `확인할 수 없음: <reason>`)을 보여준다. reason은 probe의 영어 문자열이다.
- **시스템에서 온 텍스트(경로, 설정 값, git origin, Unknown reason)는 터미널에 그대로 쓰지 않는다.** 줄바꿈·탭·C0/C1 제어 문자·DEL은 `\n`, `\t`, `\x1b` 같은 보이는 표기로 바꾼다(터미널 제어 시퀀스 주입과 레이아웃 깨짐 방지 — 리뷰 후 추가). (0.2) bidi 제어 문자(U+202A–202E, U+2066–2069)와 폭 없는 문자(U+200B–200F, 맨 앞이 아닌 U+FEFF)는 `\u{202e}`처럼 바꾼다. 맨 앞 BOM은 호출하는 쪽 규칙대로 둔다. (0.3, hardening-2) 보이지 않는 문자 전체로 넓힌다: Unicode 15.0 일반 범주 Cf 전부, 한글 채움 문자(U+115F, U+1160, U+3164, U+FFA0), 이형 선택자(U+FE00–FE0F, U+E0100–E01EF) — `text.rs`의 정렬된 범위 표 `INVISIBLE`(이진 탐색, 새 의존성 없음). JSON은 serde_json이 이스케이프하므로 그대로 둔다.
- `action`에 나오는 `wsl-doctor fix <id>`는 `remedy` 모듈이 만든다. V1 doctor 단계에서는 문구에만 나오고, 명령이 아직 없을 수 있다.

### JSON (`wsl-doctor check --json`)
언어와 무관하다(`LANG`이 바뀌어도 바이트 단위로 같다). 사람용 문구는 넣지 않는다.
```json
{
  "findings": [
    { "check_id": "vhdx-bloat", "severity": "warn", "outcome": "bloated", "fix": "none",
      "evidence": { "vhdx_file_size": 162636234752, "root_disk_used": 98123481088, "ratio": 1.66 },
      "unknown_reason": null }
  ],
  "summary": { "warn": 3, "info": 0, "unknown": 0, "ok": 2 },
  "snapshot": { ... probe의 StaticSnapshot JSON 그대로 ... }
}
```
- `evidence`는 key → 값 객체. Bytes는 bytes 숫자, Percent(0–100)·Ratio는 소수, Text는 문자열, Bool은 불리언.
- `snapshot`을 함께 넣어 결과의 원자료를 남긴다(공유·버그 리포트용).

### 종료 코드
- `0`: Warn 없음, 모든 점검을 함 (Info는 실패로 보지 않는다)
- `1`: Warn 1개 이상
- `3` (0.3, `spec/SPEC-interop-latency.md`): Warn 없음, Unknown 1개 이상 — 결과가 불완전. Windows 멈춤 뒤에는 다시 실행하면 되지만, 점검을 할 수 없는 환경(git 없음, WSL2 아님, interop 꺼짐, Windows 프로그램이 PATH에 없음)에서는 매번 3
- `2`: 실행 자체 실패 — stdout 쓰기 실패(EPIPE, ENOSPC 등), 현재 디렉터리를 읽을 수 없음, JSON 직렬화 실패. 인자 오류는 clap 기본 동작(도움말, 2). 인자 없음은 터미널이 아닐 때 도움말과 2, 터미널이면 TUI(`spec/SPEC-cockpit.md`).
  - stdout이 처음부터 닫힌 채 실행된 경우(EBADF, `>&-`)는 Rust 표준 라이브러리가 출력을 조용히 버리므로 실패로 보지 않고 리포트의 종료 코드를 따른다(Task 9 실측).

## Code Style
capability map의 Code Style에 더해, 점검 하나는 이런 모양이다:
```rust
pub struct VhdxBloat;

impl Check for VhdxBloat {
    fn id(&self) -> &'static str { "vhdx-bloat" }

    fn run(&self, s: &StaticSnapshot) -> Finding {
        let (Probed::Ok(vhdx), Probed::Ok(disk)) = (&s.vhdx, &s.root_disk) else {
            let reason = unavailable_reason(&s.vhdx).or_else(|| unavailable_reason(&s.root_disk));
            return Finding::unknown(self.id(), reason.unwrap_or_default());
        };
        let slack = vhdx.file_size.saturating_sub(disk.used);
        let bloated = slack >= 20 * GIB && vhdx.file_size as f64 >= 1.5 * disk.used as f64;
        Finding::new(self.id(), if bloated { Severity::Warn } else { Severity::Ok })
            .outcome(if bloated { "bloated" } else { "ok" })
            .evidence("vhdx_file_size", EvidenceValue::Bytes(vhdx.file_size))
            .evidence("root_disk_used", EvidenceValue::Bytes(disk.used))
            // no .fix(): there is no documented way to shrink a VHD (SPEC-doctor-fix-kinds)
    }
}
```
- 기준값은 각 점검 파일 맨 위의 이름 있는 상수로 둔다(`const MIN_SLACK: u64 = 20 * GIB;`).

## Testing Strategy
- **점검:** `probe::testing`이 아니라 `StaticSnapshot`을 직접 만들어 넣는다(점검은 시스템을 쓰지 않으므로). 점검마다 Ok/Info/Warn/Unknown 각 경로와 기준값 경계 3지점을 테스트한다.
- **카탈로그 완전성:** 모든 `(check_id, outcome)` 조합에 대해 영어·한국어 문구가 모두 있고, 문구의 `{placeholder}`가 그 점검이 내는 evidence key에 모두 있는지 테스트한다(번역 누락·오타 방지).
- **렌더링:** 고정된 Report로 영어·한국어 텍스트와 JSON을 insta 스냅샷으로 고정한다.
- **언어 감지:** 변수 우선순위와 값 형식(`ko`, `ko_KR.UTF-8`, `C`, 빈 문자열)을 테이블 테스트로.
- **바이너리:** 실제 시스템 `#[ignore]` 테스트로 `CARGO_BIN_EXE_wsl-doctor`를 실행해 종료 코드와 JSON 파싱 가능 여부를 확인한다(추가 의존성 없이 `std::process::Command`).

## Boundaries (map 대비 추가분)
- **Always:** 점검은 `StaticSnapshot`만 입력으로 받는다 / 필요한 probe 항목이 없으면 Unknown으로 두고 추측하지 않는다 / 새 문구는 영어·한국어를 함께 추가한다
- **Ask first:** 기준값 변경 / 점검 추가·삭제 / JSON 키 이름 변경(외부 사용자가 생기면 깨진다)
- **Never:** doctor crate에서 파일 읽기·명령 실행·설정 변경 / JSON에 사람용 번역 문구 넣기 / `check_id` 바꾸기

## Success Criteria
1. 점검 5개 각각에 대해 Ok·Info(해당 시)·Warn·Unknown 경로 테스트와, 기준값(30%, 20 GiB, 1.5배)의 바로 아래·정확히·바로 위 경계 테스트가 통과한다.
2. `doctor` crate의 라이브러리 코드는 `probe::System`·`Fs`·`CommandRunner`를 쓰지 않는다(`grep`으로 확인). `run_all`은 `&StaticSnapshot`만 받는다.
3. 모든 `(check_id, outcome)`에 영어·한국어 문구가 있고, 모든 placeholder가 evidence key와 맞는다(카탈로그 완전성 테스트).
4. `LANG=ko_KR.UTF-8`이면 한국어, `LANG=C`·`en_US.UTF-8`·미설정이면 영어로 나온다. `LC_ALL`이 `LANG`보다 우선한다.
5. `--json` 출력은 `LANG`과 무관하게 같고(한국어·영어 실행 결과를 비교), insta 스냅샷과 일치한다.
6. 이 PC에서 `wsl-doctor check`가 `vhdx-bloat`를 Warn, `mnt-c-repo`·`git-autocrlf`·`wslconfig-memory`·`page-cache`를 Ok로 보고하고 종료 코드 1로 끝난다. (실측이 바뀌면 그때 값으로 확인하고 기록한다.)
7. WSL2가 아닌 가짜 스냅샷에서 `.wslconfig`·vhdx가 필요한 판정은 Unknown이고(캐시가 작으면 `page-cache`는 Ok), 패닉 없이 리포트가 나온다.
8. 종료 코드: Warn 없음 → 0, Warn 있음 → 1. Info·Unknown만 있으면 0. (0.3에서 바뀜: Unknown이 있고 Warn이 없으면 3)
9. 점검 실행(`run_all`)과 렌더링은 `static_snapshot` 수집 시간 외에 10ms 안에 끝난다.
10. clippy 경고 0, `cargo fmt --check` 통과, 라이브러리 코드에 `unwrap()`/`expect()` 없음.

## Out of Scope (Deferred)
- 기준값 설정 파일 — 실측을 더 모은 뒤 V2에서
- ~~스왑 사용량 점검~~ — 0.3에서 `swap-usage`로 구현(`spec/SPEC-swap-check.md`)
- ~~Windows interop 응답 시간 점검~~ — 0.3에서 `interop-latency`로 구현(`spec/SPEC-interop-latency.md`)
- 한국어·영어 외 언어
- 문구에 Microsoft 문서 링크 — 링크가 낡을 위험
- Unknown 사유의 구조화(문자열 대신 enum) — 리뷰 FYI. V1은 probe의 reason 문자열을 그대로 보여준다
- WSL2 판별 보강(커스텀 커널) — 리뷰 FYI. probe 쪽 후속 과제
- 결과 캐시·이력 비교 ("지난번보다 vhdx가 10 GiB 늘었음")
- ~~"결과 불완전" 종료 코드~~ — 0.3에서 종료 코드 3으로 구현

## Decisions (2026-11-27, 승인 시 초안대로 확정)
- JSON에는 사람용 문구를 넣지 않는다(언어 무관 보장). 문구가 필요하면 V2에서 `--lang` 같은 옵션으로 추가한다.
- ~~`.wslconfig` 파일이 아예 없으면 `wslconfig-memory`는 Warn(`no-memory-reclaim`)이다.~~ → 아래 Task 7 결정으로 대체: 파일이 없으면 Info(`no-memory-limit`).
- V1 사람용 출력에는 색상을 넣지 않는다. 색은 cockpit에서.

- **(Task 7, 2026-11-27) `autoMemoryReclaim` 판정을 공식 문서에 맞춘다.** 출처: https://learn.microsoft.com/en-us/windows/wsl/wsl-config (페이지 메타데이터 2026-10-16). 문서 내용: 이 설정은 `[experimental]` 섹션에 있고, 값은 `disabled`·`gradual`·`dropCache`, **기본값 `dropCache`**, "`dropCache` or an unknown value"면 즉시 회수. 문서에 키 대소문자 규칙은 없어 대소문자를 무시해 읽는다. 문서는 이 기본값이 적용되는 WSL 버전을 밝히지 않는다 — 개발 PC는 WSL 2.7.10.0. 따라서 reclaim은 `disabled`일 때만 꺼진 것으로 보고, outcome 이름을 `no-memory-reclaim` → `reclaim-disabled`로 바꾼다.

- **(Checkpoint B, 2026-11-27) Unknown은 종료 코드에 반영하지 않는다(변경 없음).** Windows interop 지연 구간에는 `vhdx-bloat`(PowerShell)와, `windows_profile` 실패를 거쳐 `wslconfig-memory`·`page-cache`가 Unknown이 될 수 있고, 그러면 실제 Warn이 가려져 종료 코드가 0이 된다(실측: `cmd.exe` 40회 중 2회 10초 정지 구간에서 재현). 사람은 요약의 "N unknown"으로 알 수 있으므로 V1은 그대로 두고, README에 이 한계를 적는다. "결과 불완전" 종료 코드(예: 3)는 Deferred. → **(0.3, `spec/SPEC-interop-latency.md`) 바뀜:** Warn이 없고 Unknown이 있으면 3(기본 동작), Warn이면 1, 그 밖 0. 새 점검 `interop-latency`(맨 끝, Info 이하: `timed-out`/`slow` ≥ 1.5초/`ok`/`not-used`)가 Windows 호출이 어땠는지 알린다. evidence에 `Millis`·`Count` 값 종류 추가(JSON은 숫자).

## Open Questions
- (없음)
