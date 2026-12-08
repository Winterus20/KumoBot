# 2026-12-08 — Liquid Glass Faz 0-4 Uygulaması (Team)

## Bağlam
- Plan: research/2026-12-08-liquid-glass-premium.md — "Premium Glass as Chrome": cam yalnızca chrome/overlay; içerik opak; tek accent; 680px sohbet; 52px rail + 296px oturum listesi.
- Uygulama orchestrator (lead) + 4 subagent ile takım halinde yürütüldü (paylaşılan task board: task-1..4). Faz 2 ve Faz 3 paralel, ayrık write scope.

## Fazlar
- **Faz 0 (ölçüm + karar):** Baseline build yeşil alındı (JS 296.99 KB gzip). Kararlar: varsayılan tema nötr koyu (light birinci sınıf), backdrop nötr gradyan + %1-2 grain, WebGL tamamen kaldırılıyor.
- **Faz 1 (foundation + shell, phase1-foundation):** apps/kumo-ui/src/ui altında tokens.css, glass.css, GlassSurface.tsx, Button.tsx, AppShell.tsx, Rail.tsx, SessionList.tsx kuruldu. App.tsx AppShell'e taşındı; Atmosphere + .kumo-slab + Live/Wait/Demo pill kaldırıldı, tek durum noktası. Tema bootstrap scripti (localStorage + prefers-color-scheme, FOUC önleme). Sidebar.tsx silindi. design-system/kumobot → design-system/_archive/2026-12-08-kumobot/ arşivlendi. Pencere çerçevesi solid (rail tek cam, "cam üstüne cam yok" kuralı).
- **Faz 2 (chat yüzeyi, phase2-chat):** ChatView.tsx — asistan düz metin, kullanıcı tek accent bubble, ToolCard hairline opak, Approval inline amber; composer tek GlassSurface variant=floating; tüm liquid-glass importları söküldü. Bundle 288 → 210 KB gzip. Kullanıcının commitlenmemiş thread scroll/approval düzeltmeleri korundu.
- **Faz 3 (ikincil görünümler, phase3-views):** Providers/BotsSettings/ApprovalCenter/PluginManager/SduiRenderer/ProviderModelPicker/BotAppearanceEditor/BotAvatar — kart gridi yerine satır listesi, divide-y, opak yüzey, sky→token, 10-11px metin kalmadı. Yeni CommandPalette.tsx (Ctrl+K, tek glass overlay). MobilePreviewFrame Settings toggleına bağlandı. SettingsView.tsx tema satırı + mobil önizleme toggle. App.tsx delta minimal (6 satır).
- **Faz 4 (polish + QA, phase4-polish + lead):** Composer'a pointer specular + Chromium-only SVG feDisplacementMap refraction (@supports guard, reduced-motion/transparency/contrast fallbackleri). components/liquid-glass/ ve Atmosphere.tsx silindi; @ui-sdk/core + @ui-sdk/react package.json'dan çıkarıldı (import 0 doğrulandı). index.html: Google Fonts kaldırıldı, theme-color meta eklendi. kumo-markdown sky renkleri accent tokena bağlandı.

## Doğrulama (2026-12-08)
- pnpm --dir apps/kumo-ui build → **exit 0**; JS **211.60 KB gzip** (önceki 296.99), CSS **9.67 KB gzip** (önceki 19.97), TS strict dahil.
- cargo clippy --workspace --all-targets -- -D warnings → **exit 0**.
- cargo test --workspace → 256 passed, **4 failed** (önceden var olan, Windowsa özgü): pid_is_live_rejects_a_mismatched_starttime, probe_reports_running_for_our_own_process (Linux /proc/<pid>/stat alanını okuyor), spawn_background_records_the_exit_code_in_the_sentinel, external_acp_turn_records_agent_reported_usage_and_meters_the_next_prompt (NotFound). UI değişikliği Rusta dokunmadı; 4 hata bu oturum kapsamı dışı.
- Anti-slop grep: sky- / 0ea5e9 → 0; backdrop-blur içerikte 0; text-[10px]/[11px] → 0; hover:scale → 0; cam yüzey envanteri ~5 (rail, composer, palet, modal, popover).
- Ekran görüntüleri oturum içinde %TEMP%\kumo-shots\out\faz4\ altına 1600/1280/390 × light/dark (6 adet) yakalandı ve doğrulandı; kesinti sonrası temp temizliğiyle dosyalar silindi (yeniden üretime gerek yok — kod değişmedi).

## Notlar
- Kesinti sonrası ortamda pwsh spawn EPERM verdi; doğrulama komutları cmd.exe batch üzerinden çalıştırıldı. MSVC ortamı vcvars64.bat ile kuruldu; bozuk rm -rf artifactları cargo clean -p ile temizlendi (sonraki koşular: build/test/clippy sağlıklı).
- Tetikleyiciler değişmedi: glass kit CSS'e indi → UI ~21k satır; gelecekteki Rust-native göç adayı Leptos/Dioxus pilotu, native mobil kararı halinde NSH — bkz. research/2026-12-08-stack-evaluation.md.
