# 2026-12-12 — UI overhaul + beş denetçinin MAJOR/MINOR bulgularının düzeltmesi (toplu)

Dal: feat/provider-lifecycle (yerel commit; dal taşıma/push kararı kullanıcıda). Kullanıcı onayı: MAJOR+MINOR hepsi düzeltilecek, overhaul ile toplu commitlenecek.

## UI overhaul (sub-agent: ui-overhaul; araştırma OpenBot/MausBot/Rakazo + yerel notlar)

- Soğuk nötr rampa (dark 07080B/27282B/3C3E40/505254; light 9CA0A2/BABABD/D8D9DB/FAFBFC), komşu adımlar ölçüldü 1.359-1.372 (kapı 1.35); açıkta birincil 7.17:1, soluk 4.53:1 (sınırda). Accent koyuda 4DA3E8; seçim artık dolgu+birincil mürekkep, accent yalnız işaretlerde. Hairline %11/%7/%24, hover %6; composer hapı raised; tablo başlığı bant değil kart; onay kartı gölgesiz. DESIGN.md bölüm 3'e hiyerarşi mürekkepten ilkesi eklendi. scripts/ui-audit/ramp.py eski sabitlerle çalışıyor (kendi hesabımla doğruladım).

## Denetim düzeltmeleri (reviewer + review-ui/state/copilot/flows; BLOCKER yoktu)

- Probe yarışları: her seçim probe'u sıfırlar; resolve taslak modeli eşleşmeyen probe'u düşürür; seviyesiz inişte bayat efor temizlenir + commit; kısmi BotUpdated yankısında devam eden seçim taslağı korunur (sync_bot_edit); palet Ctrl+K/rail araması ve sekme değişimi close_header_model_menu üzerinden kapatır; probe 30 sn zaman aşımı (poll tick); bağlantı kaybı ve son bot silinmesi probe'u temizler; ertelenmiş probe prefetch hatasında yeniden kuyruğa girer.
- Efor taşıması: seviyesiz bilinen modelde (ACP dışı cache-miss dahil) eski seviye yeni modele commitlenmeden önce temizlenir.
- Cache: atomik yazım (temp+rename) + dizin oluşturma + 2 sn debounce + poll flush; gelecek damga stale; damgasız girdi 0 damgayla yüklenir; boş iniş damgalanmaz ve stale sayılır; sürüm >1 okunmaz; oturum listesi damgayı da kazanır; çıkışta (ProviderLogoutDone) ilgili giriş bellek+diskten düşer.
- Arama: Türkçe katlama (i ailesi tek i'ye katlanır: openai/OpenAI ve I/ırmak eşleşir); free sorgusu yalnız is_free (grup + pinned pane); sayaç pinned-only sağlayıcıyı sayar; sentetik grup #current sentinel.
- Render: gerçek scrim (dış tık kapatır); katalog yükleniyor/hata ayrımı; efor rezervi içerikten (çip satırı sayısı) + sayaç gizliyken krom ayarı; body tahmini grup başlığı + 56pt satır; meta 2 satıra sarılır + tooltip; sayaç mürekkebi overlay'de secondary; çipler/ray hit::SM; rail dar kartta küçülür, iç kolon w_full; satır çıkış fade; pinned anahtarına entry_id; yetim pin etiketi; aria imleç/seçili etiketleri.
- Klavye: Alt+Down efor çiplerine odak, çiplerde sol/sağ gezinme + Enter/Space seçim + Up aramaya dönüş, Alt+P imleç satırını sabitler, ok tuşları imleç satırını kaydırır (scroll_into_view). Altlık ipuçları genişledi.
- Copilot: cache generation (invalidate sonrası geç iniş reddedilir, damga fetch başında); mutex zehirlenmesinde kurtarma+log; gh auth token 5 sn timeout; hata önceliği (CAPI 401/403 gizlenmez, boş SDK + CAPI auth hata döner); test_connection çıkışsız auth'ta models_count None; CAPI'de reasoning_effort bool/scalar + thinking; SDK eşlemesinde aynı id filtreleri + dedupe + lowercase/trim normalizasyonu; sunucu test dalında auth hatasında cache geçersizleştirme.
- Girdi çözümleme: entry_id_for_model tek yardımla profil/taslak/render yollarında; bot-panel cache gölgesi (seviyesiz katalog seviyeli bot kaydını gizlemez); uses_default artık seçili seviye yoksa true (desteksiz saklı seviye dahil); bellek anahtarı yalnız bot cache'indeki modelde de yazılır.

## Doğrulama

- cargo test -p kumo-rune --lib → 214/214 yeşil (yeni: A→B yarışı, free yalnızlığı, Türkçe katlama, Copilot uçtan uca seviye, cache kenarları, probe payload'ı, probe hata yolları, çıkış temizliği, yankı koruması, pinned-only sayaç; chat: scrim kapatır, katalog yükleniyor, 5 seviye kart içinde).
- cargo test -p kumo-external → 69/69 yeşil (generation reddi, CAPI effort formları).
- cargo clippy -p kumo-rune -p kumo-external --all-targets -D warnings temiz; cargo check -p kumo-server temiz. NOT: kumo-server clippy, başka oturumun commitlenmemiş kumo-provider değişikliklerindeki kullanılmayan importlardan dolayı o pakette duruyor (kapsam dışı, dokunulmadı).
- Yeni rampa kontrastı bağımsız hesapla doğrulandı: komşu 1.359-1.372, birincil 7.17:1, soluk 4.53:1.
- Headless anlık görüntüler (demo): varsayılan/arama/boş durum + overhaul önce/sonrası target/ui-snap/.
- Doğrulanmadı: gerçek daemon + girişli sağlayıcılarla uçtan uca (OpenCode probe süresi, Copilot HTTP/SDK paritesi canlıda), palet görüntüsü (script paleti açamadı), wasm32 derlemesi, ui-audit measure kapıları (ramp.py sabitleri eski).
