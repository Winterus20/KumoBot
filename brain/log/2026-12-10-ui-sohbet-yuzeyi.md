# 2026-12-10 — Sohbet kolonu tek sürekli yüzey (kullanıcı geri bildirimi)

## Tetik
Kullanıcı, Dalga 1 sonrası ekran görüntüsüne bakarak: "ortadaki o siyah üstüne gri sohbet balonu iyi olmamış, siyah kısımlar hep boş kalmış, o siyah kısmın hepsi sohbet ekranı olacak."

## Ölçülen kusur (düzeltme öncesi, lead ölçümü)
- `chat-main` [336,0,944,800] dolgu **#07080A**; ortada yüzen `timeline-sheet` [508,63,600x643] dolgu **#3C3D3F** (kolonun %63,6'sı).
- Sheet'in solunda/sağında kalan 172 pt şerit: **%100 near-black**; sohbet gövdesi **%45,9–46,8 near-black**.
- Kullanıcı balonu `bubble-m1` **#07080A** = tuval rengi → gri sayfa üstünde siyah balon.
- `header-bot-pill` **#07080A** → gri header üstünde siyah blob; `approval-mode-segment` composer içinde siyah delik.
- `rail` + `botlist` ikisi de #27282A, dikiş yok → 336 pt tek gri levha; içerik kromdan daha koyu (hiyerarşi ters).

## Yapılan (ajan `ui-token-fix`, task-7)
Kademelerin **değerleri değil rolleri** değişti: `canvas` (#07080A) = krom (rail + bot list), `surface` (#27282A) = sohbet kolonu ve diğer sekme kökleri, `raised` kart/çip, `overlay` yüzen katman.
- `chat.rs`: yüzen `timeline-sheet` tamamen kaldırıldı; `timeline-wrap` = surface + hafif dikey düşüş (`chat_falloff`, #27282A→#1E1F21, 1,12:1); okuma ölçüsü 600 pt **hizalama** ile korundu (dolgu farkı değil); header hapı/model hapı `raised`+hairline; kullanıcı balonu `bubble_fill()` = accent yıkaması.
- `theme.rs`: `inset` artık `surface`→`canvas` %40 = #1E1F21 (near-black eşiğinin üstünde, "delik" değil hafif çukur); `border_strong` (%30) rail|botlist dikişi.
- `rail.rs`/`bot_list.rs` krom = canvas + dikiş; `composer.rs` bar gölgesi kalktı; `usage.rs` offline banner `reveal(Edge::Top)` + `CUT|STEP`; diğer sekme kökleri surface.
- Araçlar: `scripts/ui-audit/measure.py` bölge modu + N1/N2/N3 kapıları; yeni `scripts/ui-audit/mapview.py` (PNG → ızgara sembol haritası, görüntü okumadan görsel doğrulama).

## Bağımsız doğrulama (lead)
| Kriter | Önce | Sonra (lead ölçümü) |
| :--- | ---: | ---: |
| N1 CHAT_BODY near-black | %45,9 | **%0,0** |
| Sol/sağ şerit near-black | %100 | **%0,0** |
| N2 süreklilik | chat-main #07080A ≠ sheet #3C3D3F | **chat-main = header = timeline-wrap = composer = #27282A** |
| N3 balon kontrastı | 1,84 (siyah balon) | **2,25** (#39627A ↔ #27282A) |
| radius / punto / satır | 4 / 4 / 4 | 4 / 4 / 4 (korundu) |
| render uyarısı | 0 | **0** |
| `cargo test -p kumo-rune` | — | **29 passed; 0 failed** |
| clippy `-D warnings` | — | **exit 0** |
| hareket kapısı (daemon kapalı) | default 2 · demo 3 | **default 2 (never-settles ×2) · demo 3** = taban |
Açık tema: krom #A2A097 (%83,5), sohbet #B3B1A8→#DBD9D0 — aynı hiyerarşi (içerik daha açık).

## Kalan / dikkat
1. **Krom artık siyah:** rail+botlist #07080A (ekranın %26'sı); bot listesinin içerik altı bölgesi demo verisinde %99 boş. Gerçek kullanımda botlarla dolar; yine de kullanıcı "sol taraf boş siyah" derse krom #1E1F21'e çekilebilir.
2. **`chat_falloff` gradyanı** 1,12:1 ile sınırda — gözle bakılması gereken tek nokta.
3. Görsel teyit yok (model görüntü girişini desteklemiyor); kanıt piksel + ızgara haritası + ağaç ölçümü.

## Dosyalar
`apps/kumo-rune/src/{chat,theme,rail,bot_list,composer,usage,plugins,sdui,settings,providers,gorunum_editoru}.rs`, `scripts/ui-audit/{measure,mapview,ramp}.py`, rapor [research/2026-12-10-ui-sohbet-yuzeyi.md](../research/2026-12-10-ui-sohbet-yuzeyi.md).
