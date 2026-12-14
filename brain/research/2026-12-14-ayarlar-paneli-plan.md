# Ayarlar Paneli — Sağlayıcı Gömme + Panel Cilasası Planı (ONAYLANDI)

> Tarih: 2026-12-14. Kaynaklar: [mevcut-durum](2026-12-14-ayarlar-paneli-mevcut-durum.md) (repo haritası), [en-iyi-pratikler](2026-12-14-ayarlar-paneli-en-iyi-pratikler.md) (birincil kaynaklar).
> Durum: ONAYLANDI (2026-12-14). Kararlar: Kapsam A (gömme + hedefli cila) · Chat kapısı Ayarlar>Sağlayıcılar'a çevrilir + `RailTab::Providers` kaldırılır · Önce `brain/state.md` ayrı yerel commit, sonra `feat/settings-providers-pane` dalı.

## Problem (isimlendirilmiş)

Gezinti mimarisi kusuru: Sağlayıcılar, Ayarlar'da sahte bölüm. Nav/arama tıklaması `settings_section` değiştirmiyor, `RailTab::Providers` tam ekranına atlıyor (settings.rs:656-658); `settings_pane` Providers dalı Görünüm kartına fallback (908); navda active istisnası (681). Sonuç: sol nav kaybolur, geri butonu gerekir. Doğru desen (Microsoft list/details, navigation-basics; Apple HIG Settings): kabuk sabit, sağ bölme değişir.

## Kararlar (kapıda soruluyor)

1. **Kapsam:** (A) Gömme + hedefli cilalar [önerilen] / (B) yalnız gömme / (C) tam overhaul (arama klavye zinciri, sonuca kaydırma, çapraz geçişler).
2. **Chat menüsü kapısı + `RailTab::Providers` akıbeti** (chat.rs:1325-1328 ikinci gerçek kapı).
3. **Dal + kirli ağaç:** `brain/state.md`'deki önceki MCP işi değişikliği ayrı yerel commit mi, yeni dal mı.

## Kabul edilmiş iskelet (karar 1-A varsayımıyla)

### Sözleşme (paralel paketler bu imzaya kilitli)

- `providers::content(s, kit, theme, narrow) -> El` (providers.rs içinde): yalnız gövde — refresh-error şeridi, arama+çipler, ray+detay. Tam ekran katmanları YOK: kök/header/back/divider, kendi scrollu (`providers-list`), çift ölçü (max_w760+px16), grow'lu loading/centered paneller.
- Durum özeti + Yenile, bölüm başlığı satırında (MCP/Arşiv deseni, I5): Ayarlar tarafı `section_header_with_icon` + sağda Yenile ghost; alt satırda `status_summary`.
- Tek scroll sahibi: `settings_content` (settings.rs:920-925). Kart-içinde-kart yok (I10): sağlayıcı gövdesi doğrudan pane olur, `card()` sarmalayıcı yok.
- Narrow (412pt): 248pt sabit ray detayı ~24pt'ye boğuyor (providers.rs:2731). Ray dar modda üste taşınır (arama/çipler zaten yatay filtre); detay tam genişlik. `narrow` parametresi `settings_pane`'den gövdeye geçer.

### Paketler (tek yazıcı, dosya sahipliği)

- **PK1 — providers.rs** (2810 impl; gövde ayıklama burada kalır, settings.rs'e taşınmaz): `content` fn çıkarımı, narrow kolu, loading/empty/error'un scroll-kolonu uyumlu hâli. Mevcut unit testler (2811+) dokunulmaz.
- **PK2 — settings.rs (+ gerekirse settings/*)**: gerçek pane (`Providers => providers_section`), fallback + active istisnası + `open_providers_screen` silinir; nav/arama press tek kapı (`open_settings_section`, I2); ölü `gap(20)` (I7); arama kataloğuna sağlayıcı aksiyon etiketleri (I3, preselect yok); doküman senkronu (I9: settings.rs doc, state.rs:106-108, providers.rs:35-36 çift satır). Testler tersine çevrilir (nav/arama tıklaması Settings'te kalır, bölüm=Providers, gövde keyleri görünür, nav active).
- **PK3 — state/screens.rs + lib/poll.rs**: `open_settings_section(Providers)` → `ensure_providers_loaded` (Permissions deseni; çevrimdışı ilk açılış loading'de takılmasın). Poll'deki tab tetiği karar-2'ye göre.
- **PK4 — karar-2 "enum kaldır" ise**: state/types.rs, rail.rs, lib/root_view.rs, state/palette.rs, chat.rs mekanik güncelleme (ayrı sahip). "Enum kalsın" ise PK4 boş; `providers::render` ince sarmalayıcı olarak kalır, chat kapısı ayara döner.
- **PK5 — metin/DESIGN**: bot_create.rs:174 metni "Ayarlar > Sağlayıcılar"; DESIGN.md §5/§6 gömülü bölüm dili. (Main ajan, PK1-3 sonrası.)

### Kapsam dışı (A'da özellikle yok)

- Arama ↑↓/Enter klavye zinciri + sonuca kaydırma + sağlayıcı preselect (C'ye kalır).
- Vault/MCP'ye çapraz sıçrama düğmeleri (I4).
- providers.rs bölmesi (2810 impl > 1200 eşiği): sıcak alan ertelemesi — iş raporunda öneri, bu turda değil.

## Doğrulama zinciri

1. Paketler yalnız ucuz kapı: `scripts/check.ps1 -Fast -Package kumo-rune`.
2. Verifier: kullanıcıya sorulur (hepsi / yalnız riskli / atla); onaylanırsa ayrı ajan, paket başına 1 tur.
3. Kapı ajanı bir kez: clippy + nextest + doctest + build + wasm32 (proto değişmedi → drift yok).
4. Canlı kanıt: headless scene/anlık görüntü — geniş + dar pencerede Sağlayıcılar'ın Ayarlar içinde sağda açıldığı; ters test: başka bölüme geçince nav vurgusu güncellenir, sağlayıcı durumu (install/login akışı) pane içinde sürer.
5. `brain/state.md` + log + index (main ajan); providers.rs bölme önerisi rapora.

## Bilinen riskler

- Poll avatar istisnası (poll.rs:211-217) gömmede kalkıyor — canlıda ölçülecek (I8).
- Dar mod sağlayıcı detayı: install/login kod alanı 412pt'de sığmalı (test pinli).
- settings.rs impl 1027 → gövde providers'da kaldığı için şişme yok; yine de 800+ dokunuş raporu düşülecek.
