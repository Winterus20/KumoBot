# 2026-12-24 — Uygulama Kapanınca Backend de Kapansın (Kısayol Kapsamı)

**Dal:** `main` (yerel commit; kullanıcının/paralel dalganın `apps/kumo-rune` ve `crates/**` kirli dosyalarına dokunulmadı)  
**Durum:** Uygulandı; bekçi yaşam döngüsü canlı doğrulandı, gerçek kısayolun build kapısı bu sırada süren paralel düzenlemeler yüzünden uçtan uca tekrar koşulamadı (aşağıda açık).

## Karar

Kullanıcı seçimi: **yalnız kısayolun (launcher'ın) başlattığı `kumod`, Rune penceresi kapanınca dursun.** `dev.ps1` veya elle başlatılmış hazır daemon'a dokunulmaz.

## Değişenler

- `scripts/start.ps1`:
  - `-WatchKumodPid` gizli bekçi modu eklendi. Bekçi, hiç `kumo-rune` süreci kalmayana kadar 500 ms aralıkla bekler; sonra yalnız verilen `kumod` PID'i hâlâ `kumod` ise durdurur.
  - Durdurma yolu `Send-KumodCtrlC` (FreeConsole → AttachConsole(kumod) → SetConsoleCtrlHandler(NULL, true) → GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0)) ile kısa (2 sn) bir nazik deneme, çıkmazsa `Stop-Process -Force`. Sonuç `.kumo-data\logs\launcher-watcher.log`'a yazılır.
  - Launcher yalnız `kumod`'u kendisi başlattıysa (`$startedKumodPid > 0`) ve bir Rune penceresi varsa bekçiyi `powershell.exe -File scripts\start.ps1 -WatchKumodPid <pid>` olarak gizli başlatır. Hazır daemon yeniden kullanıldıysa bekçi başlatılmaz; mesaj bunu açıkça söyler.
  - Launcher `kumod`'u başlatıp Rune açılamadan hata verirse `catch` bloğu o `kumod`'u aynı yolla durdurur; açık Rune varsa dokunmaz.
  - Rune penceresi zaten açıkken launcher `kumod` başlattıysa bekçi tüm Rune süreçleri kapanınca durdurur.
- `README.md` masaüstü kısayolu maddesi yeni davranışı anlatır.
- `brain/state.md` güncellendi.

## Doğrulama (canlı)

- PS 5.1 parser: `PS5.1 parse: OK`.
- Bekçi tek başına (PID 15444, kumod çalışır, Rune yok): 15 sn bekleme + force eski ayardaydı → log: `... forcing stop`; ardından bekleme 2 sn'ye indirildi.
- İzole launcher fixture'ı (temp repo kopyası: `scripts/start.ps1` build kapısı kapatılmış kopya, `target` junction → gerçek binary'ler, taze `.kumo-data`):
  - Başlatma: `kumod ready (PID 16336)`, `kumo-rune launched (PID 23780)`, `kumod will stop automatically...`; health `ok`, pencere `KumoBot` `visible=True`; bekçi süreci 1 adet.
  - Rune kapatma (`CloseMainWindow`, gerçek pencere kapanışı): `kumodGone=True elapsed=3.09s`, port 8787 dinleyicisi 0, Rune 0, bekçi 0. Bekçi logu: `00:08:43 watcher started` → `00:08:48 kumo-rune closed; stopping kumod` → `00:08:50 kumod still alive after Ctrl-C wait; forcing stop`.
  - Hazır daemon yeniden kullanımı (elle başlatılmış kumod PID 27928): launcher `reusing the running daemon`, `Reused kumod keeps running after Rune closes`, bekçi 0; Rune (PID 17732) kapatılınca kumod `alive=True`, health `ok`.
- Stale kaynak + kırık build yolu (paralel dalga sırasında yanlışlıkla tetiklendi): `cargo build -p kumod -p kumo-rune` `kumo-server`'daki `AgentLoop::purge_checkpoints_for_bot` / `rewind_to_message` / `AgentError::TurnActive` eksikliğiyle exit 101; launcher `[start] ERROR: cargo build failed...` verip çıktı, mevcut kumod (PID 15444) sağlığı bozulmadı.

## Açık kalan / dürüst sınır

- **Gerçek masaüstü kısayolu bu değişiklikten sonra uçtan uca tekrar koşulmadı:** o sırada başka bir aktif oturum `crates/**` ve `apps/kumo-rune/**` dosyalarını yazıyordu (00:08:19'a kadar) ve workspace derlenmiyordu. Launcher kod yolu izole fixture'da gerçek binary'lerle doğrulandı; gerçek build kapısı önceki oturumda doğrulanmıştı.
- **Nazik Ctrl+C teslimi çalışmıyor:** detached `kumod`'a AttachConsole + `GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0)` `True` dönsede tokio `ctrl_c` tetiklenmedi (logda `received Ctrl-C shutdown signal` yok). Bu yüzden kapanış ~2 sn sonra `Stop-Process -Force` ile tamamlanıyor. Kısayolun başlattığı `kumod` boşta ölürken SQLite WAL/journal kurtarmasına güvenilir; kısayol dışı `dev.ps1` (terminal Ctrl+C) akışı değişmedi.
- Temp fixture dizini (`%TEMP%\opencode\kumo-launcher-test`) boş kaldı; içindeki süreçlerden biri (muhtemelen `kumod`'un başlattığı MCP klonu) cwd kilidi bıraktığı için silinemedi; repo `target` sağlam.
