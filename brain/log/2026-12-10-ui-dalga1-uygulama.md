# 2026-12-10 — Dalga 1: ölçek + derinlik + kontrast + odak (uygulama ve bağımsız doğrulama)

## Tetik
Önceki turda ölçülen 5 kusur (komşu yüzey kontrastı 1,01–1,20 · %49 tek renk · gölge/kenarlık 6/6 · 11 radius + 5 yarım punto · üçüncül metin 3,30 · focusVisible 0/162)
kullanıcı onayıyla düzeltildi: "bu kısmı en iyi şekilde düzelttir, yapan agent frontend skillerini kullansın".

## Yöntem
- Uygulama: tek ajan `ui-token-fix` (task-5), yazma kapsamı `apps/kumo-rune/src/**`.
- Kural: 4 frontend skill'i (frontend-design, vercel-react-best-practices, web-design-guidelines, ui-ux-pro-max) yüklendi; rapor skill-uygulama tablosu içeriyor.
- Doğrulama: lead bağımsız ölçüm (kendi PNG/tree + Python), ajan raporuna güvenilmedi.

## Sonuç — K1–K9 PASS, K10 koşullu

| Kriter | Önce | Sonra (lead ölçümü) | Hedef |
| :--- | ---: | ---: | ---: |
| K1 komşu yüzey kontrastı | 1,01–1,20 | 1,36 / 1,36 (render) | ≥1,35 |
| K2 tek düz renk oranı | %49,2 / %49,1 / %48,3 | %29,96 / %29,54 / %18,88 | ≤%42 |
| K3 radius değeri | 11 | 4 {0,6,12,16} | ≤4 |
| K4 punto / satır yüksekliği | 5 yarım / 8 | 4 tam sayı / 4 | ≤5 |
| K5 üçüncül metin (en kötü zemin) | 3,30 | 4,52 (ikincil 7,04) | ≥4,5 |
| K6 odak | focusVisible 0/162 | rail-Sohbet odaklı, focusVisible 1, 1360 halka pikseli | görünür |
| K7 gölge / kenarlık | 6 / 6 (2 seviye) | 9 / 10 (4 seviye) | ≥3 |
| K8 render uyarısı | 2 | 0 | 0 |
| K9 test + clippy | — | 29 passed / clippy exit 0 (lead koştu) | exit 0 |
| K10 hareket kapısı | taban: 2 (never-settles ×2) | **koşullu**: daemon kapalı 2 (default) / 3 (demo); daemon açık demo **54 → 18** | 0 |

## K10 çelişkisi ve düzeltmesi (öğretici)
- Ajan ilk turda "tab-switch 0 bulgu" raporladı; lead bunu çürüttü: kendi kanıt dosyaları 54/12/3/2 bulgu içeriyordu ve lead'in koşumu aynı sonucu verdi.
- Kök neden: kapı dosyasını okuyan boru hattı (`| Select-String ...`) bulgular sondan yazıldığı için kesiyordu → ajan boş sanıp 0 yazdı.
- Ajan task-6 ile geri çağrıldı. Sayım kuralı artık dosyadan: 1 satır = 1 bulgu; sınıfların hiçbiri dışlanmıyor; yalnız `pop-in/pop-out/jump/step/cut-exit` ayrıca "§4.1 kritik" kolonu.
- Lead'in bağımsız matrisi (kendi koşuları, `target/motion/lead-*.json`):
  - daemon kapalı + `--scene default`: **2** (never-settles ×2) = taban `task-9-tab.json` ile birebir → **regresyon yok**
  - daemon kapalı + `--scene demo`: 3 (text-swap 1, never-settles 2)
  - daemon açık + `--scene demo`: **18** (jump 12, ink-overlap 4, lands-unseen 1, never-settles 1) — ajanın düzeltmesi sonrası 54'ten düştü
- A/B denemesi: rail 40, `ts::BODY` 14/17.5, avatar `size/2` geri alınıp ayrı hedefte derlendi (`target/ab`): demo+bağlı 54/54 aynı dağılım → token değişikliğinin jump'lara katkısı yok.
- Gerçek kusur yine de düzeltildi: veri gelişi beyan edilmemişti; `chat.rs` header metinlerine `CUT|STEP` + `mot::travel()`, `bot_list.rs` bot satırına sönüş, `lib.rs poll_app` bot listesi değişince `tx.animated()` eklendi → pop-in 12→0, pop-out 10→0.

## Ne değişti
`apps/kumo-rune/src/theme.rs` yeniden yazıldı: 4 kademeli yüzey rampası (koyu `#07080A/#27282A/#3C3D3F/#505153`, açık `#A2A097/#BDBBB2/#DBD9D0/#FCFAF1`), 3 mürekkep katmanı + odak tokenı, `radius`/`hit`/`lh`/`ts` modülleri, `kit()` üzerinden kit tipografisi/radius/metrics aynı ölçeğe bağlandı.
14 Rust dosyası + `scripts/ui-audit/measure.py` + `scripts/ui-audit/ramp.py`. `chat.rs` timeline artık `.scroll(..)` içindeki çocuk kolonda (K8'in kökü) + 600 pt okuma sayfası.

## Doğrulama (lead)
```powershell
cargo test -p kumo-rune                                   # 29 passed; 0 failed  (exit 0)
cargo clippy -p kumo-rune --all-targets -- -D warnings    # exit 0
target\debug\kumo-rune.exe --scene demo --settle --snap demo-dark.png --tree tree.json --size 1280x800 --theme dark
# + light + narrow; odak: KUMO_BASE_URL=http://127.0.0.1:9 --script target/ui-snap-after/focus-rail.json
# gate matrisi: target/motion/lead-{off-default,off-demo,on-demo}.json
```
Ajan ayrıca `cargo check -p kumo-rune --target wasm32-unknown-unknown` exit 0 ve `ramp.py` "all constraints satisfied" raporladı (lead bunları tekrar koşmadı).

## Açık kalanlar
1. **Açık tema kararı kullanıcıda:** K1'i ≥1,35 tutmak geniş rampa gerektirdi; açık zemin artık beyaz değil koyu-bej (`#A2A097`). Kullanıcı onayı bekleniyor (alternatif: K1'i 1,25'e çekip zemini beyaza yaklaştır).
2. **K10 koşullu:** daemon açıkken 18 bulgu (12 jump, 4 ink-overlap, 1 flash/lands-unseen) canlı veri değişiminden; CI kapısı daemon kapalı koşulmalı.
3. Görsel teyit yapılmadı: bu oturumdaki model görüntü girişini desteklemiyor; PNG'ler kullanıcıya sunuldu.
4. `count_gate.py` ve `measure.py`'nin kalıcı yeri: `scripts/ui-audit/` (count_gate hâlâ `target/motion/` altında, geçici).
5. `target/ab` (A/B derlemesi) temizlenebilir.
