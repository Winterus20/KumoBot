---
title: KumoBot Rune arayüzü — nesnel ölçüm raporu (headless snapshot + element tree)
date: 2026-12-10
status: draft
tags: [ui, rune, olcum, metrik, kontrast, tipografi]
---

# Rune arayüzü — nesnel ölçüm raporu

## 1. Yöntem (yeniden üretilebilir)

```powershell
# demo sahnesi sentetik veriyle çizer; kumod çalışmıyor
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap\demo-dark.png   --size 1280x800 --theme dark
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap\demo-light.png  --size 1280x800 --theme light
target\debug\kumo-rune.exe --scene demo --settle --snap target\ui-snap\demo-narrow.png --size 420x900  --theme dark
target\debug\kumo-rune.exe --scene demo --settle --tree target\ui-snap\tree.json       --size 1280x800 --theme dark
```

Analiz: Python + Pillow ile renk/kontrast dağılımı (`target/ui-snap/analyze.py`), `tree.json` üzerinden stil tokeni sayımı
(`analyze2-4.py`). PNG'ler 2x ölçekte (2560x1600).

**Sınır:** Bu raporu yazan model görüntü girişini desteklemediği için PNG'ler **görsel olarak** değerlendirilmedi;
aşağıdaki her sayı piksel/istatistik veya element ağacı ölçümüdür. Estetik yargı içermez.

## 2. Yüzey (surface) paleti — "derinlik" ölçümü

| Ölçüm | Koyu tema | Açık tema |
| :--- | :--- | :--- |
| Baskın renkler (piksel %) | `#202020` 49,2 · `#212121` 22,1 · `#2b2b2b` 10,9 · `#1f1f1f` 4,7 · `#2e2e2e` 4,1 · `#2a2a2a` 3,5 | `#f3f3f3` 49,1 · `#f0f0f0` 26,7 · `#ffffff` 14,9 · `#ececec` 3,5 · `#e4e4e4` 0,4 |
| Farklı gri yüzey tonu | **6** (31/32/33/42/43/46) | **+** beyaz dahil 4 |
| Komşu yüzey kontrastı | 32↔33 **1,01** · 32↔31 **1,01** · 32↔43 1,15 · 32↔46 1,20 | 243↔240 **1,03** · 243↔255 1,11 |
| Ekranın tek renk kapladığı alan | **%49,2** | **%49,1** |
| Örneklenen yatay satırdaki farklı renk (üst/orta/alt) | 18 / **2** / 6 | 18 / **2** / 6 |
| Gölge tanımlı element | **6 / 162** (`shadows`) | — |
| `blur` / `backdropBlur` | **0,0** (162/162) | **0,0** (162/162) |
| Kenarlık (`borderColor`) | **6 / 162** | — |

**Okuma:** Yedi ayrı yüzey tonu var ama aralarındaki fark 1–2 birim (kontrast 1,01–1,20). Bu aralık algı eşiğinin altında:
kart, panel ve zemin ayrışmıyor, derinlik yalnızca "biraz daha koyu" ile anlatılıyor. Gölge neredeyse hiç yok (6/162),
blur hiç yok. Ekranın yarısı tek düz renk. Bu, "modern görünmüyor" hissinin **ölçülmüş** karşılığıdır.

## 3. Kontrast (WCAG) — okunabilirlik

Zemin `#202020` (ana yüzey) ve `#2b2b2b` (ikincil yüzey) üzerinde:

| Metin rengi | #202020 üzerinde | #2b2b2b üzerinde | Kullanım | Durum |
| :--- | ---: | ---: | :--- | :--- |
| `#f5f5f5` (birincil) | 14,94 | 12,99 | 21 element | AA ✔ |
| `#a8a8a8` (ikincil) | 6,85 | 5,95 | 19 element | AA ✔ |
| `#7a7a7a` (üçüncül) | 3,80 | **3,30** | 5 element | **AA ✘** (normal metin 4,5 ister) |
| `#60cdff` (vurgu) | 9,06 | 7,87 | 2 element | ✔ |
| `#ff847d` (hata) | 6,87 | 5,97 | 2 element | ✔ |

**Okuma:** Yalnız üçüncül metin rengi (`#7a7a7a`) AA eşiğinin altında; ikincil yüzeye düştüğünde 3,30'a iner.

## 4. Köşe yarıçapı ölçeği

`radius` dağılımı: `0` (116) · `6` (15) · `8` (10) · `16` (5) · `14` (5) · `18` (4) · `9` (2) · `12` (2) · `4` (1) · `10` (1) · `2` (1)

**11 farklı değer.** Hâkim 6 ve 8; ama 9, 10, 12, 14, 16, 18 aynı ekranda birlikte kullanılıyor. 6/8/12/16 gibi 4'lü bir ölçek yeterken
yarım adımlar (9, 10, 14, 18) sistemsizlik olarak görünür — kullanıcı "bir şeyler oturmamış" der ama nedenini adlandıramaz.

## 5. Tipografi

`textStyle` ölçümü (yalnız Inter; 57 elementte `color`, 42'sinde `text`):

| Boyut | Adet | Satır yüksekliği |
| ---: | ---: | :--- |
| 11,5 | 2 | 14,38 |
| 12 | 17 | 15,0 / 15,63 |
| 12,5 | 1 | 15,63 |
| 13 | 13 | 16,0 / 16,25 / 17,5 / 20,0 |
| 14 | 9 | 17,5 / 20,0 / 22,4 |

**5 punto, 8 satır yüksekliği.** 12 ve 12,5 gibi yarım puntolar; 13 pt için dört ayrı satır yüksekliği (16/16,25/17,5/20).
Aile tarafı iyi: gövde Inter, kod `Cascadia Mono`, sembol `Segoe UI Symbol` — kod bloğu tek örnekte (`role=code`, 1 element).

## 6. Kontroller ve dokunma hedefleri

| Kontrol | Ölçü (pt) | Not |
| :--- | :--- | :--- |
| Rail sekme düğmesi | 40×40 (`radius` 8) | 8 sekme, 46 pt aralık |
| Bot satırı | 256×52 | `radius` 6 |
| Thread çipi | 240×32 | `radius` 6 |
| Bot arama girdisi | 236×28 | `radius` 6 |
| "Yeni sohbet" satırı | 256×24 | `radius` 6 |

Dokunma hedefi alt sınırı 24×24 (WCAG 2.5.8) karşılanıyor; ama hedefler arasında tutarlı bir ölçek yok (24/28/32/40/52).

## 7. Erişilebilirlik ağacı

- Rol dağılımı (162 element): `group` 59 · `text` 40 · `button` 26 · `icon` 15 · `image` 5 · `textbox` 4 ·
  `cell` 4 · `row` 3 · `columnheader` 2 · `img` 1 · `separator` 1 · `table` 1 · `code` 1.
  **Not:** markdown tablosu gerçekten `table/row/cell/columnheader` rollerine sahip (yani "hiç semantik yok" doğru değil);
  ama `list`, `listitem`, `log`, `tab`, `heading` hiç yok — sohbet geçmişi ve listeler semantik değil.
- `focusable`: **28 / 162**; `focusVisible`: **0 / 162** (bu karede görünür odak çizilmiyor).
- `label` 31 elementte, `help` 12 elementte; `truncate` 7, `clips` 13.
- Canlı bölge / duyuru (`LiveRegion`, `announce`) uygulama katmanında hiç yok (bkz. envanter raporu B5).

## 8. Render çalıştırmasının verdiği uyarılar (hâlâ açık)

```
rune: virtual stack at "root/chat-column/chat-main/timeline-wrap/timeline-list" is not inside a scroll viewport;
      wrap it in `.scroll(..)` or set `scrollY = true`
rune: scroll viewport "root/.../timeline-list" (.scroll at apps\kumo-rune\src\chat.rs:297:18) also sets `.growth(..)`;
      put `.growth(..)` on a child column inside `.scroll(..)` so the viewport box does not take the stack's presented height.
```

Sohbet zaman çizelgesi sanal liste (`.virtual_rows(..., 88.0, ...)`, `chat.rs:290-297`) ile kuruluyor ve viewport sıralaması
uyarı üretiyor: uzun geçmişte kaydırma/stick-bottom davranışının bozulma riski **ölçülmedi** (bench20k koşturulmadı).

## 9. Sonuç — "eksik hissi"nin ölçülmüş nedenleri

1. **Derinlik yok:** 6–7 yüzey tonu ama 1,01–1,20 kontrast; gölge 6/162, blur 0/162, kenarlık 6/162.
2. **Doku yok:** ekranın %49'u tek düz renk; örneklenen orta satırda yalnız 2 farklı renk.
3. **Ölçek yok:** 11 radius değeri, 5 punto + 8 satır yüksekliği, 5 farklı kontrol yüksekliği.
4. **Okunabilirlik sınırda:** üçüncül metin AA altı (3,30–3,80).
5. **Odak görünmüyor:** `focusVisible` 0/162, `focusable` 28/162.
6. **Sohbet kaydırma borcu:** sanal liste + `.growth()` yerleşimi uyarı veriyor (`chat.rs:290-297`).

Bu altı madde, trend araştırmasının "minimalizm değil, ağırlık hiyerarşisi" (Linear, Mart 2026) ve
"karanlık modda ayrım yüzey katmanlarının korunmasına kaydı" bulgularıyla aynı yeri işaret ediyor.
