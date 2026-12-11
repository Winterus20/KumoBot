# Everything is Plugin Felsefesi ve Kesinleşen Çekirdek Sınırı

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## Referanslar: DeepSeek Harness, Cordis, Pi ve Goose

- **DeepSeek Harness (`dsh`) & Cordis (Koishi v4 çekirdeği):** TypeScript tabanlı, küçük çekirdekli meta-çatı. En güçlü fikri yan etki ve kapsam (`Context`) takibi: bir eklentinin açtığı timer, olay dinleyicisi ve bağlantılar kendi kapsamına kaydedilir; eklenti kapatılınca tüm izleri sıfır sızıntıyla temizlenir. Tamamen TypeScript olduğu için doğrudan seçilmedi ancak **otomatik kapsam temizliği** ilkesi Rust çekirdeğimize alınır.
- **Pi (`pi.dev`) ve Goose (`oi-kit`):** Ajan döngüsünü dış OS sürecine bölüp dağıtık state-machine karmaşasına düşmek yerine **çok ince bir çekirdek döngüsü** kurup her adımı **durdurulabilir ve ezilebilir (override)** kanca noktalarına bağlarlar (`on_context_build`, `on_before_compact`, `on_before_tool` vb.). Bu sayede kullanıcı mevcut hafızaya hem 30 satırla ek özellik katabilir hem de varsayılanı komple ezebilir.

## İki Kişilik Ekip İçin Artılar ve Gerçeklik Sınırı

1. **Çakışmadan paralel geliştirme:** Bir geliştirici çekirdek kanca/hafıza tarafında çalışırken diğeri Telegram, UI veya provider eklentisini yazabilir.
2. **Kullanıcı özgürlüğü (ana ayrıştırıcı):** Kullanıcı mevcut hafıza veya sıkıştırma sistemini beğenip birkaç özellik eksik hissettiğinde ajanıyla birlikte kanca ekleyerek genişletebilir; hiç beğenmezse komple kapatıp sıfırdan kendi mantığını yazabilir.
3. **Neden "Saf Out-of-Process AgentLoop" seçilmedi?**
   - Ajan döngüsünü ayrı bir OS sürecine çıkarmak; canlı token akışında `provider -> core -> loop -> core -> channel` şeklinde çift zıplama (double-hop), prompt cache kontrol kaybı ve kullanıcının saatler sonra Telegram'dan basacağı "Onayla" butonunda dağıtık crash-recovery karmaşası doğurur.
   - AI ajanlarla kod yazmak boilerplate maliyetini düşürse de çoklu süreç arası race-condition ve iptal (cancel) hatalarını ayıklama maliyetini sıfırlamaz.

## Kesinleşen Mimari: İnce Rust Mikro-Çekirdek + Override'lı Kanca Pipeline

Karar netleşti: Ne katı monolitik bir çekirdek ne de dağıtık süreç karmaşası yaratan saf dış-süreç döngü — **ikisinin en güçlü yanlarını birleştiren ince mikro-çekirdek + 2 katmanlı eklenti modeli** seçildi:

### 1. Çekirdekte Sabit Kalanlar (Mikro-Kernel — %100 Rust)
- **İnce Ajan Döngüsü (State Machine):** Streaming yönetimi, iptal (cancel), sonsuz döngü kesici ve prompt cache sabitliği.
- **Güvenlik, Onay Kapısı ve Sır Kasası (Credential Vault):** Geri dönüşsüz işlemlerde zorunlu onay ve API anahtarlarının LLM bağlamından yalıtımı (hiçbir eklenti bunu atlayamaz).
- **Ham Oturum Deposu (SQLite):** Tüm mesaj ve araç çıktılarının silinmeyen ham kaydı.
- **Süreç Yöneticisi ve Kapsam (Context) İzleyici:** Eklenti yaşam döngüsü, hot-reload ve kapanışta sıfır sızıntılı kaynak temizliği.
- **Override'lı Kanca (Interceptor) Pipeline:**
  - `on_context_build` (bağlama girecek hafıza/bilgi seçimi)
  - `on_before_compact` / `on_after_compact` (sıkıştırma öncesi hafızaya süzme ve sıkıştırma stratejisi)
  - `on_before_model` / `on_after_model`
  - `on_before_tool` / `on_after_tool` (çıktı budama, doğrulama, ek politikalar)
  - `on_turn_end`

### 2. Varsayılan Rust Bileşenleri ve Tam Değiştirilebilirlik
- **Varsayılan Hafıza, Sıkıştırma (Compactor), Temel Araçlar ve Temel Kanallar** kutudan çıktığı an çalışan **%100 Rust** modülleri olarak gelir.
- **Kısmi Genişletme (Hook):** Kullanıcı mevcut hafızayı beğenip 2 özellik eklemek istediğinde, varsayılanı silmeden ilgili kancalara (ör. `on_context_build`, `on_before_compact`) hafif bir **Luau eklentisi** bağlar.
- **Tam Değiştirme (`override: true`):** Kullanıcı varsayılan hafızayı veya sıkıştırmayı hiç beğenmezse kancada/ayarda `override: true` ile varsayılanı tamamen devre dışı bırakıp yerine kendi Luau eklentisini takar (ağır dış veritabanı/vektör servisi gerekiyorsa Luau eklentisi bunu `kumo.http` veya standart MCP aracı üzerinden çağırabilir).
- **Özel Ajan Döngüsü Kapısı:** İleri seviye bir kullanıcı standart döngü yerine tamamen özel bir ajan mimarisi (ör. Tree-of-Thought veya özel orkestratör) çalıştırmak isterse bunu **`ExternalAgentRunner` (ACP / JSON-RPC alt-bot)** olarak sisteme bağlayabilir.
