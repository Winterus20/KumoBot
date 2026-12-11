# 2026-12-11 — v0.1.0-pre-alpha.4 Tag + Telefonda Web Çalıştırma

Gloss kaldırma iş paketinin (`347f01f`) telefonda webden görülebilmesi için otomatik etiket kuralı uygulandı: `v0.1.0-pre-alpha.4` anotasyonlu tag `347f01f`'e atılıp pushlandı; Release workflow'u web wasm artifact'ını üretti.

## Yapılanlar

- kumod güncel koddan derlendi: `cargo build --bin kumod` (debug, aarch64, exit 0, 1dk34sn).
- Ara adım: mevcut `target/web-ui3` (pre-alpha.3) ile kumod başlatıldı, kullanıcı hemen girebildi; watcher scripti pre-alpha.4 web job'unu bekleyip artifact'ı `target/web-ui4`'e çıkardı.
- Swap tuzağı: watcher'daki `pkill -x kumod` Termux'ta eski süreci öldürmedi, yeni kumod `Address already in use` ile düştü (log `target/kumod-web4.log`); eski PID (23541) doğrudan `kill` edilip kumod `KUMO_UI_DIR=target/web-ui4` ile yeniden başlatıldı.
- Telefon Termux'unda wasm32 std yok (sysroot yalnız android hedefleri) ve rustup yok; web paketi bu yüzden yerel derlenemedi, CI artifact'ından alındı.

## Doğrulama ve Kanıtlar

- `curl -sI http://127.0.0.1:8787/kumo_rune_bg.wasm` → 200, `content-length: 31159596`, `last-modified: 09:44:29` (web-ui4 diskiyle birebir; eski pakette 31176568/09:21:36 idi).
- `curl http://127.0.0.1:8787/VERSION` → `v0.1.0-pre-alpha.4`.
- kumod log: `kumod listening addr=127.0.0.1:8787`.
- Güneş/gloss görünümü: kullanıcı gözüyle onaylanacak (sayfayı yenilemesi gerekir, wasm cache'liyse).

## Açık Kalanlar / Sıradaki Adım

- Release workflow'unun windows/linux asset'leri + publish adımı arka planda sürüyor; bu kayıt ondan bağımsız.
- sccache hit oranı CI'da %12 (kullanıcı bildirimi): telefonda sccache yok, oran CI'a ait; CI job logunda stats satırı bulunamadı, kök neden ayrıca incelenmeli.
