# Hızlı kazançlar: hover blink, tık popu, çalışan noktası, merak bakışı (2026-12-11)

Kullanıcı onayı: önerilen dört hızlı kazanç en iyi şekilde uygulandı.

## Uygulama (`feat/avatar-exact-gaze` üstüne ek commit)

- **Hover giriş blink'i:** `LiveAvatar::note_follow` girişte tohumdan 250-700ms sonraya tek kırpma damgası basıyor; `step` 90ms kapanma/32ms tutma/68ms açılma palsı uygular. Tekrar giriş yeniden basar, reduced motion'da yok.
- **Tık popu:** `select_bot` seçim damgasını `avatar_pop_at`'e yazar; tick LiveAvatar'a aktarır, step 0.28sn'lik tek lift palsı ekler. Aynı botun tekrar tıklaması da tetikler.
- **Çalışan bot noktası:** meşgul botun avatar köşesinde 8pt success noktası (token: `avatar-working-dot`), nefes alan opaklık; reduced motion'da sabit. Meşgul metni kalktığından beri satırda durum artık bununla okunuyor.
- **Merak bakışı (glance):** bakış hedefi 1.8sn sabit kalınca tohumdan yönlü 0.45sn'lik bir sapma bakışa karışır; imleç hareket edince iptal, reduced motion'da yok.

## Doğrulama

- `cargo test -p kumo-rune --lib` **126 passed** (yeni: giriş blink'i, glance, pop, seçim damgası, çalışma noktası runtime testi); clippy `-D warnings` temiz.
- Görsel onay kullanıcıda.

## Dağıtılan devam işleri (subagent, izole worktree)

- Kontur 3D dönüş (path parser + ortografik projeksiyon).
- Avatar hareketi aç/kapa ayarı (kalıcı pref).
- Yeni botta deterministik görünüm atama.
