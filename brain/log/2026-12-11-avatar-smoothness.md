# Hareket pürüzlülüğü düzeltmesi (tarama + düzeltme) (2026-12-11)

Kullanıcı bildirimi: hareketler doğal değil, smooth değil, bazen takılıyor, bir anlığına farklı yere eğriliyor. İş subagenta verildi: önce tarama, sonra düzeltme (`hareket-duzgunlestirme` → `5a4e69a`).

## Kök nedenler → düzeltmeler

| # | Kök neden | Düzeltme |
|---|---|---|
| 1 | hover() spring'i zeta=0.7: adım yanıtı %4,6 aşım, her poll retarget büyütüyor (yanlış yöne eğilme) | yeni mot::follow() tokenı (zeta=1.0 kritik sönüm) gaze+attention için |
| 2 | Kontur pitch işareti ters: aşağı bakış silüeti yukarı eğiyordu | pitch işaret çevrildi + apeks yön testi |
| 3 | Glance iptali anında: hedef tek karede ışınlanıyordu; hız poll kadansına bağımlı eşikti | sin² zarf, iptalde 0.18sn fade-out, hız gerçek birim/sn (0.30) |
| 4 | tick her poll'da koşulsuz poz saklıyor: 1e-3 pose_changed kareden kareye karşılaştırınca yavaş kuyruklar sonsuza dek yutuluyordu (donma) | yalnız commit edilen pozlar saklanıyor, karşılaştırma sunulan kareye karşı |
| 5 | Önizleme çip pozu ham OS gaze'i ağırlık 1.0 veriyordu (jitter) | canlı follow spring çıktısı yeniden kullanılıyor |
| 6 | Kontur her kare tam SVG tarama+flatten koşuyordu (hitch) | path::cached_subpaths gövde başına Arc önbellek |
| 7 | drop_faintest görünür ağırlıklı variant'ı da silebiliyordu (pop) | cap yumuşatıldı: görünür ağırlık asla düşürülmüyor |

Elenen şüpheliler: büyük dt alt-adım sorunu yok (Spring::sample kapalı form, testle kilitlendi); wander/blink saccade'leri smoothstep'li ve sürekli.

## Doğrulama

- Subagent: 149 → 157 passed, clippy temiz. Entegrasyon sonrası ana ağaçta yeniden: 157 passed + clippy temiz.
- 8 yeni deterministik test: aşım/monotonluk, büyük-dt eşdeğerliği, glance iptal süreksizliği yokluğu, variant cap, yavaş drift commit'i, pitch yönü, parse önbelleği, preview gaze geçişi.
- Görsel onay kullanıcıda.
