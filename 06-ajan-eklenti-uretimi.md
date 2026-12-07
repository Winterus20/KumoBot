# Ajanlarla Canlı Özellik ve Eklenti Ekleme

## Temel Gerçek: Kullanıcı Makinesinde Rust Kurulumu

- Derlenmiş Rust uygulaması kurulduğunda kullanıcının bilgisayarında `rustc` veya `cargo` hazır kurulu gelmez.
- Kurulumla birlikte Rust derleyicisi ve Windows'taki ağır C++ Build Tools (linker) paketlemek kurulumu büyütür; ayrıca her küçük eklenti için `remoc` ve Tokio gibi bağımlılıklarla ilk derleme dakikalar sürebilir ve düşük RAM'li VPS'lerde makineyi zorlayabilir.
- Geliştiricilerin ve topluluğun yazdığı Rust eklentileri önceden derlenip paylaşılır; kullanıcı hazır binary indirir.

## Derlemeli vs Derlemesiz Eklenti Tradeoff'u

- **Rust ile derlemeli eklenti (güvenlik ve tip öncelikli):** Rust derleyicisi `Result` ve tip sistemini zorunlu tuttuğu için yarım veya hatalı eklenti daha sisteme girmeden derleme aşamasında elenir. Hedef kitle geliştiriciyse (makinesinde Rust varsa) ya da eklentiler uzakta derlenip indirilecekse ajan doğrudan Rust + `remoc` eklentisi üretebilir.
- **Derlemesiz script eklenti (`mcp-bridge` arkası):** Kurulum ve bekleme süresi olmadan saniyeler içinde üretilip yüklenir, ancak tip/mantık hatalarının bir kısmı ancak çalıştırıldığında ortaya çıkar (TypeScript `tsc` ve otomatik testlerle risk azaltılır).

## Ajanların Eklenti Üretme Akışı

1. **İki katmanlı seçenek:** Kalıcı ve ağır özellikler için Rust + `remoc` eklentisi (veya geliştirici makinesinde derleme); hızlı ve hafif otomasyonlar için ise mevcut araçları birleştiren kural/skill ya da `mcp-bridge` üzerinden hafif script.
2. **Sıcak yükleme (hot-load):** Üretilen eklenti ilgili klasöre manifestiyle eklenir, çekirdek servisi kapatıp açmadan canlıda başlatılır. Eklenti kapatıldığında açtığı zamanlayıcı ve dinleyiciler temizlenir.
3. **Çökme izolasyonu:** Her eklenti ayrı süreçte çalıştığı için hata verirse veya kilitlenirse ana bot ve diğer botlar düşmez.
4. **Doğrulama ve geri alma (rollback):** Eklenti canlıya alınmadan önce şema/izin kontrolünden ve çalışma testinden geçer; sorun çıkarırsa bir önceki çalışan sürüme otomatik dönülür.
