# Dil ve Mimari Tradeoff'ları (Rust + Tauri + JSON-RPC)

## Kesinleşen Mimari

- **Çekirdek (Daemon):** Rust ile yazılmış, arayüzden bağımsız arka plan servisi. VPS üzerinde 7/24 çalışabilir ve telefondan ya da masaüstünden erişilebilir.
- **Arayüz (İstemci):** Tauri + TypeScript (masaüstü) ve/veya Web arayüzü. Çekirdek Tauri'nin içine gömülmez, sadece bu bağımsız servise bağlanan bir istemci olarak çalışır.
- **Eklenti Haberleşmesi:** Varsayılanlar dahil tüm eklentiler ayrı süreç üzerinden **JSON-RPC** konuşur.

## Karşılaştırma ve Seçim Nedenleri

### 1. Rust Çekirdek + Bağımsız Servis
- Düşük RAM tüketimi, tek binary dağıtım ve uzun süreli arka plan hizmetlerinde kararlılık sağlar.
- Mesaj yönlendirme, izin kapısı, CLI/ACP süreç yönetimi ve kalıcı veri deposunu taşır.

### 2. Neden Dinamik Kütüphane (`.so` / `.dylib`) Değil?
- Rust derleyici sürümleri arasında sabit ABI olmadığı için sürüm uyumsuzluğu ve çökme riski yaratır.

### 3. Neden Ana Omurga Olarak WASM (Extism / Wasmtime) Seçilmedi?
- Zed ve Zellij gibi editörler/terminaller katı sandbox ve UI işleri için Wasmtime + WIT seçiyor; hızı yerel kodun yaklaşık %75-95'i bandında, açılışı 1-10 ms ve bellek tüketimi birkaç MB seviyesinde.
- Ancak WASM içinde hazır shell, ağ soketi, Telegram bağlantısı veya CLI/ACP alt süreç yönetimi yok; her biri için çekirdekte özel host köprüsü yazmak gerekiyor.
- Bizim gibi yoğun dış servis, CLI, ACP ve ağ kullanan bir ajan botunda ana omurgayı WASM yapmak yerine sadece ileride güvenilmeyen küçük scriptleri izole etmek istersek opsiyonel kafes olarak düşünülebilir.

### 4. Neden `tarpc` Yerine JSON-RPC Seçildi?
- **Ölçülen performans farkı:** Yerel JSON-RPC çağrısı ortalama ~200 mikrosaniye (0.2 ms), `bincode` kullanan Rust IPC ~20 mikrosaniye (0.02 ms); `serde_json` okumada `bincode`'a göre ~2.4 kat yavaş.
- **Pratik etki:** Model yanıtları 1-10 saniye sürdüğü için 0.2 ms fark kullanıcıya hiç yansımaz.
- **`tarpc` eksileri:** Sadece Rust-to-Rust çalışır, ajanların derlemesiz script eklenti yazmasını engeller, varsayılan `bincode` şema değişikliğinde geriye dönük uyumu kırar ve ikili akış yüzünden debug zordur.
- **JSON-RPC artıları:** ACP ve MCP zaten JSON-RPC tabanlı olduğundan tüm sistemde tek protokol olur; eski/yeni alanları kırmadan taşır, logdan satır satır okunur ve her dilden eklenti yazılabilir.

## Dağıtım ve Performans Kuralları

- **Tek dosya kolaylığı:** Kendi yazdığımız Rust temel eklentileri 10 ayrı dosya olarak dağıtmak yerine tek binary içinde alt komutlar (`app plugin-memory` gibi) olarak paketlenip ayrı süreçte JSON-RPC ile başlatılabilir.
- **Akış (streaming) kuralı:** Model çıktısını harf harf JSON-RPC'ye basmak yerine mesaj, araç çağrısı veya gruplanmış parçalar halinde taşımak süreçleri rahatlatır. İleride çok büyük veri taşıyan belirli eklentiler için isteğe bağlı MessagePack modu (Nushell tarzı) değerlendirilebilir.
