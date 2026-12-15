# TipTour (macOS) ↔ KumoBot bilgisayar katmanı karşılaştırması

**Tarih:** 2026-12-15 · **Durum:** kanıta dayalı, kodsuz öneri
**Karşılaştırılan:** `milind-soni/tiptour-macos` (main, contract sürümü `2026-09-19`) ↔ KumoBot (`cua-driver 0.73.7`)

## 0. Yöntem ve sınırlar

- Klon yok; TipTour dosyaları `raw.githubusercontent.com` + GitHub trees API ile tek tek okundu, KumoBot tarafı yerel kaynaktan.
- **Okunan TipTour dosyaları:** README.md, docs/tiptour-agent-contract.md, docs/source-layout.md, LICENSE, TipTour/CUA-LICENSE.txt, Core/TipTourAgentContract.swift, Workflow/WorkflowPlan.swift, Workflow/WorkflowRunner.swift, Workflow/ElementResolver.swift, Perception/LocalPerceptionTargetCache.swift, Perception/LocalTargetContinuity.swift, Harnesses/TipTourHarnessServer.swift, Utilities/TipTourDefaults.swift, Skills/blender/SKILL.md.
- **Okunmayan (bilinçli):** Core/TipTourEngine.swift (124 KB), App/CompanionManager.swift (105 KB), UI/OverlayWindow.swift (75 KB), Actions/ActionExecutor.swift (35 KB) → §6.
- **Canlı koşum yok.** Hiçbir iddia "çalıştırıldı" değil.

## 1. Lisans uyumu

| Dosya | Lisans | Sonuç |
|---|---|---|
| `LICENSE` | MIT — Milind Soni 2026 + "Portions Copyright (c) 2025 Farza (Clicky, upstream fork)" | Desen almak serbest; kod kopyalanırsa MIT metni + telif satırı korunur |
| `TipTour/CUA-LICENSE.txt` | MIT (Cua AI 2025) + üçüncü taraf tablosu (trope-cua, Interface-Agent, yabai, QuickJS-ng, rquickjs, T3 Code; Inter OFL; Wayland BSD-3/LGPL-2.1; uniffi/option-ext MPL-2.0) | Sürücü tarafı da MIT; bizim sürücümüz bağımsız pin (0.73.7) |

**Bağlayıcı kural:** Öneriler desen düzeyindedir; hiçbir Swift/Rust satırı ve hiçbir SKILL.md metni birebir taşınmaz. Skill metni yazılacaksa sıfırdan yazılır.

## 2. Karşılaştırma tablosu

| # | Konu | TipTour | KumoBot | Karar | Gerekçe |
|---|---|---|---|---|---|
| 1 | Tur başına tek eylem | Sözleşme "One action per request" (`docs/tiptour-agent-contract.md`, `TipTourAgentContract.swift` rules[0]); `/v1/workflow-plan` "exactly one step"; runner çok adımlı planı kırpar (`WorkflowRunner.swift:214`) | Tek `call_tool` = tek kapılı eylem; `batch_actions` 20 adım / 25 genişletilmiş, adım arası ucuz predicate (`schema.rs:290`, `actions.rs:1198-1375`); hedef-düzeyi ajan aracı `schema.rs:444` | **ALMA** | Tur = model turu; tek-eylem zorunluluğu gecikmeyi 2-3 katına çıkarır. Batch'in predicate'i sözleşmenin niyetini (bayat resimde devam etme) koruyor (`actions.rs:1369-1375`) |
| 2 | `trace_id` sürekliliği | Plan başına tek `traceID`, her istekte; `/v1/action-history` bununla süzülür | `turn_id` (`events.rs:28-65`, `api.rs:92`, `computer_audit.rs:66`), `action_id` = tool-call id (`computer.rs:191-193`); tur-üstü görev kimliği yok | **KISMİ / ERTELE** | Tur-üstü kimlik store kolonu + göç ister; değer/risk ilk 3'ün gerisinde |
| 3 | Exact ID tutmazsa yakın etikete düşme | Sözleşmede kural var, kodda uygulanmıyor: `WorkflowRunner.swift:705` nil → AX/etiket hattı (`ElementResolver.swift:9-17` 5 kademe) | **Var ve katı:** bayat/bilinmeyen hedef tokenı → ret + "önce oku" (`computer_gate.rs:69-71`); yeniden kimliklendirmede çoklu aday → `Ambiguous` (`wait_scroll.rs:820-865`) | **ALMA (bizde var)** | Onların kuralı çağıran ajana talimat; bizde sunucu tarafında zorunlu |
| 4 | Target cache | 60 sn TTL, `targetID = source:label:x1:y1:x2:y2`, `mark = index+1`, `cacheAgeMs` görünür; IoU ≥ 0.6 süreklilik | Anlık görüntü: `element_token`, `element_index`, role, label (`visibility.rs:82-139`); tazelik `ui_tree_revision` (`kumo-security/computer_control.rs:33-45`) | **ALMA (kısmi, düşük)** | Bizde token + revision tazelik taşıyor; "yaş" ancak yeniden-nişan UX'i için |
| 5 | Action history | `GET /v1/action-history` (bellek içi, `trace_id` filtreli) | Kalıcı `computer_audit` (`computer_audit.rs:64-108`) + `GET /api/bots/{id}/computer-audit` (`handlers/computer.rs:142`), `/api/computer-audit` (:176) | **ALMA (bizde daha iyi)** | Kalıcı + bot kapsamlı; ek değeri yalnız çözümleme-kaynağı telemetrisi |
| 6 | İşaret etme (guide) modu | Auto-click kapalı → `ClickDetector.arm`, imleç uçar, kullanıcı tıklar; tıklamasız tipler `pause(.actionRequiresAutopilot)` (`WorkflowRunner.swift:66-73`, `:933`) | **Yok.** Overlay = ışıklar + imleç sprite + bubble + onay + kilit; `move_cursor` izinli, mutasyon sayılmıyor (`mcp.rs:344`, `mod.rs:169-175`) | **AL ★** | Tek yeni kullanıcı yeteneği; `flight` bunun için ayrılmış (`bot.rs:673-675`) |
| 7 | Auto-click ↔ `flight` | İki bağımsız anahtar, ikisi de varsayılan **açık** (`TipTourDefaults.swift:26-56`) | `mode` (`bot.rs:506`) · `permission_level` (`:514-568`) · `flight.dry_run` (`:661-692`) | **AL (dar)** | Eksik tek durum "işaret edebilir, mutasyon yapamaz"; varsayılan-açık auto-click alınmaz (`bot.rs:554-565`) |
| 8 | Sürücü sürüm pinleme | `cua-driver 0.76.3`; build fazı kaynağı doğrulayıp **statik link**; daemon yok | `PINNED_CUA_DRIVER_VERSION = "0.73.7"`, aralık `0.73.7 ≤ v < 0.74.0`, izole kurulum, Authenticode + SHA256SUMS, **ayrı daemon** (`computer_registration.rs:89,110,142,554-562`) | **ALMA (bizimki katı)** | Farklı dağıtım modeli; Windows'ta statik link seçenek değil |
| 9 | Markdown skills | `TipTour/Skills/<app>/SKILL.md` + `MarkdownAppSkill.swift`; `tiptour-runtime-hints` JSON | **Yok** (repoda `SKILL.md`/skills yüzeyi aramasında sıfır eşleşme) | **AL ★** | Canvas/no-AX uygulamalarda yanlış hedefe tıklama sınıfını kapatır; proto değişmez |
| 10 | Gizlilik anahtarları | CUA açık, Autopilot açık, **Remote Screenshots açık**, Accurate Grounding kapalı; kapalıyken bile "app names, AX labels, selected text, focus context and tool results can still be shared" | `visual_input` opt-in (`bot.rs:643`), adım başına görüntü yok (`:640-642`), profil izole/gerçek + audit `profile_kind`, `{{secret:...}}`, `<untrusted_content>` (`untrusted.rs:75-88`) | **ALMA (bizimki iyi)** | Görüntü varsayılan-açık bizim çizgimizi bozar |
| 11 | Harness güvenliği | `127.0.0.1:19474`, **auth yok** (yalnız CORS `127.0.0.1`); eylem için CUA+Autopilot şart | Okumalar onaysız, mutasyonlar onay modu + sert sınıf + `risk` + audit | **ALMA** | Makinedeki her süreç sürücüyü sürebilir; kopyalamak kapı hiyerarşimizi anlamsız kılar |
| 12 | Post-action doğrulama | Tıklama öncesi/sonrası AX parmak izi (≤120 düğüm, 0.15 sn); değişmediyse duraklat (`WorkflowRunner.swift:1389-1455`) | `ui_tree_revision`/kare parmak izi → `Confirmed`/`ObservedChanged`/`Unverified`; "no visible change (revision unchanged)" + "Do not repeat this action blindly" (`computer_gate.rs:2514-2601`) | **AL (dar)** | Pause bizde doğru değil; eksik olan **değişmeyen sonuçtan sonra aynı hedefe tekrar** yasağı → §4/C |

## 3. Konu bazlı kanıt notları

**3.1** TipTour'un tek-eylem kuralı üç yerde (rules[0], canonicalLoop[7], `WorkflowRunner.swift:214` kırpma). Bizim `batch_actions` aynı endişeyi adım-arası predicate + `aborted_at_step` ile karşılıyor; sert tavanlar (`MAX_BATCH_STEPS`, `MAX_BATCH_EXPANDED_ACTIONS`, `actions.rs:1248-1301`) "çalıştırmadan söyle" ilkesini uyguluyor.

**3.2 (en keskin)** TipTour sözleşmesi "A failed exact ID must not fall back to an arbitrary nearby label" diyor; `WorkflowRunner.swift:705`'te tam-ID nil dönünce `ElementResolver.resolve` etiket hattına devam ediyor. Bizde kapıda **ret** var (`computer_gate.rs:69-71`); yeniden kimliklendirme `Ambiguous` (`wait_scroll.rs:848-864`). Davranış değiştirilmemeli, regresyon testiyle kilitlenmeli.

**3.3** İki kimlik modeli karıştırılmamalı: onlarınki konuma bağlı (`targetID` içinde dikdörtgen + 60 sn TTL + IoU 0.6), bizimki ağaç-anı (`element_token` + `ui_tree_revision`).

**3.4** Guide modunun parçaları hazır: `move_cursor` (mcp.rs:344, mod.rs:169-175), imleç sprite/balon (`computer_overlay/*.rs`), `flight` yorumu (`bot.rs:673-675`).

**3.5** Eksenler: yüzey (`mode`) / sorulsun mu (`permission_level`) / hiç mutasyon olmasın (`flight.dry_run`). Eksik ara durum: "işaret et, mutasyon yok".

**3.6** `blender/SKILL.md`: frontmatter + tek-eylem kuralları + runtime hints JSON. Bizde yüzey yok; AGENTS.md Prompt Cache Integrity gereği `<system-update>` kuyruğuna girmeli (`computer_status.rs:48`).

**3.7** Onların harness'ında auth yok + auto-click varsayılan açık → yerel her süreç masaüstünü sürebilir. Bizim kapı hiyerarşisi bu sınıfı kapatıyor.

## 4. Alınacak 3 madde (yer, sıra, risk)

### A ★ `guide` ("işaret et, sen tıkla") ekseni

| Adım | Dosya:satır | İş |
|---|---|---|
| 1 | `crates/kumo-proto/src/bot.rs:676-692` | `ComputerFlightConfig`'e `pub guide: bool` (serde default). Eski satırlar `flight: None` → byte-identical, göç yok |
| 2 | `crates/kumo-agent/src/computer_gate.rs:44-58` | `GUIDE_REFUSAL`: guide açıkken mutasyon araçları **onay yolundan önce** ret (dry-run'ın komşusu) |
| 3 | `crates/kumo-mcp/src/computer_middleware/mod.rs:157-175` | Guide'da batch'e yalnız `move_cursor`/okuma adımları girer |
| 4 | `crates/kumo-agent/src/computer_status.rs:48` | `<system-update type="computer">` bloğuna `flight=guide` + "kullanıcı tıklayacak; yalnız işaret edebilirsin" (**zorunlu**, yoksa model ret döngüsüne girer) |
| 5 | `crates/kumod/src/computer_overlay/sprite.rs` + `bubble.rs` | Hedef dikdörtgenine kilitlenen işaret çizimi |
| 6 | `apps/kumo-rune/src/bot_panel/sections.rs:368` + `computer_labels.rs:38-75` | TR anahtar ("İşaret et, ben tıklarım") |

**Sıra:** 1 → 2 (+test) → 4 → 3 → 5 → 6.
**Riskler:** (a) model tıklamaya çalışıp ret döngüsü; (b) audit semantiği — guide'da `asked_approved` üretilmemeli; (c) `move_cursor` hedef dikdörtgeni canlı doğrulanmadı; (d) proto donmuş → generated drift.

### B ★ Markdown uygulama rehberi (skills)

| Adım | Dosya:satır | İş |
|---|---|---|
| 1 | yeni `crates/kumo-agent/src/computer_guide.rs` | `app_name` + `app_kind` eşleşmesi; ≤ ~1200 karakter; eşleşme yoksa boş |
| 2 | `crates/kumo-agent/src/computer_status.rs:48` | `<system-update type="computer">` sonuna `skill=<ad>` + sınırlı gövde |
| 3 | içerik | Sıfırdan 1 rehber (Canvas/no-AX uygulama: tek eylem, menü sonrası tazeleme) |
| 4 | `crates/kumo-mcp/src/computer_middleware/schema.rs:59` | `MULTI_STEP_HINT`'e "aktif rehber varsa onun sırası öncelikli" |

**Riskler:** prompt şişmesi; rehber metni kapı davranışını değiştirmemeli (metin veri, kural değil); yanlış eşleşme.

### C ★ `Unverified` sonrası aynı hedefe tekrar yasağı

| Adım | Dosya:satır | İş |
|---|---|---|
| 1 | `crates/kumo-agent/src/computer_gate.rs:2514-2601` | `Unverified` + "no visible change (revision unchanged)" ise son eylem hedef tokenını kaydet |
| 2 | `crates/kumo-agent/src/computer_gate.rs:41-58` | Aynı `element_token` ile yeni mutasyon → taze okuma iste |
| 3 | `crates/kumo-mcp/src/computer_middleware/schema.rs:303` | `batch_actions` notu: taze-okuma zorunluluğu batch'in ilk adımını da kapsar |

**Riskler:** yanlış pozitif (meşru ikinci tıklama/`double_click` → muafiyet listesi); yalnız *revision değişmedi* gerekçesi tetiklemeli; durum `note_action` tarafında tutulmalı.

## 5. Alınmayacaklar (gerekçeli)

| Alınmayan | Neden |
|---|---|
| Tur başına tek eylem **zorunluluğu** + plan kırpma | Sesli arayüz varsayımı; bizde batch + predicate aynı güvenliği daha az gecikmeyle veriyor (ADR 0007 ile çelişmez: tek eylem kuralı *ekran kapısı* düzeyinde, batch içi de kapıdan geçer) |
| macOS AX/CoreML algılama yığını | Platforma özgü; Windows'ta `uia`/DXGI sürücü içinde |
| Blender'a özel dallanmalar | Uygulama adına gömülü `if` büyüyor; §4/B ile veri olarak çözülür |
| Gerçek zamanlı ses modeli | Ürün ekseni farklı |
| Uzak ekran görüntüsü varsayılanı | Gizlilik çizgimizi bozar |
| Auto-click varsayılan açık | Kullanıcı "Açık mod" kararı bilinçli ve denetimli |
| Kimlik doğrulamasız yerel harness | §3.7 |
| `targetID` konum kimliği + 60 sn TTL | `element_token` + `ui_tree_revision` daha katı |
| Statik link sürücü (daemon'suz) | Süreç izolasyonu kasıtlı |
| `/v1/tasks` deterministik mini-dizi ucu | `batch_actions` üst kümesi |

## 6. Doğrulanamayanlar

- `Core/TipTourEngine.swift` (124 KB) okunmadı → `/v1/tasks` içi, `groundTarget` iç mantığı doğrulanmadı.
- `ActionExecutor.swift` okunmadı → auto-click'in gerçek tıklama yolu doğrulanmadı.
- CoreML detector doğruluğu ölçülmedi; yalnız varlığı doğrulandı.
- `postClickStateUnchanged` duraklatması gerçek cihazda koşulmadı.
- `cua-driver 0.76.3` Windows davranışı ölçülmedi (bizim pin 0.73.7, 63 araç fixture'ı).
- Swift `String.hashValue` süreç başına tohumlanır → onların parmak izi yalnız süreç içi anlamlı.

## 7. Kaynaklar

**TipTour (GitHub `main`):** README.md · docs/tiptour-agent-contract.md · docs/source-layout.md · LICENSE · TipTour/CUA-LICENSE.txt · Core/TipTourAgentContract.swift · Workflow/WorkflowPlan.swift · Workflow/WorkflowRunner.swift · Workflow/ElementResolver.swift · Perception/LocalPerceptionTargetCache.swift · Perception/LocalTargetContinuity.swift · Harnesses/TipTourHarnessServer.swift · Utilities/TipTourDefaults.swift · Skills/blender/SKILL.md

**KumoBot:** `crates/kumo-proto/src/{bot,computer,mcp}.rs` · `crates/kumo-mcp/src/computer_middleware/{schema,actions,mod,wait_scroll,visibility}.rs` · `crates/kumo-mcp/src/computer_registration.rs` · `crates/kumo-agent/src/{computer_gate,computer_status,untrusted,decision_drive}.rs` · `crates/kumo-security/src/computer_control.rs` · `crates/kumo-store/src/computer_audit.rs` · `crates/kumo-server/src/{handlers/computer.rs,computer/session.rs}` · `crates/kumod/src/computer_overlay/{lights,sprite,bubble,approval,lock}.rs` · `apps/kumo-rune/src/{bot_panel/sections.rs,computer_labels.rs}` · `brain/lessons.md:57` · `brain/research/2026-12-12-computer-use-faz-c-kontrat.md`
