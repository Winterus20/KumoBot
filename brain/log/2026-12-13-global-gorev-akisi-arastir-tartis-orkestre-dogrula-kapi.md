# Global görev akışı: brief → paralel araştırma → plan tartışması → orkestrasyon → verifier → kapı

**Tarih:** 2026-12-13 · **Tür:** kural (global, tüm projeler) · **Kapsam:** `~/.config/opencode/AGENTS.md` §10 + §8 notu; `OPENCODE_CONSTITUTION.md` §2/§3/Modül D; proje `AGENTS.md` işaretçisi

## Karar
Kullanıcının istediği çalışma modeli global hafızaya yazıldı — her projede varsayılan akış:

| # | Aşama | Kim |
|---|---|---|
| 1 | Brief (istek netleşir) | ana ajan ↔ kullanıcı |
| 2 | Paralel araştırma, bulgular **dosyaya** | `explore`/`explorer` + harici (`context7`/web) |
| 3 | Plan tartışması — **tek durma noktası** | ana ajan ↔ kullanıcı |
| 4 | Orkestrasyon: dosya sahipliğine göre paketler, maksimum paralellik | ana ajan + iş subagent'ları |
| 5 | Verifier: her paket sonrası bağımsız denetim | `code-reviewer` (+ hassas işte `security-auditor`) |
| 6 | Kapı: clippy+test+build+drift(+wasm), **bir kez** | kapı ajanı |

Kullanıcı yalnız ana ajanla konuşur; ana ajan makro işte kaynak kodu yazmaz ve ağır kapıyı koşmaz. Mikro iş (tek dosya / ≤3 çağrı) akışa sokulmaz.

## Çakışma çözümü (kritik)
Eski §8 "ara adımda asla sorma" kuralı ile çelişiyordu. Çözüm yazıldı: **plan onayı bilinçli tek durma noktası**; onaydan sonra §8 aynen işler. §8 başlığına "Kapsam notu" satırı, anayasa §2'ye "Tek istisna — plan kapısı" maddesi eklendi.

## Yapılan düzenlemeler
- `~/.config/opencode/AGENTS.md`
  - Üst blok: 🔁 görev akışı kalıcı tercih bannerı (§10'a işaret).
  - §8: plan öncesi kapsam notu.
  - Yeni **§10**: 6 aşama tablosu, aşama kuralları, değişmez roller, yasaklar.
  - §9 öncelik satırına §10 eklendi.
- `~/.config/opencode/OPENCODE_CONSTITUTION.md`
  - Üst öncelik + çakışma çözümü satırları güncellendi.
  - §2: plan kapısı istisnası.
  - §3: makro döngü §10'a bağlandı.
  - Modül D: **Single-Writer "aynı anda tek yazıcı" → "aynı dosyaya tek yazıcı"** (paralelliği engelliyordu), Maker-Checker'a verifier ajanı + PASS/NEEDS_IMPROVEMENT/FAIL akışı, yeni **kapı ajanı** maddesi (7), skill yönlendirmesi 8'e kaydı.
- `KumoBot/AGENTS.md`: orkestrasyon maddesine §10 işaretçisi.

## Doğrulama
- Başlık ağacı kontrol edildi: global `AGENTS.md` §1–§10 sıralı, §10 son satırda; anayasa Modül D 1–8 numaralı, çift numara yok.
- Harness yeni kuralı oturum içinde yükledi (üç dosya için `<system-update>` diff'i geldi) — yani kural sonraki turlarda bağlayıcı.
- Kod/derleme değişikliği yok; tam kapı koşulmadı.
