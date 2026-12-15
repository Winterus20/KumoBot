# Altı saat ölçüm düzeni — bizim sayaçlara oturtma planı

Tarih 2026-12-15. Yöntem: yalnız statik kod okuma (dosya:satır). Hiçbir sayı bu raporda ölçülmüş gibi sunulmaz. Referans: [Freefall mimarisi](2026-12-15-freefall-mimarisi.md) §6.

## 1. Altı saatin bizdeki karşılığı

Tek bilgisayar eyleminin zinciri:

```
agent turu
  ├─ bağlam kurulumu                        ← ölçülmüyor
  ├─ [3] model çağrısı (stream_with_retry)  ← model_ms ✔
  └─ [4..6] tool_ms (tek yumak)             ← ✔ ama bölünmemiş
        ├─ onay kapısı                      ← sadece event'te, üreticide yok
        ├─ computer_gate
        │    ├─ park (wait_until_free)      ← sayaç var, süre yok
        │    ├─ [4+2] call_payload (action) ← süre yok
        │    ├─ [1+6] call_payload (post-read) ← süre yok, 3 sn tavan
        │    └─ sınıflandırma               ← sonuç var, süre yok
        └─ [5] settle                       ← YOK
```

| # | Saat | Bizim dikiş | Bugün | Kaynak |
|---|---|---|---|---|
| 1 | gözlem (capture+UIA) | `get_window_state` yürüyüşü | ✗ süre, ✔ sayaç | middleware mod.rs:119-143, 392-399 |
| 2 | taşıma (IPC) | stdio JSON-RPC / in-process | ✗ | proxy.rs:689,834; manager.rs:944 |
| 3 | çıkarım | `stream_with_retry` | ✔ `model_ms` | turn_loop.rs:761-763; bench.ps1:901-905 |
| 4 | gönderim | gate → provider | kısmen (`tool_ms` içinde) | turn_loop.rs:1147-1151; benchn.ps1:892-937 |
| 5 | uygulama yanıtı (settle) | *yok* | ✗ | computer_gate.rs:2355-2367 |
| 6 | geri bildirim | sınıflandırma | ✗ süre, ✔ sonuç | computer_gate.rs:2409-2470 |

**Bizde fazladan 7. saat:** onay bekleme — bench'te event gap'i var (bench.ps1:939-953), üreticide tur düzeyinde taşınmıyor.

## 2. Eksikler

### (a) settle
Bugün settle beklemesi **yok**; sürücü döner dönmez tek post-read atılıyor (computer_gate.rs:2355-2367, tavan 3 sn :75).
- **S1 (önerilen):** `post_read_ms` — iki `Instant`. Adı "settle" değil, "post_read".
- **S2:** `settled` boolean + revizyon farkı (veri zaten var :2422-2432).
- **S3 (flag'li):** revizyon değişene kadar bekle — davranış değişikliği, varsayılan kapalı (`KUMO_SETTLE_PROBE=1`).

### (b) dispatch / transport ayrımı
Üç ölçülebilir sınır: gate→provider (computer_gate.rs:2164-2176), manager→middleware (manager.rs:944), middleware→invoker→sürücü (mod.rs:1282-1284). **Gerçek IPC ile sürücü işi ayrılamaz** (sürücü kendi damgasını atmıyor). `action_ms − driver_ms` = kumo tarafı; `driver_ms` = UIA+capture+IPC.
**Zorunlu etiket:** `driver_wiring: in_process | proxy_relay` — aksi halde koşular karşılaştırılamaz.

### (c) capture/UIA süresi
Middleware'de **yok**; yalnız sayaç farkı ve debug satırı (mod.rs:1282-1295). Öneri: `driver_ms` (invoke_raw sınırı) + `middleware_ms` = toplam − driver_ms.

### (d) Karar katmanı boşluğu
Karar adımının eylemi timed + event'li; **okuması** (decision_drive.rs:765-767) ne timed ne event'li, canlı bench'te `model_ms`'e yazılıyor. Düzeltme: `decision_ms` ayrı kalem veya okumayı event'li yap.

## 3. Çıktı deposu

| Sıra | Depo | Artı | Eksi |
|---|---|---|---|
| 1 | `turn_journal` `kind="action_timing"` | proto/migration yok, kanonik DB | okuma ucu gerekir |
| 2 | bench raporu + 4-6 alan | kanal + `-Compare` hazır | canlıda `null` kalır |
| 3 | JSONL | replay kolay | daemon başlangıcına dokunur |
| 4 | ayrı tablo | SQL | migration |

**Öneri: 1 + 2.** `null` = ölçülmedi (0 değil). Eksik post-read'de alan `null` değil, `post_read_ms + outcome=unverified`.

## 4. replay karşılığı
`-Compare` agregada delta verir; **eylem bazlı tablo** ister:
`turn step tool action_ms post_read_ms park_ms approval_ms outcome driver_wiring`
→ yeni `scripts/computer-bench-replay.ps1` (bench raporu + `/api/events` veya journal ucu; daemon'sız fixture testi).

## 5. Proto
Gerekli değil; gerekirse **additive**:
- `EventKind::ToolCallResult += timing: Option<ToolTimingDto>` (events.rs:35-41) — `#[serde(default)]`, precedent `TurnCompleted.usage`
- `TurnCompleted += timing: Option<TurnTimingDto>`

Kırıcı değil; `ts-rs` + drift kapısı maliyeti var.

## 6. İlk adım (en küçük, en değerli)
`computer_gate.rs`'te üç sınırı `Instant` ile sar, mutasyon başına tek satır yaz:
- park (`wait_until_free` :2078)
- eylem (`call_payload` :2164-2176) → `action_ms`
- post-read (`call_payload` :2355-2367) → `post_read_ms`, `outcome`
- `tracing::debug!(action_ms, post_read_ms, park_ms, outcome, driver, "computer action timing")`

Proto yok, event yok, davranış yok; `RUST_LOG=kumo_agent=debug` ile canlıda okunur ve bugünkü `tool_ms` yumağını (iki yürüyüş + IPC + onay) üçe ayırır.

## 7. Test planı
1. Gate zamanlaması: sahte provider ile `action_ms>0`; post-read hatasında `post_read_ms=Some` + `Unverified` (computer_gate.rs:3912/3948/5942/6459 desenleri)
2. Park süresi (sahte port :2765)
3. `TurnTimingReporter` (turn_loop.rs:1850-1865)
4. `driver_ms`/`middleware_ms` (wait_scroll.rs:1288-1814 harness)
5. Proto additive round-trip (eski payload okunur + drift)
6. Bench şeması null-kuralı + `timing_source` yeni değeri
7. Replay script'i fixture ile deterministik
8. **Kabul (yalnız insan):** canlı `-Live` bench'te event türetimi ile in-process sayı tolerans içinde; `driver_wiring` raporda

## 8. Açık
- Sürücü payload'ında hazır süre alanı var mı — canlı probla doğrulanmalı.
- `Utc::now` monotonik değil → negatif delta için clamp.
- Post-read tavanı aşılırsa "ölçülmedi" yazılmalı, 3000 yazılmamalı.
- Altı saat tablosu yalnız bilgisayar eylemi satırlarından beslenmeli (sohbet turları ortalama seyreltir).
