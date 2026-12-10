---
title: Winkfold Avatar Kütüphanesi — Avatar Hattı İçin Kaynak Notu
date: 2026-12-10
status: draft
tags: [ui, bots]
---

# Winkfold Avatar Kütüphanesi — Avatar Hattı İçin Kaynak Notu

## Soru / Amaç

Kullanıcı `https://github.com/AdityaKodez/winkfold` adresini "avatar için not et" diyerek verdi. Bu not, referansı `apps/kumo-rune/src/avatar/` hattı için kalıcı hale getirmek ve lisans durumunu netleştirmek için açıldı. Kod değişikliği yok.

## İncelenen Birincil Kaynaklar

- https://api.github.com/repos/AdityaKodez/winkfold — depo meta verisi (erişim: 2026-12-10)
- https://raw.githubusercontent.com/AdityaKodez/winkfold/main/README.md — 15.412 bayt (erişim: 2026-12-10)
- https://api.github.com/repos/AdityaKodez/winkfold/contents/ ve `.../contents/packages/avatars` — dosya listesi (erişim: 2026-12-10)
- https://registry.npmjs.org/@winkfold%2Favatars — npm kaydı (erişim: 2026-12-10)

## Doğrudan Gözlemler (Kanıtlı)

- Depo açıklaması: "Winkfold avatar studio and SVG avatar library". 90 yıldız, 3 fork, 0 açık issue; oluşturma 2026-12-06, son push 2026-12-09; konular: `avatars`, `nextjs`.
- README: `boring-avatars` yerine geçen, sıfır çalışma zamanı bağımlılıklı, deterministik animasyonlu SVG avatar kütüphanesi; 4 pakette 80 karakter (Doodles 20, Blocks 20, Profiles 32, Bloom kalanı).
- Etkileşim: `blocks` paketinde **imleç göz takibi**, `profiles`'ta hover/click/klavye tepkileri (`delight`, `curious`, `sleepy`), `doodles` ve `bloom`'da yüz eğimi; README `prefers-reduced-motion` desteği ve tam klavye gezinmesi iddia ediyor.
- Determinizm: `name` (kullanıcı adı, e-posta veya id) verildiğinde her zaman aynı karakter ve renk.
- Foto yolu: `src` verilirse kullanıcı fotoğrafı; boş veya yüklenemezse deterministik SVG'ye düşüyor.
- Paket: `@winkfold/avatars` npm son sürüm **2.0.0** (2026-12-08), npm meta verisinde `license: MIT`, çalışma zamanı bağımlılığı yok, `react >= 18` isteğe bağlı peer; `/server` (client JS 0 KB) ve `styles.css` girişleri var.
- Lisans kanıtı zayıf: depo kökünde `LICENSE` yok, kök `package.json`ta `license` alanı yok, `packages/avatars/LICENSE` isteği 404. MIT beyanı yalnızca npm meta verisinde.

## Çıkarımlar ve Öneriler

- Bizim hattaki karşılığı: [avatar/README.md](../../apps/kumo-rune/src/avatar/README.md) "Differences from the vendor engine" listesindeki **#5** (bakışın yön başına sınırlandırılması), **#10** (foto avatarlar) ve `reduced_motion` politikası. Winkfold'un göz takibi ve klavye tepkileri, `avatar/live.rs` + `avatar/follow.rs` dilimleri için davranış referansı olarak kullanılabilir.
- Kopyalama değil referans: depoda lisans dosyası bulunmadığı için gövdeye vendor etmek lisans netleşmeden yapılmamalı; npm'deki MIT alanı tek başına yeterli kanıt değil.
- React/Web odaklı olduğu için Rune (Rust) tarafına doğrudan taşınamaz; alınacak şey davranış tasarımı ve isim→karakter/renk deterministik eşleme fikri.

## Doğrulanmamış Noktalar

- Canlı demo (`winkfold.dev`, `winkfold.akoder.xyz`) ve docs sayfaları açılmadı; karakter üretim algoritması (hash → karakter/renk) okunmadı.
- `prefers-reduced-motion` altında etkileşimlerin gerçekten durduğu tarayıcıda ölçülmedi.
- Kodun Rune/Rust tarafındaki herhangi bir davranışla birebir karşılaştırması yapılmadı.
