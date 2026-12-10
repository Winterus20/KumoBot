# Rune Faz 3 — SDUI ve Pencere

Tarih: 2026-12-10
Kapsam: Faz3 ekranları, SDUI döngüsü, pointer gaze, pencere Mica ve layout bulgusu.

## Faz3 Ekranları

- **Providers** — provider listesi ve seçim yüzeyi.
- **Usage** — kullanım özeti yüzeyi.
- **Settings** — ayarlar yüzeyi.
- **PluginManager** — eklenti yönetimi yüzeyi.
- **Görünüm editörü** — panel görünümünün düzenlendiği ekran.

Sözleşme yüzeyleri tek başlık altında toplandı:

```text
Providers · Usage · Settings · PluginManager · görünüm editörü
```

## SDUI

- Varyant kapsaması: **8/8 varyant** işlendi.
- Eylem döngüsü `PanelAction` üzerinden kapandı.
- Panel isteği, eylem cevabı ve yeniden çizim aynı döngüde buluştu.

```text
Panel isteği -> PanelAction -> panel güncellemesi -> yeniden çizim
```

## Pointer Gaze

- API bulundu: `on_pointer_move_local`.
- Pin kanıtı: `cb9bbfa` upstream referansı ile doğrulandı.

```rust
on_pointer_move_local(... )
// kanıt: pin cb9bbfa (upstream)
```

## Pencere Mica

- Pencere arka planı Mica ile bütünleştirildi.
- Giriş noktası: `App::window_backdrop`.

```rust
App::window_backdrop(...)
```

## Layout Bulgusu

- `rect` rc ölçümü: **56/280**.
- Ölçümde **bindirme yoktu**; sorun üst üste binme değildi.
- Buna karşın **görünmez sınır** sorunu ayrıca adreslendi.

```text
rect rc ölçümü -> 56/280
bindirme -> yok
görünmez sınır -> adreslendi
```

## Doğrulama

- `check` kanıtı kaydedildi.
- Test kanıtı: **424** test.
- `clippy` kanıtı kaydedildi.
- `snap` kanıtları kaydedildi.

```text
check  -> kanıt mevcut
test   -> 424
clippy -> kanıt mevcut
snap   -> kanıt mevcut
```

Bu kayıt yazılırken Cargo yeniden koşulmadı; yukarıdakiler Faz3 çalışmasının kaydedilmiş doğrulama kanıtlarıdır.

## Kalan İşler

- **Canlı provider turu** — gerçek provider ile uçtan uca tur hâlâ bekliyor.
- **Pencere düzeyi görsel teyit** — Mica ve görünmez sınır düzeltmesinin pencere düzeyinde görsel teyidi hâlâ bekliyor.

```text
canlı provider turu        -> bekliyor
pencere düzeyi görsel teyit -> bekliyor
```
