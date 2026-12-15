# Computer Engine v2 — Faz 1–3 Uygulama Planı (kod haritalı, kilitli plan v2.1'e bağlı)

**Tarih:** 2026-12-15
**Durum:** `plan — kullanıcı onayı bekliyor`
**Bağlı olduğu:** [2026-12-15-computer-engine-v2-plan.md](2026-12-15-computer-engine-v2-plan.md) (kilitli v2.1), Faz 0 tamamlandı (`feat/computer-engine-v2` @ `3b5df0e` + `163d708`).

## 0. Keşif sonucu ölçülen zemin (Faz 0 sonrası)

| Alan | Bugünkü gerçek | Kanıt |
|---|---|---|
| Model görünür araç | **27** = 39 sürücü adı (17 okuma + 22 eylem) + 5 sentetik − 17 gizli | `kumo-proto/src/mcp.rs:310,363,458,499`; test `:1776`, `kumo-agent/src/mcp_surface.rs:1076` |
| Kapı | Struct yok; `execute_computer_tool_call_with_clocks` 16 parametreli serbest fonksiyon | `kumo-agent/src/computer_gate.rs:2039` |
| SixClocks | Yalnız başarılı mutasyon yolunda yazılıyor; ~15 erken çıkış clocks+action kaydı yazmıyor | `computer_gate.rs:2059…2417`, clock `:2527` |
| Audit | Kapıdan **önce** `policy.rs` yazıyor → erken retlerde audit var, clocks yok | `policy.rs:1098,1213` |
| Sürücü | cua-driver MCP stdio (`mcp --direct`), 63 araç ilan, 120 s istek | `kumo-mcp/src/computer_registration.rs:615,1084`; fixtures `cua-driver-tools-0.73.7.txt` |
| Native gözlem | **Yok**: DXGI/WGC/BitBlt/UIA/SendInput kodda yok; repo deseni elle `extern "system"` | `win_focus.rs:188`, `screens.rs:144`, `computer_overlay.rs:1896`; `windows` yalnız transitif |
| Settle | `wait_for_change` ışık poll'u (100 ms) var; eylem-sonrası uyarlanabilir settle yok | `wait_scroll.rs:196-500` |
| Tarayıcı | `browser-` klonu + Playwright MCP kurulu; **yönlendirme kararı yok**, browser'a middleware yok | `browser_registration.rs:249`, `kumo-proto/mcp.rs:92` |
| Decider | `kumo-provider/src/decisions.rs` tam yazılı, **0 çağıran**; `DeciderBackend` yok | `decisions.rs:213,250`; grep |
| Replay | Yok; şema baş sürümü **v22**, yeni tablo deseni `MIGRATIONS` dizisine ekleme | `kumo-store/src/schema/migrations.rs:17,562` |
| Uçuş | Yalnız `ComputerFlightConfig{dry_run}`; 4 mod yok | `kumo-proto/src/bot.rs:676` |
| Rune panel | `bot_panel/computer.rs` **936 impl**, test `:937`; proto'da flight bloğu yok | explorer D |
| `egress_summary` | Repoda **0 kod** | grep |

## 1. Kapsam kararları (onay maddeleri)

1. **Native sürücü (Faz 1b):** Bu oturumda **gerçek DXGI/WGC/UIA/SendInput motoru yazılmaz.** `DriverPort` trait'i (var: `kumo-computer/src/engine.rs:31`) `CuaDriverPort` adaptörüyle gerçek bağlanır; `NativeWindowsPort` derleme-zamanı feature arkasında **fail-closed stub** olur (asla sessizce "native" olduğunu iddia etmez). `LocalObserver` aktif-tur settle olarak sürücünün ışık-poll sinyali (`list_windows` revizyonu) üzerinden çalışır: sıfır yeni bağımlılık, ölçülebilir. Gerçek DXGI/WGC = ayrı iş (yeni `windows` bağımlılığı, AGENTS.md "Ask first").
2. **Canlı kabul:** daemon + cua-driver ile **motor düzeyi** canlı kanıt (pipe, `tools/list`=4, `computer_find`/`computer_act` ile Hesap Makinesi, `instant scroll` pid bağlı, SixClocks satırı). LLM sürücülü tam Native+ACP görev koşusu kimlik bilgisi gerektirir → kullanıcı koşar veya sağlar; yapılamayan kısım "canlı doğrulanmadı" diye raporlanır.
3. **Faz 4 (VisualGrounder / LiveSession):** Kapsam dışı — planın kendisi "Ayrı Onay" diyor, model harcaması gerektirir. Bu oturumda **yapılmaz**.

## 2. Hedef mimari (bu oturumda teslim)

```text
kumo-proto   ── ComputerFlightMode{Drive,Background,Guide,DryRun} + ComputerFlightConfig.mode
             ── 4 araç isim otoritesi (computer_act/find/check/say), visible=4, driver partition 39 korunur
             ── Replay/egress DTO'ları (UI'ya giden) + ts-rs yenileme
kumo-store   ── v23 action_replay_cache + replay_cache.rs (verify-before-store, predicate, TTL)
kumo-computer── flight.rs, resolve.rs (≤24, HardClass-önce), decider.rs (LocalHeuristic + GeminiDecisions),
                settle.rs (eylem-sınıfına göre uyarlanabilir), semantic.rs (4 araç step motoru + predicate +
                Unverified tekrar yasağı), replay.rs, browser_route.rs, ports.rs (CuaDriverPort + Native stub)
kumo-mcp     ── 4 sentetik araç şeması + dispatch, flight-farkında tools/list, browser- öncelikli yönlendirme
kumo-agent   ── kapı sınıflandırma (4 araç), flight kapısı (Guide/DryRun/Background), SixClocks tüm çıkışlarda,
                fast_intent scroll pid bağlama, sıralı step_done ön-kontrol, streaming any_tool_executed kilidi
kumo-external── 4 araç adının kimlik doğrulamalı pass-through'u (bare-ad tespiti yeni isimlere daraltılır)
kumo-server  ── IPC flight okuma + egress_summary uç noktası/DTO
kumo-rune    ── flight çipleri, gizlilik sheet'i (egress_summary tek kaynak), panel bölünmesi
```

## 3. Faz → paket eşlemesi (dosya sahipliği, sıfır çakışma)

**Round 0 (tek yazıcı, zorunlu sıra):** `kumo-proto` (bot.rs, mcp.rs, computer.rs, lib.rs) + `cargo test -p kumo-proto` → generated yenilenir.

**Round 1a (paralel, ayrık crate):**
- P1: `crates/kumo-computer/**` (yeni modüller + Cargo deps) — `cargo check -p kumo-computer`
- P2: `crates/kumo-store/**` (v23 migration + replay_cache + testler) — `cargo check -p kumo-store`

**Round 1b (paralel, P1 API'sine karşı):**
- P3: `crates/kumo-mcp/**` (schema, mod, manager, proxy, registration)
- P4: `crates/kumo-agent/**` (computer_gate, fast_intent, streaming, turn_loop, mcp_surface, support, policy)
- P5: `crates/kumo-external/**` (acp/permission, copilot/permission, mcp_scope)
- P6: `crates/kumo-server/**` + `crates/kumod/**` (ipc_server, handlers/computer, session, bootstrap)

**Round 2 (paralel, proto'ya bağlı, ayrık dosyalar):**
- P7: `apps/kumo-rune/**` (bot_panel/computer bölünmesi, flight çipleri, privacy.rs, root_view, chat pill, state)
- P8: `scripts/computer-use-bench.ps1` + bench replay (flight etiketleri) — P7 ile çakışmaz

**Round 3:** Verifier (kullanıcı onayıyla) → tek kapı ajanı (`clippy+nextest+doctest+build+drift+wasm32+replay`) → canlı masaüstü kanıtı → brain kaydı.

## 4. Paket şartnameleri (6 blok TSBC, kısa)

Her paket için ortak yasak: `kumo-proto`'ya dokunma (Round 0 kapandı), başka crate'in dosyasına yazma, `#[ignore]` ile test gizleme, "TODO/placeholder" bırakma, `cargo clippy/test/build` koşma (yalnız `cargo check -p <crate>`), `rustfmt` (repo temiz değil).

- **P1 kumo-computer:** flight (mod→eylem sınıfı kararı), resolve (aday üretimi HardClass/parola ÖNCE elenir, lexical+rol+sıra skoru, ≤24, tek net kazanan → decider çağrılmaz), decider (trait `Predicate/Choice/Score`, LocalHeuristic çoklu-terim+marj, GeminiDecisions `DecisionClient` sarmalı, her hata → ana modele düşüş), settle (okuma için kısa, mutasyon için ilk değişim+120ms sakin, tavan 800/1500), semantic (adım→sürücü çağrısı planı, adımlar arası predicate, ilk hatada kes, Unverified sonrası aynı token yasağı), replay (anahtar üretimi, verify-before-store sert sınıf/parola reddi, salt-okunur predicate), browser_route (hedef pencere tarayıcı + `browser-` bağlı → Playwright öncelik), ports (CuaDriverPort gerçek, Native stub fail-closed). Testler: saf fonksiyon + fake DriverPort.
- **P2 kumo-store:** `MIGRATIONS` sonuna v23 `computer_action_replay`; kolonlar (bot_id, app_id, intent_norm, tree_sig, steps_json, created_at, hits); indeks; `replay_cache.rs` CRUD (insert/lookup/touch/prune) + `StoreError::Validation`; `schema/tests.rs` tablo listesi; dört `22` assertion'ı `23`.
- **P3 kumo-mcp:** 4 şema (`computer_act(steps[])`/`find`/`check`/`say`), `augment_tools_list_response` + `rebuild_tool_index` + `list_tool_defs` 4'e, driver adları model dışı, proxy filtre aynı proto predicate'i, flight-farkında filtre (`Guide` → `computer_act` yok), browser- varken `find/act` yönlendirme notu, middleware dispatch 4 araca.
- **P4 kumo-agent:** `is_mutation_tool`/fresh-read/form-write sınıfları 4 ada göre; flight kapısı (Guide çağrılırsa ret, Background'da foreground gerektiren adım ret, DryRun mevcut); SixClocks + ActionRecord tüm erken çıkışlarda; fast_intent scroll `pid/window_id` (observation'dan); `step_done` sıralı ön-kontrol (yalnız decider kullanılabilirse, ≤200 ms, eşik altı → normal planner); streaming `any_tool_executed` retry kilidi + salt-okunur batch paralel (sıra korunur).
- **P5 kumo-external:** bare-ad tespiti 4 isim + mevcut sürücü adları; çift onay/audit üretmediğini koru; Guide'da `computer_act` ret.
- **P6 kumo-server/kumod:** IPC `list_tools` flight-farkında; `call_tool` 4 araç + flight; `GET /bots/{id}/computer/egress` (egress_summary DTO); overlay `computer_say` balonu; bootstrap değişmez.
- **P7 kumo-rune:** `computer.rs` → `computer/{mod,mode,flight,browser,mcp,decision,audit}.rs` (element anahtarları bayt-eş); flight çipleri + kapalı başlık özeti; `privacy.rs` sheet + header pill; önce 3 skill (`frontend-design`, `ui-ux-pro-max`, `web-design-guidelines`) yüklenir; `--tree` + geniş/dar PNG + `measure.py` kapısı.
- **P8 scripts:** bench flight etiketleri + replay script uyumu.

## 5. Faz kabul kapıları

- **Faz 1:** `tools/list` = **4** (native + named-pipe + ACP yolu), `computer_find`/`computer_act` ile Hesap Makinesi canlı; çift UIA yürüyüşü 1 (read-cost sayacı), settle süresi ölçülü.
- **Faz 2:** Replay hit → 0 LLM adımı + ölçülmüş hız; Decider A/B `decider_hits > 0`, yanlış tıklama 0, prefill tasarrufu; pre-check eşiği.
- **Faz 3:** 4 mod canlı (Guide: 0 `computer_act` ilanı + `computer_say` vurgusu), Rune dar/geniş `--tree` PASS, egress pill canlı, final Six Clocks.
