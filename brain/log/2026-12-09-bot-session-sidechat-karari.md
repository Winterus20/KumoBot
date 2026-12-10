# 2026-12-09 — Bot Sessionı ve Side Chat Kararları

**Tarih:** 2026-12-09  
**Faz:** v0.1 MVP çekirdeği sonrası, bot/session modeli  
**Durum:** Devam Ediyor

---

## Amaç

Sessionların bota bağlanması (OpenBot deseni), bot altında ek session/side chat açma-kapatma ve ana sessionda "Sohbeti temizle" davranışının ekiple araştırılıp karara bağlanması.

## Yapılanlar

1. Üçlü paralel ekip araştırması: mevcut bot/session kodu, OpenBot deseni, tasarım eleştirisi.
2. Grill görüşmesi: 8 karar kullanıcı onayıyla alındı (kapat=arşiv, silinemez ana session, model değişimi tüm sessionlara, /btw side chat, okur-yazmaz bağlam, tam metin taşıma, paralel çalışma, sohbeti temizle + öncesi hafıza flush).
3. Araştırma notu yazıldı: [research/2026-12-09-bot-session-sidechat.md](../research/2026-12-09-bot-session-sidechat.md).
4. Kod değişikliği yapılmadı (grill kuralı: ortak anlayış onayı sonrası uygulama).

## Doğrulama ve Kanıtlar

- Kod taraması dosya:satır kanıtıyla yapıldı (şema, handler, UI, hafıza, ACP eşlemesi).
- Bu oturumda test/derleme çalıştırılmadı; kapsamı araştırma ve karar kaydıdır.

## Açık Kalanlar / Sıradaki Adım

- "Sohbeti temizle" kalıcılığı sorusu (kalıcı silme mi arşiv mi) kullanıcıya sorulacak.
- Sonra uygulama dilimleri: session yaşam döngüsü → side chat → sohbeti temizle.

## Ek Karar: DM Hissi (aynı gün)

- Ana session WhatsApp DM'i gibi hissettirmeli: tek sürekli sohbet, yukarı kaydırdıkça geçmiş. Compaction mesajları silmiyor; UI tüm geçmişi görüyor, yalnızca model bağlamı kısalıyor (store `list_messages` vs `list_active_messages`).
- Temizleme kalıcılığı çözüldü (Karar 11): temizle arşive kaldırır; ayrı "arşivleri sil" ayarı kalıcı siler, memory kalır.

## Ek Karar: Eski Mesajlar / Arşiv Silme (aynı gün)

- Her mesaj kaydedilmeye devam eder. Sohbeti temizle mesajları arşive alır; "Eski mesajları sil" / "Arşivleri sil" ayarı arşivi kalıcı siler, memory korunur.
- Kapsam: bot bazlı (Karar 12).

## Ek Karar: Üç Katmanlı Hafıza (aynı gün)

- Vault (her şey, aranabilir arşiv) + sıcak hafıza (botun sürekli bilmesi gerekenler) + anlık context (aktif pencere). Temizle flush MVP: olgular sıcak hafızaya, tam metin vault/arşivde; LLM özeti sonraki geliştirme.
- Sıcak hafızaya giriş: otomatik çıkarım + kullanıcı pinleme (Karar 14); pinlenen bilgi her tur bağlamda.
- Vault erişimi: bot kendiliğinden çekebilir (Karar 15). Grill açık soruları bitti (15 karar).

## Uygulama Dilim 1: Session Yaşam Döngüsü (aynı gün, ekip)

- **Store/proto (impl-store):** migration v9 `session_lifecycle` (status/is_default/closed_at + partial unique index), `SessionStatus`/`UpdateSessionRequest` DTO, `ensure_default_session`, idempotent close/reopen, delete korumaları (Validation), `list_sessions(bot_id, include_closed)`, 5 yeni test; TS regen.
- **Server (impl-server):** `GET /sessions?bot_id=&include_closed=`, close/reopen/PATCH/DELETE uçları, 409 korumaları (default, çalışan tur, Validation), bot oluşumunda ensure, `AgentLoop::is_turn_active`.
- **UI (impl-ui):** api metotları, store aksiyonları, SessionList bot filtresi + Ana rozeti + arşivle/geri aç/sil + Arşivdekiler anahtarı, App'te yeni sohbet aktif botta, rail'den bot seçimi ana/first sessiona gider.
- **Lead entegrasyon düzeltmesi:** `kumod/lifecycle.rs` yeni `list_sessions` imzasına uyarlandı.
- **Doğrulama (lead):** `cargo test --workspace` → **413 passed / 0 failed** (30 suite), `cargo clippy --workspace --all-targets -- -D warnings` exit 0, `pnpm --dir apps/kumo-ui build` exit 0. Tarayıcı smoke testi kullanıcıda.
- **Sonraki dilimler:** side chat + taşı/terfi; sohbeti temizle (flush → arşiv) + bot bazlı arşiv silme; compaction görünürlüğü ayarı; üç katmanlı hafıza ayrımı.

## Uygulama Dilim 2-4: Side Chat + Temizlik + Hafıza (aynı gün, ekip)

- **Store/proto (impl2-store):** migration v10 `session_kind_parent`, v11 `message_archive`, v12 `memory_pinned`; `SessionKind`, side/transfer/clear DTOları, `MemoryItemDto.pinned`; side create/promote, mesaj kopyalama, arşiv+context reset, bot arşiv silme, sayfalı mesaj, bot vault arama, pin list/set; 7 yeni test (proto 78, store 52).
- **Server/bağlam (impl2-server):** side-chat/transfer/promote/clear/arşiv-sil/memoriler+pin/sayfalı mesaj uçları; `flush_session_facts` (dedup'lı olgu flush); bağlamda pin→recall→vault sırası; side turunda parent context tek tail update (parent yazılmaz).
- **UI (impl2-ui):** ChatView yan sohbet paneli (taşı/sessiona çevir), sonsuz kaydırma sayfalama, compaction divider ayarı (varsayılan kapalı, `kumo_compaction_visible`), SessionList "Sohbeti temizle", bot ayarında Arşivleri sil + Hafızalar pin listesi.
- **Lead entegrasyon düzeltmesi:** `kumo-luau` `MemoryItemDto` literallerine `pinned: false`.
- **Doğrulama (lead):** `cargo test --workspace` → **429 passed / 0 failed**, clippy `-D warnings` exit 0, `pnpm --dir apps/kumo-ui build` exit 0. Tarayıcı smoke testi kullanıcıda.
- **Kalan:** yok (bu turun dilimleri). Hafıza sistemi ileride kullanıcının planıyla genişleyecek (LLM özeti vb.).

## Ek Karar: Compaction Görünürlüğü (aynı gün)

- Kullanıcı ayarı: compaction işareti açılıp kapatılabilir; varsayılan kapalı.
