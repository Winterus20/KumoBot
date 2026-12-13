# 2026-12-12 — OpenCode model seçiminde düşünme seviyesi yoklaması (probe)

Dal: feat/provider-lifecycle (yerel commit; dal/push kararı kullanıcıda). Önceki tur: [seviyeli modelde açık menü](2026-12-12-model-seviyesi-acik-menu.md).

## Sorun

Kullanıcı: OpenCode modellerinde düşünme oranı (efor) seçilemiyor.

## Kök neden (kod kanıtı)

- Daemon tarafında ACP model listesi yalnız oturumun o anki modeline seviyeleri yazar (extract_models_from_session_new, crates/kumo-external/src/acp/models.rs); diğer modeller supported_efforts boş döner.
- Seviye yoklaması (probe_acp_model_efforts) yalnız sorgudaki adlandırılmış model için çalışır ve handler yalnız o modeli zenginleştirir (merge_acp_model_probe). Seçici ön-yüklemesi botun o anki modeli dışında yoklama yapmaz.
- Sonuç: başka OpenCode modeli seçilince önbellek seviyesizdi; çipler hiç görünmüyor, menü kapanıyordu.

## Ne değişti

- ACP seçiminde seviyeler bilinmiyorsa menü açık kalır ve seçilen model için hedefli yoklama kuyruğa girer (queue_header_effort_probe). Liste inince resolve_header_effort_probe: seviyeler geldiyse model varsayılanını taslağa uygular ve menüyü çipler için açık bırakır; yoklama sonrası hâlâ seviyesizse menüyü kapatır; prefetch in-flight iken yoklama ertelenip inişte yeniden ateşlenir. Hata durumunda bekleyen yoklama düşer ve menü kapanır.
- Beklerken panelde Düşünme seviyeleri yükleniyor… satırı görünür (header-model-effort-loading).
- İlgili gerçek hata: draft_effort_choices provider+preset ile ilk girdiyi buluyordu; aynı preset li iki katalog girdisinde (demo) yanlış girdinin önbelleğine bakıyordu. Yeni draft_entry_id_for_model önce seviyeli kaydı, sonra modeli bulunduran girdiyi seçer; aynı düzeltme bellek anahtarı ve varsayılan efor aramasına da uygulandı.

## Doğrulama

- cargo test -p kumo-rune --lib → 200/200 yeşil. Yeni testler: ACP seçimi + hedefli yoklama + zengin inişin çipleri açması; yoklama seviyesiz inerse kapanma; meşgulken erteleme ve inişte yeniden ateşleme; render testi (yükleniyor satırı → çipler → çip seçimi).
- cargo clippy -p kumo-rune --all-targets -- -D warnings temiz.
- Doğrulanmadı: gerçek OpenCode CLI ile uçtan uca yoklama süresi ve görsel akış (daemon + kurulu CLI gerekir).
