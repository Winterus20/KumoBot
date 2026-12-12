# 2026-12-11 — Brain İnceltme: state/index Şişmesi

**Tarih:** 2026-12-11  
**Faz:** pre-alpha (`feat/avatar-exact-gaze`)  
**Durum:** Tamamlandı

---

## Amaç

Kullanıcı bildirimi: `brain/state.md` (115,5 KB) ve `brain/index.md` (56,5 KB) her oturum başında tam metin okunuyordu. Ölçüm kök nedeni gösterdi: `state.md` canlı durum yerine başına eklenen 102 maddelik changelog'a (110 satır, 70,1 KB, madde başı ort. 627 karakter) dönmüştü; `Mevcut Gerçeklik` de tarihli kayıtlarla 36,6 KB olmuştu. `index.md` ise dosya sisteminin elle tutulan kopyasıydı (Log bölümü tek başına 37,3 KB, Research 16,2 KB). Her iki dosya da `brain/log/` kayıtlarının tekrarını taşıyordu.

| Dosya | Önce | Sonra |
| :--- | ---: | ---: |
| `brain/state.md` | 115,5 KB / 213 satır | 4,6 KB / 38 satır (bütçe ≤20 KB) |
| `brain/index.md` | 56,5 KB / 258 satır | ~7 KB / ~101 satır (bütçe ≤15 KB) |
| `brain/archive/state-history-2026-12.md` | — | 113,8 KB (taşınan tarihli kayıtlar, oturum başında okunmaz) |

## Yapılanlar

1. **Arşivle (silme yok):** `brain/archive/state-history-2026-12.md` oluşturuldu; `state.md` üst changelog maddeleri (102), `Mevcut Gerçeklik` tarihli kayıtları (37 madde) ve `Son Oturum Bağlantısı` listesi aynen taşındı (arşivde toplam 160 madde satırı). `brain/log/` ve `brain/decisions/` dosyalarına dokunulmadı (append-only kuralı korundu).
2. **Snapshot:** `brain/state.md` canlı durum olarak yeniden yazıldı: Aktif Faz, Mevcut Gerçeklik özeti, Sıradaki Adımlar, Son Oturum Bağlantısı. Yeni iş buraya changelog maddesi olarak eklenmez; ayrıntı günlüğe gider, snapshot satırı güncellenir.
3. **Üretim:** `scripts/brain-index.ps1` yazıldı. `brain/index.md` içindeki işaretler arası bölümleri dosya sisteminden üretir: Decisions tam tablo (ADR frontmatter + H1), Research en yeni 10, Log en yeni 15; tam envanter `glob` ile bulunur. Statik bölümlere dokunmaz, tekrar koşumu aynı çıktıyı verir.
4. **Kurallar:** `AGENTS.md` okuma rotası (index tam metni okunmaz, ≤20/≤15 KB bütçeler, index tazeleme = betik koşumu) ve `brain/README.md` okuma/yazma kuralları güncellendi. Yeni ders `brain/lessons.md` sonuna eklendi (PS5.1 BOM dersi).

## Doğrulama ve Kanıtlar

- Bölüm bazlı bayt ölçümü (pwsh): state toplam 115,5 KB — üst bölüm 70,1 KB, Mevcut Gerçeklik 36,6 KB, Son Oturum 6,6 KB, Sıradaki 2,2 KB; index toplam 56,5 KB — Log 37,3 KB, Research 16,2 KB.
- Arşiv aktarımı sayıldı: üst 102 madde + Mevcut Gerçeklik 37 madde kaynakta; arşiv dosyasında 160 madde satırı (Son Oturum listesi dahil).
- Betik: pwsh ile exit 0; `powershell` (5.1) -ExecutionPolicy Bypass ile exit 0 (BOM onarımı sonrası; ilk koşuda BOM düşmesi parse hatası verdi); aynı dosya kümesinde iki koşu aynı SHA256 üretti (idempotent).
- `brain/state.md`: 4723 bayt / 38 satır. `brain/index.md`: ~7 KB (betik çıktısı sizeKB ile raporlanır).
- Link kontrolü (state + index, göreli bağlantıların hedef varlığı): günlük dosyası oluşturulduktan sonra kırık bağlantı kalmadı beklentisiyle bu kayıt yazıldı; toplu sonuç oturum raporunda.
- Kod değişmedi; belge-only iş olduğundan cargo koşulmadı (hüküm: link/git status kontrolü).

## Açık Kalanlar / Sıradaki Adım

- `brain/lessons.md` 23,6 KB / 45 satır ile oturum başı rotasında hâlâ en büyük kalem; bu işte dokunulmadı. Gerekirse konu bölümlerine ayrıştırma ayrıca ele alınır.
- Çalışma sırasında paralel bir oturum `brain/research/2026-12-11-frontend-ilham-sentez.md` dosyasını ekledi ve ağaçta önceden duran `brain/research/_tmp-test.md` bırakıldı; ikisine de dokunulmadı ve bu commit'e alınmadı. Index üretimi frontend-ilham-sentez dosyasını da listeler; sahibi oturum commitleyince dizin tutarlı olur.

