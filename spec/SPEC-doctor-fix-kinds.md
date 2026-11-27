# Spec Delta: doctor fix kinds for remedy V1

Status: implemented (2026-11-27) — folded into `spec/SPEC-doctor.md` (V1.1)
Original spec: `spec/SPEC-doctor.md` (implemented)
Driven by: `spec/SPEC-remedy.md` decisions (2026-11-27)

## Objective
`remedy` V1의 결정에 맞춰 doctor가 각 결과에 붙이는 `fix` 종류와 조치 문구를 바꾼다.
1. **vhdx-bloat는 V1에서 자동 수정하지 않는다.** Microsoft 문서(https://learn.microsoft.com/en-us/windows/wsl/disk-space, 2026-06-02)에는 vhdx를 줄이는 방법이 없고, "AppData의 WSL 파일을 Windows 도구로 수정하지 말라 — 배포판이 손상될 수 있다"는 경고가 있다.
2. **wslconfig-memory는 WSL 안에서 `.wslconfig`를 직접 편집해 고친다.** 스크립트를 만들지 않는다.

## Current Behavior
(`spec/SPEC-doctor.md` V1 Checks 표, Public Interface)
- `vhdx-bloat`/`bloated`: `Fix::WindowsScript`, 조치 "Compact the virtual disk (wsl-doctor fix vhdx-bloat)."
- `wslconfig-memory`/`reclaim-disabled`, `no-memory-limit`: `Fix::WindowsScript`
- `pub enum Fix { None, InWsl, WindowsScript }`, JSON `fix`는 `none`/`in_wsl`/`windows_script`

## New Behavior
- `vhdx-bloat`/`bloated`: **`Fix::None`**. 조치 문구:
  - en: "There is no documented way to shrink it; check the WSL disk-space docs before trying third-party methods, and back up first (wsl --export)."
  - ko: "줄이는 방법이 공식 문서에 없습니다. 다른 방법을 쓰기 전에 WSL 디스크 공간 문서를 확인하고, 먼저 백업하세요(wsl --export)."
- `wslconfig-memory`/`reclaim-disabled`: **`Fix::InWsl`**. 조치 문구: "Set it to gradual (wsl-doctor fix wslconfig-memory), then run `wsl --shutdown` from Windows." / "gradual로 바꾸고(wsl-doctor fix wslconfig-memory) Windows에서 `wsl --shutdown`을 실행하세요."
- `wslconfig-memory`/`no-memory-limit`: **`Fix::InWsl`**. 조치 문구: "Set a limit, e.g. wsl-doctor fix wslconfig-memory --memory 8GB, then run `wsl --shutdown` from Windows." / "상한을 정하세요. 예: wsl-doctor fix wslconfig-memory --memory 8GB, 그다음 Windows에서 `wsl --shutdown`을 실행하세요."
- **`Fix::WindowsScript` 삭제.** 만드는 점검이 없어진다. `pub enum Fix { None, InWsl }`, JSON `fix`는 `none`/`in_wsl`.
  - 이유: 쓰이지 않는 값을 남기면 cockpit·remedy가 처리 경로를 따로 만들어야 한다. V2에서 Windows 쪽 스크립트가 다시 필요하면 그때 추가한다.

## Success Criteria
1. `vhdx-bloat` Warn의 `fix`가 `None`, `wslconfig-memory`의 Warn·Info가 `InWsl`이다(점검 테스트).
2. `Fix` enum에 `WindowsScript`가 없고, 코드·테스트·JSON 스냅샷·README 어디에도 `windows_script`/`WindowsScript`가 남지 않는다(`grep`).
3. 새 조치 문구가 영어·한국어로 있고 카탈로그 완전성 테스트가 통과한다.
4. 다른 점검의 판정·evidence·JSON 모양은 바뀌지 않는다(그 밖의 스냅샷 변화 없음).
5. README의 Checks 표 "Fix (planned)" 열이 새 동작과 맞는다.

## Boundaries
원래 spec과 같다.
