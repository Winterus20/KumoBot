# 2026-12-09 — Baseline 5 Fail'in Kök Neden Düzeltmeleri

**Dal:** `refactor/modularization`. 5 testin tamami artik yesil; workspace test toplami 321 passed / 5 failed -> 381+ passed / 0 failed (lead final kosumu exit 0).

## Kok nedenler ve duzeltmeler

1. **Windows /proc yoklugu (2 test: pid_is_live_rejects_a_mismatched_starttime, probe_reports_running_for_our_own_process).** crates/kumo-agent/src/tools.rs:1996 proc_starttime yalniz /proc/<pid>/stat okuyordu; Windows'ta her zaman None. DUZELTME (fix-proc-windows): Windows impl kernel32 FFI ile GetProcessTimes (creation FILETIME) ayni token semantigini sagliyor (tools.rs:2021-2081); Unix /proc impl aynen (2008-2019); pid_is_live imzasi/semantigi aynen. Windows crate yokken FFI secildi (crate eklemek tools.rs-only kapsami asardi). Ek kanit: ilk denemede NULL ciktilar 0xC0000005 crash verdi, tahsisli FILETIME ciktilariyla duzeldi.
2. **spawn_background PowerShell sh-syntax (1 test: spawn_background_records_the_exit_code_in_the_sentinel).** tools.rs:1922 sh wrapper (subshell + printf sentinel) Windows'ta powershell -Command ile kosuluyordu; sh syntax PowerShell'de calismiyor, sentinel hic yazilmadi (10 sn timeout). DUZELTME (fix-spawn-acp): Windows'ta nested-process deseni — inner .cmd.ps1 + wrapper.ps1 yazilir, powershell -File wrapper kosulur; $LASTEXITCODE sentinel'e yazilir (deney matrisi PS5.1+pwsh7.7: exit3->3, ok->0, native->5, throw->1). Unix blogu birebir korundu.
3. **ACP JS path kacisi (1 test: external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt, lib.rs:4070 NotFound).** prompt_log yolu JS string literaline kacissiz gomuluyordu; backslash'lar escape sanilip yutuldu, script cwd'ye duz isimle yazdi, test asil yolda okuyamadi. DUZELTME: prompt_log_js escape (\\ ve \") (lib.rs:3991-3999) + AgentTestEnv::new explicit create_dir_all (lib.rs:3209). Usage meter akisi gozleme amaci korundu.
4. **Copilot catalog credential tutarliligi (1 test: catalog_advertises_install_for_missing_cli_backed_rails).** Mantik (catalog.rs:271): copilot_needs_auth = !has_key && !env_token && gh_user.is_none(). Bu makinede gh signed-in kullanici var -> available=true; TEST yalniz env token bakip available=false bekliyordu. DUZELTME (fix-copilot-catalog): mantik DEGISMEDI (uc kanal dogru); test ayni 3 kanali (COPILOT_GITHUB_TOKEN/GH_TOKEN/GITHUB_TOKEN + github_cli_signed_in_user helper i) ile cift yonlu assert_eq dogruluyor (kumo-server lib.rs:1082-1092).

## Dogrulama (lead final kosumu)

- cargo test --workspace -> exit 0 (381 passed toplami cikti satirlarindan sayildi; 0 failed, failNames bos).
- cargo clippy --workspace --all-targets -- -D warnings exit 0.
- pnpm --dir apps/kumo-ui typecheck exit 0; build exit 0; generated drift DRIFT_CLEAN.
- Subagent hedefli kosular: proc fix pid_is_live 1p + probe_reports 4p; spawn fix 3 hedef test 1.42 sn; copilot fix server 1p + provider 75p.

## Sonraki adim

Commit/PR kullanici karari. check.ps1 artik adim 1 de DURMIYOR (tam yesil beklenir).
