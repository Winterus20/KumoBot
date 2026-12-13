# 2026-12-13 — Büyük Dosya Auditi ve Bölme Standardı

## Ölçüm

- Kapsam: 408 kaynak dosyası (`.rs`/`.py`/`.ps1`/`.ts`/`.js`); vendored `.agents/` ve ts-rs çıktısı `apps/kumo-ui/src/generated/` hariç, `target/`/`.git` yok.
- **Impl satırı** = ilk `#[cfg(test)] mod ...tests` başlangıcı öncesi fiziksel satır (boş satır dahil). Test-only dosyalar (`tests.rs`, `*_tests.rs`, `tests/` altı) ayrıca sayıldı.
- Dağılım: impl 400+ → 104 dosya, **800+ → 32 dosya, 1200+ → 11 dosya**. Kökler (`lib.rs`/`main.rs`) ~300 impl satırının altında; kök sorunu yok.
- Ağaç notu: ölçüm sırasında `feat/computer-use` dalında bilgisayar işi kirli (dirty) durumdaydı; o hafta sıcak dosyalar "ertelenmiş" işaretlendi, dokunulmadı.

## Karar: şimdi toplu refactor YOK

1. Proje pre-alpha ve ağır geliştirme altında; sıcak alanlarda yarıda bölme, süren işle çakışır ve merge borcu üretir.
2. Saf bölme ayrı refactor dalı + PR ister (davranış değişmez, `pub use` facade); özellik işiyle karıştırılırsa review ve hata ayıklama zorlaşır.
3. Bunun yerine standart [AGENTS.md](../../AGENTS.md) "Modül Bölme Standardı" bölümüne yazıldı: 800+ dosyaya dokunan agent ölçüp öneri sunar, 1200+ planlı bölme sırasına girer, sıcak alan ertelenir. Boyut tek başına bölme sebebi değildir; sorumluluk kümesi / dev fonksiyon / çakışma sinyali birlikte aranır.

## Adaylar (ilk sıra, onaylı başlayınca)

| Dosya | Impl satırı | Görülen kümeler / öneri |
|---|---:|---|
| `apps/kumo-rune/src/providers.rs` | 3225 | grup/ton + kurulum işi blokları + login/vault/uninstall kurulum bölümü + detay + manuel modeller → `install_ui`, `setup`, `detail`, `manual_models` |
| `apps/kumo-rune/src/state/header.rs` | 2766 | projeksiyon/stamp önbelleği, prefs kalıcılığı, pin/özel model, effort hafızası, satır/imleç (71 metot tek `impl AppState` altında) |
| `apps/kumo-rune/src/chat.rs` | 1805 | `model_menu_overlay` tek işlevde ~695 satır; başlık-model satırları ve picker ayrı alt modlar |
| `crates/kumo-external/src/manager.rs` | 1706 | ACP oturum/önbellek, izole profil env, model listeleme/probe (ACP/Copilot/Codex), turn çalıştırma/iptal |
| `apps/kumo-rune/src/chat/timeline.rs` | 1563 | markdown render ↔ zaman çizelgesi satırları ↔ tool/thinking render |
| `crates/kumo-mcp/src/computer_registration.rs` | 1502 | sürücü çözümleme/probe ↔ kayıt kurma (bilgisayar işleri inince) |
| `crates/kumo-provider/src/install/run.rs` | 1472 | komut hazırlama (npm/PowerShell/archive) ↔ stream yürütme |
| `apps/kumo-rune/src/lib/worker.rs` | 1368 | WS istemci döngüsü, install poll, model yükleme jobları, snapshot |

### Ertelenmiş (sıcak alan — dal inince yeniden ölçülür)

- `crates/kumo-server/src/computer/session.rs` — 2604 impl; bilgisayar oturumu işi sürüyor, üzerinde kirli değişiklik var.
- `crates/kumod/src/computer_overlay.rs` — 2906 impl; `approval`/`bubble`/`lights`/`lock` alt modları zaten ayrılmaya başlamış (kirli ağaç), gömülü `http`/`win32` modları dal inince yeniden değerlendirilir.
- `crates/kumo-agent/src/computer_gate.rs` — 1312 impl (toplam 3613'ün 2301'ü test); tek sorumluluk (kapı politikası), dokunulursa reddetme metinleri/sabitleri ayrılır.

## Dokunuşta önerilecekler (800–1200 bandı, seçili)

`crates/kumo-server/src/handlers/bots.rs` (1063 impl; satır içi test bölümü 1947 satır — testi ayrı dosyaya çıkarmak en düşük riskli ilk adım, impl'de CRUD ↔ clone ensure/sweep ayrımı), `apps/kumo-rune/src/state/events.rs` (1059; `apply_client_event` ~761 satırlık tek fonksiyon), `apps/kumo-rune/src/rail.rs` (1068), `crates/kumo-mcp/src/proxy.rs` (1072), `crates/kumo-mcp/src/browser_registration/resolution.rs` (1050), `apps/kumo-rune/src/settings.rs` (1027), `apps/kumo-rune/src/state/types.rs` (1005; tip/kayıt bildirimi ağırlıklı), `crates/kumo-provider/src/auth_probe.rs` (996), `apps/kumo-rune/src/state/core.rs` (963), `crates/kumo-server/src/handlers/providers.rs` (955), `crates/kumo-agent/src/turn_loop.rs` (948), `crates/kumo-agent/src/external_turn.rs` (931), `crates/kumo-agent/src/tools/filesystem.rs` (882), `crates/kumo-external/src/acp/reverse.rs` (861), `crates/kumo-store/src/messages.rs` (844).

### İzle / istisna

- `crates/kumo-provider/src/catalog/build.rs` (1146) — bildirimsel katalog kurucu; ~845 satırlık tek işlevi dokunulursa giriş kurucularına ayrılır, acelecisi yok.
- `crates/kumo-proto/src/mcp.rs` (921) — donmuş DTO, bölme ts-rs/sözleşme riski; mantık büyümedikçe dokunma.
- `apps/kumo-rune/assets/open-bot-avatar/src/render.ts` (1015) — bağımsız asset betiği, workspace kodu değil.

### Test-only dosyalar (1500+ standardı)

`crates/kumo-agent/src/tests.rs` (4084), `apps/kumo-rune/src/chat/tests.rs` (3590), `apps/kumo-rune/src/state/tests.rs` (2701), `crates/kumo-external/src/acp/tests.rs` (2097). Konu/fake ailelerine göre bölme düşük öncelikli öneri; ortak fake'ler (`AgentTestEnv`, mock ACP betiği) ortak modda kalır.

## Önerilen sıra

1. `handlers/bots.rs` satır içi test çıkarımı (sıfır davranış riski).
2. `providers.rs` bölmesi.
3. `state/header.rs` bölmesi.

Her biri ayrı refactor dalı + PR, davranış değişmez.

## Doğrulama

Ölçüm scratch betikleriyle koşuldu; sayılar bu kayda işlendi. Bu oturumda kod değişikliği yok — belge-only teslim (standart + bu günlük + state/lessons güncellemesi); link/`git status` kontrolü ve `scripts/brain-index.ps1` tazeleme ile doğrulanır.
