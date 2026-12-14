# R2 — İç Risklerin Kapanış Planı

**Tarih:** 2026-12-12 · **Dal:** `feat/computer-use` · **Kapsam:** salt-okuma analiz (kod/git yazımı yok)
**Kaynak riskler:** [computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md#L194) ve [computer-use-uygulama.md](../log/2026-12-12-computer-use-uygulama.md#L44) açık risk listesi.
**Denetim:** V-R2 (2026-12-12) — düzeltilen maddeler belge sonundaki "V-R2 düzeltme kaydı"nda.

> **Durum notu (2026-12-12, V-R2 sonrası ölçüm):** Bu belgedeki satır numaraları **düzeltme öncesi HEAD** kodunu gösterir. Çalışma ağacında eşzamanlı bir oturum Fix 1a (sıfır-spawn `resume` denemesi) ile Risk 2'nin (1) ve (2) maddelerini **zaten uygulamış** durumda (`git diff`: `manager.rs`, `control.rs`, `turn_entry.rs`, `kumo-store/src/bots.rs`, `acp/tests.rs`) — commit edilmemiş. Belge risk kanıtı + doğrulama sözleşmesi olarak okunmalı; uygulanmış kısmın kabulü Risk 4 tablosundaki doğrulamaya bağlı.

## Hüküm Özeti

| # | Risk | Kök neden (kanıt) | Hüküm | Öncelik |
|---|---|---|---|---|
| 1 | ACP resume-only ajanlarda restart geçmişi | `manager.rs:715-726` + `1332-1351`: sıfırdan süreç doğduğunda **yalnız** `loadSession` bayrağı soruluyor; `sessionCapabilities.resume` sıfır-spawn yolunda hiç okunmuyor. Ayrıca `stored_session_id` (`manager.rs:277-283`) preset/cwd/izole bayrak uyuşmazsa kimliği hiç döndürmüyor | **Gerçek, kısmi.** Geçmiş tamamen kaybolmuyor: `external_turn.rs:46-68` son 8 mesajı 600 karakterle yeniden enjekte ediyor; kayıp, 8 mesajlık pencerenin ötesi. En küçük düzeltme: sıfır-spawn'da resume denemesi + başarısızlıkta `session/new` (S boyut) | 2 |
| 2 | Compaction `updated_at` bump'ı route'u geçersizleştiriyor | `kumo-store/src/bots.rs:143-149` → `kumo-agent/src/control.rs:301-303` → `kumo-agent/src/turn_entry.rs:225-231`. Bump **tur içi** (`context.rs:78-95`) ve **tur sonu** (`turn_loop.rs:533`, `external_turn.rs:812`) compaction'da oluşuyor | **Gerçek, ama çerçeve yanlış: HTTP 409/404 yok.** "Route" burada HTTP yolu değil, bellek içi model-route overlay'i; sonuç *sessiz geri dönüş* (ajanın `switch_model` seçimi bir sonraki turda kaybolur). En dar düzeltme timestamp yerine yönlendirme alanları parmak izi: 6 satır, migration yok | 1 |
| 3 | `67d821b` karışık commit | 96 dosya; **51'i `6b9e7f6` (Faz A) ile ortak**, 45'i yalnız bu commit'te | **Maliyeti yüksek, faydası düşük.** Dosya düzeyinde ayrılamaz (proto/migration/store aynı dosyalarda iki iş parçası). Squash+auto-merge akışı zaten dal geçmişini `main`e taşımıyor → **(a) olduğu gibi bırak + belgele** | 3 (ilk push'tan önce karar) |
| 4 | Yeniden doğrulama sırası | — | Risk 2 → Risk 1 → Risk 3 kararı; hepsi Faz C kod yazımından **önce**, çünkü Faz C aynı süreç/oturum ve route yüzeylerine yük bindiriyor | — |

---

## Risk 1 — ACP resume-only ajanlarda restart geçmişi sürdürülmüyor

### Kök neden (dosya:satır)

1. **Yetenek kapısı iki ayrı bayrağa bölünmüş.**
   `crates/kumo-external/src/acp/session.rs:33-38` → `loadSession` üst düzey boolean;
   `session.rs:43-48` → `sessionCapabilities.resume` nesnesi. İki bayrak birbirinden bağımsız okunuyor.

2. **`resume` yalnız bellek içi cache'e uygulanıyor.**
   `crates/kumo-external/src/manager.rs:658-680`: `session_resume` çağrısı yalnız `if let Some(cached) = self.cached_acp(...)` dalında, yani *süreç hâlâ yaşıyorsa*. Koşul `same_process_context && cached.initialize.supports_session_resume()` (`same_process_context` tanımı `manager.rs:648-651`: preset + cwd + izole-profil bayrağı).

3. **Sıfırdan doğan süreçte sorulan tek bayrak `loadSession`.**
   `manager.rs:712-726`: `stored_sid` okunuyor, ama `load_advertised = initialize.supports_load_session()` — `supports_session_resume()` bu yolda hiç çağrılmıyor. Aynı hata retry yolunda da tekrarlanıyor (`manager.rs:803-812`).

3b. **Tutamak daha erken kopuyor.** `stored_session_id` (`manager.rs:277-283`) depodaki kaydı yalnız preset + cwd + izole-profil bayrağı **birebir** eşleşirse döndürüyor; biri değişmişse `None` dönüyor ve `session/load` denemesi **kapı bile sorulmadan** atlanıyor. Yani "preset değişti" ile "ajan yeteneksiz" aynı sonuca düşüyor.

4. **Karar noktası `load_or_new_session`.**
   `manager.rs:1326-1351`: `load_advertised` false ise sadece `debug!` düşüp `session_new` çağrılıyor; `stored_session_id` atılıyor. Yorum satırı (`1321-1325`) durumu açıkça kabul ediyor: "Without that capability the protocol forbids the call".

5. **Neden geçmiş geri dönüşsüz:** `kumo-store/src/external_sessions.rs:66-94` tekil satır (`ON CONFLICT(bot_id)`), `session_id` yeni kimlikle **üzerine yazılıyor**. Eski ajan-oturum kimliğinin KumoBot tarafında kopyası kalmıyor; sonradan `session/load`/`resume` denemesi için tutamak yok.

6. **İkinci tetikleyici (restart değil):** `manager.rs:189-224` → resume ilan edilmeyen ajanda MCP imzası değişince `evict_persistent_acp` çağrılıyor; `session/close` ilanlıysa oturum kapatılıyor ve yorum satırı `196-203` "bazı ajanlar kapalı oturumu unutmuş sayar" diyor. Sonra sıfır-spawn → madde 4 → yeni oturum.

### Kısmi telafi (mevcut davranış)

`crates/kumo-agent/src/external_turn.rs:46-68`: prompt'a `[Conversation History]` bloğu ekleniyor — son **8** mesaj, her biri **600** karakterden kırpılarak. Yani:
- 8 mesajlık pencere içindeki bağlam restart'ta da korunuyor (düz metin özetiyle),
- pencere dışı (araç çıktıları, uzun tur geçmişi, ajanın kendi plan/compaction state'i) kayboluyor,
- üstelik bu blok **her turda** ekleniyor — süreç canlıyken de. Ajan hem kendi oturum geçmişini hem son 8 mesajın kopyasını görüyor: çift bağlam, gereksiz token. (Bu bir hata değil, tasarım borcu; Fix 1b'ye bağlı.)

### En küçük düzeltme önerisi

**Fix 1a — sıfır-spawn'da resume denemesi (öneri, S boyut).**
`load_or_new_session`'a ikinci bir bayrak (`resume_advertised`) geçir; sıra: `load` ilanlıysa `session/load` → değilse ve `resume` ilanlıysa `session/resume(stored_sid, params)` → o da hata verirse bugünkü `session/new`. Hata yolu zaten var (`manager.rs:1335-1343` deseni). Yaklaşık 15-20 satır + fixture'la 2 test. Fixture `MockAcpFixture` (`acp/tests.rs:1000-1025`), sayaç `method_calls` (`acp/tests.rs:1019`); en yakın senaryolar `acp/tests.rs:1199` (`acp_fast_path_reuses_the_same_process_while_the_mcp_signature_matches`), `:1282` (`…evicts_and_kills_the_old_process`), `:1380` (`…failed_fresh_spawn_after_eviction_leaves_no_cached_process`), `:1467` (`…resumes_in_process_when_advertised`), `:1545` (`…eviction_closes_and_loads_when_capabilities_are_advertised`). *(Satırlar `async fn` satırları; `#[tokio::test]` nitelik satırları ~11 satır yukarıda.)*

**Fix 1c — eski kimliği ezme (öneri, XS).** Upsert'te önceki `session_id` farklıysa son N kimliği sakla (ya da `external_sessions`'a `previous_session_id`); `load`/`resume` başarısız olduğunda ikinci turda denenebilsin. Tek başına sorunu çözmez, 1a'yı dayanıklı kılar.

**Reddedilen — Fix 1b:** geçmişi `session/new`'e elle yeniden enjekte etmek (8→40 mesaj, kırpma oranını düşür). Token maliyeti her turda ödenir, canlı oturumda kopyayı büyütür, ajanın araç/plan durumu yine taşınmaz. Genişletme mantıklı ama 1a'nın yerine değil, yanına.

### Risk ve maliyet

- **Doğrulanmamış varsayım (spekülasyon):** `session/resume`'un **süreç yeniden doğduktan sonra** geçerli olup olmadığı ajan başına değişir. Protokol metni "re-attach without replay" diyor; süreçler arası süreklilik garanti değil. Bu yüzden fix *probe + fallback* olmalı, tek yol bırakılmamalı.
- **Maliyet:** S (yarım gün altı). Risk: düşük — hata yolu bugünkü davranışa düşüyor, geri alma kolay.
- **Doğrulama:** `cargo nextest run -p kumo-external acp` (fixture resume-only + resume-capable senaryoları) + opencode/antigravity/custom için tek canlı restart smoke'u (A oturumu → daemon restart → aynı sohbetin 9. mesajı).

---

## Risk 2 — Compaction `updated_at` bump'ı route'u geçersizleştiriyor

### Çerçeve düzeltmesi (kanıt)

Görev tanımındaki "hangi istekler 409/404 alıyor" varsayımı **kodda karşılıksız**:
- `rg "updated_at" crates/kumo-server/src` → tek sonuç `handlers/bots.rs:746`, o da bir test fixture'ı (`String::new()`).
- `crates/kumo-server/src/handlers/bots.rs` içindeki tek `conflict` çağrısı satır **526**: "tur çalışırken sohbet temizlenemez". `not_found` çağrıları hep "bot bulunamadı".
- **Mesaj ucu cutoff'u hiç uygulamıyor:** `GET /bots/{id}/messages` → `handlers/messages.rs:217`/`:234` → `kumo-store/src/messages.rs:580-597` (`list_messages_sync`) **tüm mesajları** döner. Gizleme yalnız model bağlamına ait: `list_active_messages_sync` (`messages.rs:599-636`) cutoff'tan öncesini listelemez, satırları **silmez**. Yani ne 404 var, ne boş liste.

Yani risk HTTP katmanında değil, **bellek içi model-route overlay'inde**.

### Kök neden (dosya:satır)

1. `crates/kumo-store/src/bots.rs:143-149` — `update_bot_compaction` SQL'i `updated_at = ?3` (Utc::now) yazıyor. Üretimde **iki** çağıranı var: `kumo-memory/src/compaction.rs:142` (compaction akışı) ve `kumo-server/src/handlers/bots.rs:532` (`clear_bot` → `update_bot_compaction(None, None)`). Düzeltme **çağrı noktasında değil, gövdede** yapılmalı; aksi hâlde `clear_bot` yolu bump etmeye devam eder.
2. `crates/kumo-agent/src/control.rs:301-303` — `route_is_stale`: `route.updated_at < db_bot.updated_at` **string** karşılaştırması; eşit damga "route kazanır".
3. `crates/kumo-agent/src/turn_entry.rs:225-231` — tur başında stale route **siliniyor** (`clear_bot_route`), yerine DB profili kullanılıyor.
4. `crates/kumo-memory/src/context.rs:78-95` — compaction **tur içinde** tetikleniyor (bağlam bütçesi aşıldığında).
5. `crates/kumo-agent/src/turn_loop.rs:144-150` — tur içinde route yeniden okunuyor ama **stale kontrolü yok**.
6. **Tur-sonu yolu aynı bump'ı yapıyor:** `turn_loop.rs:533` ve `external_turn.rs:812` → `memory.maybe_compact()` (`kumo-memory/src/compaction.rs:26/142`). Yani compaction tur içinde olmasa bile, tur bittiğinde çalışırsa damga ileri gider.

**Somutlaşan sekans:** (a) tur N bağlam bütçesini aşar → tur içi compaction → ya da (b) tur N biter, `maybe_compact` tetiklenir → `bots.updated_at` ileri gider → tur N route'u hâlâ uygular (madde 5; stale kontrolü yok) → **tur N+1** başında route stale sayılıp silinir → bot kalıcı profildeki (eski) sağlayıcı/modeline döner.

**Kimin route'u etkilenir:** (i) `switch_model` — bu bir **ajan aracıdır** (`crates/kumo-agent/src/delegation.rs:148`), UI'dan model seçimi değil; (ii) `crates/kumo-agent/src/reroute.rs:111` host tükenme yeniden yönlendirmesi. Route yazan yalnız bu iki çağrıdır (`set_bot_route` tanımı `control.rs:112`); **UI'dan model değişimi `update_bot` yolundan gider ve route oluşturmaz.** (ii) daha ağır: tükenmiş raya geri dönülür, tur yine hata verir. Kullanıcıya görünen "hata" yok — sessiz geri dönüş.

**Yan bulgu (temizlik):** `kumo-store/src/messages.rs:110` yorumu "assistant mesajı ve `bots.updated_at` bump'ı tek transaction" diyor; oysa `rg "UPDATE bots" crates/kumo-store/src` içinde mesaj ekleme yolunda böyle bir SQL **yok**. `updated_at` pratikte yalnız üç yerde artıyor: insert (`bots.rs:308` `now`), `update_bot` (`bots.rs:515` `Utc::now()`, yazımı `:545`/`:561`) ve `update_bot_compaction` (`bots.rs:147`). Soft-delete (`bots.rs:616`) yalnız `deleted_at` yazar; "computer reset" (`bots.rs:798`) bir test içindedir. Yani `updated_at` zaten "son aktivite" değil; yorum bayat.

### "Bilinçli kabul" durumu

Evet, duruyor: [master-plan.md:194](2026-12-12-computer-use-master-plan.md#L194) "Bilinçli kabul; daraltma opsiyonu açık" diyor. Ancak kabulün gerekçesi yazılı değil; üstteki sekans (tükenme reroute'unun geri alınması) kabul metninde yok.

### Daraltma opsiyonları

| Seçenek | Ne yapar | Yan etki | Maliyet |
|---|---|---|---|
| **(1) Compaction'da `updated_at`'i koru** | `update_bot_compaction` **gövdesinde** `updated_at` kolonu hiç yazılmaz | `updated_at` "satır değişti" sinyali olmaktan çıkar. Ölçtüm: hiçbir bot listesi `ORDER BY updated_at` kullanmıyor (`bots.rs` içindeki tek sıralamalar `created_at`/`is_primary`/`deleted_at`; `updated_at` sıralaması yalnız `memories`'te) → sıralama/recency kırılmıyor | **XS (~3 satır)** |
| **(2) Route'ta içerik revizyonuna bak** ⭐ | `route_is_stale` timestamp yerine yönlendirme alanlarını (`provider`,`model`,`base_url`,`provider_config`) karşılaştırsın; farklıysa stale | Kullanıcı yalnız `computer`/`appearance` değiştirirse route korunur — ama `apply_route_overlay` zaten yalnız yönlendirme alanlarını yazıyor (`control.rs:282-287`), dolayısıyla davranış doğru. Kullanıcı modeli UI'dan değiştirirse fark oluşur → route düşer (doğru). Ek fayda: RFC 3339 string karşılaştırmasının kesir/milisaniye kırılganlığı (`tests.rs:1083` bunu "fractionless '+' sırası" diye belgeliyor) tamamen kalkar | **S** (6 satır + 1 test yeniden yazımı + 1 doğrulama) |
| **(3) Ayrı `compacted_at` alanı** | Compaction state'i kendi kolonuna taşı, `updated_at`'e dokunma | Şema migration (v21) + `get_bot_compaction_state` dönüş tipi; `proto`ya yansımıyor (iç alan) → ts-rs drift yok. Ama ts-rs/proto dokunulmadığı için "temiz" olsa da 1 satırlık soruna migration maliyeti | **M** |

**Öneri: (2), yanına (1) yedek emniyet.** (2) tek başına compaction bump'ını zararsız kılar ve string-timestamp kırılganlığını kapatır; (1) hem kavramsal olarak doğru (compaction profil düzenlemesi değil) hem ~3 satır. İkisi birlikte risk 2'yi tamamen kapatır; (3) ancak compaction durumu başka bir tabloya taşınacaksa anlamlı.

### Risk ve maliyet
- (2) yönlendirme alanlarını karşılaştırdığı için `provider_config` içindeki serde eşitliğine güvenir; `ProviderConfig`'in `PartialEq` türetmesi `crates/kumo-proto/src/bot.rs:57-59` (`BotProfile` derive satırı) — deserialize yolu eşitliği zaten varsayıyor. Doğrulaması testle kilitlenmeli.
- Toplam maliyet ≈ S; Faz C'den bağımsız, tek başına PR'lanabilir.

---

## Risk 3 — `67d821b` karışık commit hijyeni

### Ölçüm

```
git log -1 --format=%B 67d821b     → "feat(provider): CLI kaldirma, izole profil ve token cipi"
git show --stat 67d821b            → 96 files changed, 6114 insertions(+), 234 deletions(-)
git log --oneline origin/main..HEAD → 28 commit
git rev-parse --abbrev-ref @{u}    → "fatal: no upstream configured"  ⇒ dal push EDİLMEMİŞ
```

**Kritik ölçüm — dosya kesişimi:** `67d821b`'nin 96 dosyasından **51'i** `6b9e7f6` (Faz A computer-use) tarafından da değiştirilmiş; yalnız bu commit'te görünen 45 dosya var. Yani iki iş parçası **dosya düzeyinde iç içe**, commit sırasına göre değil eşzamanlı oturumlara göre ayrılmış.

**Dalın geneli (karşılaştırma):** Mega-commit eşiği **≥50 dosya**; bu eşiği geçen **beş** commit var: 113 (`783b115`), 116 (`6421abb` cargo fmt), 96 (`67d821b`), 90 (`6b9e7f6`), 53 (`feat(providers)`). Geri kalanı ≤23. `67d821b` **aykırı değil**.

### Mantıksal iş parçaları (dosya düzeyi sınıflandırma)

| Parça | Ana dosyalar (kanıtlanmış) | Not |
|---|---|---|
| **A. Provider install/uninstall (CLI kaldırma)** | `kumo-provider/src/install.rs`, `install/job.rs`, `install/run.rs`, `install/tests.rs`, `kumo-proto/src/…ProviderInstallAction`, `kumo-server/src/handlers/providers.rs`, `kumo-ui/src/generated/ProviderInstallAction.ts` | Commit mesajının iddia ettiği ana parça; büyük ölçüde temiz |
| **B. Bot başına izole CLI profili** | `kumo-external/src/acp/command.rs` (+230), `acp/reverse.rs`, `manager.rs` (izole alan eklemeleri), `apps/kumo-rune/src/state/bot_edit.rs` (+180), `bot_panel/provider.rs`, `state/catalog.rs`, `ProviderConfig.ts`, `Create/UpdateBotRequest.ts` | commit mesajıyla uyumlu |
| **C. Token çipi (usage)** | `kumo-proto/src/telemetry.rs`, `TurnUsageDto.ts`, `apps/kumo-rune/src/composer.rs`, `chat/right_panel.rs`, `state/types.rs`, `state/events.rs` | commit mesajıyla uyumlu |
| **D. Computer-use (sızan parça)** | `kumo-proto/src/bot.rs` (+103: `ComputerMode`, `ComputerPermissionLevel`, `ComputerConfig`…), `kumo-store/src/schema/migrations.rs` (+101: **v18 `computer_json`**), `kumo-store/src/bots.rs` (+200), `apps/kumo-rune/src/bot_panel/computer.rs` (yeni, +230), `kumo-agent/src/computer_status.rs`, `mcp_surface.rs`, `kumo-external/src/mcp_scope.rs`, `kumo-mcp/src/browser_registration.rs` | **İlgisiz sızıntı — ve sızıntı olduğunu commit mesajı kendisi yazıyor:** "eszamanli oturumun bilgisayar/migration isinde 7 test ucusta" |
| **E. Beyin/kayıt** | `brain/state.md`, `brain/index.md`, `brain/archive/state-history-2026-12.md`, `brain/log/2026-12-12-kaldirma-izolasyon-token-cipi.md`, `brain/research/2026-12-12-computer-use-master-plan.md` | beklenen; sorun değil |

Sızıntının kanıtı (sınıflandırma tahmini değil, diff'ten): `git show 67d821b -- crates/kumo-proto/src/bot.rs` → `+pub struct ComputerConfig` … ; `git show 67d821b -- crates/kumo-store/src/schema/migrations.rs` → `+version: 18`, `+name: "bot_computer_json"`. Yani **Faz A'nın şema temeli** provider başlıklı commit'e girmiş; `6b9e7f6` aynı dosyaya `+175/-2` daha ekliyor (`git show --numstat 6b9e7f6 -- crates/kumo-store/src/schema/migrations.rs`; v19/v20 migration'ları). Aynı şekilde `manager.rs`: `67d821b` izole-profil alanlarını, `6b9e7f6` `computer_signature`/`evict_persistent_acp`'i aynı dosyaya yazmış.

*(Sınır: sınıflandırma **dosya** düzeyinde. 51 ortak dosyanın içinde hunk düzeyi ayrım yapılmadı; bu dosyalar tek parçaya atfedilemez.)*

### Seçenekler

| Seçenek | Yapılabilirlik | Maliyet / risk | Hüküm |
|---|---|---|---|
| **(a) Olduğu gibi bırak + belgele** | Trivial | 0 / 0 | **Önerilen.** Repo akışı squash + auto-merge (AGENTS.md "Branch/PR Stratejisi") → dal geçmişi `main`'e **hiç taşınmıyor**; hijyen maliyeti yalnız `git bisect`/dal üzerinde inceleme için ödenir. Üstelik dalda ≥50 dosyalık **dört** commit daha var; 67d821b'yi tek başına bölmek dalı "temiz" yapmaz |
| **(b) `rebase -i` ile parçalama** | Unpushed olduğu için **teknik olarak mümkün** | **L.** Dosya düzeyinde ayrılamıyor (51 ortak dosya) → hunk düzeyi elle bölme: `proto/bot.rs`, `migrations.rs`, `store/bots.rs`, `agent/tests.rs` (+342), `server/handlers/approvals.rs` (+497). Her ara commit **derlenebilir** olmak zorunda → proto/migration/store zinciri aynı commit'te kalmalı, yani parçalama yarım iş üretir. Ayrıca 6b9e7f6 ve sonraki 2 commit yeniden çakışır. Geri dönüş için `git reflog` yeterli ama risk gerçek | **Ret** |
| **(c) Yalnız ilgisiz dosyaları sonraki commit'e taşı** | Kısmen | Computer-use parçasının yalnız-A dosyaları ~**7**: `ComputerConfig.ts`, `ComputerMode.ts`, `ComputerPermissionLevel.ts`, `VmPlacement.ts`, `CaptchaPolicy.ts`, `BrowserProfileKind.ts`, `computer_status.rs`. Ama bunların **üreticisi** olan `proto/bot.rs` + `migrations.rs` ortak dosyada → taşınamaz → `kumo-ui/src/generated` **ts-rs drift** verir, store testleri v18 kolonu olmadan kırılır. Not: `apps/kumo-rune/src/bot_panel/computer.rs` **kesişim kümesinde** (67d821b'de +230 doğdu, 6b9e7f6'da değişti), yani "yalnız-A" sayılamaz | **Ret (sahte seçenek)** |

**Net öneri: (a) + bu belgedeki sızıntı kaydı.** Ek olarak teslim öncesi tek ucuz hijyen: `6421abb` (116 dosyalık saf `cargo fmt`) iki iş commit'i arasında duruyor; squash akışında önemsiz, ama `git blame`/`bisect` için tek başına en "bedava" birleştirme adayı. (b'nin tek mantıklı varyantı bu olurdu: fmt commit'ini komşuya yutmak — davranış değişikliği değil.)

**Kullanıcı onayı gereken adımlar (hiçbiri bu oturumda yapılmadı):**
1. `(b)`/`(c)` denenmeyecekse yalnız kayıt — onay gerekmez.
2. `(b)` seçilirse: `feat/computer-use` üzerinde rebase + force-push (pushlanmamış olsa da dal paylaşılacaksa) → **sahip onayı**.
3. PR açma / push / auto-merge → AGENTS.md gereği oturum sonunda tek soruda toplanır, onay olmadan yapılmaz.

---

## Risk 4 — Yeniden doğrulama sırası

| Sıra | İş | Faz C'ye göre | Gerekçe | Doğrulama |
|---|---|---|---|---|
| 1 | **Risk 2** — compaction bump'ını kaldır + `route_is_stale` parmak izi | **Faz C'den önce** (bağımsız, tek başına PR) | En ucuz (S), sıfır migration, sessiz hata sınıfı. Faz C uzun sohbetli bilgisayar turlarında compaction sıklığını artıracağı için öncelik kesin | `cargo nextest run -p kumo-agent route` (**`route_` yazımı `stale_route_is_cleared…` testini kaçırır**) + `cargo test -p kumo-agent route` + `-p kumo-store compaction` + ters test: compaction sonrası ilk turda `provider/model` overlay'in **korunduğu** |
| 2 | **Risk 1** — sıfır-spawn resume + eski kimlik saklama | **Faz C'den önce** (paralel yürüyebilir) | Faz A'nın MCP-imza evict yolu (`manager.rs:658-680`) computer-mode değişiminde eviction sıklığını artırdı; Faz C bunu daha da artıracak. Fix gecikirse kayıp, kullanıcı bilgisayar ayarını her değiştirdiğinde tekrar eder | `cargo nextest run -p kumo-external acp` + opencode/antigravity/custom canlı restart smoke (A→restart→9. mesaj) |
| 3 | **Risk 3** — karar + belge | **Faz C bitiminde, ilk push'tan hemen önce** | Rebase'i şimdi yapmak, üstüne gelecek Faz C commit'leriyle çakışmayı yeniden üretir. Karar bugün verilebilir, uygulama push sınırında | `git log --oneline origin/main..HEAD` + `git show --stat` (dosya kesişimi raporu) |
| 4 | Tam kapı | Push/PR öncesi | AGENTS.md: kırmızı CI ile merge yok | `.\scripts\check.ps1` (test+clippy+ts-rs drift) |

**Paralel yürüyebilir mi?** 1 ↔ 2 evet (farklı crate'ler; `kumo-agent` vs `kumo-external`). 3 hiç kod değil, her an. Hiçbiri "Faz C düzeltmesinden sonra"ya ertelenmemeli; risk 2 Faz C'nin model/route yüzeyini, risk 1 oturum yüzeyini doğrudan besliyor.

---

## Sınırlar ve doğrulanmamış noktalar

- `session/resume`'un süreç yeniden doğduktan sonra geçerliliği **canlı smoke ile doğrulanmadı** (protokol metni + repo yorumuna dayanıyor, `acp/session.rs:43-45`). Öneri bu yüzden fallback'li.
- `67d821b` sınıflandırması dosya düzeyinde; hunk düzeyi ayrım yok. Hangi satırın hangi oturuma ait olduğu yalnız commit mesajındaki itirafla ve dosya kümesiyle çıkarıldı.
- Satır numaraları **düzeltme öncesi HEAD** koduna aittir. Çalışma ağacında `manager.rs`, `control.rs`, `turn_entry.rs`, `kumo-store/src/bots.rs`, `acp/tests.rs` değişmiş durumda (eşzamanlı oturum, commit edilmemiş) → bu dosyalardaki satırlar kaymıştır; çelişki görülürse `git show HEAD:<dosya>` ile doğrula.
- Bu belgede kod çalıştırılmadı (yalnız salt-okuma `git show`/`rg`/dosya okuma); hiçbir test koşulmadı, hiçbir şey commit'lenmedi. Sayılan "doğrulama" satırları **yapılacaklar** listesidir.

---

## V-R2 düzeltme kaydı (2026-12-12)

Denetim: V-R2 doğrulama ajanı. Uygulanan düzeltmeler — kaynak: V-R2 raporu; her biri yeniden ölçülerek teyit edildi.

| No | Konu | Düzeltme |
|---|---|---|
| D1 | `/messages` davranışı | "404 yok" tezi korundu; "boş liste döner" **yanlıştı** → uç cutoff uygulamıyor (`handlers/messages.rs:234` → `messages.rs:580-597`), gizleme yalnız model bağlamında (`messages.rs:599-636`) |
| D2 | Compaction yazan yer | "tek yer" **yanlıştı** → ikinci üretim çağıranı `handlers/bots.rs:532` (`clear_bot`); düzeltme `update_bot_compaction` gövdesinde olmalı (çağrı noktasında değil) |
| D3 | `updated_at` bump listesi | soft-delete (`:616`) yalnız `deleted_at`; "computer reset" (`:798`) test içinde. Doğrusu: insert (`:308`), `update_bot` (`:515`/`:545`/`:561`), `update_bot_compaction` (`:147`) |
| D4 | `6b9e7f6` migration katkısı | "+8 satır" **yanlıştı** → `--numstat` = **+175/-2** (v19/v20) |
| D5 | Yalnız-A bilgisayar dosyaları | "21" **yanlıştı** → ~7 dosya; `bot_panel/computer.rs` kesişim kümesinde |
| D6 | Mega-commit sayısı | Eşik ≥50 dosya olarak tanımlandı; sayı **beş** (113/116/96/90/53), diğer atıf "dört" olarak tekilleştirildi |
| D7 | Route'u kim yazar | `switch_model` **ajan aracı** (`delegation.rs:148`); UI model değişimi `update_bot` yolundan gider, route oluşturmaz. Route yazan iki yer: `delegation.rs:148`, `reroute.rs:111` |
| D8 | Test/kod referansları | `method_calls` → `acp/tests.rs:1019` (fixture bloğu 1000-1025); en yakın testler 1199/1282/1380/1467/1545; `PartialEq` → `kumo-proto/src/bot.rs:57-59` |
| D9 | Risk kapsamı | Tur-sonu compaction da aynı bump'ı yapıyor (`turn_loop.rs:533`, `external_turn.rs:812`) → sekans (a) tur içi / (b) tur sonu olarak ikiye ayrıldı |
| — | Yeni kanıt | `stored_session_id` (`manager.rs:277-283`) preset/cwd uyuşmazsa kimlik döndürmüyor; resume yolu `same_process_context` (`manager.rs:648-651`) koşuluna bağlı → Risk 1 madde 3b |
| — | Satır aralığı kaymaları | `external_sessions.rs` 66-94 · `external_turn.rs` 46-68 · `turn_entry.rs` 225-231 (tam yolla) |
| — | Doğrulama komutu | `cargo nextest run -p kumo-agent route` (+ `cargo test`); `route_` filtresi `stale_route_is_cleared…` testini kaçırır |
| — | Maliyet tablosu | Opsiyon (1) **~3 satır**; opsiyon (2) **1 test yeniden yazımı + 1 doğrulama** |

**Ayrıca (denetim dışı, V-R2 sonrası ölçüm):** çalışma ağacında eşzamanlı bir oturum Fix 1a'yı (`manager.rs` `load_or_new_session` resume dalı) ve Risk 2'nin (1)+(2) maddelerini (`update_bot_compaction` bump'ı kaldırıldı, `routing_fields_equal`/`stamp_moved_past` eklendi) uygulamış; commit edilmemiş. Bu belge o değişikliğin **doğrulama sözleşmesi** olarak da kullanılabilir.
