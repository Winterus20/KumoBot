# 2026-12-09 — Bot ayarları UI düzeltmeleri (ikinci ekran)

**Kapsam:** Bot ayarları modal ekranı için önceki turdaki aynı denetim kalıpları uygulandı; Rust/proto değişikliği yok, yeni bağımlılık yok.

**Uygulananlar:**
- Dil: modalın tüm görünür metni TR'ye çevrildi (Bot detayı/Create Bot/Edit/Primary/derinlik/eklentiler; Vault/MCP/Daemon bölümleri; görünüm düzenleyici gövde/renk/yüz hâli). Enum değerleri (worker/primary, mood/happy) ve sistem istem içerikleri korundu; varsayılan yeni-bot sistem istemi TR yapıldı.
- Etiketler: Name/Role/çalışma dizini/temel URL/derinlik/sistem istem/Vault/Daemon URL girişlerinin tümü htmlFor+id+name+autocomplete ile bağlandı; select'e dark arka plan + odak halkası; checkbox'lara accent rengi.
- Kontroller: tüm küçük düğmeler min-h-11 (44px) + touch-manipulation + odak halkası; seçim düğmelerine aria-pressed, MCP aç/kapat düğmesine aria-expanded, görünürlük düğmesine aria-pressed; rozet/grup başlıklarına role=group + aria-labelledby.
- Modal: scrim tıklamasıyla kapatma, kapanışta odağı geri yükleme, bölümler başlığı h2, iç kaydırma overscroll-contain, form eylemleri sticky alt çubuk.
- Silme onayı: arşiv silme window.confirm yerine satır içi iki aşamalı onay (alertdialog) ile değiştirildi.

**Doğrulama:** pnpm --dir apps/kumo-ui build exit 0 (tsc dahil, JS gzip 218.93 KB). Tarayıcı smoke testi kullanıcıda.
