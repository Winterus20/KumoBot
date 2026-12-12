# Araştırma: Genel Tarama — Rakip Durumu ve "Alabileceklerimiz" (2026-12-12)

Kapsam: yalnız araştırma; kod/genel tarama ürün seviyesinde. Önceki iki araştırma tekrar sayılmaz, üstüne çıkar:
[çalışma görünürlüğü](2026-12-12-calisma-gorunurlugu-rakip-arastirmasi.md) (presence deseni) ve
[ayarlar overhaul](2026-12-12-ayarlar-overhaul-arastirmasi.md) (ayar iskeleti + kalıcılık).
Bu oturumda bitenler (çalışma görünürlüğü P0, ayarlar overhaul dalga 1–2, model seçici hızı, simgeler) ve yolda sayılan şeritler (Rune hata görünürlüğü, Kilo birleştirme) **tekrar önerilmez**; tabloya eksik olarak da yazılmaz.

## Rakip kümesi (beyindeki mevcut araştırmalardan)

| Rakip | Bu beyinde geçtiği yer | Bu turda birincil kaynakla doğrulandı mı |
| :--- | :--- | :--- |
| OpenBot (nightly-labs) | çalışma görünürlüğü, ayarlar, görsel karşılaştırma, avatar planı | Evet — README, TROUBLESHOOTING, CHANGELOG |
| MausBot / OpenMausBot | çalışma görünürlüğü, ayarlar, görsel karşılaştırma, avatar planı | Evet — docs.openmausbot.com (providers, configuration, first-bot, quick-tour, bots-and-tasks, automation, troubleshooting, approvals, attachments, skills, voice-and-memory, permissions) |
| Grok (xAI) — Build TUI + Grok Bot | çalışma görünürlüğü, ayarlar, provider araştırmaları, ajan-servis formları | Evet — docs.grok.com (Build overview/dashboard/permissions/modes/sessions/background-tasks, Grok Bot overview) |
| Hermes Agent (Nous Research) | ajan-servis-formları Ek 2 | Evet — resmî repo README |
| OpenClaw | ajan-servis-formları Ek 2, ACP rakip desenleri planı | Evet — resmî repo README |
| Yuki | 2026-12-11 görsel karşılaştırma (kullanıcı ekranı) | Hayır — URL yok; **kaynak iddiası**, bu rapor hiçbir öneriyi Yuki'ye dayandırmaz |
| LibreChat, Open WebUI, Cherry Studio, LM Studio, Ollama | 2026-12-10/11 model-seçici araştırmaları | Bu turda yeniden açılmadı — önceki sentezler model seçimi konusunu kapattığı için tekrar sayılmadı |

## KumoBot genel taraması (ürün seviyesi, bu ağaçtaki kod grep'leriyle)

- **Sohbet akışı:** gönder → Phase-0 presence satırı (yuva ayrılmış) → stream → thinking/tool blokları → worked özeti. Hata satırında retry çipi var. Tur başına tek sohbet (`bot_id` tabanlı, session kavramı yok).
- **Model seçici:** iki panelli (sağlayıcı rayı + modeller), liste önbelleği, seviye yoklaması — var.
- **Sağlayıcılar:** katalog kartları, arka plan kurulum/güncelleme işi + canlı çıktı + iptal, giriş akışları ve test/modeller butonları — var. Kartta "tanılamayı kopyala" yok.
- **Ayarlar:** dalga 1–2 sonrası sol-nav iskeleti + `rune-prefs.json` kalıcılığı (tema, stick-bottom vb.) — var. Vault'ta arama var; satırda son kullanım / kullanan bot bilgisi yok.
- **Bot paneli:** sistem talimatı, eklentiler, delegasyon, görünüm, tehlike bölümleri var. Hafıza bölümü, şablonlar, "yeni bot varsayılanları" yok. Sağ panelin İş sekmesi bunu dürüstçe yazıyor: *"No routines or threads are faked — the model has neither (one conversation per bot)"* (`apps/kumo-rune/src/chat/right_panel.rs:101-104`).
- **Onaylar:** sohbet kartı (3 aksiyon) + satır rozeti var; "Her zaman izin ver" Ask→Auto moduna çeviriyor (geniş kapsam). İzin listesi ekranı ve dar kapsamlı kalıcı izin yok.
- **Boş durum / ilk çalıştırma:** hero + starter çipleri + sağ panel "Dene" kartları var; ilk çalıştırma sihirbazı yok (kodda onboarding/welcome karşılığı 0 sonuç). Boş kurulum botsuz açılıyor.
- **Kullanım:** kota pencereleri ("% kaldı" + yenilenme zamanı) ve sağlayıcı toplamları var; sohbet bağlam yüzdesi ve "şimdi sıkıştır" aksiyonu grep'te yok (doğrulanmalı: sunucu bağlam bilgisi yüzeye çıkıyor mu).
- **Mesaj yüzeyi:** kopyala/alıntı/pin/reaksiyon ve sohbet içi arama yok; oturumda gönderilen görsele thumbnail var. Mesaj saati başlığı yok.
- **Kuyruk:** FIFO şerit + Düzenle/İptal var; sıralama, duraklat/sürdür, "şimdi gönder" yok.
- **Eksik altyapılar:** zamanlayıcı/rutin (crate'lerde cron/schedule karşılığı yok), ses (mikrofon ikonu tanımlı, tüketicisi yok), beceri kavramı (eklentilerde izi yok), bilgisayar/tarayıcı kontrolü (Bilgisayar kartı yalnız daemon durumu gösterir).

## 1. Rakip envanteri (birincil kaynaklı, kısa)

### OpenBot — nightly-labs/openbot

- Ajan başına hazır çalışma alanı + bağımsız sohbet; prompt'la ajan oluşturma/düzenleme, kaydetmeden önce **bölüm bölüm inceleme**; bölüm incelemesinde avatar ve talimatlar düzenlenebilir. ([README](https://github.com/nightly-labs/openbot/blob/main/README.md), "What works")
- FIFO mesaj kuyruğu: duraklat/sürdür/iptal + çökme-güvenli kalıcılık. (README)
- Ajanlar arası mesajlaşma + paylaşılan kanal sohbetleri tek görev sahibi + Stop/Resume/Reassign/Archive/Restore denetimleriyle. (README)
- Ajan başına bağlam izleme + uzun konuda otomatik sıkıştırma öncesi uyarı; "Compact now" aksiyonu. (README; [CHANGELOG](https://github.com/nightly-labs/openbot/blob/main/CHANGELOG.md) düzeltme kaydı)
- Yönetilen CLI indirme (seçince indir), saatlik yeni sürüm kontrolü, sağlayıcı kartında **Check for updates** ve hata durumunda **Copy diagnostics**. (README "Agent setup"; [TROUBLESHOOTING](https://github.com/nightly-labs/openbot/blob/main/docs/TROUBLESHOOTING.md) "Report a problem")
- Özel OpenAI-uyumlu uçlar + yerel model sunucu algılama (Ollama, LM Studio). (README)
- Gömülü tarayıcıda ajan kenarı: sayfada ne yaptığını gösteren bar + **Take over**; kullanıcı devralınca ajan bekler, geri alınca sayfayı yeniden okur. (CHANGELOG 0.88.0)
- Yerel beceri kütüphanesi: ajan iş akışından `SKILL.md` yazar, kütüphaneye kaydedilir, diğer ajanlar ekler; revizyon korunur, güncellenince **Update çipi**, değiştirilmiş kopya korunur. Örnek istemle **Try skill** taslağa ekler (göndermez). (README "Local skills" + "Marketplace launch catalog")
- Grok Bot'tan içe aktarma: `.zip` dosyasından ad/talimat/avatar/beceriler/rutinler/hafıza gelir, sohbet geçmişi gelmez. (README "Import agents from Grok Bot")
- Harici tema palet dosyaları: veri klasöründeki `themes/<name>.json` dosyaları Ayarlar > Görünüm > Tema altında listelenir, değişiklik yeniden başlatmadan uygulanır; yarı yazılmış dosya okunmaması için rename ile yazma uyarısı belgelenmiş. (README "Theme palette files")
- Kota dolunca sohbet **yedek modele** geçer, sınır ve tekrar çalışabileceği zaman görünür; bildirim telefona da düşer. (CHANGELOG 0.88.0 düzeltmeleri)
- Gönderilen mesaj ~10 sn içinde onaylanmazsa ekranda **"Not confirmed"** + Düzenle/Vazgeç ile yeniden gönderme yolu. (CHANGELOG 0.88.0)
- Uygulama yeniden başlarken iş yarıda kalan ajan kendiliğinden sürer, sohbet bunu söyler; ikinci kesintide durur ve "mesaj gönder" der. (CHANGELOG 0.88.0)
- Tekrarlı açılış çökmesinde kurtarma penceresi: veriye dokunmadan tekrar dene / tanılama dışa aktar / veri klasörünü aç / sürüm indir. (TROUBLESHOOTING "did not open, several times in a row")

### MausBot — docs.openmausbot.com

- Motorlar: Claude/Codex/Grok Build/Copilot/Command Code/Kiro/Devin/Kimi/Droid/Antigravity/OpenCode/Qwen/Hermes/Pi/OMP/Mistral birleşik tabloda; **kullanılamayan motor görünür kalır, gerekçesiyle** — filo çökmüyor. Algılama arka planda; bulunamazsa **Settings → AI → Providers**'tan açık çalıştırılabilir yol seçilir. ([Agent engines](https://docs.openmausbot.com/docs/providers))
- Model seçici sağlayıcıya göre gruplu, varsayılanlar işaretli, katalog kurulu CLI'dan tazelenebilir, seçim geçmişi değiştirmez; her bot ayrı motor/model kullanır. ([Agent engines](https://docs.openmausbot.com/docs/providers) "Model selection")
- Çoklu Claude hesabı: isimli hesaplar (Work/Personal), seçim bot başına, başlıkta hesap adı, değişim cevap veren bot varken engellenir, geçmiş silinmez. ([Agent engines](https://docs.openmausbot.com/docs/providers) "Multiple Claude accounts")
- İlk bot: yeni kurulum **Chief of Staff** botuyla gelir; ilk mesajı kurulumda kalanları listeler ve her adımı kullanıcıla birlikte yapar. Yeni bot "New bot" ile anında, kayıtlı varsayılanlardan oluşur; **Set me up** tek cümleyle işi tarif ettirir. Şablonlar düzenlenebilir taslak açar. ([Create your first bot](https://docs.openmausbot.com/docs/getting-started/first-bot))
- Thread'ler: bot altında bağımsız sohbetler (bot başına 3 doğrudan), her birinin Stop/onayları ayrı; klasörler gruplar, model/izin taşımaz. ([Bots, folders, and threads](https://docs.openmausbot.com/docs/features/bots-and-tasks))
- Rutinler: tek seferlik/tekrarlı/hafta günü; koşu sonucu bot sohbetine **tek mesaj** olarak düşer, "yeni bir şey yok" koşusu sessiz kalır; koşu onaya/soruya ihtiyaç duyarsa aynı sohbette kartla sorar; **Run logs** geçmişi tutar. "Remember the last run" önceki raporu taşır; açılışta da koş seçeneği var; rutin kendi modelini taşıyabilir. ([Routines and webhooks](https://docs.openmausbot.com/docs/features/automation))
- İlk-cevap kurtarması: AI 20 sn hiçbir şey göndermezse sohbete tek sakin bildirim — **Switch AI** o tur için model seçiciyi açar, **Connect your subscription** sağlayıcıya götürür; cevap gelince "yavaş başladı ama cevap verdi"ye oturur, saat onay/bilgisayar beklerken durur, izlenmeyen (rutin) tura çıkmaz. ([Engine troubleshooting](https://docs.openmausbot.com/docs/providers/troubleshooting))
- Ortak kullanıcı profili ("About me"): tüm botların talimatına dahil, otomatik kaydedilir ve **Saved** görünür, nereye paylaşıldığı `?` ile açıklanır. ([Configuration](https://docs.openmausbot.com/docs/getting-started/configuration))
- Onaylar sohbet içinde kart; botun kendi üzerinde yaptığı değişiklikler (beceri/profil/model) onay beklemeden tek satır + **Details + Undo** ile görünür ("Changes a bot makes"). ([Approvals and inspector](https://docs.openmausbot.com/docs/features/approvals-and-inspector))
- Mesaj araçları: **Pin, Copy, React, Retry, Read aloud**; kenar çubuğu araması bot adları + sohbet içeriğini bulur. ([Attachments, search, and message tools](https://docs.openmausbot.com/docs/features/attachments-and-search))
- Beceri sistemi: `SKILL.md` klasörleri; bot turda yalnız dizin (ad + tek satır açıklama + yol) görür, gövdeyi eşleşince okur — prompt küçük kalır. İçe gelen beceri **kapalı** gelir; gelen metin birkaç bilinen desene karşı taranıp uyarı verilir. Bot sohbetten beceri yazabilir (Undo satırıyla); oto-öğrenme varsayılan kapalı. ([Skills](https://docs.openmausbot.com/docs/features/skills))
- Vault satırında kaynak, **hangi botların kullanabildiği ve son kullanım** görünür; değer bir daha gösterilmez, yalnız değiştirilebilir. Anahtar isteyen bot sohbette değil güvenli kartta (`request_credential`) sorar. ([Permissions and secrets](https://docs.openmausbot.com/docs/security/permissions-and-secrets))
- Temalar sayfası özeti: uygulamayı baştan boyatan botla tema / Settings'te tema yapıp paylaşma. ([Themes](https://docs.openmausbot.com/docs/features/themes)) — yalnız özet satırı okundu, **kaynak iddiası**.

### Grok — docs.grok.com (Build TUI + Grok Bot bulut)

- **Agent Dashboard:** tüm oturumların durum gruplu (Needs input / Working / Idle / Inactive / Completed / Failed) tam ekran görünümü; satır seçince peek panelde cevaplama (meşgulse kuyruğa), izin/sorular sayı tuşlarıyla satır içi cevaplanır; pin/rename/stop, `a:`/`s:` önekli arama. ([Agent dashboard](https://docs.grok.com/build/features/dashboard))
- İzin katmanı: Ask / **Auto** (sınıflandırıcı güvenli araçları otomatik onaylar, tehlikeliler yine sorabilir) / Always-approve; `allow`/`deny` kural desenleri, **deny her zaman kazanır**; hatırlanan "her zaman izin" bile `rm`/`git push` gibi tehlikeli desenlerde yine sorar. ([Permissions](https://docs.grok.com/build/features/permissions))
- Modlar izin modundan **ayrı**: Plan (onaylanana kadar yalnız Markdown), Ask (değiştirmeden cevap, alt ajanlarda da geçerli). ([Modes and commands](https://docs.grok.com/build/modes-and-commands))
- Oturum araçları: `/context` bağlam kullanımı, `/compact [talimat]` + otomatik sıkıştırma, `/export` Markdown (panoya da), `/copy [N]`, `/find`, `/rewind`, `/fork`, **todos** (pending/in-progress/completed/cancelled, oturumun parçası), `/btw` yan soru. ([Sessions](https://docs.grok.com/build/features/sessions), [Modes and commands](https://docs.grok.com/build/modes-and-commands))
- Arka plan işleri: komutlar/monitors arkada koşar, ön plan komutu arkaya atma (`Ctrl+B`), panoda öldürme; `/loop 5m <prompt>` aralıklı tekrar; **prompt kuyruğu panelden düzenlenebilir/sıralanabilir/silinebilir**. ([Background tasks](https://docs.grok.com/build/features/background-tasks))
- Hedefler `/goal`: çok turlu amaç, her turda ilerleme denetimi, "bitti" demeden önce kendini denetleme, takılırsa duraklama; durum/pause/resume. ([Modes and commands](https://docs.grok.com/build/modes-and-commands) "Goals")
- Hafıza komutları: `/remember <not>`, `/memory` (gör/yönet), `/flush`, `/dream` (konsolidasyon). ([Modes and commands](https://docs.grok.com/build/modes-and-commands) "Shell-provided commands")
- Uzantılar tek modalda sekmeli: Hooks/Plugins/Marketplace/Skills/MCP aynı pencerede, komut sekmeyi ön seçer. (Modes)
- Grok Bot (bulut): botlar handoff yapar, paylaşılan bulut bilgisayarı ve bağlı uygulamalar (Slack/Notion/Drive/Gmail/Teams) vardır; "show once → skill kaydet → rutinle koş" döngüsü ürünün çekirdeğidir. ([Grok Bot overview](https://docs.grok.com/grok-bot/overview)) — KumoBot'un self-hosted vaadiyle çelişen kısım ayrıca işaretli.

### Hermes Agent — ek emsal (Nous Research)

- Kendi kendine öğrenme döngüsü: deneyimden beceri oluşturma, kullanımda beceri iyileştirme, FTS5 oturum arama + özetle çapraz oturum hatırlama, periyodik hafıza dürtmeleri. ([README](https://github.com/NousResearch/hermes-agent/blob/main/README.md))
- Dahili cron zamanlayıcı + her platforma teslim; hızlı başlangıç iddiası (~2 dk) ve setup sihirbazı; `hermes doctor` teşhis komutu. (README)
- Başka ajanlardan içe aktarma (OpenClaw/Claude Code/Codex/Cursor): `--dry-run` ile önizleme, sırlar yalnız açık isteyle. (README "Migrating from OpenClaw")
- Alt ajanlara delege + paralel iş akışları; terminal arka uçları (local/Docker/SSH/uzak sandboxlar). (README)
- Mesajlaşma geçidi (Telegram/Discord/Slack/WhatsApp/Signal...) tek süreçten. (README)

### OpenClaw — ek emsal

- Tek Gateway; 20+ kanal (WhatsApp/Telegram/Slack/Discord/iMessage...), eşlikçi düğümlerde ses/Canvas/kamera/ekran eylemleri. ([README](https://github.com/openclaw/openclaw/blob/main/README.md))
- Kurulum sihirbazı (`openclaw onboard --install-daemon`): model erişimini doğrular, çalışma alanını kurar, Gateway'i yapılandırır. (README)
- Tanımayan gönderici DM eşlemesi varsayılan açık: kodla onaylanmadan sohbet başlamaz. (README "Security")
- Beceri/eklenti genişlemesi (ClawHub) ve sandbox rehberi, model/güç takası yalnız eklenti değiştirerek. (README)

## 2. Alabileceklerimiz (öncelikli)

| Özellik | Hangi rakipten | Bizdeki durum | Fayda | Efor | Öncelik | Entegrasyon notu (kaba) |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| İlk çalıştırma sihirbazı: algılanan sağlayıcı varsa direkt kullan, yoksa en yaygın bağlama yolları üstte + diğerleri katlı; adım adım sağlayıcı bağla → Ana Bot → test mesajı | MausBot (welcome/first-bot), OpenClaw (onboard), Hermes (setup) | Yok | Boş DB "botsuz duvarı" kalkar; ilk 5 dakikada çalışan bot — README'deki CLI adımlarının yerini alır | M | **P0** | `bot_create.rs` + `providers.rs` (kurulum/giriş işleri hazır), ilk açılış durumu `rune-prefs` deseni; wasm'da oturum-içi notu |
| Küresel "Benim hakkımda" profili (About me): tüm botlar okur, otomatik kayıt + "Kaydedildi" işareti | MausBot (Configuration) | Yok | Kişisel bağlamı her botta tekrar anlatma biter; tek kullanıcılı üründe ucuz, anında değer | S | P1 | Alan `settings`'e; enjeksiyon **system prompt başına değil** mesaj sonuna `<system-update>` (ADR 0004 disiplini MausBot'ın "instructions'a göm" yolundan ayrılır) |
| Tanılama metni kopyala/indir: sürüm + sağlayıcı kartı hatası + son hata satırları, sırsız tek blok | OpenBot (Copy diagnostics + sorun formu) | Yok | Pre-alpha destek yükünü azaltır; kullanıcı hata metnini elle taşımaz | S | P1 | `providers.rs` kart menüsü + daemon sağlık bilgisi; sır taraması zorunlu |
| Sohbeti Markdown çıkar (panoya/dosyaya) + mesajdan kopyala / alıntı ile composer'a taşı | Grok (`/export`, `/copy`), MausBot (Copy) | Yok (yalnız hata satırı retry) | Self-hosted veri sahipliği vaadinin görünür karşılığı; uzun cevabı paylaşma/taşıma | M (export) / S (kopyala-alıntı) | P1 | `chat/timeline.rs` mesaj eylemleri; export istemci tarafında yüklü mesajlardan |
| Sohbet içi arama + tüm sohbetlerde arama (sonuçtan mesaja atlama) | MausBot (sidebar search), Grok (`/find`) | Yok (FTS motoru sunucuda var, UI yok) | Uzun geçmişte bulma; hafıza motorunun kullanıcıya açılması | M | P1 | `kumo-store` FTS sorgu ucu (varsa) + `command_palette.rs` / timeline atlama |
| Beceri (skill) kütüphanesi ilk dilim: `SKILL.md` klasörleri, bot başına aç/kapa, turda yalnız dizin (ad+tek satır+yol) enjekte, içe gelen kapalı + desen taraması uyarısı | MausBot (Skills), OpenBot (local skills), Hermes (skills) | Yok (Luau eklentisi var; metin prosedürü yok) | "Ana Bot uzmanlaşır" vaadinin tekrar kullanılabilir prosedür karşılığı; üç rakipte de var | M | P1 | `bot_panel/sections.rs`'e Beceri bölümü + kayıt `kumo-bots`/store; dizin `<system-update>` sonuna (ön ek bozulmaz) |
| Hafıza tarayıcısı: bot başına kayıtları listele/gör/düzelt/sil + "bunu hatırla" kısayolu | MausBot (Memory), Hermes (`/memory`), Grok (`/remember`, `/memory`) | Kısmi (motor var, UI yok) | Kalıcı hafıza vaadi denetlenebilir olur; yanlış hatırlamayı düzeltme yolu | M | P1 | `kumo-memory` listeleme ucu doğrulaması ister; `bot_panel/sections.rs` yeni bölüm |
| Bot şablonları + yeni bot varsayılanları + tek cümle "Set me up" kurulum taslağı | MausBot (Templates/New bots/Set me up), OpenBot (prompt-driven creation + bölüm inceleme) | Yok (form var) | İlk botu kurmak form doldurmaktan "işi söyle"ye döner | M | P1 | `bot_create.rs` taslak adımlarına; varsayılanlar `rune-prefs`/sunucu `ui_prefs` deseni |
| İlk-cevap kurtarma kartı: 20 sn sessizlikte tek bildirim + "modeli değiştir" ve "sağlayıcıya git" düğmeleri; cevap gelince yerleşir, saat onay beklerken durur | MausBot (troubleshooting "first-reply rescue") | Yok (presence satırı var, kurtarma katmanı yok) | "Bot öldü mü?" belirsizliğini aksiyona çevirir; önceki araştırmanın P1 "20 sn alt satırı"nın çalışan hâli | M | P1 | `chat/timeline.rs` presence altına kart; "AI değiştir" bizde bot modelini değiştirir — etikette dürüst yazılır (tur-içi model yok) |
| Rutinler çekirdek dilim: tek seferlik/tekrarlı prompt koşusu, sonuç bot sohbetine tek mesaj, "yeni şey yoksa sessiz", koşu geçmişi; ihtiyaçta sohbete kart | MausBot (Routines), OpenBot (routines), Hermes (cron), Grok (`/loop`) | Yok | "7/24 arka planda çalışan" vaadi (README) gerçek işleve kavuşur; ürünün en büyük eksik halkası | L | P1 | Yeni zamanlayıcı `kumod`'da + koşu kaydı `kumo-store`; §5'e bak |
| Vault satırına "kim kullanıyor / son kullanım" bilgisi | MausBot (Vault) | Kısmi (arama var, bilgi yok) | Hangi sırrın neden durduğunu gösterir (önceki ayarlar araştırması madde 4 ile örtüşür — dalga kapsamı teyit ister) | M | P2 | `settings/vault.rs` + sunucu kayıtlarına son-kullanım damgası (veri yolu kontrolü ister) |
| Mesaj eylemleri seti: pini (karar/talimat işaretle) — reaksiyon hariç | MausBot (Pin/Copy/Retry) | Yok (retry yalnız hatada) | Uzun sohbette kalıcı kararları bulma | S | P2 | `chat/timeline.rs` hover eylemleri; pin kaydı mesaj üstünde (proto additive alan = ask-first) |
| Bot filosu durum panosu: durum gruplu liste (onay bekleyen/çalışan/boş/hatalı) + satırdan sohbete/onaya gitme | Grok (Dashboard) | Yok (rail var, gruplu bakış yok) | Çok botlu kadroda "kim ne yapıyor" tek bakışta | M | P2 | Görünüm katmanı (`rail.rs`/`bot_list.rs` verisi yeterli); peek cevap (busy ise kuyruğa) ikinci dilim |
| Bağlam göstergesi (bot sohbetinde % doluluk) + "Şimdi sıkıştır" | Grok (`/context`, `/compact`), OpenBot (context monitoring, Compact now) | Kısmi (kullanım ekranında kota var; sohbet bağlamı doğrulanmalı) | Uzun sohbette sessiz tıkanmayı önceden gösterir | M | P2 | Sunucudan bağlam bilgisi yüzeye çıkıyor mu önce doğrula; `usage.rs` deseni + timeline uyarısı |
| Kuyruk sıralama + duraklat/sürdür + şimdi gönder | Grok (queue panel), OpenBot (FIFO pause/resume) | Kısmi (Düzenle/İptal var) | Yoğun turda kontrol hissi; ucuz tamamlayıcı | S | P2 | `composer.rs` kuyruk şeridi (`state.rs` queue) |
| Hata kartından "modeli değiştirip aynı mesajı gönder" | MausBot (Switch AI), OpenBot (ACP başlangıçta durursa tekrar gönder) | Kısmi (retry aynı yolla var) | Başarısız turda bağlamı kaybetmeden kurtarma | S | P2 | Hata satırı eylemine (`timeline.rs:277` civarı retry çipi) model seçici kısayolu |
| Gönderim onaylanmadı durumu (~10 sn): "Onaylanmadı" + Düzenle/Vazgeç | OpenBot (CHANGELOG 0.88) | Kısmi (SendFailed retry çipi var; sessiz kayıp davranışı doğrulanmalı) | Kayıp mesaj belirsizliğini kapatır | S | P2 | `state/draft.rs` gönderim durumu + `events.rs` onay olayı eşleşmesi |
| Dış tema palet dosyası: klasöre `<ad>.json` bırak, Ayarlar'da listelensin, yazma rename ile | OpenBot (theme palette files) | Yok (tema prefs içinde) | Tema paylaşımı/programatik değiştirme; bakım borcu düşük | M | P2 | `theme.rs` palet kurulumu + dosya izleme; geçersiz dosya sessizce yoksay (OpenBot deseni) |
| Dar kapsamlı kalıcı izin + izinler listesi: "her zaman izin" neyi kapsar kartta yazar, tehlikeli desenler yine sorar, liste geri alınabilir | Grok (deny-wins kuralları, tehlikeli desende yine sor), MausBot (narrow always-allow) | Kısmi ("Her zaman izin" tüm modu Auto'ya çeviriyor; liste yok) | Onay yorgunluğunu azaltır ama kapıyı gevşetmez — ürün kararı ister | M | P2 | `approval_card.rs` kapsam satırı + `kumo-security` izin kaydı görünümü; sunucu tarafında saklanan kapsam doğrulanmalı |
| Todo adımları görünümü: planlanan/süren/bitti listesi sohbetten ayrı panelde | Grok (todos pane) | Yok (araç akışı var, plan listesi yok) | Çok adımlı işte ilerleme hikâyesi | M | P2 | **Önce ajana todo aracı** gerekir; araçsız UI sahte olur — dürüstlük şartı |
| Bot profili aktarımı: profil+talimat+avatar+beceri zip'i, içe aktarmada önizleme/çakışma çözümü (geçmişsiz) | OpenBot (Grok Bot import), Hermes (`import-agent --dry-run`) | Yok | Geçiş ve yedekleme kolaylığı; yeni kullanıcıya hazır kadro | M | P2 | `kumo-bots` profil DTO serileştirme + `bot_create.rs` içe aktarma adımı; sır asla zip'te yok |

## 3. Hızlı kazanımlar (S efor, yüksek fayda — ayrı liste)

1. **Küresel About-me alanı** (S/P1) — tek alan, `settings` + `<system-update>` enjeksiyonu; MausBot deseni birebir, bizim cache disiplinimize uyarlanmış hâliyle.
2. **Tanılama kopyala** (S/P1) — sağlayıcı kartı menüsüne bir satır; pre-alpha'da her hata bildirimiyle geri döner.
3. **Mesaj kopyala + alıntı** (S/P1) — timeline hover eylemi; Grok `/copy` + MausBot Copy karşılığı.
4. **Mesaj saati modu** (S/P2, Grok `/timestamps`: kapalı/minimal/açık) — yalnız ekleme, varsayılan minimal.
5. **Kuyruk sırala/duraklat** (S/P2) — mevcut şeride yukarı/aşağı + duraklat düğmesi.
6. **Onay kartına kapsam satırı** (S/P2) — "Her zaman izin ver"in neyi kapsadığı tek satır dürüst metin; davranış değişmeden önce ilk adım.

## 4. Kopyalamayalım (gerekçeyle)

1. **Silerek geri sarma (`/rewind` geçmişi kırpar)** — KumoBot'un "ham geçmiş asla silinmez" ilkesiyle (README mimari ilkeleri, ADR 0004) doğrudan çelişi. İstenirse silmesiz **dal (fork)** ayrı mimari işidir, rewind değildir.
2. **Varsayılan tam erişim / onaysız çalışma** (OpenBot `danger-full-access` + `approvalPolicy: never`, ilk onay sonrası) — onay kapısı ürün vaadidir; "Her zaman izin"in dar kapsamı alınır, genel muafiyet alınmaz.
3. **Varsayılan açık telemetri / günlük güncelleme kontrolü** (OpenClaw) — self-hosted + gizlilik vaadiyle çelişi; tanılama yalnız kullanıcı eylemiyle dışa çıkar (yukarıdaki Copy diagnostics gibi).
4. **Kotayı USD "tasarrufa" çevirme** (OpenBot usage savings) — bilinçli karar: kota USD'ye çevrilmez (`brain/state.md`, usage spec). Yüzde kaldı + yenilenme zamanı zaten dürüst gösterimdir.
5. **Mesaj reaksiyonları** (MausBot/Grok grup deseni) — tek kullanıcılı yerel üründe akran/grup yok; pin+kopyala+alıntı alınır, reaksiyon alınmaz.
6. **Bulut hesap/ekip/çok kullanıcılı sunucu katmanı** (OpenBot accounts/teams/hosted server, MausBot My Cloud/Team Cloud, Grok Bot bulut bilgisayarı) — mimari tek `kumod` + loopback sınırıdır; ekip özellikleri bu vaadi bozmadan taşınamaz. Eşlenik yerel karşılık (çoklu bot kadrosu) zaten var.
7. **CSS shine / WebGL avatar gösterimi** (OpenBot ActivityShine, vendor WebGL yolları) — Rune'da karşılığı yok; önceki avatar araştırmalarında da elendi. Opacity pulse ucuz eşit olarak zaten kabul görmüş desen.
8. **Kodlama-ajanı özel yüzeyleri** (Grok worktree/paralel oturum izolasyonu, TUI `/btw` yan soru) — ürün genel kişisel ajandır; `/btw` ve thread'ler session mimarisi ister (§5), worktree dosya-çakışma modeli KumoBot'a ait değildir.
9. **Uydurma yüzde ilerleme** — rakiplerde de yok; dürüst geçen-süre sayacı ilkesi korunur.

## 5. Büyük işler (L — gerekçeli)

- **Rutinler / zamanlanmış görevler + webhook teslimi.** Dört rakibin dördünde de var (MausBot Routines, OpenBot routines, Hermes cron, Grok `/loop`); README'nin "7/24 arka planda" vaadi şu an zamanlayıcısız. Çekirdek dilim: tek seferlik + tekrarlı prompt, her koşu taze tur, sonuç sohbete tek mesaj, sessiz koşu sessiz biter, koşu geçmişi (Run logs deseni), koşu onaya ihtiyaç duyarsa kart. Webhook ikinci dilim (MausBot'un ayrı dar dinleyici + imzalı uç deseni kopyalanabilir). Maliyetin aslı zamanlayıcı değil, **koşu kimliği ve teslim semantiğidir** (kaçırılan koşu bir kez mi koşar, onay bekleyen koşu sohbete nasıl düşer) — bu yüzden L.
- **Thread / yan sohbet mimarisi.** MausBot thread'leri (bot başına 3, kendi Stop/onay/modeli) ve Grok `/btw`/`/fork` bu sınıfın beklenen parçası; KumoBot'ta bilinçli olarak yok (`bot_id` tek sohbet, session kavramı yok — `state.md`). Proto + store + ACP süreç havuzu (MausBot: thread başına süreç, 10 dk boşta kapatma, `session/load` ile sürdürme) birlikte değişir; en pahalı ürün sıçraması, rutin+beceri oturmadan başlanmaz.
- **Bağlı uygulamalar kataloğu (hazır bağlayıcılar).** MausBot Connected Apps (Composio üzerinden Gmail/GitHub/Slack/Notion...), Grok Bot uygulamaları, OpenBot Marketplace Google uygulamaları (gönderim kart onayı şartıyla). KumoBot'ta MCP var ama kullanıcı sunucuyu kendisi kurar; hazır preset + bot başına araç grantı görünürlüğü yok. L; **Composio gibi dış aracıya bağımlılık kopyalanmaz** — MCP preset yolu + mevcut onay kapısı kullanılır, tokenlar Vault deseninde kalır.
- **Ses: dikte → sesli cevap → canlı çağrı merdiveni.** Mikrofon ikonu var, altında altyapı yok. MausBot (yerel Windows/macOS sesleri + bulut STT kanıtlarıyla), OpenBot (Gemini Live), Hermes (gateway ses notu) üç basamak gösterir. Dikte tek başına alt dilim (M–L arası) olabilir; canlı çağrı (kesintili konuşma, sesli onay) ayrı L. Önce dikte, kanıtla.
- **Bilgisayar / gömülü tarayıcı kontrolü.** OpenBot gömülü tarayıcı + devralma barı, MausBot Computers (yerel VM/VPS), Grok bulut bilgisayarı. KumoBot'un Bilgisayar kartı şu an yalnız daemon durumu gösterir ve bu dürüstlük korunmalı: tarayıcı yüzeyi gelmeden "bilgisayar" dili kullanılmaz. Güvenlik yüzeyi (ekran görüntüsünde sır, devralma semantiği) onay kapısıyla birlikte tasarlanmak zorunda — L ve ürün kararı ister.
- **Beceri oto-öğrenmesi + hafıza konsolidasyonu.** Hermes kapalı öğrenme döngüsü, MausBot "Learn skills automatically" (arka planda gözden geçirir, Undo satırıyla), Grok `/dream`. Beceri kütüphanesi (P1/M) oturmadan konmaz; oto-öğrenen botun ürettiği metin yine insan onayından/Undo'dan geçer — kopyalanacak olan **denetim dili**dir (satır + Details + Undo), oto-uygulama değil.
- **Hedef döngüsü (`/goal`) ve mesajlaşma kanalları.** Grok'un çok turlu hedef + kendini denetleme + takılma duraklaması, Ana Bot delegasyonunun üstüne "doğrulanabilir bitiş" katmanı olarak L işidir. Telegram/WhatsApp/Slack geçidi (Hermes/OpenClaw/OpenBot) kanal başına kimlik eşleme + DM eşlemesi (OpenClaw pairing deseni) gerektirir; loopback sınırı ve auth-proxy kararı (§4-6 ile) birlikte verilmeden başlanmaz.

## Doğrulanamayanlar

- Rakip uygulamalar canlı kullanılmadı; kanıt resmî docs + repo README/CHANGELOG/TROUBLESHOOTING metinleridir. Ekran görüntüsü eşli iddialar docs sayfalarının kendi ekran görüntüleriyle sınırlıdır.
- Yuki hiçbir URL'si olmadığı için **kaynak iddiası** olarak elendi; MausBot Themes yalnız özet satırından **kaynak iddiası**dır.
- KumoBot "var/kısmi/yok" hükümleri çalışma ağacındaki kod grep'lerine dayanır (oturumda biten işler commit'li günlükte henüz görünmüyor). Sunucu taraflı iki davranış doğrulanmalı işaretlidir: "her zaman izin" kaydının saklanan kapsamı ve sohbet bağlam bilgisinin yüzeye çıkıp çıkmadığı.
- OpenBot AgentActivity eşikleri (750 ms, 5 sn) önceki araştırmada koddan okunmuştu; bu turda yeniden açılmadı, tekrar sayılmadı.
