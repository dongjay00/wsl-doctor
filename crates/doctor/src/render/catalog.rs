//! Human text for each `(check_id, outcome)`, per language.
//!
//! Templates may contain `{key}` placeholders, filled from the finding's
//! evidence by the renderer.

use super::lang::Lang;

/// The text shown for one finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Message {
    pub summary: &'static str,
    pub evidence: Option<&'static str>,
    pub action: Option<&'static str>,
}

/// The message for `(check_id, outcome)` in `lang`, if the catalog has one.
pub fn message(check_id: &str, outcome: &str, lang: Lang) -> Option<Message> {
    let msg = |summary, evidence, action| {
        Some(Message {
            summary,
            evidence,
            action,
        })
    };
    match (lang, check_id, outcome) {
        (Lang::En, "page-cache", "large-cache") => msg(
            "Page cache holds {cache_percent} of WSL memory and automatic reclaim is disabled, so Windows cannot get it back.",
            Some("cache {cache_bytes} of {memory_total}"),
            Some("Free the cache now (wsl-doctor fix page-cache) and re-enable autoMemoryReclaim."),
        ),
        (Lang::En, "page-cache", "ok") => msg(
            "Page cache is below the limit or reclaimed automatically.",
            None,
            None,
        ),
        (Lang::Ko, "page-cache", "large-cache") => msg(
            "페이지 캐시가 WSL 메모리의 {cache_percent}를 차지하는데 자동 회수가 꺼져 있어서 Windows가 이 메모리를 돌려받지 못합니다.",
            Some("캐시 {cache_bytes} / 전체 {memory_total}"),
            Some("지금 캐시를 비우고(wsl-doctor fix page-cache) autoMemoryReclaim을 다시 켜세요."),
        ),
        (Lang::Ko, "page-cache", "ok") => msg(
            "페이지 캐시가 기준 이하이거나 자동으로 회수됩니다.",
            None,
            None,
        ),
        (Lang::En, "interop-latency", "timed-out") => msg(
            "Windows did not answer in time ({timeouts} of {calls} calls), so some checks could not be done.",
            Some("{timeouts} timed out; slowest call: {slowest_program} {slowest_ms}"),
            Some("Run the check again in a moment (r in the UI); such stalls usually pass."),
        ),
        (Lang::En, "interop-latency", "slow") => msg(
            "Windows answered slowly; the results are complete, but the next run may time out.",
            Some("slowest of {calls} calls: {slowest_program} {slowest_ms}"),
            None,
        ),
        (Lang::En, "interop-latency", "ok") => msg(
            "Windows answered in time.",
            Some("slowest of {calls} calls: {slowest_program} {slowest_ms}"),
            None,
        ),
        (Lang::En, "interop-latency", "not-used") => msg(
            "No call into Windows was made (not WSL2, interop disabled, or the Windows programs were not found).",
            None,
            None,
        ),
        (Lang::Ko, "interop-latency", "timed-out") => msg(
            "Windows가 제때 응답하지 않아(호출 {calls}번 중 {timeouts}번) 일부 점검을 하지 못했습니다.",
            Some("시간 초과 {timeouts}번, 가장 느린 호출: {slowest_program} {slowest_ms}"),
            Some("잠시 뒤 다시 진단하세요(UI에서는 r). 이런 멈춤은 보통 곧 지나갑니다."),
        ),
        (Lang::Ko, "interop-latency", "slow") => msg(
            "Windows 응답이 느립니다. 결과는 완전하지만 다음 실행에서는 시간 초과가 날 수 있습니다.",
            Some("가장 느린 호출: {slowest_program} {slowest_ms} (호출 {calls}번)"),
            None,
        ),
        (Lang::Ko, "interop-latency", "ok") => msg(
            "Windows가 제때 응답했습니다.",
            Some("가장 느린 호출: {slowest_program} {slowest_ms} (호출 {calls}번)"),
            None,
        ),
        (Lang::Ko, "interop-latency", "not-used") => msg(
            "Windows를 부르지 않았습니다(WSL2가 아니거나, interop이 꺼져 있거나, Windows 프로그램을 찾지 못함).",
            None,
            None,
        ),
        (Lang::En, "swap-usage", "memory-pressure") => msg(
            "WSL is short of memory and is using swap, which slows everything down.",
            Some(
                "swap {swap_used} of {swap_total} ({swap_percent}), available memory {memory_available} of {memory_total}",
            ),
            Some(
                "Close programs that use a lot of memory (the Live tab lists the top ones), or raise [wsl2] memory in .wslconfig and run `wsl --shutdown` from Windows.",
            ),
        ),
        (Lang::En, "swap-usage", "swap-in-use") => msg(
            "Much of the swap is in use from an earlier memory shortage; memory is available now, so this alone is not a problem.",
            Some(
                "swap {swap_used} of {swap_total} ({swap_percent}), available memory {memory_available} of {memory_total}",
            ),
            Some(
                "If WSL feels slow, look at the top processes in the Live tab; raising [wsl2] memory in .wslconfig gives WSL more room.",
            ),
        ),
        (Lang::En, "swap-usage", "ok") => msg(
            "Swap is not under pressure.",
            Some("swap {swap_used} of {swap_total}"),
            None,
        ),
        (Lang::Ko, "swap-usage", "memory-pressure") => msg(
            "WSL의 메모리가 모자라 스왑을 쓰고 있어서 전체가 느려집니다.",
            Some(
                "스왑 {swap_used} / {swap_total} ({swap_percent}), 사용 가능한 메모리 {memory_available} / {memory_total}",
            ),
            Some(
                "메모리를 많이 쓰는 프로그램을 닫거나(실시간 탭에 상위 프로세스가 나옵니다), .wslconfig의 [wsl2] memory를 늘리고 Windows에서 `wsl --shutdown`을 실행하세요.",
            ),
        ),
        (Lang::Ko, "swap-usage", "swap-in-use") => msg(
            "예전에 메모리가 모자랐던 흔적으로 스왑을 많이 쓰고 있습니다. 지금은 메모리에 여유가 있어서 이것만으로는 문제가 아닙니다.",
            Some(
                "스왑 {swap_used} / {swap_total} ({swap_percent}), 사용 가능한 메모리 {memory_available} / {memory_total}",
            ),
            Some(
                "WSL이 느리게 느껴지면 실시간 탭의 상위 프로세스를 보세요. .wslconfig의 [wsl2] memory를 늘리면 WSL에 여유가 생깁니다.",
            ),
        ),
        (Lang::Ko, "swap-usage", "ok") => msg(
            "스왑에 부담이 없습니다.",
            Some("스왑 {swap_used} / {swap_total}"),
            None,
        ),
        (Lang::En, "wslconfig-memory", "reclaim-disabled") => msg(
            "Automatic memory reclaim is disabled, so WSL keeps cached memory instead of returning it to Windows.",
            Some("autoMemoryReclaim = {reclaim}"),
            Some(
                "Set it to gradual (wsl-doctor fix wslconfig-memory), then run `wsl --shutdown` from Windows.",
            ),
        ),
        (Lang::En, "wslconfig-memory", "no-memory-limit") => msg(
            "No memory limit is set for WSL, so it may use up to half of Windows memory.",
            None,
            Some(
                "Set a limit, e.g. wsl-doctor fix wslconfig-memory --memory 8GB, then run `wsl --shutdown` from Windows.",
            ),
        ),
        (Lang::En, "wslconfig-memory", "ok") => msg(
            "WSL memory settings look fine.",
            Some("memory = {memory}"),
            None,
        ),
        (Lang::Ko, "wslconfig-memory", "reclaim-disabled") => msg(
            "메모리 자동 회수가 꺼져 있어서 WSL이 캐시 메모리를 Windows에 돌려주지 않습니다.",
            Some("autoMemoryReclaim = {reclaim}"),
            Some(
                "gradual로 바꾸고(wsl-doctor fix wslconfig-memory) Windows에서 `wsl --shutdown`을 실행하세요.",
            ),
        ),
        (Lang::Ko, "wslconfig-memory", "no-memory-limit") => msg(
            "WSL 메모리 상한이 설정되어 있지 않아 Windows 메모리의 절반까지 쓸 수 있습니다.",
            None,
            Some(
                "상한을 정하세요. 예: wsl-doctor fix wslconfig-memory --memory 8GB, 그다음 Windows에서 `wsl --shutdown`을 실행하세요.",
            ),
        ),
        (Lang::Ko, "wslconfig-memory", "ok") => msg(
            "WSL 메모리 설정에 문제가 없습니다.",
            Some("memory = {memory}"),
            None,
        ),
        (Lang::En, "vhdx-bloat", "bloated") => msg(
            "The WSL disk file is {slack} larger than the space in use.",
            Some("file {vhdx_file_size}, used {root_disk_used} ({ratio})"),
            Some(
                "There is no documented way to shrink it; check the WSL disk-space docs before trying third-party methods, and back up first (wsl --export).",
            ),
        ),
        (Lang::En, "vhdx-bloat", "ok") => msg(
            "The WSL disk file is not much larger than the space in use.",
            None,
            None,
        ),
        (Lang::Ko, "vhdx-bloat", "bloated") => msg(
            "WSL 디스크 파일이 실제 사용량보다 {slack} 더 큽니다.",
            Some("파일 {vhdx_file_size}, 사용 {root_disk_used} ({ratio})"),
            Some(
                "줄이는 방법이 공식 문서에 없습니다. 다른 방법을 쓰기 전에 WSL 디스크 공간 문서를 확인하고, 먼저 백업하세요(wsl --export).",
            ),
        ),
        (Lang::Ko, "vhdx-bloat", "ok") => msg(
            "WSL 디스크 파일 크기가 실제 사용량과 크게 다르지 않습니다.",
            None,
            None,
        ),
        (Lang::En, "mnt-c-repo", "repo-on-windows-drive") => msg(
            "This git repository is on a Windows drive, where file access from WSL2 is much slower.",
            Some("repository {git_root}"),
            Some("Move the repository into the Linux filesystem (e.g. ~/projects) and work there."),
        ),
        (Lang::En, "mnt-c-repo", "on-windows-drive") => msg(
            "The current directory is on a Windows drive, where file access from WSL2 is slow.",
            Some("current directory {cwd}"),
            Some("Keep project files in the Linux filesystem (e.g. ~/projects)."),
        ),
        (Lang::En, "mnt-c-repo", "ok") => msg(
            "The current directory is in the Linux filesystem.",
            None,
            None,
        ),
        (Lang::Ko, "mnt-c-repo", "repo-on-windows-drive") => msg(
            "이 git 저장소가 Windows 드라이브에 있어서 WSL2에서 파일 접근이 훨씬 느립니다.",
            Some("저장소 {git_root}"),
            Some("저장소를 Linux 파일 시스템(예: ~/projects)으로 옮겨서 작업하세요."),
        ),
        (Lang::Ko, "mnt-c-repo", "on-windows-drive") => msg(
            "현재 디렉터리가 Windows 드라이브에 있어서 WSL2에서 파일 접근이 느립니다.",
            Some("현재 디렉터리 {cwd}"),
            Some("프로젝트 파일은 Linux 파일 시스템(예: ~/projects)에 두세요."),
        ),
        (Lang::Ko, "mnt-c-repo", "ok") => {
            msg("현재 디렉터리가 Linux 파일 시스템에 있습니다.", None, None)
        }
        (Lang::En, "git-autocrlf", "autocrlf-true") => msg(
            "Git converts line endings to CRLF on checkout, which breaks shell scripts in WSL.",
            Some("core.autocrlf = {autocrlf}, from {origin}"),
            Some("Set core.autocrlf to input (wsl-doctor fix git-autocrlf)."),
        ),
        (Lang::En, "git-autocrlf", "ok") => msg("core.autocrlf is not set to true.", None, None),
        (Lang::Ko, "git-autocrlf", "autocrlf-true") => msg(
            "Git이 체크아웃할 때 줄바꿈을 CRLF로 바꿔서 WSL의 셸 스크립트가 깨질 수 있습니다.",
            Some("core.autocrlf = {autocrlf}, 설정 위치 {origin}"),
            Some("core.autocrlf를 input으로 바꾸세요 (wsl-doctor fix git-autocrlf)."),
        ),
        (Lang::Ko, "git-autocrlf", "ok") => {
            msg("core.autocrlf가 true로 설정되어 있지 않습니다.", None, None)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::all_checks;

    /// `{key}` names used by a template.
    fn placeholders(template: &str) -> Vec<&str> {
        template
            .split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(key, _)| key))
            .collect()
    }

    #[test]
    fn every_declared_outcome_has_text_in_every_language() {
        for check in all_checks() {
            for outcome in check.outcomes() {
                for lang in Lang::ALL {
                    assert!(
                        message(check.id(), outcome.name, lang).is_some(),
                        "missing {lang:?} text for {}/{}",
                        check.id(),
                        outcome.name
                    );
                }
            }
        }
    }

    #[test]
    fn templates_only_use_evidence_the_outcome_always_has() {
        for check in all_checks() {
            for outcome in check.outcomes() {
                for lang in Lang::ALL {
                    let Some(msg) = message(check.id(), outcome.name, lang) else {
                        continue;
                    };
                    for template in [Some(msg.summary), msg.evidence, msg.action]
                        .into_iter()
                        .flatten()
                    {
                        for key in placeholders(template) {
                            assert!(
                                outcome.evidence.contains(&key),
                                "{lang:?} {}/{} uses {{{key}}}, not in declared evidence {:?}",
                                check.id(),
                                outcome.name,
                                outcome.evidence
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn vhdx_bloat_does_not_advertise_a_fix_command() {
        for lang in Lang::ALL {
            let action = message("vhdx-bloat", "bloated", lang)
                .and_then(|m| m.action)
                .unwrap();

            assert!(!action.contains("wsl-doctor fix"), "{lang:?}: {action}");
            assert!(
                action.contains("wsl --export"),
                "{lang:?} must suggest a backup: {action}"
            );
        }
    }

    #[test]
    fn wslconfig_memory_actions_say_a_wsl_restart_is_needed() {
        for lang in Lang::ALL {
            for outcome in ["reclaim-disabled", "no-memory-limit"] {
                let action = message("wslconfig-memory", outcome, lang)
                    .and_then(|m| m.action)
                    .unwrap();

                assert!(
                    action.contains("wsl --shutdown"),
                    "{lang:?}/{outcome}: {action}"
                );
            }
        }
    }

    #[test]
    fn placeholder_parser_finds_keys() {
        assert_eq!(placeholders("a {x} b {y_z}"), ["x", "y_z"]);
        assert!(placeholders("none").is_empty());
    }
}
