---
title: Computer Use Planı Değerlendirmesi — Bağımsız Kod Kanıtlı Denetim
date: 2026-12-13
status: research
tags: [core, security, mcp, computer-use, plan-review]
---

# Computer Use Planı Değerlendirmesi (2026-12-13)

## Soru / Amaç

[2026-12-13-computer-use-plan.md](2026-12-13-computer-use-plan.md) planının iddialarını
dayanak üç araştırma + kod gerçeğiyle bağımsız gözle doğrulamak/çürütmek:
faz sıralaması, 44→24 araç hedefi, onay üçlüsünün uygulanabilirliği, hız maddelerinin
gerçekçiliği, eksik riskler ve "Beklenti dürüstlüğü" bölümünün doğruluğu.

**Kural:** her bulgu `dosya:satır` kanıtlıdır. Sahip kararları tartışmaya açılmadı;
yalnız "karar kodda uygulanabilir mi / plandaki karşılığı doğru mu" denetlendi.
Kod değişikliği yapılmadı.

## Hüküm (özet)

Planın **yönü doğru, iskeleti sağlam**: ölçüm-önce disiplini, literatür sayılarını
KumoBot puanı gibi sunmama, etiketi "duvar değil levha" sayma ve sert taban fikri
üç dayanak raporla da uyumlu. Ancak planda **üç yük taşıyan yanlış/eksik** var:

1. **Faz 3'ün "kod değişikliği yok denecek kadar az" iddiası yanlış.**
   "Otomatik" modu bugün yok (davranış değil, isim değişikliği değil: yeni gate
   davranışı + model risk kararı mekanizması gerekir); sert sınıf tabanı kodda
   **hiç yok** ve gönder/öde/paylaş tıklama altında araç adından ayırt edilemez;
   Açık modun "denetim kaydı" bugün yalnız tracing log satırıdır, kalıcı (DB)
   kayıt değildir. Bkz. §3.
2. **Faz 1'in kendi madde listesi 24'e ulaşmıyor (27'de kalıyor) ve listedeki
   `get_screen_size` gizlemesi canlı kayıt probunu kırar.**
   `check_permissions`, `get_guide`, `set_window_frame` planda hiç anılmıyor;
   sayı ancak optimizasyon raporunun tam 16'lık listesiyle tutuyor. Ayrıca
   canlı shim hazırlık probu `get_screen_size`'ı herkese açık `call_tool`
   yoluyla çağırıyor — allowlist'ten çıkarmak kaydı `NotReady` yapar. Bkz. §2.
3. **Ön şart (kirli ağaç) artık geçersiz.**
   2026-12-13 ölçümü: `git status --porcelain` yalnız bu plan dosyasının
   kendisini (`??`) gösteriyor; dal `feat/computer-feedback-tools`, HEAD
   `4e5d116`. Middleware/schema WIP'i `e14aee8`/`4e5d116` ile commit'li.

Bunların dışında hız maddelerinin çoğu kodda karşılığıyla gerçekçi; planın
atladığı iki kalem var: **gate'in mutasyon başına tek post-okuması** (batch'in
asıl kazanç mekanizması, planda adsız) ve optimizasyon raporundaki
**effort/model kademesi + tarihçe budama** kalemlerinin sessizce düşürülmesi.

## 1. Faz Sıralaması

### Doğru olanlar

- **Faz 0 (ölçüm) gerçekten önce gelmeli.** Planın kendi itirafı: "Bugüne kadarki
  bütün sayılar rakip ve literatür ölçümleridir; KumoBot görev setinde ölçüm
  yoktur" ([plan:15](2026-12-13-computer-use-plan.md#L15)). Faz 1 ve Faz 2'nin
  verify'leri baza bağlı yazılmış ([plan:43](2026-12-13-computer-use-plan.md#L43),
  [plan:53](2026-12-13-computer-use-plan.md#L53)) — bu disiplin korunmalı.
  "Önce ucuz gizlemeyi yapalım" alternatifi savunulabilir görünür ama gizlemenin
  `get_guide` kaybı gibi regresyonlarını ancak baz ölçüm yakalar; ayrıca §2'deki
  probe kırılması gibi yan etkiler de ancak canlı baz koşumunda görünür.
- **Etiketin (Faz 4) sona kalması etki açısından savunulabilir:** etiket en zayıf
  katman (bkz. §6); asıl koruma Faz 1 kısıtı + Faz 3 kapısı. Kodda bugün
  `<untrusted_content>` sarmalı **yok** (grep: yalnız plan/raporlarda geçiyor,
  `crates/` altında yok) — yani Faz 4 tamamen yeni iş ve ertelenmesi güvenlik
  açık penceresi yaratmıyor, çünkü asıl koruma zaten kapıda.

### İtirazlar ve alternatif sıralama gerekçesi

1. **Sert sınıf tabanı ölçüm beklememeli.** Bugün `Rahat` seviyesinde bilgisayar
   yüzeyindeki **her** çağrı otomatik geçiyor ([policy.rs:51-56](../../crates/kumo-agent/src/policy.rs#L51-L56))
   — `kill_app`, `clipboard_write` ve "Gönder"e tıklama dahil. Master planın
   "sert sınıflar her seviyede korunur" vaadi
   ([master plan:113](2026-12-12-computer-use-master-plan.md#L113)) kodda
   karşılıksız. Bu bir güvenlik açığı; Faz 0'ın uzun görev seti bitene kadar
   bekletmek yerine, Faz 0 ile **paralel** kapatılacak ayrı bir dilim olmalı
   (bkz. §7).
2. **Etiketin ucuz iskeleti Faz 1 ile aynı anda konmalı.** Sarmalama (wrap) tek
   noktada — middleware/gate çıkışında tam sonuç metnini sarmak — Faz 2'nin
   diff/compact format değişikliklerinden bağımsızdır. Sonraya bırakılırsa
   format değişiklikleri sarmalama noktasını iki kez değiştirir. Öneri:
   sarmal iskeleti erken, datamarking deneysel kısmı ölçümle Faz 4'te.
3. **Faz 1'in iki yarısı ayrılmalı:** *gizleme* (tek kaynak: allowlist) ucuz ve
   düşük riskli; *birleştirme* (merge) middleware çevirisi + beş ayrı kod
   listesi gerektirir (bkz. §2). Plan ikisini tek fazda topluyor; gizleme önce,
   merge ölçümden sonra ayrı adım olmalı.

## 2. 44→24 Hedefi: Sayı Tutuyor mu, Kod Uyumlu mu?

### Sayı hesabı planda tutmuyor

Bugün: 39 allowlist ([mcp.rs:310-352](../../crates/kumo-proto/src/mcp.rs#L310-L352):
17 okuma + 22 eylem) + 5 sentetik ([mcp.rs:363-369](../../crates/kumo-proto/src/mcp.rs#L363-L369))
= **44** — planın "bugün 44"ü doğru. Sürücü 63'ü de doğru
([fixture](../../crates/kumo-mcp/tests/fixtures/cua-driver-tools-0.73.7.txt),
satır sayısı ölçümü: 63).

Ama planın Faz 1 madde listesi ([plan:38-40](2026-12-13-computer-use-plan.md#L38-L40))
şunları sayıyor: teşhis 2 (`health_report`, `debug_window_info`) + oturum 4 +
imleç kozmetiği 5 (`set_agent_cursor_*` ×4 + `get_agent_cursor_state`) +
ölçüm 2 (`get_cursor_position`, `get_screen_size`) = **13 gizli**; artı ayrı
madde `parse_visual_regions` = 14; birleştirmeler −3 (tıklama üçlüsü −2, tuş
ikilisi −1). **44 − 14 − 3 = 27, 24 değil.**

Optimizasyon raporunun 16'lık listesi ([rapor:343-350](2026-12-13-computer-use-arac-optimizasyon.md#L343-L350))
planda anılmayan üç aracı daha içeriyor: `check_permissions`, `get_guide`,
`set_window_frame`. Onlar da eklenirse 44 − 16 − 1(`get_screen_size` emilme,
raporda ayrı) − 3 = 24 tutuyor. **Sonuç:** 24 hedefi raporun listesiyle doğru,
ama plan metni listeyi eksik yazmış; Faz 1 verify'si ("tools/list'te 24 araç")
bu hâliyle madde listesinden geçilemez — plan düzeltilmeli.

### Araç araç kod uyumu

Gizleme mekanizması tek kaynaklı ve gerçek: `is_model_surface_tool_allowed`
([mcp.rs:413-428](../../crates/kumo-proto/src/mcp.rs#L413-L428)) hem advertise
([mcp_surface.rs:221-229](../../crates/kumo-agent/src/mcp_surface.rs#L221-L229):
"Advertise and dispatch share this verdict"), hem dispatch
([computer_gate.rs:1108-1113](../../crates/kumo-agent/src/computer_gate.rs#L1108-L1113)),
hem manager son kontrolü ([manager.rs:561-565](../../crates/kumo-mcp/src/manager.rs#L561-L565)),
hem proxy çağrı kapısı ([proxy.rs:187-193](../../crates/kumo-mcp/src/proxy.rs#L187-L193))
ve proxy `tools/list` filtresi ([proxy.rs:981-988](../../crates/kumo-mcp/src/proxy.rs#L981-L988))
tarafından kullanılıyor. Allowlist'ten çıkarmak iki yolda da (native + relay)
gizler ve çağırılamaz yapar. `allowlist∩yasaklı = ∅` testi de zaten var
([mcp.rs:1528-1595](../../crates/kumo-proto/src/mcp.rs#L1528-L1595) testleri).

| Araç | İç kullanım (grep, `crates/`) | Gizlenirse kırılır mı? |
|---|---|---|
| `health_report`, `debug_window_info`, `check_permissions`, `get_guide`, `get_session`, `list_sessions`, `get_agent_cursor_state` | Yalnız allowlist + fixture'da geçiyor; iç çağıran yok | Hayır |
| `get_cursor_position` | Yalnız allowlist + fixture + middleware test listesi ([tests.rs:1315](../../crates/kumo-mcp/src/computer_middleware/tests.rs#L1315)). Devral akışında **kullanılmıyor** — devralma kumod overlay + güvenlik kilidi tarafında, bu araçla değil | Hayır |
| `start_session`, `end_session` | İç çağıran yok. Otomatik başlatma sürücü oturumu açmıyor: kumod `activate_computer_session_for_bot` ([session.rs:2763-2775](../../crates/kumo-server/src/computer/session.rs#L2763-L2775)) clone kaydı/kullanılabilirliği yönetiyor; sürücü tarafında ilk çağrı implicit oturum açıyor (optimizasyon raporu cua dokümanı) | Hayır — otomatik başlatmayla çakışma yok |
| `set_agent_cursor_*` (×4) | İç çağıran yok (yalnız gate/liste testlerinde ad olarak) | Hayır |
| `get_screen_size` | **Canlı kayıt probu buradan geçiyor:** `mcp.call_tool(&probe_fqn, ...)` ([computer_registration.rs:1214-1235](../../crates/kumo-mcp/src/computer_registration.rs#L1214-L1235)), o da `call_tool_inner`'daki allowlist kapısından geçiyor ([manager.rs:637-638](../../crates/kumo-mcp/src/manager.rs#L637-L638)). Ephemeral prob (CLI üzerinden, [computer_registration.rs:991](../../crates/kumo-mcp/src/computer_registration.rs#L991)) allowlist'e bakmaz ama canlı kayıt probu bakar | **EVET — kırılır.** Clone `NotReady` olur, kayıt silinir. Çözüm: probu gate-bypass'lı internal yola taşımak (middleware'in kullandığı `invoke_raw` → `client.call_tool_raw`, [manager.rs:789-798](../../crates/kumo-mcp/src/manager.rs#L789-L798)) veya `get_screen_size`'ı allowlist'te tutup yalnız advertise'dan gizlemek — ama advertise/dispatch bugün aynı verdict'i paylaşıyor ([mcp_surface.rs:222-229](../../crates/kumo-agent/src/mcp_surface.rs#L222-L229)), yani bu da yeni ayrım işi |
| `parse_visual_regions` | Middleware dispatch kolu ipucu ekliyor ([mod.rs:788](../../crates/kumo-mcp/src/computer_middleware/mod.rs#L788), [mod.rs:1177](../../crates/kumo-mcp/src/computer_middleware/mod.rs#L1177)) | Hayır; ipucu yolu da gizlenir, kol ölü kalır. Katalog gelince yeniden açma şartı planda var, doğru |

### Birleştirmeler (merge) plandan pahalı

Plan "tıklama üçlüsü → `click{button, count}`; tuş ikilisi → `press_key{keys[]}`"
diyor ([plan:39](2026-12-13-computer-use-plan.md#L39)). Sürücü hâlâ ayrı araçlar
sunuyor (63 dokunulmuyor kararı); yani merge = middleware çevirisi. Dokunulacak
yerler (grep kanıtlı):

- batch adım enum'u `BATCH_ALLOWED_TOOLS` ([mod.rs:65-77](../../crates/kumo-mcp/src/computer_middleware/mod.rs#L65-L77)) — `double_click`, `right_click`, `hotkey` içeriyor;
- mutasyon listesi `is_mutation_tool` ([computer_gate.rs:601-621](../../crates/kumo-agent/src/computer_gate.rs#L601-L621));
- caption listesi `CAPTION_ACTION_TOOLS` ([mod.rs:84-94](../../crates/kumo-mcp/src/computer_middleware/mod.rs#L84-L94));
- şema artırımları click ailesi için ayrı ayrı ([schema.rs:153-167](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L153-L167)).

Uygulanabilir ama "iki parametre ekle" değil; optimizasyon raporunun P1 notundaki
"eski adlar middleware'de alias kalır" ([rapor:358](2026-12-13-computer-use-arac-optimizasyon.md#L358))
plana taşınmamış. Merge gizlemeden ayrı faz/adım olmalı (§7).

Küçük eksik: `verify_state` planın hiçbir listesinde anılmıyor (raporda
"Kalsın (koşullu)", [rapor:304](2026-12-13-computer-use-arac-optimizasyon.md#L304));
24 hesabında kalıyor sayılıyor ama planda belirsiz. `get_guide` gizlenirse guide
metninin prompt'a gömülmesi (rapor:305) planda yok — modelin araç kullanım
rehberinin bir kısmı kaybolur; Faz 0 bunu ölçer ama trade-off planda yazılı değil.

## 3. Onay Üçlüsü Uygulanabilir mi?

### Mevcut eşleme gerçeği

Bugün üç seviye var: `Rahat`/`Sor`/`Siki` ([bot.rs:518-523](../../crates/kumo-proto/src/bot.rs#L518-L523)),
varsayılan `Rahat` ([bot.rs:568-571](../../crates/kumo-proto/src/bot.rs#L568-L571)).
Gate davranışı: `Rahat` → otomatik geç + audit; `Sor`/`Siki` → her çağrıda
`ComputerAction` kartı ([policy.rs:41-57](../../crates/kumo-agent/src/policy.rs#L41-L57)).
`Sor ≡ Siki` bugün birebir aynı (test: [policy.rs:952](../../crates/kumo-agent/src/policy.rs#L952)
"Siki asks exactly like Sor"). UI etiketleri: Rahat / "Önce sor" / "Sıkı"
([computer_labels.rs:35-39](../../apps/kumo-rune/src/computer_labels.rs#L35-L39)).

Planın eşlemesi ([plan:16-20](2026-12-13-computer-use-plan.md#L16-L20)) bu tabloya
şöyle oturur: **Açık ≡ Rahat** (dürüst), **Her şeyi sor ≡ Sor** (dürüst),
**Otomatik ≡ ?** — boşta kalan tek seviye `Siki`, ama `Siki` bugün `Sor` demek.
Yani Otomatik, bir seviyenin **davranışının yeniden tanımlanması**dır; plandaki
"yeni isim dışında değişiklik yok" iması ve Faz 3'ün "Kod değişikliği yok
denecek kadar az" cümlesi ([plan:58](2026-12-13-computer-use-plan.md#L58)) bu
yüzden yanlış.

### "Otomatik: model riskine karar verir" mekanizması kodda yok

Kodda risk sınıflandırıcı / model risk beyanı alanı **bulunamadı** (grep:
`classifier|risk_score|RiskClass|auto_review` → yalnız alakasız eşleşmeler).
Kendi bilinçli reddi de kodda yazılı: "no tool-risk classification exists in the
proto contracts... reads such as `browser_snapshot` prompt at `Sor`/`Siki` too"
([policy.rs:22-25](../../crates/kumo-agent/src/policy.rs#L22-L25)). Otomatik mod
için seçenekler ve bedelleri:

- **Modelin çağrıya risk beyanı eklemesi** (yeni şema alanı): enjeksiyon altında
  beyanın kendisi de enjekte metinden beslenir — plan bunu görüp sert tabanı
  koyuyor, doğru içgörü; ama beyan alanı + gate mantığı + prompt değişikliği
  gerekir.
- **Ayrı classifier LLM çağrısı:** her çağrıda ek inference — Faz 2 hız
  hedefiyle çelişir, planda yok.
- **Araç-sınıfı deterministik tablo** (okuma geçer, mutasyon sorar): en ucuzu
  ama kodun bilinçli reddettiği sınıf — ve aşağıdaki sert-tabon sorununu çözmez.

Hangisi seçilirse seçilsin bu yeni tasarım işidir. Plan Faz 3'ü "kayıt + isim"
olarak sunuyor; gerçek kapsam: şema/gate/prompt + testler. **Bu, planın en büyük
kapsam hatası.**

### Sert sınıf tabanı: araç adından tespit edilemez (yük taşıyan bulgu)

Plan: "Sert sınıf listesi (gönder/sil/öde/paylaş/yayınla, kimlik değiştirme,
shell komutu) bu modda da sorulur" ([plan:18](2026-12-13-computer-use-plan.md#L18))
ve "Sert sınıflar her seviyede sorulur" ([plan:61](2026-12-13-computer-use-plan.md#L61)).

Kod gerçeği:

- **Shell kısmı zaten var:** `shell_exec` her zaman `ShellExec` kartından
  geçiyor, seviye `Rahat` olsa bile ([tool_exec.rs:174-195](../../crates/kumo-agent/src/tool_exec.rs#L174-L195));
  desen izni de çalışıyor ([policy.rs:129-162](../../crates/kumo-agent/src/policy.rs#L129-L162)).
  Planın Faz 3 verify'si ("Rahat'ta shell kartı çıkar") bu yüzden bugün de geçer.
- **Kimlik değiştirme kısmı kısmen var:** hassas forma yazma reddediliyor
  ([computer_gate.rs:1182-1198](../../crates/kumo-agent/src/computer_gate.rs#L1182-L1198));
  eleman adı desenleri `SENSITIVE_NAME_PATTERNS` ([computer_gate.rs:193-202](../../crates/kumo-agent/src/computer_gate.rs#L193-L202)).
- **Gönder/öde/paylaş kısmı araç adından tespit EDİLEMEZ:** bu eylemler
  `click`/`press_key` altında, hedef elemanın anlamına bağlı. Kodda en yakın
  mekanizma eleman adı desenleri (şu an yalnız şifre alanları için). "Gönder/Send/
  Öde/Pay" desenleri eklemek label-heuristic'tir: çok dil, ikonsuz butonlar,
  değişken label'lar → yanlış negatif (atlanır) ve yanlış pozitif (her "Öde"
  kelimesi içeren menü sorulur) üretir. Plan bu tespiti varmış gibi yazıyor ve
  verify'i yalnız shell kartıyla sınırlıyor ([plan:63](2026-12-13-computer-use-plan.md#L63))
  — click-send sert sınıfı için hiç test yok.

Yani sert tabanın **araç-seviyesi çekirdeği** uygulanabilir
(`kill_app`, `clipboard_write` ve shell; mutasyon listesi zaten var:
[computer_gate.rs:601-621](../../crates/kumo-agent/src/computer_gate.rs#L601-L621)),
ama **click-send/öde tabanı ayrı spike + heuristik + hata oranı ölçümü** ister.
Plan bunu Faz 3'e tek maddede gömüyor; ayrılmalı (§7).

### Açık mod audit kaydı: bugün kalıcı değil

`Rahat` audit'i `tracing::info!` satırıdır; kod kendi yorumunda açık yazar:
"Tracing-only audit record (**no DB row**; durable decision log is a
later-phase decision)" ([policy.rs:193-210](../../crates/kumo-agent/src/policy.rs#L193-L210)).
Plan Açık için "denetim kaydı (audit) yine tutulur" ve Otomatik düşük-risk için
"(kayıt tutulur)" diyor ([plan:18-19](2026-12-13-computer-use-plan.md#L18-L19)).
Log satırı rotasyonlu dosyaya yazılsa bile sorgulanabilir kalıcı kayıt değildir;
durable audit satırı yeni store işidir. (Karşılaştırma: `Sor` kartları kalıcı
approval satırı yazıyor, maskeli payload ile — [policy.rs:220-224](../../crates/kumo-agent/src/policy.rs#L220-L224).)

### Planda zaten doğru yazılanlar

- `run_script` açılmayacak kararı kodla birebir uyumlu ve zaten uygulanmış:
  desen ailesi `run`+`script`'i yasaklıyor ([mcp.rs:279-298](../../crates/kumo-proto/src/mcp.rs#L279-L298)),
  allowlist'te yok.
- Şifre hattı sabit: güvenli form kapısı + sır satırı ([computer_gate.rs:50-52](../../crates/kumo-agent/src/computer_gate.rs#L50-L52)).
- Desen izinleri UI'ı **zaten var**: ayarlar listesi deseni gösteriyor, tek tıkla
  geri alıyor ([tool_policies.rs:76-155](../../apps/kumo-rune/src/settings/tool_policies.rs#L76-L155),
  geri alma komutu [worker.rs:1254-1262](../../apps/kumo-rune/src/lib/worker.rs#L1254-L1262)).
  Plan Faz 3'teki "UI'da netleşir" maddesi büyük ölçüde yapılmış işi yeniden
  vaat ediyor.
- Shell desen riski küçük ama gerçek: desensiz (NULL) grant "tüm çağrılar"
  demek ve UI bunu dürüstçe yazıyor ([tool_policies.rs:36-41](../../apps/kumo-rune/src/settings/tool_policies.rs#L36-L41));
  ama desenin *token-boundary prefix* olduğu (örn. `cargo test` deseninin
  `cargo test --release`'i de geçirdiği, `cargo test; rm...`'i reddettiği —
  [policy.rs:434-439](../../crates/kumo-agent/src/policy.rs#L434-L439)) kullanıcıya
  açıklanmıyor. Plan bu UI aynen kalacaksa bile not etmeli.

## 4. Hız Maddeleri: Kod Karşılığı ve Gerçekçilik

| Plan maddesi | Kod gerçeği | Hüküm |
|---|---|---|
| Batch varsayılan yol, `observe_after` ile toplu doğrulama ([plan:47](2026-12-13-computer-use-plan.md#L47)) | `batch_actions` var: max 20 adım/25 genişletilmiş ([mod.rs:43-44](../../crates/kumo-mcp/src/computer_middleware/mod.rs#L43-L44)), `observe_after` varsayılanı **false** ([schema.rs:207](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L207)). Ayrıca gate mutasyon başına **zaten tek post-okuma** yapıyor ([computer_gate.rs:1322](../../crates/kumo-agent/src/computer_gate.rs#L1322)) — batch çağrısı da bir mutasyon sayıldığı için batch'in **asıl kazancı bu post-okumanın çağrı başına bir kez** olması. Batch prompt varsayılanı değişikliği ucuz (prompt/şema açıklaması) ama planda gate post-okuması hiç anılmıyor; `observe_after=true` eklenirse gate post-okumasıyla **çift okuma** riski var — plan bunu netleştirmeli | Gerçekçi; mekanizma adı yanlış/eksik |
| Fotoğraf kısma, `include_screenshot: false`, 1280×720 ön-küçültme ([plan:48](2026-12-13-computer-use-plan.md#L48)) | Model fotoğrafı zaten politika kapılı: `visual_input` opt-in + vision desteği yoksa görsel iletilmiyor ([tool_exec.rs:442-451](../../crates/kumo-agent/src/tool_exec.rs#L442-L451)); gate post-okuması `include_screenshot`'u bu politikaya bağlıyor ([computer_gate.rs:1351](../../crates/kumo-agent/src/computer_gate.rs#L1351)). Kalan: `scroll_into_view` varsayılanı hâlâ **true** ([schema.rs:293](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L293)) ve modelin elle `get_window_state include_screenshot:true` çağrıları. **Ön-küçültme kodda yok** — yeni iş (görüntü yolu middleware/gate). Token sayısı (~1.000-1.800) literatürden (optimizasyon raporu §9.3), planda ölçüm şartı var, dürüst | Kısmen zaten var; küçültme yeni iş, planda iş olarak yazılmamış |
| `compact` sık kullanılan yol + diff ([plan:49](2026-12-13-computer-use-plan.md#L49)) | `compact` var, varsayılanı **false** ([schema.rs:92-99](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L92-L99), testi [schema.rs:574-586](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L574-L586)); gate post-okumada compact'ı koruyor ([computer_gate.rs:1338](../../crates/kumo-agent/src/computer_gate.rs#L1338)). Diff dönüşü yok — yeni iş. %22 bulgusu tek çalışma, plan bunu yazıyor ([plan:49](2026-12-13-computer-use-plan.md#L49)) | Gerçekçi; varsayılan çevirme ucuz, diff ayrı iş |
| `wait_for_change` hafifletme ([plan:50](2026-12-13-computer-use-plan.md#L50)) | Kodda yazılı: 250ms taban çünkü her yoklama tam `get_window_state` yürüyüşü ([schema.rs:272](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L272), [wait_scroll.rs:189-192](../../crates/kumo-mcp/src/computer_middleware/wait_scroll.rs#L189-L192)); iç okumalar screenshotsuz ama yine tam ağaç. Revision-only probe sürücüde yok (`verify_state` var ama ucuz probe olduğu doğrulanmadı); UIA event yolu planda açık soru — doğru | Gerçekçi ve dürüst; etki büyüklüğü bekleme süresi baskın görevlerde |
| Isıtma öne çekme ([plan:51](2026-12-13-computer-use-plan.md#L51)) | İki yol ayrımı planda yok: **native yol**da oturum aktivasyonu ilk driver çağrısından zaten önce koşuyor ([tool_exec.rs:416-429](../../crates/kumo-agent/src/tool_exec.rs#L416-L429) `notify_computer_activity` → [control.rs:103-112](../../crates/kumo-agent/src/control.rs#L103-L112)); kayıt sırasında clone zaten spawn+probe ediliyor. **Proxy (relay) yolu**nda sürücü ilk izinli istekte lazy spawn oluyor ([proxy.rs:863-866](../../crates/kumo-mcp/src/proxy.rs#L863-L866)) — ısınma maddesi fiilen yalnız burası için geçerli. "İlk gözlemin" öne çekilmesi ayrıca taze-okuma kilidini ([computer_gate.rs:1165-1169](../../crates/kumo-agent/src/computer_gate.rs#L1165-L1169)) gevşetmemeli | Kısmen zaten var (native); plan yol ayrımı yapmadan yazmış |

**Atlanan büyük kalemler:**

1. **Gate post-okuma maliyeti** (yukarıda): mutasyon başına bir tam okuma +
   3sn bütçe ([computer_gate.rs:73-74](../../crates/kumo-agent/src/computer_gate.rs#L73-L74)).
   Batch bunu amortize ediyor; planın hız modeli bunu saymadan tur sayısına
   bağlanmış. Etki Faz 0'da ayrıca ölçülmeli (post-okuma süresi ayrı sayaç).
2. **Effort/model kademesi** (optimizasyon raporu §9.7 #3,
   [rapor:497](2026-12-13-computer-use-arac-optimizasyon.md#L497)): planda hiç
   yok. Kodda bot başına effort config'i var ([bot.rs:71](../../crates/kumo-proto/src/bot.rs#L71),
   model başına efforts haritası [api.rs:169](../../crates/kumo-proto/src/api.rs#L169)).
   Düşürmek savunulabilir (kapsam) ama plan düşüşü not etmiyor — YAGNI notu eksik.
3. **Tarihçe budama** (rapor Ek 6): görsel girdi açıkken eski karelerin toplu
   budanması — planda yok. `visual_input` varsayılan kapalı olduğu için etkisi
   sınırlı; yine de sessiz düşüş.
4. **Prompt-cache sabitliği:** araç listesi değişimi (44→24, merge) oturum
   içinde sabit tutulmazsa cache bozulur (optimizasyon §1.3; proje kuralı:
   dinamik içerik system prompt başına yazılmaz). Faz 1 verify'inde yok.

## 5. Planda Eksik Risk / Konular

1. **Kirli ağaç ön şartı bayat** (§Hüküm 3): ağaç temiz; ön şart kapatılmalı,
   Faz 1'i bloklamıyor.
2. **Çok monitör hâlâ açık:** `list_screens` sentetiği canlı kodda Win32 ile
   enumere ediyor ([screens.rs:199-234](../../crates/kumo-mcp/src/computer_middleware/screens.rs#L199-L234),
   karışık-DPI uyarısı [schema.rs:324](../../crates/kumo-mcp/src/computer_middleware/schema.rs#L324)).
   Ama sürücü koordinat uzayının çok monitörde canlı doğrulaması yok
   ([rakip analiz:287](2026-12-13-computer-use-rakip-fark-analizi.md#L287) "çok-monitör
   doğrulanmadı"). Plan `get_screen_size`'ı `list_screens`'e yaslayıp gizlemeyi
   öneriyor — çok monitörlü makinede koordinat tıklama riski ölçülmeden Faz 1'e
   gömülmemeli. Faz 0 görev setine çok-monitör görevi (ya da tek-monitör sınırı)
   açıkça yazılmalı.
3. **Perception kataloğu:** gizleme kararı doğru, ama plan "katalog gelince aç"
   dışında deferred-tier davranışını (oturum başında sabit liste) yazmıyor.
   Middleware kolu gizlenince ölü kalıyor; temizlik maddesi yok.
4. **Shell desen izinleri:** UI var (§3), ama desen semantiğinin
   (token-boundary prefix, desensiz = hepsi) kullanıcıya anlatımı eksik.
   Faz 3 verify'si canlı kartı test ediyor; desen genişliği regresyon testi yok.
5. **`get_guide` kaybı ve prompt rehberliği:** gizlenirse modelin araç kullanım
   bilgisi yalnız driver açıklamalarına kalıyor; plan bunu not etmiyor (§2).
6. **Faz 0'ın maliyeti:** görev seti canlı bot + model koşumu gerektirir;
   plan süreyi/bütçeyi (15 ve 50 adım × görev sayısı × model fiyatı) hiç
   yazmıyor. "Kod değiştirmez" doğru ama "maliyetsiz" değil.
7. UWP hedefleri fail-closed reddediliyor ([computer_gate.rs:1171-1175](../../crates/kumo-agent/src/computer_gate.rs#L1171-L1175));
   Faz 0 görev seti UWP uygulaması içerirse ölçüm yanlı çıkar — plan kapsam notu yok.

## 6. "Beklenti Dürüstlüğü" İddiaları

| İddia ([plan:72-75](2026-12-13-computer-use-plan.md#L72-L75)) | Hüküm |
|---|---|
| "Kısa net görevlerde bugün de çalışılıyor" | **Desteksiz genelleme.** Eldeki kanıt tek canlı örnek (Calculator post-state PASS, [rakip analiz:35](2026-12-13-computer-use-rakip-fark-analizi.md#L35)) ve benzeri günlük kayıtları; görev seti ölçümü yok — planın kendi Faz 0 gerekçesiyle çelişiyor. "Tekil canlı örnekler var" diye yazılmalı |
| "%61-65 OSWorld bandı model+araç birlikte ölçümü" | **Doğru ama eksik çerçeve.** %61,4 Sonnet 4.5 (100 adım koşullu) + %64,7 GPT-5.3-Codex (adım bütçesi doğrulanmadı) — bant doğru. Ama Opus 5.5 %81,8 **partial** (OSWorld 2.1, sürüm farklı) anılmıyor; rakip raporu "sürüm aynı olmayınca sıralama kurulmaz" diye uyarıyor ([rakip analiz:185-187](2026-12-13-computer-use-rakip-fark-analizi.md#L185-L187)). Plan bandı daraltırken partial'ı dışarıda bırakmanın gerekçesini yazmalı |
| "Uzun çok-uygulamalı işler literatürde bile pahalı ve zayıf" | **Destekli:** OSWorld-Human 2,7-4,3× adım, sürenin >%50'si planlama (optimizasyon §9.1); CoACT çoklu uygulama %47,87 (kod-güvenlik §4.1) |
| Faz 4 dürüst sınırları: sözel ~%50-60 etkisiz, ayraç yarıya, datamarking %1-88 ([plan:68](2026-12-13-computer-use-plan.md#L68)) | **Destekli:** Spotlighting + bağımsız tekrar ile birebir ([kod-güvenlik §2.1](2026-12-13-computer-use-kod-calistirma-guvenligi.md#L114-L139)). Küçük not: %1 alt sınırı GPT-4 laboratuvar koşulu; KumoBot modellerinde ölçülmedi — plan "modele göre değişir" diyor, yeterli |
| "Kazanç hız ve seçim doğruluğunda" ([plan:74](2026-12-13-computer-use-plan.md#L74)) | **Yön olarak destekli, büyüklük taşınamaz** — raporların kendi uyarılarıyla uyumlu (RAG-MCP yüzlerce araçlık havuz; Anthropic iç ölçümü). Plan Faz 0 ile ölçme şartını koyuyor, tutarlı. Ama Faz 1 gerekçesindeki "ölçülmüş şekilde yükseliyor" ([plan:41](2026-12-13-computer-use-plan.md#L41)) ifadesi bu uyarıyı taşımıyor |

## 7. Düzeltilmiş Faz Sıralaması Önerisi

| Adım | İş | Fark / gerekçe |
|---|---|---|
| 0 | Ön şartı kapat (ağaç temiz — ölçüldü) + **kısa** Faz 0 bazı: yalnız 15-adımlı kısa görevler, tur/token/seçim-hatası + post-okuma süresi sayaçları ayrı | Planın "önce ölç"ü doğru; ama tam 50-adımlı uzun set erken aşamada kilitlemesin. Çok-monitör ve UWP kapsam notu görev setine yazılsın |
| 0.5 (yeni, Faz 0 ile paralel) | **Sert taban çekirdeği + durable audit:** araç-seviyesi taban (`kill_app`, `clipboard_write`, shell zaten var) her seviyede sorulur; Açık/Otomatik için DB audit satırı. Click-send/öde heuristiği ayrı spike olarak işaretlenir (label desenleri + hata oranı ölçümü) | Güvenlik açığı ölçüm beklememeli; planın Faz 3'ü bunu isimlendirmeye gömmüş |
| 1a | **Yalnız gizleme** (16 araç, rapor listesinin tamamı; `get_screen_size` probu internal yola taşınarak) + etiket sarmal iskeleti aynı middleware çıkış noktasından | Probe kırılması düzeltilmeden gizleme yapılmaz; sarmal ucuzken konur |
| 1b | **Birleştirmeler** (click/press_key çevirisi; batch enum, mutation/caption listeleri, şema artırımları birlikte) — Faz 0 bazına göre ölçülerek | Gizlemeden ayrı risk; plan tek fazda topluyor |
| 2 | Hız: batch prompt varsayılanı (gate post-okuması sayacıyla) → `scroll_into_view` default çevirme → `compact` default/prompt → diff → `wait_for_change` hafif probe → proxy lazy-spawn ısınması (native'de zaten var, yol ayrımı yazılarak). Effort kademesi ve tarihçe budama ya plana madde ya da açık "kapsam dışı" notu | Plan maddeleri korunur; atlanan kalemler ya eklenir ya bilinçli düşülür |
| 3 | Onay üçlüsü tam tasarımı: Otomatik için risk kararı mekanizmasının seçimi (beyan alanı? deterministik tablo?), isimlendirme, Şiki'nin yeniden tanımı. ADR yazımı ayrıca sorulur (plan doğru yazmış) | "Kod yok denecek kadar az" yerine gerçek kapsam yazılmalı |
| 4 | Etiket etkinliği: datamarking + kırmızı test ([plan:70](2026-12-13-computer-use-plan.md#L70) verify'si aynen) | Planın verify şablonu iyi; sarmal iskeleti 1a'da konduğu için bu faz yalnız ölçüm/etkinlik |

## Doğrulanmayan Noktalar

- UIA event aboneliğinin cua-driver 0.73.7 MCP yüzeyinde olup olmadığı —
  dokümanda yok, planda açık soru olarak kalması doğru.
- `verify_state`'in ucuz probe olarak kullanılıp kullanılamayacağı — ölçülmedi.
- Click-send label heuristiğinin yanlış-negatif oranı — bu değerlendirmede
  ölçülmedi, spike konusu.
- Çok monitörde sürücü koordinat uzayı — canlı kanıt yok (§5.2).
- Tracing log dosyasının kumod'da kalıcılık/rotasyon süresi — durable audit
  yerine geçip geçmeyeceği bu çalışmada ölçülmedi; kod yorumu "DB satırı yok"
  dediği için hüküm buna dayanıyor.

## Kaynaklar

Plan ve dayanak raporlar:

- [2026-12-13-computer-use-plan.md](2026-12-13-computer-use-plan.md)
- [2026-12-13-computer-use-rakip-fark-analizi.md](2026-12-13-computer-use-rakip-fark-analizi.md)
- [2026-12-13-computer-use-arac-optimizasyon.md](2026-12-13-computer-use-arac-optimizasyon.md)
- [2026-12-13-computer-use-kod-calistirma-guvenligi.md](2026-12-13-computer-use-kod-calistirma-guvenligi.md)
- [2026-12-12-computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md)

Kod kanıtları (hepsi bu çalışmada okundu/grep'lendi):

- `crates/kumo-proto/src/mcp.rs` — allowlist/sentetikler/yasaklı desen
- `crates/kumo-proto/src/bot.rs` — `ComputerPermissionLevel`, effort config
- `crates/kumo-agent/src/policy.rs` — ComputerAction kapısı, audit, desen eşleme
- `crates/kumo-agent/src/tool_exec.rs` — shell_exec kapısı, aktivasyon, görsel politika
- `crates/kumo-agent/src/computer_gate.rs` — mutasyon listesi, güvenli form, post-okuma
- `crates/kumo-agent/src/mcp_surface.rs` — advertise/dispatch ortak verdict
- `crates/kumo-mcp/src/computer_middleware/{mod,schema,wait_scroll,screens}.rs` — batch/wait/compact/perception/list_screens
- `crates/kumo-mcp/src/computer_registration.rs` — canlı shim `get_screen_size` probu
- `crates/kumo-mcp/src/manager.rs` — son kapı, `invoke_raw` internal yolu
- `crates/kumo-mcp/src/proxy.rs` — relay lazy spawn, tools/list filtresi
- `crates/kumo-server/src/computer/session.rs` — otomatik oturum aktivasyonu
- `apps/kumo-rune/src/settings/tool_policies.rs` — desen izinleri listesi/geri alma
- `git status` (2026-12-13): yalnız bu değerlendirme öncesi plan dosyası untracked; dal `feat/computer-feedback-tools`, HEAD `4e5d116`

---

## Bağımsız doğrulama (ana ajan, 2026-12-13)

Yukarıdaki bulgular ana ajan tarafından kodda tek tek doğrulandı.

**Doğrulananlar (kodla teyitli):**

- `Sor ≡ Siki` tek kol, tek davranış: `policy.rs:53`. Otomatik mod bugün yok.
- Kalıcı onay kaydı yok, yalnız `tracing::info!`: `policy.rs:194-208` (yorum açıkça "no DB row ... later-phase decision").
- Sert sınıf tabanı (gönder/sil/öde/paylaş) kodda **yok**. Tek hassasiyet sınıflandırması şifre alanları için: `computer_gate.rs:193-220`. `SEND|DELETE|PAY|publish|dangerous` grep'inde eşleşme yok.
- `get_screen_size` canlı sağlık probudur: `computer_registration.rs:19, 727, 799, 1214-1222`; gizlenirse clone `NotReady` olur.
- Plan listesi eksik yazılmış: başlıkta 16 araç, sayılanlar 13 (`check_permissions`, `get_guide`, `set_window_frame` isimsiz). **16 sayısıyla 24 hesabı tutuyor** (44-16=28, parse -1 = 27, birleştirme -3 = 24); eksik olan yalnız liste metni.

**Ana ajanın eklediği dört yeni bulgu:**

1. `COMPUTER_READING_SECTION_LEN = 17` sabit indeksi (`proxy.rs:233`) allowlist'in Okuma/Eylem bölüm sınırını taşır; birleştirme veya araç çıkarma bu indeksi kaydırır ve mutasyon sınıflandırması sessizce bozulur (`proxy.rs:557-582`, proto testi 39'a pinli). Birleştirme işi "iki parametre" değil, sabit-indeksli bölümleme sözleşmesinin yeniden yazımı.
2. Üçüncü mod tasarım gerilimi: "model riskine kendi karar versin" modele sorularak yapılırsa her eylemde **ekstra model turu** demektir; bu Faz 2'nin (tur sayısını azalt) tam tersi. Öneri: risk kararı aracın kendi argümanında gelsin (opsiyonel `risk` alanı), ekstra tur olmasın; sert taban bu argümandan bağımsız değerlendirilsin.
3. "Her şeyi sor" modu okumaları da soruyor (`policy.rs:22-25`, "deliberately no read-only exemption"). Bu seçenek pratikte botu kullanılamaz kılar; okuma muafiyeti ayrıca netleştirilmeli.
4. Bugünkü `Rahat` davranışı istenen `Açık` mod ile aynıdır (ikisi de sormaz); tek fark audit satırı. Üç modun gerçek yeni işi `Otomatik` modunu yaratmak ve `Açık`ı audit'ten ayırmak.
