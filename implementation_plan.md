# MCP Klonlarına Tembel Başlatma + Boşta Uyutma — Uygulama Planı

> Tarih: 2026-12-14 · Dal: `feat/mcp-clone-idle-lifecycle` (yerel; push/PR oturum sonunda sorulacak)
> Araştırma: [yaşam döngüsü](brain/research/2026-12-14-mcp-klon-yasam-dongusu.md) · [test kalıpları ve emsaller](brain/research/2026-12-14-mcp-klon-test-ve-ornekler.md)

## Hedef

Bot-başı `browser-*` ve `computer-*` klon süreçleri kayıt anında kurulup boşta sonsuz yaşıyor
(bot başına ~63 MB ayrılmış bellek). Hedef davranış: süreç yalnız kullanılırken yaşasın —
boşta süre dolunca ölsün, kayıt ve araç listesi korunsun, ilk gerçek araç çağrısında kendiliğinden
geri kurulsun.

## Kullanıcı kararları (plan kapısı — 2026-12-14 onaylandı)

- **Boşta süre: 15 dakika** (900 sn). Temkinli seçenek; uzun molalarda bile sayfa durumu çoğunlukla yaşar.
- **Kapsam: iki klon tipi de** (`browser-*` + `computer-*`).
- Kabul edilen sonuç: tarayıcı klonu uyurken açık sayfalar gider; profil dizini (çerez/giriş) disktedir, kalıcıdır.

## Tasarım kararları

1. **Dormant temsili (proto'ya dokunmadan):** `ManagedServer`'a `dormant: bool` + `last_used_at: Option<Instant>`
   alanları. İç durum `Connected` kalır (araç indeksi ve ilan kapıları aynen çalışır — araçlar model yüzeyinde
   görünmeye devam eder); yalnız `summary()` uyuyan sunucuyu dışarıya `Disconnected` raporlar (dürüst UI,
   session türetimi canlı saymaz). `list_servers` liveness sweep'i dormant kaydı `Error`'a çevirmez, araçları silmez.
2. **Aktivite damgası:** başarılı araç çağrısı dönüşünde `last_used_at = now` (note_driver_ok emsali).
   Kayıt ve uyanış da damgalar. Frame/preview ve iç probe çağrıları **damgalamaz ve uyandırmaz**:
   dormant bilgisayarda `call_computer_frame_raw` uyanışsız `NoFrame` döner (arayüz poll'u klonu diriltmez).
3. **Eviction:** yalnız evictable klonlar (prefix `browser-`/`computer-` + enabled). Süre dolunca:
   scope'u al, iç kilidi bırak, `shutdown().await` ile süreci zarif öldür (remove_server deseni),
   `dormant = true`. Kayıt, config, tools ve computer middleware durumu **korunur**
   (yalnız remove/config değişimi middleware'i temizler — mevcut davranış).
4. **Wake (ilk çağrıda uyanma):** manager-içi özel yol — `add_or_update_server` DEĞİL (o middleware'i ve
   araçları siler, `Starting`'e düşürür). Saklı config'den connect + tools/list (mevcut connect gövdesinden
   çıkarılan ortak yardımcı), tools tazelenir, middleware korunur, `dormant = false`, damga tazelenir.
   Başarısız wake: dormant kalır, çağrı hata döner; sonraki çağrı tekrar dener.
5. **Serileştirme:** sunucu başına spawn kilidi. Wake bu kilidi alır (tek-uçuş);
   connect sonrası kayıt config'i değişmişse kurulan client düşürülür (nesil koruması).
   `add_or_update_server` da evictable kimliklerde aynı kilidi alır.
6. **Reaper:** manager-içi tembel başlayan arka plan görevi (`spawn_quota_ticker` deseni; ilk sweep gecikmeli).
   Tick aralığı: `clamp(timeout/4, 50ms, 30s)`. Handle iç durumda, `shutdown_all` abort eder.
   Süre ayarı: const varsayılan **900 sn** + `KUMO_MCP_CLONE_IDLE_SECS` env (turn_loop resolve deseni) + test/bootstrap için
   `set_clone_idle_timeout(Duration)` setter'ı. **0 = tamamen kapalı.**
7. **Computer ensure uyumu:** dormant kayıt summary'de `Disconnected` göründüğü için tur başı
   `ensure_computer_for_turn` mevcut tam kayıt yolunu koşar (denetim+probe) — süreç tur başında eager geri kurulur.
   Browser'da tur başı ensure yok; uyanma yalnız ilk araç çağrısında olur (yeni yol, wake bunu karşılar).

## Dosya haritası (tek yazıcı paketi P1)

| Dosya | Değişiklik |
|---|---|
| `crates/kumo-mcp/src/manager.rs` | `ManagedServer` alanları; summary dormant eşlemesi; list_servers sweep istisnası; call_tool_inner'da wake kancası + aktivite damgası; frame/probe dormant kapısı; connect yardımcısı çıkarımı; idle modül bildirimi |
| `crates/kumo-mcp/src/manager/idle.rs` (yeni) | idle timeout resolve (const+env+setter), evictable predicate, `evict_idle_clones` sweep, reaper görevi, wake gövdesi, testler |

Dokunulmayacaklar: `computer_registration.rs` (impl 1528, zaten 1200+ bölme eşiğinde — yeni kod içine girmez),
`kumo-proto` (donmuş DTO; yeni status varyantı yok), `kumod` tesisatı (env manager içinden okunur).

Modül bölme notu: `manager.rs` impl 991 satır (800 bandı aşık). Yeni mantık `manager/idle.rs` altına gidecek;
kalan büyüme iş raporunda bölme önerisiyle sunulacak (sıcak alan: bölme dal inince).

## Kabul kriterleri (testler, gerçek node mock süreçleriyle)

1. `evict_then_wake_on_call`: browser- mock kaydı → çağrı başarılı → süre dolunca sweep süreci öldürür
   (summary `Disconnected`, iç scope boş, araçlar hâlâ ilanda) → sonraki çağrı yeniden kurar, aynı cevap, süreç canlı.
2. `dormant_not_woken_by_frame`: computer- mock dormant iken frame yolu uyanışsız NoFrame döner, süreç ölü kalır.
3. `generic_server_never_evicted`: prefixsiz mock (örn. `alpha`) sweep sonrası canlı ve `Connected`.
4. `zero_timeout_disables`: timeout 0 iken sweep hiçbir şeyi uyutmaz.
5. `concurrent_wake_single_spawn`: dormant sunucuya iki paralel çağrı ikisi de başarılı; tek süreç ayağa kalkar.
6. Aktivite tazeleme: çağrı yapıldıkça süre dolmaz (kısa timeout + aralıklı çağrılarla sweep'in öldürmediği gösterilir).

Ucuz kapı: `.\scripts\check.ps1 -Fast -Package kumo-mcp`. Sonra kullanıcıya sorularak verifier,
ardından tek kapı ajanı (clippy + test + doctest + build).

## Riskler

- İlk computer çağrısı wake latent'liği: connect timeout computer'da 120 sn'ye kadar çıkabiliyor;
  pratikte sürücü açılışı saniyeler mertebesi. Kabul: yalnız uzun boşluktan sonraki ilk çağrı öder.
- Tur ortasında uzun duraklama (>15 dk) tarayıcı sayfa durumunu sıfırlar — kullanıcının kabul ettiği sonuç.
- Harici proxy kendi çocuğuyla sürerken manager klonunun uyuması: session türetimi summary `Disconnected`
  göreceği için tutarlı; canlı doğrulama kapı sonrası ayrıca not edilecek.

## Doğrulama kanıtı

- Yeni süreç-düzeyi testler (spawn/ölüm/respawn gerçek çocuk süreçle).
- Kapı raporu (clippy/test/build yeşil).
- Canlı ölçüm: yeni binary ile kumod açılıp klon süreçlerinin boşta ölüp ilk çağrıda kalktığı
  süreç listesiyle gösterilecek (kullanıcının çalışan eski daemon'una dokunulmayacak).
