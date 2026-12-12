# Ekran dili genişletme — tüm sekmeler ve paneller (2026-12-11)

Önceki görsel yenilemenin (bot kimlik rengi + cevap bloğu) dili diğer sekmelere
ve panellere taşındı; [DESIGN.md](../../apps/kumo-rune/DESIGN.md) ve
[spec.md](../../apps/kumo-rune/design/spec.md) güncellendi. Temel araştırma:
[2026-12-11-gorsel-rakip-karsilastirma.md](../research/2026-12-11-gorsel-rakip-karsilastirma.md).

## Değişiklikler (apps/kumo-rune)

- **Rail**: aktif sekme hapı seçili botun kimlik renginde dolu (matched uçuş
  korundu), ikon çift mürekkebiyle. İpucu: koyu mor botta açık mavi yerine mor hap.
- **Sayfa başlıkları**: Sağlayıcılar, Eklentiler, Kullanım, Ayarlar, Paneller
  başlıkları TITLE -> DOC hero adımına çıktı.
- **Sağlayıcılar**: simge karosu müsaitken dolu kimlik yüzeyi (CARD radius),
  ikon çift mürekkebinde. Küçük seçim göstergeleri (check/kenarlık/"yeni")
  global accent'te kaldı — koyu kart üzerinde okunabilirlik kararı.
- **Kullanım**: istatistik değerleri DOC; çevrimdışı bandı %12 -> %8 danger.
  Kota Progress barları kit accent'inde kaldı (kit düzeyi, bot başına değil).
- **Eklentiler**: kartlar CARD radius + 14 padding + gölge; durum rozeti SHEET hap.
- **Ayarlar**: kartlar CARD radius; tema segmenti aktif hapı kimlik çifti.
- **Sağ panel**: Bot/İş sekmeleri kimlik dolgulu; İş akışında durum işareti
  semantik renkli (✓ success, ! danger, … accent), araç adı ikincil mono.
- **Paneller (SDUI)**: panel çipleri kimlik dolgulu; liste işareti kimlik
  renginde; başlık DOC.
- **Komut paleti**: seçim hapı kimlik yıkaması (%20) — `bot_accent_or` yardımcısı
  slots.rs'e eklendi.
- **DESIGN.md**: §3 accent maddesi dolu kimlik yüzeyleri listesiyle genişletildi;
  §4 DOC hero kullanımı netleşti; §6'ya ekran dili, sağ panel ve SDUI maddeleri
  eklendi. **spec.md**: §3.1 rail aktif sekme maddesi kimlik hapıyla güncellendi.

## Doğrulama

- `cargo check -p kumo-rune`: geçti.
- `cargo nextest run -p kumo-rune`: **172/172 geçti**.
- `cargo clippy -p kumo-rune --all-targets -- -D warnings`: temiz.
- **Doğrulanmadı**: ekran görüntüsü alınmadı; görsel onay kullanıcıda.
  Push/PR yok (oturum sonu sorusu). Bot panelindeki küçük seçim göstergeleri
  bilinçli olarak global accent'te bırakıldı (DESIGN §3 kuralı).
