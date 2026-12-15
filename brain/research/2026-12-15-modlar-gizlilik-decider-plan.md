# Modlar, gizlilik beyanı ve değiştirilebilir karar arka ucu - tasarım notu

Tarih: 2026-12-15 · Freefall'da olup bizde olmayan üç özellik (C/D/E). **Kod yazılmadı**; yalnız yerleşim (dosya:satır), DTO etkisi, risk, test planı, ilk adım.
Zemin dosyaları: `brain/research/2026-12-15-freefall-mimarisi.md`, `crates/kumo-proto/src/bot.rs`, `crates/kumo-proto/src/mcp.rs`, `crates/kumo-agent/src/computer_gate.rs`, `crates/kumo-agent/src/tool_exec.rs`, `crates/kumo-agent/src/decision_drive.rs`, `crates/kumo-agent/src/decision_shadow.rs`, `crates/kumo-provider/src/decisions.rs`, `crates/kumod/src/computer_overlay.rs`, `crates/kumo-server/src/handlers/computer.rs`, `apps/kumo-rune/src/**`.
**Uyarı:** bu turda kumod A/B ölçümü koşuyor; daemon'a dokunulmadı, hiçbir canlı doğrulama yapılmadı. Canlı adımlar "sonra" etiketiyle duruyor.

---

## 1. Özellik C - Dry-run / Guide

### 1.1 Bugünkü zemin (kanıt)
- Eylem/mutasyon ile okuma zaten ayrı: `is_mutation_tool` (computer_gate.rs:838) ve allowlist'in `// Reading.` bölümü (kumo-proto/src/mcp.rs:310-311).
- Eylemden **önce** ret veren bir kapı var: `computer_driver_preflight_denial` (computer_gate.rs:1728-1756). Çağrı yeri onaydan önce: tool_exec.rs:408-431 ("the user is never prompted for a call that cannot run") ve defense-in-depth tekrarı computer_gate.rs:2029-2033. Yani "kullanıcıya sormadan eylemi kes" davranışı bugün de var.
- Karar katmanı mutasyonu kendi başına yapar (`click` -> `execute_single_tool_with_goal`, decision_drive.rs:118-122); dry-run açıkken bu kol da kapanmalı.
- Overlay üç küçük no-activate pencere (pill, ×, onay kartı) + tıklama geçirgen narration baloncuğu çiziyor; modül başlığı "pencereler yalnız kendi yuvarlatılmış bölgesi kadar" diyor (computer_overlay.rs:1-33). Narration boyaması yalnız yuvarlatılmış panel + sarılmış metin (:3202-3216). **Ok/daire çizimi yok.**
- Bugün "dry-run" kavramı repoda yok (yalnız `install.rs` dry-run planı, alakasız).

### 1.2 Temsil kararı: `ComputerMode` varyantı DEĞİL
Dry-run "hangi yüzey" değil "eylem yapılsın mı" sorusudur. `ComputerMode` (bot.rs:506-512) yüzeyi anlatır; varyant eklemek `computer_surface_is_on`'un pozitif exhaustive match'ini kırar (mcp.rs:74-85, yorumu: "a future ComputerMode variant must fail") ve mod × dry-run matrisi doğurur. Permission seviyesi de değil: `AskAll` sorar-sonra yapar (bot.rs:544-569).
Doğru yer: ayrı eksen, yani "uçuş planı", `ComputerConfig` üstünde opsiyonel alt yapı olarak, `decision: Option<ComputerDecisionConfig>` deseninin aynısı (bot.rs:659-660, 663-720):

`flight: Option<ComputerFlightConfig>` (`dry_run: bool`, ileride `guide: bool`)

Neden alt yapı: (a) ileride `guide` eklenince literal kırılması bu küçük yapının birkaç sitine sınırlanır, (b) alan yoksa eski davranış birebir (serde default + `None`).

### 1.3 Nereye girecek
1. `crates/kumo-proto/src/bot.rs:620-661` -> `ComputerConfig.flight` + `ComputerFlightConfig` (Default + `is_dry_run()`).
2. `crates/kumo-agent/src/computer_gate.rs:1737-1756` yanına **yeni** `computer_flight_denial(flight, raw_tool)`: `dry_run && is_mutation_tool(raw_tool)` ise model-görünür metin döner ("dry-run açık: bu araç çalıştırılmadı; planı yaz ve dur"). Mevcut `computer_driver_preflight_denial` imzası değişmez (tek sorumluluk, mevcut çağrılar dokunulmaz).
3. Çağrı yerleri: `crates/kumo-agent/src/tool_exec.rs:423-431` (onaydan ÖNCE, kullanıcı hiç sorulmaz) ve `crates/kumo-agent/src/computer_gate.rs:2029-2033` (defense in depth).
4. `crates/kumo-agent/src/decision_drive.rs:417-420` (uygulanabilirlik) ve `:709-725` (`decision_drive()` dry-run'da `None`): aksi halde karar kolu okur, tıklamayı gate reddeder, tur boşa döner ve `errors` sayacı şişer (:146-157).
5. UI: `apps/kumo-rune/src/bot_panel/computer.rs:129-159` (Mod satırının altı) + `apps/kumo-rune/src/computer_labels.rs:24` yanına etiketler; DESIGN.md:91 kuralı ("izin/mod gibi kritik bilgi kapalı başlıkta da görünür") gereği kapalı başlık özetine "plan only" eklenir.
6. Sohbet kartı: `apps/kumo-rune/src/chat/computer_card.rs:165-167` kv satırlarına "Eylem: yalnız plan", böylece kullanıcı botu "bozuk" sanmaz.

### 1.4 Guide: "anlatır" bedava, "işaret eder" pahalı
- Anlatma hâli: dry-run + modelin hedefi adıyla söylemesi. Overlay'in narration baloncuğu zaten asistan metnini gösteriyor (kaynak: `kumo-server/src/computer/session.rs:958-1012` -> `handlers/computer.rs:611-632` -> `computer_overlay.rs:2846-2882`). **Guide-1 = dry-run + prompt yönlendirmesi + mevcut baloncuk**: yeni ağ çıkışı, yeni DTO yok.
- İşaret etme (ok/daire): tam ekran tıklama-geçirgen katman + hedef dikdörtgeni gerekir. Dikdörtgeni taşımak proto değişikliği değil (overlay-state yanıtı sunucu-yerel `OverlayStateResponse`, handlers/computer.rs:627-632) ama çizim elle GDI overlay'de (computer_overlay.rs:3027, 3202, 3354) büyük iş. Ucuz alternatif (uygulama içi, `chat/computer_card.rs` çerçevesi üstüne Rune'da halka) bile element rect'i ister; rect `ComputerSessionDto`'da yok (kumo-proto/src/computer.rs:247-312).
- **Gerçekçi minimum: Guide yok, dry-run + "planı yaz" var.** İşaret etme ayrı ve sonraki dilim.

### 1.5 DTO / frozen sözleşme
`kumo-proto` değişir (additive + serde default). Kural: `cargo test -p kumo-proto` + `apps/kumo-ui/src/generated/ComputerConfig.ts` (+ yeni `ComputerFlightConfig.ts`) yenilenir.
Gerçek maliyet Rust literal'leri: `rg -c "ComputerConfig {"` -> 24 dosyada ~78 site (çoğu test). Tel formatı kırılmaz (`{}` -> hepsi default), ama derleme kırılır ve mekanik düzeltme gerekir.
Alternatif (DTO'suz): `KUMO_COMPUTER_DRY_RUN` env bayrağı. Ölçüm/spike için bedava, ama kullanıcıya dönük per-bot özellik değil ve UI'den açılamaz. Öneri: spike'ta env, kalıcı özellikte DTO.

### 1.6 Riskler
- **Yarım dry-run:** yalnız `click`/`type` kesip shell/`run_script` sınıfını kaçırmak. Tek kaynak `is_mutation_tool` olmalı; sert sınıf (`policy.rs:395` `hard_class_for_element_name`) ayrı katman olarak aynen kalır.
- **Sessiz no-op:** model reddi görmezse aynı çağrıyı tekrarlar. Ret metni net + timeline'da görünür olmalı. Ret, "failing result" sayıldığı için non-progress breaker'ı (turn_loop.rs:486-497) çevirebilir; dry-run'da turun kısa bitmesi doğru davranış, eşiği özel ayarlamaya gerek yok.
- **Karar kolu açık kalırsa** her turda boşa okuma + hata sayacı (decision_drive.rs:146-157).
- **Audit boşluğu:** dry-run reddi onay/audit yoluna girmeden döner; `computer-action-audit`'te satır olmaz, kayıt sohbette kalır. Bilinçli (eylem yok).

### 1.7 Test planı
- proto (`bot.rs` test modülü, mevcut `decision`/`appearance` deseni bot.rs:845-900): `flight` yok -> default; `{}` parse -> `flight: None`; `{"dry_run":true}` -> dry-run.
- gate (`computer_gate.rs` mevcut test aileleri 3071/3136/3214): dry-run'da okuma geçer, `click` reddeder, onay istenmez, metin model-görünür.
- decision (`decision_drive.rs:1124-1130` config üreticisi): dry-run'da `decision_drive()` -> `None`.
- UI: `apps/kumo-rune/src/state/bot_edit.rs:628-652` `non_default_cfg()` "ride along untouched" testine `flight: Some(..)` ekle; `state/computer.rs` draft/commit testi.
- Canlı (ölçüm turundan **sonra**, sahip kararıyla): dry-run bot + "Chrome'u aç" -> sohbette plan, `GET /api/computer-audit` boş, sürücü çağrısı yok; tersi: dry-run kapat -> aynı istek tıklar.

### 1.8 İlk adım
`computer_gate.rs`'e `computer_flight_denial` + `tool_exec.rs:423` çağrısı + proto `flight` alanı (tek dilim, UI'siz).

### 1.9 Değer hükmü
**Değerli ama "gerekli" değil.** Onay kapısı + audit + Devral zaten var; dry-run'ın gerçek faydası "eylemi izlemeden planı gör" (yeni kullanıcı, riskli senaryo). Guide'ın işaret etmesi pahalı, ürün değeri düşük -> **sonra**.

---

## 2. Özellik D - "Ne çıkıyor bu bilgisayardan" gizlilik beyanı

### 2.1 Bugün ne çıkıyor (kanıtlı envanter)
| Çıkış | Kod kanıtı | Ne zaman |
|---|---|---|
| Konuşma + system prompt (+ `<system-update>` ile sağlayıcı/fiyat) | provider çağrısı (`stream_chat`, kumo-provider/src/types.rs:283) | her tur |
| Pencere metni (UIA öğe adları, sayfa metni) | okuma araçlarının sonucu (mcp.rs:310-311 `// Reading.`) | computer mode açıkken her okumada |
| Ekran görüntüsü (görsel blok) | `VisualPolicy::allows` (computer_gate.rs:1758-1772) | yalnız `visual_input` açık **ve** vision `Some(true)` |
| Pencere metni parçası (`Observation excerpt`) | decisions gövdesi (kumo-provider/src/decisions.rs:20-32) | yalnız karar katmanı açıkken, **Google**'a |
| Vault anahtarı | header'da o sağlayıcıya; anahtar DTO/log/audit'e girmez (bot.rs:680-684) | her provider çağrısı |

Kullanıcıya dönük bugünkü tek satırlar: `DECISION_SCOPE_NOTE`, `DECISION_KEY_STORAGE_NOTE` (computer_labels.rs:150, 206). Kendi dokümanımız da aynı gerçeği yazmış: "Karar çağrısı zorunlu olarak pencere metnini dışarı çıkarır" (brain/research/2026-12-14-karar-katmani-oruntuleri.md:126).

### 2.2 Karar: **tek seferlik onay + bölümde özet** (ikisi birlikte, üçüncüsü header'da canlı etiket)
- Tek seferlik sheet (ilk açılış): "ne çıkar / ne çıkmaz / nerede kapatılır" + rıza. Rıza tiyatro olmasın: metin gerçek anahtarları işaret eder (`visual_input`, karar katmanı, mod) ve kapatma yerine tek tıkla gider.
- Bölümde özet: Bilgisayar bölümünün başında canlı satır, örn. "Bu bot: ekran metni -> model; görüntü: kapalı; karar: Gemini|kapalı".
- Header göstergesi (Freefall menü çubuğunun karşılığı): model pill'inin yanında üçüncü pill `Ekran -> hedef`; `chat.rs:174` (`fn header`), model pill `:244-312`, konteyner `:409`. Yalnız mode Computer/Vm iken görünür. Karar katmanı açıkken hedef **Gemini** (bot sağlayıcısı değil); aynı kare iki yere gidiyorsa iki ad yazılır: "Ekran -> Gemini · bot sağlayıcı".

### 2.3 Kalıcı bayrak: proto DEĞİL, `rune-prefs.json`
- Rune yerel tercih dosyası tutuyor: yazıcı `rune_prefs_value` (state/core.rs:82-132), okuyucu `parse_rune_prefs` (:137-186), yükleme `ensure_rune_prefs_loaded` (:706-740), yazma `persist_rune_prefs` (:745-766). Dosyada `version:1` var.
- Öneri: `privacy_ack_version: u32` (0 = gösterilmedi). Metin değişince sürüm artar, sheet bir kez daha çıkar. **Proto değişmez**; tek kullanıcı Windows'ta doğru yer (kurulum başına bir kez).
- Sheet mount: `apps/kumo-rune/src/lib/root_view.rs:131-178` desenine bir koşul daha (`if s.privacy_sheet_open { root.child(privacy::sheet(...)) }`), yeni modül `apps/kumo-rune/src/privacy.rs`; açılış koşulu `ensure_rune_prefs_loaded` sonrası `privacy_ack_version == 0`.
- Bölümde özet: `bot_panel/computer.rs:363-371` çağrı sırasına `privacy_section` (decision_section'ın yanına); metin `computer_labels.rs`.
- **Sınır:** UI onayı güvenlik sınırı değil (API'den `visual_input:true` yazan onayı atlar). Gerçek sınır `visual_input` (default false) ve `decision.enabled` (default false). Beyan bunu açıkça yazar.

### 2.4 DTO / frozen
**Değişmiyor.** Sunucuya da taşımak (proto alanı) churn + ikinci doğruluk kaynağı getirir; eklemeyin.

### 2.5 Riskler
- **Bayat metin** (en büyük): elle yazılan beyan kod değişince yalan olur. Azaltma: tek kaynak `computer_labels::egress_summary(bot) -> [(ad, hedef, açık/kapalı)]`; sheet, bölüm ve pill **aynı** fonksiyonu okur; test `visual_input=true` -> "görüntü açık" içerir.
- **Karar katmanı, bot sağlayıcısından farklı olabilir** -> pill iki hedef yazmalı (2.2).
- **Tünel senaryosu:** kumod loopback'te; kullanıcı Cloudflare tüneli kurmuşsa dışarı açılır (brain/archive/state-history-2026-12.md:157). Beyan "daemon 127.0.0.1" der; tünel sorumluluğu kullanıcıda.
- Sır yasağı: sheet/bölüm metninde anahtar değeri veya anahtar adı geçmez (mevcut kural).

### 2.6 Test planı
- `state/core.rs` test ailesi (:995-1063): sürüm yaz/oku; bozuk alan -> 0; eski dosya (alan yok) -> 0 (sheet bir kez daha, kabul).
- `apps/kumo-rune/src/chat/tests.rs` (başlık testleri): pill mode Off'ta yok; Computer + `visual_input` true'da doğru metin; karar açıkken hedef Gemini.
- `apps/kumo-rune/src/computer_labels.rs` (:648-744 "benzersiz etiket" ailesi): egress satırları çelişkisiz, tek fonksiyondan.
- Canlı (sahip): `rune-prefs.json` sil -> ilk açılışta sheet; onay -> dosyada sürüm; ikinci açılışta yok; karar katmanını aç -> pill hedefi değişir.

### 2.7 İlk adım
`computer_labels::egress_summary` + `state/core.rs` `privacy_ack_version`. İkisi ağsız, DTO'suz.

### 2.8 Değer hükmü
**En yüksek değer/emek oranı, ilk sırada.** Etik/yasal minimum, proto maliyeti sıfır, bugünkü "sessiz çıkış"ı görünür kılar.

---

## 3. Özellik E - Değiştirilebilir karar arka ucu

### 3.1 Bugünkü zemin
- Soyutlama **yarı kurulu**: `ShadowDecider { client: Option<DecisionClient> }` (decision_shadow.rs:153-177) iki kollu; `None` sezgisel, `Some` Decisions API. `ShadowAdapter::{Decisions, Heuristic}` zaten var (:93-97), `Debug` adapter'ı client varlığından türetiyor (:353).
- Sezgisel kol çalışır: goal/etiket token kesişimi, skor = eşleşen etiket terimi / etiket terimleri (:285-313); eşik kuralı ortak (:317-336).
- `DecisionClient` somut ve ucu sabit: `DECISIONS_ENDPOINT` + 3 s default (kumo-provider/src/decisions.rs:44-54). Bizim "decisions" = **yalnız Gemini Decisions API**; Freefall'daki "OpenAI Decisions" bizde yok.
- Yapılandırma `ComputerDecisionConfig { enabled, model, threshold_pct, vault_key }` (bot.rs:665-720); `is_usable()` üçünü zorunlu (:717-719). Sürücü kolunu kuran `DecisionDrive::from_config` **anahtar zorunlu** (decision_drive.rs:174-190) ve `decision_drive()` Vault'tan gerçek sır istiyor (:709-725). Karar bütçesi 800 ms (:97).

### 3.2 Üç kol ve gerçek maliyet
| Kol | Durum | Maliyet | Gerçek fayda |
|---|---|---|---|
| `decisions` (bugünkü) | var | 0 | Google anahtarı şart |
| `heuristic` | kod var, tüketen yok | küçük (arm enum + anahtarsız yol) | anahtarsız, çevrimdışı, sıfır ağ çıkışı, ~0 ms |
| `structured:provider` | yok | büyük: `ModelProvider` akış tabanlı (`stream_chat`, types.rs:283), JSON toplamak yeni kod + provider çözümü (`support.rs:124`) + 1-3 s gecikme | sağlayıcı bağımsızlığı; ama katmanın var oluş sebebi hız |

`structured` kolu 800 ms bütçesini (decision_drive.rs:97) aşar. Kanıt: katmanın tek varlık nedeni "main model turundan ucuz" (decisions.rs:51-54: "anything past this budget is already slower than the main-model turn it would have replaced"). Bu tanımı ihlal ettiği için **sonra**.

### 3.3 `backend` alanı mı, `model` öneki mi? Önek yetersiz
Önek (`model = "heuristic:"`) DTO'yu değiştirmeden görünür, ama:
1. **Anahtarsız kol ifade edilemez.** `is_usable()` anahtar adını zorunlu (bot.rs:717-719), `decision_drive()` Vault'ta gerçek sır arıyor (:718-723). Kapıyı gevşetmek, "switch açık ama anahtar boş" eski botları **yeni bir tıklayan kola** sokar; sessiz davranış değişikliği.
2. **Model kimliği `:` taşıyabilir** (OpenRouter `...:free` ekleri). Önek ayrıştırması audit satırı, `decision_summary` (computer_labels.rs:123) ve log'larda "model" ile "arka uç"u karıştırır.
3. **UI'de arka uç gizlenir:** bölüm bugün model adını gösteriyor; kullanıcı hangi arka uçta olduğunu yalnız metin hilesinden anlar.

Öneri: `ComputerDecisionConfig`'e `backend: DecisionBackend` (`#[serde(default)] = Decisions`). Alt yapı zaten `Option` (`decision: Option<...>`), yani eski satırlar (`null` veya alan yok) aynen parse olur. Literal churn: `ComputerDecisionConfig {` bugün **6 site** (2 UI test, 4 agent test); `ComputerConfig`'in ~78'inden çok az. Karşılığında `is_usable()` backend'e dallanır (`Decisions` -> anahtar şart, `Heuristic` -> anahtar yok sayılır) ve `decision_drive()` anahtarı yalnız gereken kolda arar.
Geçici DTO'suz alternatif: `KUMO_DECISION_BACKEND=decisions|heuristic` env (spike/ölçüm için, UI'den açılamaz).

### 3.4 Nereye girecek
1. `crates/kumo-proto/src/bot.rs:667-720` -> `DecisionBackend` enum (`Decisions` default, `Heuristic`, ileride `Structured`), `backend` alanı, `is_usable()` dallanması; `Default` (:698-707) güncel.
2. `crates/kumo-agent/src/decision_shadow.rs:153-177` -> `ShadowDecider` kolları açık enum: `DecisionArm { Decisions(DecisionClient), Heuristic }` (`client: Option<..>` yerine `arm`; `Debug`/adapter türetimi :353 buna göre). Mevcut `with_client`/`heuristic` kurucuları korunur.
3. `crates/kumo-agent/src/decision_drive.rs:174-190` -> `from_config(config, api_key: Option<&str>)`; `:709-725` sır çekmeyi yalnız `Decisions` için yapar.
4. UI: `apps/kumo-rune/src/bot_panel/computer.rs:460-496` (karar bölümü) arka uç seçici; `apps/kumo-rune/src/state/computer.rs:492-596` draft/commit, tek kapı `update_decision_config` (:688-697); etiketler `computer_labels.rs:107-218`, `decision_summary` (:123-146) arka ucu da yazsın ("Sezgisel · eşik %85 · anahtar gerekmez").
5. Vault satırı: `decision_key_state()` (:655-684) Heuristic'te "anahtar gerekmiyor" demeli; mevcut "anahtar yok" uyarısı (:117) yanlış alarm olur.

### 3.5 Riskler
- **Kaba sezgisel eşik (en tehlikeli):** skor = eşleşen/etiket terimi (:299). Tek kelimelik etiket tam eşleşince skor **1.0** olur ve varsayılan eşik %85'i geçer; yani sezgisel kol tek kelimeyle tıklar. Shadow ölçümünde zararsız olduğu için görünmemiş. Azaltma: sezgisel kolda ayrı kural (en az 2 eşleşen terim ve/veya katı `>` + taban), yoksa Fallback.
- **Anahtar kapısını gevşetmek:** regresyon testi şart: "enabled + boş `vault_key` + backend=Decisions -> arm yok" eskisi gibi.
- **Audit'te arka uç yok:** `computer_action_audit` şemasında decision-vs-model kolonu yok (decision_drive.rs:37-44 yorumu); ayrım yine tool-call id (`decision_...`) ve trace `driver` alanıyla. Backend alanı bunu düzeltmiyor (bilinçli; audit şeması ayrı iş).
- **`structured` eklenirse:** kullanıcı ikinci bir model çağrısı öder, 800 ms bütçesi biter, "hızlı" iddiası çöker.
- **İki farklı gizlilik hedefi:** heuristic -> hiçbir şey çıkmaz; decisions -> Google'a pencere parçası. Bu, D'nin pill'ini doğrudan etkiler.

### 3.6 Test planı
- proto (`bot.rs`): "backend yok -> Decisions"; "bilinmeyen arka uç string -> hata" (mevcut `ComputerPermissionLevel` deseni, bot.rs:863-900); "Heuristic + boş `vault_key` -> `is_usable` true; Decisions + boş -> false".
- `decision_shadow.rs` (:498-620 ailesi): Heuristic'te tek kelime tam eşleşme **artık recommend etmiyor**; iki terim eşleşmesi ediyor; `Debug` adapter doğru.
- `decision_drive.rs` (:1124-1130, :1239, :1279): backend=Heuristic + anahtar yok -> drive kurulur; backend=Decisions + anahtar yok -> kurulmaz (mevcut test aynen kalır).
- UI (`state/computer.rs:1402-1527`): arka uç değişimi model/anahtar/eşiği düşürmez; `computer_labels` özet metni.
- Canlı (ölçüm turundan **sonra**): backend=Heuristic, Vault'ta anahtar yok -> turda `decision_...` tool-call id'si ve audit satırı görünür, decisions HTTP isteği yok (tracing'de yok); backend=Decisions + anahtar yok -> karar adımı hiç denenmez.

### 3.7 İlk adım
En küçük dilim: **heuristic kolu + `backend` alanı** (structured yok). Sıra: proto enum/alan -> `ShadowDecider` arm enum -> `from_config` anahtar opsiyonel -> UI seçici.

### 3.8 Değer hükmü
**Kısmen değerli.** Tek gerçek kazanç: Decisions API anahtarı olmayan kullanıcıya çevrimdışı, bedava, sıfır-çıkışlı hızlı kol. `structured` getirisi düşük (ana model zaten seçebiliyor, gecikme bütçeyi aşıyor) -> **sonra**. `decisions` kolu adıyla kalır.

---

## 4. Öncelik ve karşılaştırma
| # | Özellik | Proto | Emek | Ana risk | Değer | Sıra |
|---|---|---|---|---|---|---|
| D | Gizlilik beyanı | yok | küçük | bayat metin | yüksek | **1** |
| C | Dry-run | +1 opsiyonel alt yapı | orta | yarım ret / breaker | orta | **2** |
| E | heuristic arka uç | +1 enum/alan | orta | gevşeyen anahtar kapısı, kaba eşik | orta | **3** |
| C' | Guide işaret etme | yok (sunucu-yerel) | büyük (overlay çizimi) | çizim kalitesi, ikinci UI | düşük | **4 (sonra)** |
| E' | structured arka uç | yok | büyük + gecikme | 800 ms bütçesi | düşük | **5 (sonra/ertelenebilir)** |

Not: `kumo-proto`'ya dokunan ikisi (C ve E) **tek proto PR'ında** toplanmalı (tek üretim + tek literal dalgası). D hiç dokunmadığı için bağımsız gidebilir.

## 5. Açık varsayımlar
1. Dry-run "model planı yazar" demektir; planın **uygulanması** ayrı iş (bu tasarım plan->uygula geçişini kapsamaz).
2. "Ekran -> Sağlayıcı" pill'i yalnız **bilgi** verir; hızlı kapat aksiyonu ilk dilimde yok.
3. Gizlilik onayı kurulum başına bir kez (Rune profili); çok kullanıcılı/çok makineli kapsam dışı.
4. Canlı doğrulamalar bu turda **yapılmadı** (kumod A/B ölçümü koşuyor).

## 6. Bu turda yapılmayanlar
Kod yok, git yok, kumod başlatma/durdurma yok, mesaj gönderme yok, ağır cargo yok. Yalnız bu dosya yazıldı.

