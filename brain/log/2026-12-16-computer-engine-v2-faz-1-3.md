# 2026-12-16 — Computer Engine v2 — Faz 1, 2, 3 (kilitli plan v2.1 uygulaması)

- **Dal:** `feat/computer-engine-v2` (yerel, push edilmedi; oturum 15 Aralık gece başladı, 16 Aralık'a taştı)
- **Plan:** [2026-12-15-computer-engine-v2-plan.md](../research/2026-12-15-computer-engine-v2-plan.md) (kilitli v2.1) · [faz 1–3 uygulama planı](../research/2026-12-15-computer-engine-v2-faz1-3-uygulama-plani.md)
- **Kapsam kararı (kullanıcı onayı):** (1) gerçek DXGI/WGC/UIA/SendInput motoru **bu oturumda yazılmadı** — `DriverPort` + gerçek `CuaDriverPort`, `NativeWindowsPort` fail-closed stub; (2) canlı masaüstü kabulünü **kullanıcı koşar**; (3) **Faz 4 kapsam dışı** (ayrı onay + model harcaması).
- **Orkestrasyon:** 9 yazıcı dalgası (P0 proto, P1 kumo-computer, P2 store, P3 mcp, P4 agent, P5 external, P6 server/kumod, P7 rune, R1 onarım) — her paket tek yazıcı, dosya kümeleri ayrık; 1 kapı ajanı (tek zincir, iki koşu).

## Yapılanlar (faz faz)

1. **Faz 1 — 4 semantik araç, tarayıcı yönlendirme, uyarlanabilir settle, DriverPort**
   - `kumo-proto/src/mcp.rs`: model yüzeyi **27 → 4** (`computer_act`, `computer_find`, `computer_check`, `computer_say`); 39 sürücü adının tamamı `MODEL_HIDDEN_COMPUTER_TOOLS`'a maskelendi; sürücü partition'ı (17 okuma + 22 eylem) ve relay'in 17-okuma sınırı **değişmedi**; `is_model_visible_computer_tool_for_flight` eklendi.
   - `kumo-computer`: `semantic.rs` (adım ayrıştırma, `plan_step` — `pid/window_id` enjeksiyonu Phase-0 scroll açığını kapatır, `PredicateKind`/`predicate_holds`, `unverified_repeat_denial`), `resolve.rs` (HardClass/parola **skorlamadan önce** elenir, ≤24 aday, marj kuralı, Türkçe `İ` katlama), `settle.rs` (eylem sınıfına göre plan: okuma 0 ms, scroll 200 ms, mutasyon ilk değişim + 120 ms sakin / 800 ms tavan, yükleme 1500 ms), `browser_route.rs`, `ports.rs` (`CuaDriverPort` gerçek, `NativeWindowsPort` fail-closed), `normalize.rs`.
   - `kumo-mcp`: 4 aracın şeması + gerçek yürütme (`semantic_tools.rs`), adımlar arası predicate + ilk hatada kes + tek konsolide okuma, `settle_probe.rs` (`WindowChangeProbe` = `list_windows` revizyon+başlık), `computer_find` ≤24 aday, `computer_check` dürüst `answer:null`, `computer_say` yalnız caption; `list_tool_defs`/`rebuild_tool_index` yalnız 4; `call_tool_inner`'da `browser-` yönlendirme (hata → masaüstüne düşüş + metinde not).
2. **Faz 2 — Decider, sıralı `step_done`, replay cache**
   - `kumo-computer/decider.rs`: `DeciderBackend{Predicate,Choice,Score}`; `LocalHeuristic` (ağsız, çoklu-terim + marj; açık uçlu soruda `Unavailable` — uydurma yok); `GeminiDecisions` (`DecisionClient` sarmalı, eşik altı → `BelowThreshold`).
   - `kumo-store`: şema **v23** `computer_action_replay` (benzersiz anahtar + bot indeksi), `replay_cache.rs` (upsert/lookup/touch/prune/count + katı doğrulama).
   - `kumo-server/computer/replay_wire.rs`: `computer_act` için anahtar üretimi, **hit → salt-okunur predicate doğrulaması + taze token'la yeniden yürütme + `touch`** (0 LLM adımı), uyuşmazlık → miss → normal plan; başarılı mutasyonda `verify_before_store` (sert sınıf/parola saklanmaz) → upsert.
   - `kumo-agent/turn_loop.rs`: mutasyon sonrası **sıralı 200 ms `step_done`** ön-kontrolü (decider varsa), `Ok(true)` → tur kapanır (tek assistant satırı, ikinci planner çağrısı yok); decider yoksa tam no-op.
   - `kumod/computer_decider.rs`: Vault anahtarı + `decision.is_usable()` → Gemini; aksi hâlde `LocalHeuristic`; her tur canlı satırdan `set_decider`.
3. **Faz 3 — 4 uçuş modu, güvenli streaming, Rune UI + gizlilik**
   - `kumo-proto`: `ComputerFlightMode{Drive,Background,Guide,DryRun}` + `ComputerFlightConfig.mode` (legacy `dry_run` korunur, `effective_mode()` tek otorite; elle yazılan `Serialize` **etkin** modu yazar), `ComputerEgressRow/Summary`; ts-rs yenilendi (`ComputerFlightMode/Row/Summary` + `ComputerFlightConfig`).
   - Uygulama: DryRun mutasyonu onaydan önce reddeder, Background foreground isteyen fiili reddedip Drive'a yönlendirir, Guide `computer_act`'i **hem ilan hem dispatch düzeyinde** gizler (`guide_mutation_withheld`); native advertise uçuş-farkında (`mcp_surface::guide_withholds_mutation`).
   - `kumo-agent`: 22 erken çıkışın tamamı SixClocks + ActionRecord yazıyor (Phase-0 "erken ret clocks yazmıyor" açığı kapandı); `fast_intent` artık `computer_act` tek adımı + `observation()` `pid/window_id` ile (eski `Missing required integer field pid` düştü); streaming retry kilidi `!any_tool_executed`; batch'te okumalar önce, mutasyonlar sonra (sonuç sırası deklarasyon sırasıyla korunur).
   - `kumo-rune`: `bot_panel/computer.rs` (936 impl) → `computer/{mod,mode,flight,browser,mcp,decision,audit}.rs` (79/79 element anahtarı bayt-eş), uçuş çipleri (Sürüş/Arka plan/Rehber/Deneme) + kapalı başlık özeti, `privacy.rs` gizlilik sheet'i + header pill (`Ekran → n hedef`), `egress_rows` tek kaynak, prefs'te `privacy_ack_version`.
   - `AGENTS.md`: "Derleme/Test Hızı" bölümü **yeniden yazıldı** — ölçüm (4 paralel ajan = 4 kez aynı grafik; sccache yerel 0 hit) + **yaz paralel / derle seri**, kapsamlı kapı (değişen + ters bağımlılık), çift derleme yasağı, proto tek dokunuş.

## Doğrulama

- Paket testleri (yazıcı raporları): proto **162**, store **79**, kumo-computer **73**, kumo-mcp **244**, kumo-agent **483**, kumo-external **195**, kumo-server **200**, kumod **97+8+6**, kumo-rune **484**.
- Kapı koşu 1: `nextest --workspace` **2303/2303 passed** (5 `#[ignore]`, 1 slow, 3 leaky), proto 162 + **drift yok**, doctest 0/16, `kumo-rune` wasm32 PASS, `kumod --bins` build PASS, `test-replay.ps1` PASS. Clippy **1 test-only lint** (`kumo-proto/src/bot.rs:1128` `needless_borrows_for_generic_args`) → düzeltildi; 11 crate aborted run yüzünden lintlenmemişti.
- Kapı koşu 2: `nextest --workspace` yine **2303/2303**; clippy 3 lint (`kumo-rune/privacy.rs:132` `manual_clamp`, `kumo-mcp/semantic_tools.rs:356` `needless_return`, `:736` `collapsible_if`) → mekanik onarım.
- **Kapı koşu 3 — `GATE: PASS`:** `cargo clippy --workspace --all-targets -- -D warnings` **exit 0, 0 tanı** (16/16 crate lintlendi; `kumo-agent`, `kumo-external`, `kumo-server`, `kumod` bu kapıda **ilk kez** lintlendi ve temiz); `cargo nextest run -p kumo-mcp -p kumo-rune` **728/728**. Gate dışı açık kalanlar: 60 sn `kumo-mcp` park-timeout testi (süre), ara sıra leaky `kumo-server` onay testi, `kumo-proto` ts-rs macro notu (lint değil).

## Dürüst eksikler / sonraki oturuma

1. **Gerçek native sürücü yok** (DXGI/WGC/UIA/SendInput): `NativeWindowsPort` fail-closed; Phase 1b ayrı iş (yeni `windows` bağımlılığı AGENTS.md "Ask first").
2. **Replay yalnız metinsiz tıklama ailesini saklar** (`type_text`/`drag`/`scroll`/`invoke_menu` yok — `ReplayStep` metin/koordinat taşımıyor). Kazanç LLM adımında; genişletme Faz 2b.
3. **Eşzamanlı araç yürütmesi yok**: batch'te okumalar önce koşar, paralel dispatch kurulmadı (`ctx` clone-safe değil) — rapor böyle diyor, iddia edilmiyor.
4. **`set_decider` tek slot**: aynı anda iki bot turunda son yazan kazanır; güvenlik ajanın canlı-config kapısına dayanıyor.
5. **`manager.set_bot_computer_flight` daemon'dan beslenmiyor** (yalnız kendi testinde çağrılıyor); native ilan filtresi `mcp_surface`'ta, ACP tarafı IPC `list_tools`'ta uçuş-farkında olduğu için işlevsel boşluk yok, manager haritası opsiyonel hızlandırma.
6. **`codex` CLI PATH'te yok** → `CodexAppServer` canlı turu hâlâ **canlı doğrulanmadı**.
7. **Canlı masaüstü kabulü kullanıcıda** (oturum kararı): aşağıdaki komutlar.

## Kullanıcı için canlı kabul reçetesi

```powershell
# 1) daemon + gerçek sürücü
target\debug\kumod.exe --host 127.0.0.1 --port 18787
# 2) 4 araç yüzeyi (native / pipe / ACP)
#    beklenen: computer_act, computer_find, computer_check, computer_say  (Guide: 3, computer_act yok)
# 3) Hesap Makinesi'nde find/act + instant "scroll down 1" (pid'li, hata yok)
# 4) Six Clocks JSONL: %LOCALAPPDATA%\Temp\opencode\...\clocks-*.jsonl satırlarında
#    flight/replay_hit/replay_miss ve tot ms
# 5) Guide canlı: 0 computer_act ilanı + overlay vurgusu; DryRun: dry_run_refused + clocks
```

## Modül bölme ölçümü

Bu dalda dokunulan 800+ impl dosyaları: `kumo-agent/computer_gate.rs` (~2000), `kumo-mcp/computer_middleware/actions.rs` (~1704), `kumo-mcp/proxy.rs` (~1000), `kumo-mcp/visibility.rs` (~1422), `kumo-mcp/manager.rs` (~1250), `kumo-server/handlers/bots.rs` (~1065), `kumo-agent/external_turn.rs` (~1008), `kumo-server/computer/ipc_server.rs` (+424 → ~900). Aktif özellik dalı → **sıcak alan ertelemesi**; dal iner inmez saf bölme adayları (`AGENTS.md` Modül Bölme Standardı).
