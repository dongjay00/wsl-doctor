# wsl-doctor 사용 안내

[English](guide.en.md)

wsl-doctor는 WSL 안에서 WSL2의 흔한 문제를 진단하고, 리소스 사용량을 실시간으로 보여주고, 일부 문제는 안전하게 고쳐 주는 도구입니다. 고칠 때는 항상 무엇을 바꿀지 그대로 보여주고, 먼저 묻고, 백업을 남기고, 되돌릴 수 있게 합니다.

- [설치](#설치)
- [빠른 시작](#빠른-시작)
- [터미널 UI](#터미널-ui)
- [점검 항목](#점검-항목)
- [문제 고치기](#문제-고치기)
- [되돌리기](#되돌리기)
- [안전장치](#안전장치)
- [언어](#언어)
- [종료 코드](#종료-코드)
- [문제 해결](#문제-해결)
- [wsl-doctor가 만드는 파일](#wsl-doctor가-만드는-파일)

## 설치

WSL2와 Rust 1.99 이상(edition 2024)이 필요합니다.

```
git clone <이 저장소> && cd wsl-doctor
cargo install --path crates/wsl-doctor
```

설치하지 않고 써 보려면: `cargo run -q -p wsl-doctor -- check`.

## 빠른 시작

1. **둘러보기.** 터미널에서 `wsl-doctor`를 실행합니다. UI가 **실시간** 탭으로 열리고, `2`를 누르면 **진단** 탭입니다.
2. **진단.** `wsl-doctor check`는 같은 결과를 글로 출력하고, 손볼 것이 있으면 종료 코드 `1`로 끝납니다.
3. **고치기.** 고칠 수 있는 결과는 `wsl-doctor fix <점검> --dry-run`으로 바뀔 내용을 먼저 보고, `wsl-doctor fix <점검>`을 실행해 `y`로 답합니다. 마음이 바뀌면 `wsl-doctor undo`.

```
$ LANG=ko_KR.UTF-8 wsl-doctor check
WARN    vhdx-bloat        WSL 디스크 파일이 실제 사용량보다 59.6 GiB 더 큽니다.
        근거: 파일 151.5 GiB, 사용 91.9 GiB (1.65x)
        조치: 줄이는 방법이 공식 문서에 없습니다. 다른 방법을 쓰기 전에 WSL 디스크 공간 문서를 확인하고, 먼저 백업하세요(wsl --export).
OK      mnt-c-repo        현재 디렉터리가 Linux 파일 시스템에 있습니다.
...
경고 1개, 정보 0개, 확인 불가 0개, 정상 6개
```

결과마다 수준이 붙습니다.

| 수준 | 뜻 |
|---|---|
| `WARN` | 고칠 만한 문제 |
| `INFO` | 알아 두면 좋은 것(꼭 잘못은 아님) |
| `UNKNOWN` | 확인하지 못함. 이유가 함께 나옵니다. [문제 해결](#문제-해결) 참고 |
| `OK` | 정상 |

## 터미널 UI

인자 없이 `wsl-doctor`를 실행합니다. 입력과 출력이 모두 터미널이어야 합니다. 둘 중 하나라도 리디렉션되면(`wsl-doctor < /dev/null`, `wsl-doctor | cat`) UI 대신 도움말을 출력하고 종료 코드 `2`로 끝납니다.

### 탭

- **실시간** — 메모리, 페이지 캐시, 스왑, CPU, 루트 디스크(`/`), 메모리(RSS)를 많이 쓰는 프로세스 10개. `/proc`을 읽어 1초마다 갱신하며, 이를 위해 명령을 실행하지 않습니다. 게이지 아래 `메모리 1분`·`CPU 1분`이 최근 1분을 그래프로 보여 줍니다(오른쪽이 최신, 0–100%). 옆에 지금 값과 최고값이 붙습니다. 그래프와 프로세스 3개가 들어갈 높이(18행 이상)일 때 나타나고, 기록은 UI가 떠 있는 동안에만 남습니다.
- **진단** — `wsl-doctor check`와 같은 점검. UI가 시작할 때, `r`을 눌렀을 때, 고치기·되돌리기 뒤에 백그라운드에서 돌기 때문에 Windows 응답이 느려도 UI가 멈추지 않습니다. 목록은 경고, 정보, 확인 불가, 정상 순서이고, 선택한 결과는 근거와 조치까지 자세히 나옵니다. `[f]`는 wsl-doctor가 고칠 수 있는 결과입니다. 오른쪽 위에 `진단 중…` 또는 마지막 진단 시각이 나오고, 그 뒤에 가장 느린 Windows 호출 시간(`· Windows 0.5s`)이나 `· Windows 시간 초과`가 붙습니다.

### 키

맨 아랫줄에 현재 탭에서 쓸 수 있는 키가 나옵니다.

| 키 | 동작 |
|---|---|
| `1` / `2`, `Tab` / `Shift-Tab` | 탭 전환 |
| `↑` `↓` (또는 `k` `j`) | 결과 선택 (진단 탭) |
| `f` | 선택한 결과 고치기 (진단 탭) |
| `u` | 가장 최근 수정 되돌리기 (어느 탭에서나) |
| `r` | 다시 진단 |
| `q`, `Esc`, `Ctrl-C` | 종료 |

### UI에서 고치기

`f`와 `u`에는 따로 대화상자가 없습니다. UI가 잠시 물러나고, 일반 터미널에서 `wsl-doctor fix <점검>` 또는 `wsl-doctor undo`가 그대로 실행됩니다. 명령줄과 똑같은 미리보기와 `[y/N]` 질문이 나옵니다.

1. 메모리 한도가 없는 경우에는 먼저 값을 묻습니다(`WSL 메모리 한도 (예: 8GB, 비우면 취소):`). 비워 두면 취소됩니다.
2. 미리보기가 나오고 `y` 또는 `N`으로 답합니다.
3. `Enter를 누르면 wsl-doctor로 돌아갑니다…` — Enter를 누릅니다.
4. UI로 돌아오면 맨 아랫줄에 결과가 나오고, 다시 진단합니다.

| 결과 줄 | 뜻 |
|---|---|
| `fix <점검>: 끝남` / `undo: 끝남` | 완료(또는 할 일 없음) |
| `…: 적용 안 함 (거절)` | `N`으로 답함. 아무것도 바뀌지 않았습니다 |
| `…: 거부되었거나 실패` | wsl-doctor가 거부했거나(이유는 Enter를 누르기 전에 출력됨) 변경이 실패함 |
| `…: 취소` | 메모리 값을 비워 둠 |
| `…: 실행 안 함 (TUI에서 나가지 못함)` | 터미널을 넘겨주지 못해 아무것도 실행하지 않음 |

`f`를 실행할 수 없으면 맨 아랫줄에 이유가 나옵니다. 진단이 아직 끝나지 않았거나, 확인하지 못한 결과이거나, 이미 괜찮거나, 고칠 방법이 없는 경우입니다(마지막 경우에는 조치 문구를 보세요).

터미널은 최소 60×16이어야 합니다. 더 작으면 크기를 키울 때까지 안내만 나옵니다.

## 점검 항목

| 점검 | 경고 조건 | 왜 문제인가 | 고치기 |
|---|---|---|---|
| `wslconfig-memory` | `.wslconfig`의 `autoMemoryReclaim`이 `disabled`. `[wsl2] memory` 한도가 없으면 정보 | WSL이 캐시로 쓴 메모리를 Windows에 돌려주지 않습니다. 한도가 없으면 WSL이 Windows 메모리의 절반까지 쓸 수 있습니다 | `.wslconfig` 편집(이후 Windows에서 `wsl --shutdown`) |
| `page-cache` | 페이지 캐시가 WSL 메모리의 30% 이상 **그리고** 회수가 꺼져 있음 | Windows가 그 메모리를 되찾지 못합니다. 항상 `wslconfig-memory` 경고와 함께 나옵니다 | 지금 캐시 비우기 |
| `swap-usage` | 스왑의 25% 이상(그리고 512 MiB 이상)을 쓰고 **그리고** 사용 가능한 WSL 메모리가 10% 미만. 스왑은 그만큼 쓰지만 메모리에 다시 여유가 있으면 정보 | 메모리가 모자라 스왑에 기대고 있어서 전체가 느려집니다. 메모리가 모자랐던 뒤에도 페이지는 스왑에 남으므로 스왑 사용만으로는 문제가 아닙니다 | — (메모리를 많이 쓰는 프로그램 닫기 — 실시간 탭에 나옵니다 — 또는 `[wsl2] memory` 늘리기) |
| `git-autocrlf` | `core.autocrlf = true` | WSL 안에서 파일이 CRLF로 체크아웃되어 셸 스크립트가 깨집니다 | `input`으로 변경 |
| `mnt-c-repo` | 현재 디렉터리가 Windows 드라이브(`/mnt/c/…`)에 있는 git 저장소. 저장소가 아니면 정보 | WSL2에서 Windows 드라이브의 파일 접근은 느립니다 | — (저장소를 옮길지는 사용자 판단) |
| `vhdx-bloat` | 배포판의 `ext4.vhdx`가 실제 사용량보다 20 GiB 이상 크고 **그리고** 1.5배 이상 | 가상 디스크 파일은 스스로 줄어들지 않습니다 | — (공식적으로 안전한 방법이 없음. [디스크 공간 문서](https://learn.microsoft.com/ko-kr/windows/wsl/disk-space)를 보고 먼저 백업) |
| `interop-latency` | 경고는 내지 않음. Windows 호출이 시간 초과됐거나 1.5초 이상 걸리면 정보 | 다른 결과를 얼마나 믿을 수 있는지: 시간 초과된 호출의 점검은 `UNKNOWN`이 됩니다 | — (다시 실행) |

`autoMemoryReclaim`은 WSL 문서대로 `[experimental]` 섹션에서 읽습니다. 기본값이 `dropCache`라서 명시적으로 `disabled`일 때만 회수가 꺼진 것으로 봅니다.

## 문제 고치기

```
wsl-doctor fix <점검> --dry-run               # 바뀔 내용만 보여줌. 아무것도 바꾸지 않음
wsl-doctor fix <점검>                         # 미리보기 → [y/N] → 적용
wsl-doctor fix wslconfig-memory --memory 8GB  # 원하는 메모리 한도 설정
```

모든 수정은 같은 순서를 거칩니다: 다시 진단 → 미리보기 → 사용자의 `y` → 저널에 백업 기록 → 적용 → 다시 진단해 결과 보고.

```
$ LANG=ko_KR.UTF-8 wsl-doctor fix wslconfig-memory
wslconfig-memory 수정 내용:
  - /mnt/c/Users/you/.wslconfig 편집
        [experimental]
      - autoMemoryReclaim=disabled
      + autoMemoryReclaim=gradual
  Windows에서 `wsl --shutdown`을 실행해야 적용됩니다.
  `wsl-doctor undo`로 되돌릴 수 있습니다.
적용할까요? [y/N]
```

| 점검 | `fix`가 하는 일 | 되돌리기 |
|---|---|---|
| `wslconfig-memory` | Windows 프로필의 `.wslconfig`를 편집: `[experimental] autoMemoryReclaim=gradual`, 그리고/또는 `[wsl2] memory=<값>`. 그 줄만 바뀌고 BOM과 CRLF 줄 끝은 유지됩니다. 적용하려면 **사용자가** Windows에서 `wsl --shutdown`을 실행합니다 | 파일을 바이트 단위로 복원. 수정이 새로 만든 파일이면 삭제 |
| `git-autocrlf` | `true`가 있는 범위(global, local, 또는 `sudo`로 system)에서 `git config core.autocrlf input` | 이전 값으로 복원 |
| `page-cache` | `sync` 후 `sudo sysctl vm.drop_caches=1`. 회수가 꺼져 있으면 캐시는 다시 차오르므로, 근본 해결은 `wslconfig-memory`입니다 | 되돌릴 수 없음. `undo`는 건너뛰고 그렇다고 알림 |

참고:

- **`--memory`** 는 `MB`나 `GB`가 붙은 정수이고, `1MB`부터 `1048576MB`(`1024GB`)까지 받습니다(`8GB`, `512MB`). 문제가 한도 없음뿐이면 꼭 필요합니다. 회수가 꺼져 있는 경우 `--memory`를 주면 같은 편집에서 함께 적용됩니다. `wslconfig-memory`에 고칠 것이 없으면 `--memory`는 적용하지 않고 현재 한도를 알려 줍니다. 바꾸려면 `.wslconfig`를 직접 편집하세요.
- **`undo`로 되돌릴 수 있는 편집만 합니다.** `.wslconfig`가 64 KiB를 넘거나, 탭과 줄 끝이 아닌 제어 문자가 있거나, 바꿀 줄의 값이 단순하지 않으면(끝의 `\`, 따옴표, `#` 주석) `fix wslconfig-memory`는 거부합니다. 이런 파일은 직접 편집하세요.
- **지금 있는 문제만 고칩니다.** 점검이 이제 OK면 고칠 것이 없다고 알립니다. 확인 불가 결과, `mnt-c-repo`, `vhdx-bloat`는 이유와 함께 거부합니다.
- **계획 직전에 파일을 다시 읽습니다.** 진단 뒤에 `.wslconfig`를 고쳤다면(예: `memory`를 직접 넣음) 지금 파일 기준으로 계획하고, 사용자가 넣은 값을 덮어쓰지 않습니다.
- **git-autocrlf를 거부하는 경우**(직접 고칠 파일 경로를 알려 줌): `git config`가 값이 있는 파일과 다른 파일에 쓰게 되는 경우입니다. `[include]`로 불러온 파일, `~/.gitconfig`가 있는데 값이 `~/.config/git/config`에 있는 경우, system 값이 `/etc/gitconfig` 밖에 있거나 `GIT_CONFIG_SYSTEM`/`GIT_CONFIG_NOSYSTEM`이 설정된 경우(`sudo`가 이 변수를 넘기지 않음)입니다. 그 파일에 `core.autocrlf`가 두 번 이상 있어도 거부합니다. git이 덮어쓰기를 거부해서 `y`를 누른 뒤에야 실패하기 때문입니다. 한 줄만 남기고 다시 실행하세요.
- **적용 뒤 다시 진단합니다.** 그 진단이 판단하지 못하면(예: Windows 호출 멈춤) `적용했지만 … 다시 확인하지 못했습니다(이유)`라고 알리고 종료 코드 `0`으로 끝납니다. 나중에 `wsl-doctor check`로 확인하세요.

## 되돌리기

```
wsl-doctor undo             # 미리보기 → [y/N] → 가장 최근 수정 되돌리기
wsl-doctor undo --dry-run   # 무엇이 되돌려질지만 보기
```

- `undo`는 아직 되돌리지 않은 가장 최근 수정 하나를 되돌립니다. 되돌릴 수 없는 수정(`page-cache`)은 알리고 건너뜁니다.
- 현재 상태가 수정이 쓴 그대로일 때만 되돌립니다. 그 뒤에 값이나 파일을 바꿨다면 멈추고 아무것도 바꾸지 않습니다.
- 무엇을 보여 주기 전에 저널에서 읽은 모든 단계를 확인합니다. wsl-doctor가 쓰는 단계(`core.autocrlf`를 `true`에서 `input`으로, 또는 지금 Windows 프로필의 `.wslconfig`)가 아니면 `--dry-run`이어도 거부하고 저널 경로를 알려 줍니다. [안전장치](#안전장치) 참고.
- system 범위 `git-autocrlf`를 되돌릴 때는 `/etc/gitconfig`에서 값을 읽고, 계획할 때처럼 `GIT_CONFIG_SYSTEM`이나 `GIT_CONFIG_NOSYSTEM`이 있으면 거부합니다.
- 이전 undo가 되돌리기는 했지만 기록을 못 했다면, 다음 `undo`는 이미 원래대로인 것을 확인하고 아무것도 실행하지 않은 채 기록만 합니다.

## 안전장치

- **터미널과 명시적인 `y`(또는 `yes`) 없이는 아무것도 바꾸지 않습니다.** `--yes`는 없습니다. `--dry-run`은 절대 바꾸지 않습니다.
- **보이는 것에 답합니다.** `fix`와 `undo`는 입력과 출력이 모두 터미널일 때만 묻습니다. 그래서 미리보기가 파이프나 파일로 빠져 안 보이는 채로 답하는 일이 없습니다. 질문이 나오기 전에(예: 진단하는 동안) 친 키는 버리고, `[y/N]`이 나온 뒤에 친 것만 답으로 봅니다. UI의 메모리 값·"Press Enter" 질문도 같습니다.
- **백업이 먼저입니다.** 바꾸기 전에 이전 상태를 저널에 기록합니다. 기록에 실패하면 아무것도 바꾸지 않습니다.
- **바꾸기 직전에 확인합니다.** 적용 직전과 되돌리기 직전에 현재 상태를 계획과 비교하고, 그 사이에 바뀐 것이 있으면 멈춥니다.
- **저널을 믿지 않습니다.** 저널을 고칠 수 있는 사람이 `undo`로 아무 파일이나 쓰거나 `sudo`로 아무 git 설정이나 바꾸게 할 수 없도록, 되돌리거나 끊긴 수정을 판정하기 전에 기록된 단계가 모두 wsl-doctor가 쓰는 것인지 확인합니다. `core.autocrlf`를 `true`에서 `input`으로(local이면 절대 경로의 저장소), 또는 지금 Windows 프로필의 `.wslconfig`(경로는 wsl-doctor가 직접 계산)만 받습니다. 수정마다 그 수정이 쓰는 모양(git 단계 하나, `.wslconfig` 단계 하나, 캐시 비우기 하나)이어야 하고, 한 번호로 두 번 기록된 수정도 거부합니다.
- **상태 폴더는 내 것이어야 합니다.** 심볼릭 링크이거나, 다른 사용자 소유이거나, 다른 사람이 쓸 수 있으면 거부하고 아무것도 읽거나 쓰지 않습니다. 저널은 일반 파일이어야 하고 링크를 따라가 열지 않습니다.
- **파일은 원자적으로 교체합니다.** 같은 폴더에 새 비공개 임시 파일을 만들어(이미 있는 파일이나 링크는 쓰지 않음) 쓴 뒤 이름을 바꿉니다. 기존 파일을 바꿀 때는 원래 권한을 그대로 둡니다.
- **셸을 쓰지 않습니다.** 명령은 인자 목록으로 실행합니다.
- **Windows는 건드리지 않습니다.** `wsl --shutdown`을 실행하지 않고, 가상 디스크를 건드리지 않고, Windows 관리자 권한이 필요 없습니다. `cmd.exe`는 `/d`로 실행해서 사용자의 AutoRun 명령이 먼저 돌지 않습니다.

이 확인으로 막지 못하는 것: 이미 나로서 파일을 쓸 수 있는 사람은 모양이 맞는 단계를 저널에 꾸며 넣을 수 있습니다(예: 내 다른 저장소의 `core.autocrlf`, 또는 그 사람이 정한 `memory` 값 — `.wslconfig` 단계는 수정이 하는 편집과 정확히 같아야 해서 `autoMemoryReclaim`과 `memory` 말고는 바뀌지 않습니다). 이런 단계도 `undo`가 미리보기로 보여 주고 `y`를 받은 뒤에만 실행하니, 미리보기를 꼭 읽으세요. 상태 폴더 자체만 확인하고, 그 위 폴더들은 확인하지 않습니다.

## 언어

출력은 영어나 한국어이고, `LC_ALL`, `LC_MESSAGES`, `LANG` 순서로 처음 설정된 값을 따릅니다. `ko`로 시작하면 한국어입니다.

```
LANG=ko_KR.UTF-8 wsl-doctor check
LANG=ko_KR.UTF-8 wsl-doctor          # 한국어 UI
```

`wsl-doctor check --json` 출력은 언어와 관계없이 같습니다.

## 종료 코드

| 명령 | `0` | `1` | `2` |
|---|---|---|---|
| `check` | 경고 없음, 모든 점검 완료(정보는 세지 않음) | 경고가 하나 이상 | wsl-doctor 자체 실패 |
| `fix`, `undo` | 완료, 또는 할 일 없음 | 사용자가 거절 | 거부 또는 실패 |
| `wsl-doctor`(UI) | 정상 종료 | — | 터미널이 아님(도움말 출력) 또는 UI 실패 |

`check`는 경고는 없지만 일부 점검을 하지 못했을 때(`UNKNOWN`) `3`으로 끝납니다. 결과가 불완전하다는 뜻이고, 보통 Windows가 응답하지 않았기 때문이니 다시 실행하세요. 어떤 점검을 절대 할 수 없는 환경에서는 매번 `3`입니다: `git`이 없거나, WSL2가 아니거나, interop이 꺼져 있거나, Windows 프로그램이 `PATH`에 없을 때(`/etc/wsl.conf`의 `appendWindowsPath=false`). `0`만 성공으로 보는 스크립트라면 이런 환경에서는 `3`도 받아들이거나, 어떤 점검이 `UNKNOWN`인지 확인하세요.

## 문제 해결

**결과가 `UNKNOWN`이고 이유에 `timeout`이 있어요.** WSL에서 Windows를 부르는 호출(`cmd.exe`, `powershell.exe`)이 가끔 몇 초씩 멈춥니다. `vhdx-bloat`, `wslconfig-memory`, `page-cache`는 이 호출이 필요해서 확인 불가가 될 수 있고, 그러면 실제 경고가 가려질 수 있습니다. 이때 `check`는 `3`으로 끝나고, `interop-latency` 점검이 시간 초과된 호출을 알려 주며, UI 맨 윗줄에는 `Windows 시간 초과`가 나옵니다. 다시 진단하세요(UI에서는 `r`). 이 PC에서 얼마나 자주 멈추는지는 `python3 -I scripts/interop_latency.py`로 잴 수 있습니다.

**"fix #N was interrupted"(수정이 중간에 끊김).** 수정이 도중에 멈췄습니다(예: `sudo` 비밀번호 프롬프트에서 Ctrl-C). 다음 `fix`나 `undo`는 먼저 현재 상태를 봅니다.

- 아무것도 바뀌지 않았으면 → 실패로 기록할지 묻습니다.
- 계획대로 다 쓰였으면 → 적용됨으로 기록할지 묻습니다(이후 `undo` 가능).
- 그 밖이면 → 거부하고 저널 경로를 알려 줍니다. 직접 확인하세요.

`y`로 답한 뒤 원래 명령을 다시 실행하세요.

**"cannot write the journal" / "could not record it"(기록하지 못함).** 상태 폴더에 쓸 수 없습니다. 메시지에 시스템에 실제로 무슨 일이 있었는지가 나옵니다(예: "fix #1 was applied, but the journal could not record it" — 이런 오류 메시지는 영어로만 나옵니다). 다음 `fix`나 `undo`가 그 수정을 다시 판정합니다.

**"… is not safe to use: …; nothing was changed"(안전하지 않음).** 상태 폴더나 저널이 [안전장치](#안전장치)의 확인을 통과하지 못했습니다. 링크이거나, 다른 소유자이거나, 다른 사람이 쓸 수 있거나, 일반 파일이 아닌 경우입니다. 흔한 원인은 `sudo -E wsl-doctor …`(root가 내 `HOME`으로 실행)이나, `XDG_STATE_HOME`이 Windows 드라이브를 가리키는 경우(기본 설정에서 `/mnt/c`는 모두 `0777`로 보임)입니다. wsl-doctor를 내 계정으로, 상태 폴더는 Linux 파일 시스템에 두고 실행하세요.

**"cannot check fix #N right now: the Windows profile is unknown …"(지금은 확인할 수 없음).** `wslconfig-memory` 수정을 되돌리거나 끊긴 수정을 판정할 때는 파일 경로를 Windows 프로필과 맞춰 보는데, 이때 Windows의 응답이 필요합니다. interop이 멈춰 있으면 확인할 수 없어 아무것도 실행하지 않았습니다. 저널이 조작됐다는 뜻은 아닙니다. 잠시 뒤 다시 실행하세요.

**"the journal at … is too large"(저널이 너무 큼).** 저널이 4 MiB를 넘었습니다. wsl-doctor가 쓰는 양보다 훨씬 커서 읽지 않았고 아무것도 실행하지 않았습니다. 내용을 확인하고, 기록이 필요 없으면 다른 곳으로 옮기세요. wsl-doctor가 새 저널을 만듭니다.

**"fix #N in the journal is not one wsl-doctor writes"(wsl-doctor가 쓰지 않는 수정).** 저널의 단계가 wsl-doctor가 썼을 리 없는 내용입니다([안전장치](#안전장치) 참고). 아무것도 실행하지 않았습니다. 알려 준 경로의 저널을 확인하세요. 직접 고친 적이 없다면 다른 누군가가 고쳤을 수 있습니다.

**"아무것도 바꾸지 않았습니다: 확인을 받으려면 터미널이 필요합니다".** 입력이나 출력이 터미널이 아닙니다(예: `wsl-doctor fix … | tee log`). 직접 실행하세요. 계획만 보려면 어디서든 `--dry-run`을 쓰면 됩니다.

**"Cannot fix git-autocrlf: … change it in <파일> yourself".** 값이 `git config`가 쓰지 않는 파일에 있습니다([문제 고치기](#문제-고치기) 참고). 알려 준 파일에서 `autocrlf = true`를 `autocrlf = input`으로 직접 바꾸세요.

**UI가 안 뜨고 도움말이 나와요.** 입력이나 출력이 터미널이 아닙니다. 파이프 없이 터미널 창에서 직접 실행하세요. 진짜 터미널이 없는 도구 안에서는 `wsl-doctor check`를 쓰세요.

**"터미널이 너무 작습니다".** 창을 최소 60열 × 16행으로 키우세요.

## wsl-doctor가 만드는 파일

| 경로 | 내용 |
|---|---|
| `$XDG_STATE_HOME/wsl-doctor/journal.jsonl` (기본 `~/.local/state/wsl-doctor/journal.jsonl`) | 저널: 이벤트마다 한 줄(백업이 담긴 `pending` → `applied`/`failed` → `undone`). 폴더 `0700`, 파일 `0600`. 처음 실제로 `fix`할 때 만들어지며, `check`, `--dry-run`, 되돌릴 것이 없는 `undo`는 만들지 않습니다. 상대 경로인 `XDG_STATE_HOME`이나 `HOME`은 무시합니다 |
| Windows 프로필의 `.wslconfig` | `fix wslconfig-memory`에서 `y`로 답했을 때만 바뀌거나 새로 만들어집니다 |

진단은 `/proc`, `statvfs`, `git config`, `.wslconfig`를 읽고, 배포판 디스크 파일은 PowerShell로 Windows에 묻습니다. 아무것도 바꾸지 않습니다.
