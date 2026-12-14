# Kapı ajanı: ağır doğrulama ana ajanın çağırdığı ayrı ajan; ana ajan büyük görevde yalnız orkestrasyon

**Tarih:** 2026-12-13 · **Tür:** kural (docs-only) · **Kapsam:** `AGENTS.md` "Derleme/Test Hızı"

## Karar
- **Kapı ajanı:** Ağır zinciri (`clippy` + `test`/nextest + `test --doc` + `build` + drift + wasm32) **ana ajan değil**, ana ajanın tüm işler bitince **bir kez** çağırdığı ayrı ajan (`test-runner`, yoksa `general`) koşar; tek rapor döner. Kapı ajanı, "subagent yalnız ucuz katman" kuralının tek istisnası.
- **Ana ajan rolü:** Makro işte (2+ dosya, 3+ adım, yeni crate/özellik, mimari kırılma) yalnız orkestrasyon: planla → subagent'lara böl (tek yazıcı, ucuz `check` ile döner) → kapı ajanını çağır → raporları birleştir → `brain/` kaydı. Mikro işte (tek dosya, ≤3 çağrı) doğrudan kendisi yapar.
- Kapı parçalara bölünmez, aynı iş için ikinci kez çağrılmaz; kırmızı rapor gelirse onarım sonrası **bir kez** yeniden çağrılır.
- `-Fast -Package <crate>` edit loop'ta, `-Medium` en fazla commit öncesi, tam kapı yalnız kapı ajanında.

## Gerekçe
- Ana ajan ağır zinciri kendisi koşunca hem bağlamı test/build loglarıyla şişiyor hem de orkestrasyon işi (rapor birleştirme, `brain/` kaydı) bekliyordu.
- Ağır zinciri ikinci bir ajana devretmek, tek `target/.cargo-lock` disiplinini korurken ana ajanı planlama/koordinasyon hattında tutar.
- Orkestrasyonu her işe zorlamak ters yönde zaman kaybı: tek dosyalık düzeltmede subagent açmak maliyeti artırır; bu yüzden eşik (2+ dosya / 3+ adım) yazıldı.

## Doğrulama
- `AGENTS.md` "Derleme/Test Hızı" bölümü bütün olarak okundu; `Test koşucusu` maddesi değişmedi (edit sırasında yanlışlıkla silindi, aynı oturumda geri konuldu; `git diff` yalnız kapı maddesi + yeni orkestrasyon maddesini gösteriyor).
- Kod/derleme değişikliği yok (docs-only).
