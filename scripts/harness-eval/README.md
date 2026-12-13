# harness-eval — sabit yerel değerlendirme seti (P0 ölçüm zemini)

Bu dizin, KumoBot deposunda **harness değişikliğinin işe yarayıp yaramadığını** ölçen sabit, küçük bir görev seti ve koşucusudur. Amaç sıralama tablosu üretmek değil: aynı 8 görevi hep aynı check komutlarıyla koşup, değişiklik öncesi/sonrası sonuçları yan yana koyabilmek.

## Neden böyle bir set var

Harness (prompt, araç şeması, tur döngüsü, onay kapısı, hafıza) değiştiğinde "daha iyi oldu" hissi tek başına kanıt değildir. Ölçüm zemini şu tek soruyu yanıtlar:

> Bu depoda sıradan bir işi bitirebiliyor mu, ve bitirirken derlemeyi bozmuyor mu?

- Görevler bu repoya ait (kumo-hooks, kumo-memory, kumo-security, kumo-store, kumo-provider, kumo-agent, kumo-external, `scripts/ci`).
- Her görev tek oturumda bitecek kadar küçük, check komutu deterministik ve çevrimdışı.
- Bu set bir kıyaslama tablosu **değildir**: görevler zorluk sırasına dizilmemiştir ve skor başka bir modele/repoya taşınamaz.

## Dosyalar

| Dosya | Görev |
|---|---|
| `eval.ps1` | Koşucu: `-List`, `-Validate`, `-Run`, `-DryRun` |
| `tasks.json` | 8 görev tanımı (şema: `version`, `tasks[]`) |
| `results/` | Koşu kayıtları; `results/.gitkeep` yalnızca dizini tutar |
| `README.md` | Bu belge |

Görev alanları: `id`, `class` (`fix`/`refactor`/`test`/`stub`), `prompt` (bota verilen tek cümlelik iş), `check` (başarı ölçütü komutu), `expect_files` (dokunulması beklenen dosya desenleri), `notes` (kısa gerekçe).

Kodlama sözleşmesi: `eval.ps1` ve bu belge UTF-8 BOM + CRLF (PS 5.1 Türkçe karakter tuzağı); `tasks.json` bilinçli olarak **BOM'suz** düz UTF-8'dir ki `python -m json.tool`, `jq` gibi standart araçlar da açabilsin — `eval.ps1` onu `-Encoding UTF8` ile okur ve PS 5.1'de de Türkçe karakterler doğru çözülür.

## Kullanım

```powershell
pwsh scripts/harness-eval/eval.ps1 -List        # şemayı doğrular, görevleri listeler
pwsh scripts/harness-eval/eval.ps1 -Validate    # her görevin check'ini bugünkü ağaçta koşar
pwsh scripts/harness-eval/eval.ps1 -DryRun      # -Run planını yazar, hiçbir şey göndermez
pwsh scripts/harness-eval/eval.ps1 -Run -Label before-harness
```

Tek görev üzerinde çalışmak için `-Task <id>`; başka bir daemon için `-BaseUrl`; belirli bir bot için `-BotId`.

Çıkış kodları:

| Kod | Anlam |
|---|---|
| 0 | Başarılı (şema geçerli, doğrulama yeşil, koşuların hepsi geçti) |
| 1 | Şema ihlali, doğrulama kırmızı ya da en az bir görev başarısız |
| 2 | kumod uçlarına ulaşılamadı, parametre hatası ya da kirli ağaç |

### `-List`

`tasks.json` şemasını doğrular: eksik alan, geçersiz `class`, tekrar eden `id`, boş `expect_files` → hangi görev ve hangi alan olduğu yazılır, çıkış kodu 1. Şema temizse görev tablosu basılır.

### `-Validate`

Her görevin `check` komutunu **çalışma ağacında** koşar ve **hepsinin yeşil olmasını** şart koşar. Kırmızı çıkan varsa görev tanımı bu repo için bozuktur (yani check, repoyu tarif etmiyordur), bot başarısız olmuş sayılmaz. Bu adım "başlangıçta geçen durum" ile "iş yapılmış" ayrımını check'e yüklemez; o ayrım `-Run` sırasında `expect_files` ile kurulur (aşağıya bakın).

Check komutları özellikle derleme kapılarıdır (`cargo check -p <crate>` ve bir adet stdlib unittest). Gerekçe: deterministik, ağ/servis gerektirmez, tek crate kapsamında kalır ve doğrulama adımını dakikalar içinde tutar. Test binary'leri bağlamak pahalı ve kilit üretir; bu sette amaç derlenebilirliği korumak. Python kontrolü `-B` ile koşar, böylece `scripts/ci/__pycache__` gibi iz bırakmaz ve `git status` kirlenmez.

### `-DryRun`

Hiçbir HTTP çağrısı yapmaz, hiçbir sonuç dosyası yazmaz. Hangi uçlara gidileceğini (`POST /api/bots/<id>/messages`, `GET /api/events`), botun nasıl seçileceğini, her görevin prompt/check/expect_files üçlüsünü ve sonuç dosyası adını yazar. Daemon yokken tek doğru mod budur.

### `-Run`

Gereksinimler: erişilebilir `kumod`, bir bot (`-BotId` ya da `GET /api/bots` üzerinden primary) ve **temiz çalışma ağacı** (yoksa `-AllowDirty`). Temiz ağaç şartı, bir görevin bıraktığı düzenlemelerin sonraki görevin başlangıç noktası olmasını engeller.

Her görev için sıra:

1. `git status` anlık görüntüsü + `GET /api/telemetry` anlık görüntüsü + en son `event_id` cursor'ı alınır.
2. `POST /api/bots/<id>/messages` ile `prompt` gönderilir; `turn_id` ve `accepted` kaydedilir.
3. `GET /api/events?since=<cursor>` ile turun `turn_completed` / `turn_cancelled` / `turn_error` olayı gelene kadar beklenir (varsayılan 20 dk, 5 sn aralık). Zaman aşımında tur `cancel` ile kapatılır.
4. `check` komutu koşulur.
5. `git status` farkı alınır, `expect_files` ile eşleştirilir.
6. Sonuç `results/<tarih>-<etiket>.json` içindeki `runs` dizisine eklenir.

**Geçme ölçütü üç birlikte:** tur `completed`, `check` çıkış kodu 0, ve `expect_files` desenlerinden en az biri gerçekten değişmiş dosyayla eşleşmiş. Check tek başına "iş yapıldı"yı ayırt edemez; `expect_files` da tek başına doğruluğu kanıtlamaz. İkisi birlikte anlamlıdır.

## Sonuç dosyası

Tek JSON nesnesi + `runs` dizisi (JSONL değil). Aynı etiketle ikinci koşu aynı dosyaya eklenir, geçmiş silinmez.

```json
{
  "version": 1,
  "set": "scripts/harness-eval/tasks.json",
  "label": "before-harness",
  "base_url": "http://127.0.0.1:8787",
  "bot_id": "bot_1",
  "repo_commit": "<sha>",
  "started_at": "...",
  "finished_at": "...",
  "runs": [
    {
      "task_id": "store-rail-id-normalize",
      "class": "fix",
      "check_command": "cargo check -p kumo-store",
      "expect_files": ["crates/kumo-store/src/usage.rs"],
      "seconds_total": 182.4,
      "turn": {
        "state": "completed",
        "seconds": 61.2,
        "turns": 2,
        "tool_calls": 9,
        "usage": { "uncached_input": 41200, "output": 3100, "estimated_any": false }
      },
      "tokens": { "prompt_tokens": 41200, "completion_tokens": 3100 },
      "cost": { "estimated_usd_known_price": 0.021, "cost_unknown_records": 0 },
      "files": {
        "changed_repo_paths": ["crates/kumo-store/src/usage.rs"],
        "expected_matched": ["crates/kumo-store/src/usage.rs"],
        "expected_unmatched": []
      },
      "check": { "exit_code": 0, "seconds": 41.0, "output_tail": "Finished `dev` profile ..." },
      "verdict": "passed",
      "failure_reason": ""
    }
  ],
  "summary": { "runs_total": 8, "runs_passed": 7, "runs_failed": 1 }
}
```

Alanların anlamı:

- `turn.turns`: tur içinde görülen **tekilleştirilmiş** `turn_id` sayısı (delegasyon/alt tur varsa > 1).
- `turn.tool_calls`: `tool_call_start` olaylarının sayısı.
- `turn.usage` / `tokens`: sağlayıcı raporluyorsa tur başına; `tokens` alanı `GET /api/telemetry` farkıdır ve delegasyonu da kapsar.
- `cost.estimated_usd_known_price`: yalnız **fiyatı doğrulanmış** kayıtların tahmini; `cost_unknown_records` sıfırdan büyükse bu sayı alt sınırdır.
- `files.changed_repo_paths`: yalnız bu görev sırasında ortaya çıkan değişiklikler (öncesi/sonrası fark). `results/` altındaki koşu dosyaları bu hesaba katılmaz: koşucunun kendi artefaktı "iş" sayılmaz ve kirli ağaç kapısını tetiklemez.
- `failure_reason`: boşsa geçti. Örnekler: `turn did not finish within ...`, `turn ended as error`, `check exited 1`, `check green but no expected file was touched`.

## Yorumlama ve sınırlar

- **Bu set sıralama tablosu değildir.** Skorlar yalnız aynı repoda, aynı commit ailesinde ve aynı set sürümünde karşılaştırılabilir; set değişirse sayılar da anlamını kaybeder.
- **Check'ler derleme kapısıdır, davranış kanıtı değildir.** "Test eklendi" görevi `cargo check` ile yeşil kalabilir; bu yüzden `expect_files` zorunludur. Daha derin doğrulama (clippy, tam test, canlı UI) bu setin dışındadır ve ana ajanda koşulur.
- **Token/maliyet yaklaşıktır.** Telemetri farkı, koşu sırasında aynı daemon'da başka iş yapılıyorsa o işi de sayar; tek botlu, tek koşulu bir ortamda anlamlıdır. Fiyatı bilinmeyen modellerde USD alanı alt sınırdır.
- **`expect_files` bir sezgiseldir**, kesin bir "doğru yer" kanıtı değildir. Global dosya (`Cargo.toml`, `registry.rs`) dokunulursa desen eşleşir; bu yüzden desenler dar tutuldu ve her görevde `notes` ile gerekçelendirildi.
- **Tek bot, tek tur.** Set çoklu-bot delegasyonunu ölçmez; `turn.turns > 1` yalnız bilgi olarak kaydedilir.
- **Zaman aşımı ve ağ hataları "kaldı" sayılır**, "belirsiz" değil. Uzun süren turlarda `-TimeoutMinutes` artırın; sonucu sonradan düzeltmek için yeniden koşmak gerekir.
- **Sonuç dosyası yalnız gerçek koşuda yazılır.** `-DryRun`, `-List`, `-Validate` hiçbir zaman `results/` altına dosya bırakmaz; elle uydurulmuş sonuç kabul edilmez.

## Yeni görev eklemek

1. `tasks.json` içine aynı şemada bir kayıt ekle.
2. `pwsh scripts/harness-eval/eval.ps1 -List` ile şemayı doğrula.
3. `pwsh scripts/harness-eval/eval.ps1 -Validate` ile **temiz ağaçta** check'in yeşil olduğunu kanıtla; kırmızıysa görev tanımı hatalıdır.
4. Görevleri değiştirdiysen set sürümünü ve yeni bir `-Label` ile koşuyu ayır; eski ve yeni sonuçları aynı tabloda toplama.
