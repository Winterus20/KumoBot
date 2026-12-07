# Henüz Karara Varılmamış Konular ve Masadaki Seçenekler

Tarih: 2026-12-07

Tartışma sırasında yeni gereksinimler (sonsuz akış/compaction, sarmal uyum, ajanların derlemesiz eklenti eklemesi, iki kişilik ekip hızı) ortaya çıktığı için aşağıdaki 4 başlıkta son karar henüz verilmedi.

---

## 1. Çekirdek vs Eklenti Sınırı (Sarmal Çekirdek mi, Everything is Plugin mi?)

- **Gerilim:** Hafıza, sıkıştırma ve ajan döngüsü birbirini sıkı beslemek zorunda; diğer yandan kullanıcı ve ajanlar özellik söküp takabilmeli.
- **Seçenek A - Tam Everything is Plugin:** Çekirdek sadece süreç yöneticisi, router ve izin kapısı olur. Hafıza ve zamanlayıcı dahil her şey ayrı eklenti süreci olur.
  - *Artısı:* Teoride maksimum modülerlik.
  - *Eksisi:* İki kişilik ekip için yüksek protokol karmaşası; hafıza ile sıkıştırma uyumu zorlaşır.
- **Seçenek B - Yerleşik Beyin + Eklenti Kabuğu (Önerilen):** Ajan döngüsü, hafıza + sıkıştırma motoru, izin/onay kapısı, ana bot orkestrasyonu ve temel zamanlayıcı Rust çekirdekte sarmal ve yerleşik kalır. Kanallar, provider'lar, tüm araçlar ve ajan üretimi yetenekler dış eklenti olur. İstenirse hafıza içeride bir trait arkasında tutularak ileride değiştirilebilir kalır.
  - *Artısı:* En hızlı ürün çıkışı ve kusursuz sıkıştırma-hafıza uyumu.
  - *Eksisi:* Döngünün kendisini dışarıdan komple değiştirmek zorlaşır (kanca noktalarıyla telafi edilir).

---

## 2. Eklenti İletişim Protokolü (`remoc` vs `JSON-RPC`)

- **Gerilim:** `remoc` Rust tip güvenliği ve hızı verir ama sadece Rust'ta çalışır ve dış dünya için köprü ister. `JSON-RPC` ise ajanların derlemesiz üretimi ve MCP/ACP uyumuyla tek hat sağlar ama hataların bir kısmını çalışma anına bırakır.
- **Seçenek A - İçte `remoc`, Dış Sınırda `JSON-RPC`:** Kendi Rust eklentilerimiz `remoc` kullanır; harici MCP ve scriptler için `mcp-bridge` yazılır.
- **Seçenek B - Tamamen `JSON-RPC` (Sarmal Çekirdekle Uyumlu):** Çekirdek içi zaten Rust crate'leri halinde yerleşik kalacağı için, dış kabuktaki tüm eklentiler tek ve standart `JSON-RPC` hattında birleşir. İki ayrı protokol ve bridge bakımı kalkar; tip eksikliği açılışta şema doğrulaması ile kapatılır.

---

## 3. Ajanların Canlı Eklenti Üretim Yöntemi

- **Seçenek A:** Ajanlar yalnızca **derlemesiz script** (Python/TS) veya kural/`SKILL.md` üretir; kullanıcı makinesinde Rust kurulumu gerekmez.
- **Seçenek B:** Kalıcı eklentiler Rust ile yazılıp geliştirici makinesinde veya uzak derleyicide derlenir; günlük hızlı otomasyonlar script/skill olarak kalır.

---

## 4. Araç Güvenliği ve Sandbox Derinliği

- **Seçenek A:** Hafif yerel süreç izolasyonu + Claude Duet tarzı kullanıcı onay kapısı (kurulum ve geliştirme hızlı).
- **Seçenek B:** `IronClaw` / `OpenCrust` tarzı WASM araç sandbox'ı + sınırda anahtar enjeksiyonu (ekstra güvenlik, ama ilk kurulum ve host köprüsü maliyeti yüksek).

---

## Sonraki Adım

Kod yazımına geçmeden önce **1. ve 2. maddedeki** seçenekler netleştirilip `OpenFang` ve `Moltis` repolarının crate yapılarına bakılacak.
