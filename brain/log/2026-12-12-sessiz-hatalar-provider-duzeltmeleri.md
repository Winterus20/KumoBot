# 2026-12-12 — Sessiz hatalar düzeltme paketi + sağlayıcı birleştirmesi

Kullanıcı şikâyetleri ("model seçiyorum, mesaj atıyorum, cevap vermiyor / sessizce kapanıyor" — Kilo ve Codex) üzerine açılan teşhis/denetim/düzeltme dalgasının kapanışı. Beş denetim şeridi (Rune hata görünürlüğü, Codex derin teşhis, tüm railler, API, ACP, Copilot) + iki araştırma şeridi (CLI kaldırma, CLI izolasyonu/sandbox) + genel tarama/rakip araştırması koşuldu; düzeltmeler dosya çakışması olmadan paralel şeritlerle uygulandı.

## Kök neden özeti

"Cevap yok" tek nedenden değil, üst üste üç katmandan geliyordu:

1. **Arayüz hatayı gizliyordu:** ilk cevaptan (delta/tool) önce patlayan her `TurnError` streaming satırı yoksa metniyle birlikte düşüyordu; gönderim (send) hatası state'te işaretli ama hiç render edilmiyordu. Codex olayında tetik kota dolmasıydı (kullanım limiti, 24 Ara 19:33'te yenileniyor) — sunucu hatayı DB'ye yazmış, arayüz göstermemişti (kanıt: DB'de 3 usage-limit `turn_error`, olay #2006).
2. **Boş tamamlanma başarı sayılıyordu:** native + external + Copilot yollarında boş metin (araçsız) `TurnCompleted` ile kapanıyordu.
3. **Kilo ACP yolu Windows'ta ölü:** canlı smoke ile üç kez doğrulandı — `kilo acp` (7.7.7) initialize + session/new + set_config_option OK, `session/prompt` 75-90 sn tam sessizlik (upstream #10768 reprodüksiyonu; bilinen workaround yok).

## Uygulanan düzeltmeler

- **Rune hata görünürlüğü:** send hatası balon altında danger satır + "Tekrar gönder" çipi (yetim şerit dahil), pre-delta TurnError satıra dönüşüyor, boş cevap "(boş yanıt)" notu, SendFailed sonrası kuyruk drain, onay optimistic-flip rollback, Failed görünür not + başarıda Live dönüşü, offline presence etiketi, `TurnModelResolved` ikame notu, header pane `group.error` şeridi, effort-probe hatasında açık menü + retry.
- **Tur motoru:** boş completion (araçsız) hata; fatal-tool dalında eksik emit kapatıldı; Truncated/Timeout/Blocked çift-emit giderildi (loop tek sahip, `start_turn` fallback).
- **External/ACP:** ölü `authenticate()` seam'i initialize içine bağlandı (terminal metotlar atlanır); açık model çift-reddi turu hatayla düşürüyor (varsayılan modele sessiz düşüş yok); effort-config yokluğu uyarı üretiyor; `PromptOutcome.stopReason` manager'da tüketiliyor (end_turn dışı → Warning+Failed); Custom preset'te çıplak `cmd` reddi; boş external completion hata.
- **Copilot:** boş/policy-blocked tamamlanma hata; bilinmeyen olaylar debug log; `model_picker_enabled` filtresi; HTTP zincirinde `ghs_` reddi; kuyruk drenajı (son delta kaybı kapatıldı).
- **API katmanı:** Cline header + CommandCode filtre tespiti tam-URL yerine host-bazlı; boş `supported_endpoints` bilinmiyor sayılır; zarfsız `/models` gövdesi artık hata (boş liste sessizliği bitti); OpenAI constructor base trim.
- **Katalog kapıları:** `acp_kilocode` Windows'ta `available=false` (canlı doğrulama + #10768 gerekçesiyle); `cline` ACP binary-only Ready → dürüst "kurulu, giriş gerekli" durumu (doğrulanmış login probu yok; `cline auth status` probe değil, canlı doğrulandı).
- **Sağlayıcı birleştirmesi (sunum katmanı):** Kilo/Cline/CommandCode/Grok çiftleri header seçicide ve Sağlayıcılar ekranında tek ürün olarak (`PRODUCT_PAIRS` tek tablosu; model satırında kaynak etiketi Gateway/API/CLI; seçim entry-bazlı route yazıyor). Katalog/sunucu değişmedi.
- **Aynı-kind base persist:** header seçimi kart farkını da "değişim" sayıyor; current kart rail kimliğiyle çözülüyor (`selected_bot_current_entry_id`).
- **En yeni sürüm beslemesi:** opencode dışındaki 6 rail'e genişletildi (npm registry ×4, Grok düz-metin pointer'ı platform-duyarlı, Claude adapter GitHub releases); cursor/atlandı (resmî makine-okunur kaynak yok), antigravity atlandı.
- **support.rs:** trim'lenmiş base constructor'lara; `emit_persisted_event` DB hatası artık log + ephemeral broadcast fallback.

## Araştırmalar (uygulama bekliyor)

- **CLI kaldırma** (araştırma dönüşü bu oturumda verildi, dosya ayrıca açılmadı): dalga 1 npm railleri (5) → script railleri → Claude; proto `Uninstall` varyantı + `uninstall_command` alanı, iki aşamalı inline onay. Uygulama için proto eklemesi kullanıcı onayında.
- **CLI izolasyonu:** kök neden config paylaşımı; Faz 0 (reverse-fs kökü bot working_dir'ine, sandbox switch etiketi dürüstlüğü — Codex kapalıyken tam erişim tuzağı, ACP çocuğuna env allowlist) + Faz 1 bot başına "İzole profil" (doğrulanmış env tablosu; CommandCode/Antigravity kısmi). Tasarım bu oturum araştırmasında; uygulama Faz 0/1 sırasıyla.
- **Genel tarama + rakip önerileri:** [2026-12-12-genel-tarama-rakip-onerileri.md](../research/2026-12-12-genel-tarama-rakip-onerileri.md) (ilk-çalıştırma sihirbazı P0; beceri kütüphanesi, rutinler, hafıza tarayıcısı P1; hızlı kazanımlar listeli).

## Açık kalanlar

- Bot panelinden seçimlerde base yazımı (panel yolu düzeltilmedi; header yolu düzeldi).
- `stopReason=None` ajanlarda Warning+Failed gürültüsü riski (sözleşme alanı zorunlu varsayıldı).
- Copilot araç-only/reasoning-only meşru bitişler hata sayılabilir (yorum kararı: "boş" = hiç metin ulaşmaması).
- Token çipi: `TurnCompleted.usage` proto eklemesi kullanıcı onayında (bu pakete dahil değil).
- Effort'un bot profilinde kalıcı olmaması gözlemi (Codex olayında DB config boştu) — ayrı bakılacak.
- Debug görsel sahnede growth-stack uyarısı (timeline scroll altında kardeş öğe) — yalnız gösterim uyarısı, render doğru; takip işi.

## Doğrulama

- `cargo nextest run -p kumo-rune -p kumo-provider -p kumo-agent -p kumo-server -p kumo-external --no-fail-fast`: **748/748 passed (1 leaky)**, EXIT=0 (üç Rune testi kare-zamanlama/yüzey güncellemesiyle düzeltildi).
- `cargo clippy` aynı 5 crate `--all-targets -- -D warnings`: **EXIT=0** (iki tek-satır bulgu kapatıldı: `command.rs` char-pattern, agent test helper ataması).
- Görsel: `--scene demo` anlık görüntüsü (sohbet + onay kartı + akış göstergeleri sorunsuz; model menüsü bu sahnede kapalı, birleşme projeksiyon testleriyle kilitli).
- Commit: bu oturumun dosyaları `feat/provider-expansion` dalına yerel commitlendi (push yok).
