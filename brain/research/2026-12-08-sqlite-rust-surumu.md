# SQLite'ın Rust Sürümü Var mı? — Birincil Kaynaklardan Araştırma

**Tarih:** 2026-12-08
**Soru:** SQLite'ın bir Rust sürümü var mı; varsa KumoBot için `rusqlite bundled` yerine geçebilir mi?
**Yöntem:** Her iddia birincil kaynaktan (sqlite.org, proje README/COMPAT/lisans dosyaları, crates.io/docs.rs kayıtları) alındı ve URL'i verildi. **Bu makinede benchmark yapılmadı, hiçbir aday çalıştırılmadı.** Satıcı/proje sahiplerinin uyumluluk ve çalışma iddiaları geçtiği yerde `(satıcı beyanı — ölçülmedi)` diye işaretlendi; istisnalar mümkün olduğunca projenin kendi COMPAT/limitasyon dokümanından alındı.

**Kısa hüküm:** Resmi anlamda hayır; bağımsız yeniden yazım anlamında evet — ama olgun, FTS5 dahil birebir uyumlu ve 1.0'a ulaşmış bir aday yok. KumoBot için `rusqlite bundled` yerini bugün doldurabilecek düzeyde bir aday bulunamadı. Gerekçe ve tetikleyiciler §8'de.

---

## 1. Önce: "SQLite'ın Rust sürümü" ne demek?

Bu soru tek bir şeye işaret etmiyor. Dört farklı anlamı ayırmazsak cevabın kendisi belirsizleşiyor:

| # | Anlam | Ne demek? | "Rust sürümü" sayılır mı? |
|---|---|---|---|
| A | **Resmi port** | SQLite projesinin (sqlite.org) kendi geliştirdiği, kendi sitesinde yayınladığı Rust motoru | Evet — sorunun en güçlü anlamı |
| B | **Bağımsız Rust yeniden yazım** | Üçüncü bir tarafın, sıfırdan Rust ile yazdığı, SQLite dosya biçimi + SQL lehçesi uyumluluğu iddia eden motor | Evet — ama "SQLite" değil, "SQLite uyumlu bağımsız motor" |
| C | **Binding (sarmalayıcı)** | Motor hâlâ C SQLite; Rust katmanı yalnızca FFI/API çevirisi (`rusqlite`, `sqlx`) | Hayır |
| D | **Arada kalanlar** | C fork'u (libSQL), C→Rust otomatik çevirisi (transpile), C motorunun WASM derlemesi | Her biri ayrı sınıflandırılır (§6) |

Uyumluluk da tek eksen değil; bir adayın iddiasını parçalara ayırmak gerekiyor:

- **Dosya biçimi uyumu:** Başka motorun yazdığı `.db` dosyasını açıp okuyabiliyor mu, yazdığı dosya stock `sqlite3` ile açılabiliyor mu?
- **SQL lehçesi uyumu:** `CREATE TRIGGER`, `UPSERT`, `RETURNING`, `PRAGMA table_info` gibi deyimler stock SQLite ile aynı anlamda mı?
- **FTS5:** FTS5 bir sanal tablo (virtual table) modülüdür ([SQLite FTS5](https://sqlite.org/fts5.html)); deseni `CREATE VIRTUAL TABLE ... USING fts5(...)` + trigger senkronu + `MATCH` + `bm25()`dir. "Tam metin arama var" demek FTS5 uyumu demek değildir.
- **WAL:** `PRAGMA journal_mode=WAL` gerçekten WAL yazıyor mu, yoksa kabul edip rollback journal'a mı düşüyor?
- **C API uyumu:** `sqlite3_open/step/prepare` gibi C sembolleri var mı?
- **Rust API uyumu:** `rusqlite`'ın `Connection::execute/prepare/query_map` API'siyle drop-in mi, yoksa kendi API'si mi var?

Aşağıdaki değerlendirme her adayı bu eksenlerle ayırıyor.

---

## 2. (a) Resmi durum: SQLite projesinin Rust portu var mı?

**Hayır.** SQLite'ın kendi sayfası net:

- SQLite "kuruluşundan (2000-05-29) beri generic C ile uygulanmıştır" ve **"şu anda başka herhangi bir dilde yeniden kodlama planı yoktur"** ([Why Is SQLite Coded In C](https://sqlite.org/whyc.html)).
- Özellik sayfası motoru **"ANSI-C ile yazıldı. TCL binding'leri dahil; düzinelerce başka dil için binding'ler ayrıca mevcut"** diye tanımlar ve kaynağı tek dosyalık ANSI-C amalgamation olarak sunar ([Features Of SQLite](https://sqlite.org/features.html)). Yani resmi dil desteği, motorun kendisi değil, *binding* katmanıdır — ve Rust o listede resmi bir port olarak geçmez.
- Aynı sayfa, Rust'ta yeniden kodlamanın "bir gün mümkün" olduğunu ama önkoşullar (Rust'ın olgunlaşması, 100% branch coverage tooling'i, OOM'dan zarif kurtarma mekanizması vb.) gerçekleşmeden yapılmayacağını söyler ([whyc.html §3](https://sqlite.org/whyc.html)). Bu bir "yakında" vaadi değil, şartlı bir olasılık notudur; sayfa son güncelleme 2025-05-09.

Sonuç: **(A) anlamında "SQLite'ın Rust sürümü" yoktur.** Geri kalan her şey bağımsızdır (B) ya da binding/fork/transpile'dır (C/D).

---

## 3. Keşif: Adaylar isim listesinden değil, aramadan bulundu

Anchor bias'ı kırmak için adaylar hazır listeyle başlamadan web aramasıyla keşfedildi. Kullanılan sorgular (2026-12-08):

1. `SQLite Rust rewrite reimplementation port pure Rust`
2. `site:sqlite.org Rust port official language bindings`
3. `Turso Limbo SQLite compatible Rust database compatibility COMPAT`
4. `"pure Rust" SQLite reimplementation file format compatible`
5. `C2Rust transpile SQLite C to Rust experiment`
6. `"sqlite3.c" c2rust transpiled Rust github`
7. `"SQLite" "c2rust" Rust translation project`
8. `"SQLite Rust rewrite" OR "SQLite reimplementation in Rust" github 2024 2025`
9. `"SQLite Rust rewrite" ...` sonuçlarından çıkan her adayın kendi README/COMPAT/lisans dosyası ayrıca açıldı (aşağıdaki §4–§6).

Bu keşif Turso/Limbo dışında da adaylar buldu: **graphitesql, FrankenSQLite, cursor/minisqlite, prsqlite, rsqlite-wasm** (bağımsız yeniden yazımlar) ve **slate-sqlite** (transpile). Dolayısıyla "Turso dışında başka aday bulunamadı" hükmü verilemiyor; doğru hüküm, bulunan adayların aşağıda tek tek sınıflandırılmasıdır. Aday eksikliği değil, **olgunluk ve FTS5 eksikliği** sorun.

---

## 4. (b) Bağımsız Rust yeniden yazımlar

### 4.1 Turso (eski adıyla Limbo)

- **Kimlik:** Bağımsız. Turso şirketinin projesi; resmi SQLite değil. Limbo kod adıydı, proje "resmen Turso olarak adlandırıldı" ([Turso alpha duyurusu](https://turso.tech/blog/turso-the-next-evolution-of-sqlite)). Motor Rust; SQLite lehçesi birincil frontend, deneysel bir Postgres frontend'i de var ([Turso README](https://github.com/tursodatabase/turso/blob/main/README.md)).
- **Uyumluluk iddiası (satıcı beyanı — ölçülmedi):** Dosya biçimi ✅ fully supported; SQL lehçesi 🚧 kısmen; C API 🚧 kısmen. Karşılaştırma zemini SQLite 3.50.4 olarak izleniyor ([COMPAT.md](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)). Dört garanti sayıyor: SQLite'a her zaman dönebilme, SQLite'ın oluşturduğu DB'ye erişim, uyumsuz özelliğin opt-in olması, çok süreçli karma kullanımın desteklenmemesi ([COMPAT.md Garantiler](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)).
- **Kendi dokümanındaki istisnalar:** `CREATE TRIGGER ... INSTEAD OF` ❌ No; `VACUUM` 🚧 Partial (VACUUM INTO var, in-place deneysel); `PRAGMA synchronous` 🚧 Partial (`EXTRA` yok); `WITHOUT ROWID` insert-only ve deneysel; aynı bağlantıda ikinci aktif write statement `SQLITE_BUSY` döner (bilinçli uyumluluk boşluğu) ([COMPAT.md](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)). Metin değerleri geçerli UTF-8 olmalı; blob'dan metne dönüşümde geçersiz UTF-8 U+FFFD ile değişir ([COMPAT.md Limitations](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)).
- **FTS5:** SQLite FTS3/FTS4/FTS5 **❌ No** — "Use Turso FTS instead" ([COMPAT.md FTS bölümü](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)). Turso'nun kendi FTS'i tantivy tabanlıdır: `CREATE INDEX ... USING fts`, `fts_match()`, `fts_score()` (BM25); tokenizer'lar `unicode61` değil tantivy'ninkilerdir ([Turso FTS dokümanı](https://docs.turso.tech/sql-reference/functions/fts)). Özellik durumu sayfasında FTS **experimental** listedir ([Feature status](https://docs.turso.tech/feature-status)); doküman karşılaştırması FTS değişikliklerinin "COMMIT sonrası" göründüğünü söyler ([Turso FTS](https://docs.turso.tech/sql-reference/functions/fts)). Bu, önceki araştırmadaki bulgunun ([§3.5](./2026-12-08-sqlite-alternatives.md)) hâlâ geçerli olduğunun güncel teyididir.
- **Rust API:** Kendi beyanıyla "rusqlite'a benzer arayüz, ama async Rust ile" ([Turso Rust binding README](https://github.com/tursodatabase/turso/blob/main/bindings/rust/README.md)). `Builder::new_local(...).build().await`, `conn.execute(...).await` deseni rusqlite'ın senkron `Connection` API'siyle drop-in değildir (satıcı beyanı — ölçülmedi).
- **1.0 durumu (kendi beyanıyla):** Çelişkili iki beyan var. README FAQ: "henüz 1.0'a ulaşmadık… bağımsız yedek tutun" ([Turso README FAQ](https://github.com/tursodatabase/turso/blob/main/README.md)). Feature-status sayfası (güncel: 29 Kas 2026) Turso Database'i "production ready" tablosuna koyar ama FTS'i experimental'de tutar ([Feature status](https://docs.turso.tech/feature-status)). Bu araştırma 1.0'ı **beyan edilmemiş** sayar.
- **Lisans:** MIT ([Turso README](https://github.com/tursodatabase/turso/blob/main/README.md)).

### 4.2 graphitesql

- **Kimlik:** Bağımsız (KarpelesLab). Kendi tanımıyla "bağımsız yeniden uygulama; SQLite'ın public-domain kaynağı ve dokümantasyonu yalnızca spesifikasyon referansı olarak kullanılır, hiçbir SQLite kodu derlenmez" ([graphitesql README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md)) (satıcı beyanı — ölçülmedi).
- **Uyumluluk iddiası (satıcı beyanı — ölçülmedi):** SQLite 3 dosya biçimiyle byte-for-byte uyum hedefi; WAL read+write, SQLite-format rollback journal, trigger'lar, foreign key'ler, FTS5 (`MATCH`, `bm25()`, shadow tabloların stock `sqlite3` ile round-trip'i) dahil geniş bir SQL yüzeyi ([README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md), [ROADMAP §3](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)).
- **Kendi dokümanındaki istisnalar/rezervler:** README'nin non-goal listesi hâlâ "100% her uzantı (FTS5, R-Tree, sessions…) sonradan katmanlanır" ve "drop-in C ABI çekirdekte yok" der ([README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md)) — doküman hızlı değişiyor. ROADMAP, mimari olarak tree-walker'dan SQLite VDBE'sine dönüşün sürdüğünü, kalan iş parçalarının açık olduğunu söyler ([ROADMAP §1, §4](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)). `Connection` modelinin thread-confined olduğu ROADMAP'ta kayıtlıdır ([ROADMAP Track C](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)).
- **Sürüm/1.0:** `0.1.7` ([Cargo.toml](https://github.com/KarpelesLab/graphitesql/blob/master/Cargo.toml)) — 1.0 değil, kendi sürüm numarası bunu söylüyor. Proje Haziran 2026'da başlamış ([ROADMAP §1](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)).
- **Lisans:** Public domain / SQLite "blessing" (SPDX: `blessing`) ([README License](https://github.com/KarpelesLab/graphitesql/blob/master/README.md)).
- **Özet:** Kâğıt üstünde FTS5+trigger+WAL iddiası en eksiksiz görünen aday budur; ama 0.1.x sürümü, mimari geçişin ortada olması ve üretim kullanım kanıtının dokümanda bulunmaması nedeniyle bugün geçiş adayı sayılamaz. Bu hüküm doküman incelemesidir; motor bu makinede koşturulmadı.

### 4.3 FrankenSQLite (fsqlite)

- **Kimlik:** Bağımsız, "sıfırdan Rust yeniden uygulama" beyanı ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)).
- **Uyumluluk iddiası (satıcı beyanı — ölçülmedi):** Uyumluluk modunda standart SQLite dosyaları üzerinde çalışır; UTF-8 ve UTF-16le/be kabul edilir, doğrulama derinliği UTF-8 yüzeyindedir. FTS5 (BM25), JSON1, R-tree canlı motorda kayıtlı diye listelenir ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)).
- **Kendi dokümanındaki istisnalar:** README'nin kendi "Current Implementation Status" bölümü runnable kodun **hibrit** durumda olduğunu açıkça söyler: fallback yolları, `MemDatabase` fallback'i, planner'ın tüm sorgularda hot path olmaması, küçük CLI, native/ECS bölümlerinin tasarım+kısmi uygulama olduğu, write-merge ladder'ın canlı commit yoluna bağlı olmadığı ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)). Toolchain pinned nightly Rust'tır ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)). C ABI shim'i opsiyoneldir ve `sqlite3_key`/`rekey` henüz yoktur ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)).
- **1.0 durumu:** 0.x serisi (installer notları v0.2.0'dan söz eder) ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)).
- **Lisans:** MIT + OpenAI/Anthropic Rider — "Restricted Parties"e (OpenAI/Anthropic ve iştirakleri) hiçbir hak verilmez, koşul ihlali lisansı kendiliğinden bitirir ([LICENSE](https://github.com/Dicklesworthstone/frankensqlite/blob/main/LICENSE)). Saf MIT değildir; KumoBot'ta kullanılmadan önce lisans incelemesi şarttır.

### 4.4 cursor/minisqlite

- **Kimlik:** Bağımsız (cursor organizasyonu). Kendi tanımı: "Rust'ta SQLite yeniden uygulaması… resmi disk formatına kadar" ([README](https://github.com/cursor/minisqlite/blob/main/README.md)).
- **FTS5'i yapısal olarak dışlar:** Parser'ın outright reddettiği tek statement `CREATE VIRTUAL TABLE`dır ([README Parser bölümü](https://github.com/cursor/minisqlite/blob/main/README.md)). FTS5 bir virtual table modülü olduğundan ([sqlite.org FTS5](https://sqlite.org/fts5.html)), bu motor FTS5 tablosu yaratamaz.
- **Diğer yüzey:** Trigger'lar (BEFORE/AFTER/INSTEAD OF), FK aksiyonları, `BEGIN/COMMIT/ROLLBACK` + savepoint'ler, rollback-journal ve WAL, ~iki düzine PRAGMA (`table_info`, `foreign_keys`, `journal_mode` dahil) ve dosya biçimi uyumu beyan edilir ([README What is implemented](https://github.com/cursor/minisqlite/blob/main/README.md)) (satıcı beyanı — ölçülmedi). API bilinçli olarak küçük: `Connection::{open, open_in_memory, execute, query}`; C API ve prepared statement **yoktur** ([README](https://github.com/cursor/minisqlite/blob/main/README.md)).
- **Eşzamanlılık sınırı (kendi beyanı):** Koordinasyon süreç içidir; OS file locking ve `-shm` protokolü yoktur, "bir süreçte bir seferde" desteklenen modeldir ([README Concurrency](https://github.com/cursor/minisqlite/blob/main/README.md)). `journal_mode` değişimi bağlantı ömrü boyunca sabittir, sonraki bağlantılarda etkili olur ([README](https://github.com/cursor/minisqlite/blob/main/README.md)).
- **Sürüm/lisans:** Workspace sürümü `0.0.0`, `publish = false` ([Cargo.toml](https://raw.githubusercontent.com/cursor/minisqlite/main/Cargo.toml)). Repo dosya listesinde LICENSE dosyası yoktur ([GitHub repo ana sayfası](https://github.com/cursor/minisqlite)); lisans beyanı bu araştırmada bulunamadı.
- **Özet:** FTS5 yokluğu tek başına eler; lisans belirsizliği ayrıca blokerdir.

### 4.5 prsqlite

- **Kimlik:** Bağımsız, yazarının kendi ifadesiyle "WIP ve hobi projesi" ([README](https://github.com/kawasin73/prsqlite/blob/main/README.md)).
- **Durum (kendi beyanıyla):** "Bazı sözdizimi henüz uygulanmadı", "repo henüz stabil değil, main'de bile force-push yapabilirim" ([README](https://github.com/kawasin73/prsqlite/blob/main/README.md)). Dosya biçimi uyumu iddiası vardır (satıcı beyanı — ölçülmedi) ama README'de FTS5/virtual table, WAL, trigger desteğine dair beyan yoktur.
- **Lisans:** Apache-2.0 ([README](https://github.com/kawasin73/prsqlite/blob/main/README.md)).
- **Özet:** Eğitim amaçlı yarım kalmış bir uygulama; KumoBot adayı değildir.

### 4.6 rsqlite-wasm

- **Kimlik:** Bağımsız pure-Rust motor, tarayıcı/PWA ve WebAssembly odaklı ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)).
- **Uyumluluk iddiası (satıcı beyanı — ölçülmedi):** SQLite 3 dosya biçimiyle binary uyum; trigger'lar, transaction'lar, savepoint'ler destekli diye listelenir; virtual table temeli içinde `fts5` "basic full-text search" modülü sayılır ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)).
- **Kendi dokümanındaki istisnalar:** WAL **stub**'dır — `PRAGMA journal_mode=WAL` kabul edilir ama motor rollback journal modunda çalışır ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)). Dosya backend'i single-writer'dır, `flock`/`fcntl` henüz uygulanmamıştır ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)). LIMITATIONS.md, `WITHOUT ROWID` + secondary index yolunda PK projeksiyonu bug'ını kaydeder ([LIMITATIONS.md](https://github.com/Brainwires/rsqlite-wasm/blob/main/LIMITATIONS.md)).
- **Lisans:** MIT ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)).
- **Özet:** OPFS/IndexedDB ve çok dosyalı sharding tasarımı tarayıcıya göredir; native daemon profiline WAL stub'ı ve kilit yokluğuyla uymaz.

---

## 5. (c) Binding'ler neden "Rust sürümü" sayılmaz?

- **rusqlite:** Kendi tanımıyla "SQLite'ı Rust'tan kullanmak için ergonomik sarmalayıcı" ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)). `libsqlite3-sys` ayrı bir crate olarak "SQLite C API'sinin Rust bildirimlerini" sağlar; `bundled` özelliği `cc` crate'i ile SQLite'ı kaynaktan derleyip linkler (0.43.0'da gömülü SQLite 3.54.1) ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)). Yani `bundled` bile motoru Rust yapmaz: derlenen şey C kaynağıdır, FTS5/WAL/transaction garantileri C SQLite'ınkilerdir.
- **sqlx (SQLite driver):** Dokümantasyonu driver'ın `libsqlite3-sys` kullandığını ve `bundled` varsayılanının SQLite 3'ü gömülü kaynaktan derleyip statik linklediğini, C build araçları gerektiğini söyler ([docs.rs sqlx::sqlite](https://docs.rs/sqlx/latest/sqlx/sqlite)). Bu da önceki araştırmadaki hükmün teyididir: sqlx'e geçiş motor değişimi değildir ([alternatives §3.2](./2026-12-08-sqlite-alternatives.md)).
- Ayırt edici test basit: Binding varsa, motora ait hata/semantik davranış hâlâ C SQLite'tan gelir ve C toolchain derleme anında gereklidir. Yukarıdaki iki proje de bu testi "binding" olarak geçer, "yeniden yazım" olarak geçemez.

---

## 6. (d) Arada kalanlar: fork, transpile, WASM derlemesi

### 6.1 libSQL — C fork'u (yeniden yazım değildir)

libSQL, Turso'nun sürdürdüğü SQLite **fork**'udur; kendi README'si Turso Database (Rust yeniden yazım) ile libSQL'i (fork) açıkça ayırır ve tek-yazıcı modelini miras aldığını söyler ([libSQL README](https://github.com/tursodatabase/libsql/blob/main/README.md)). SQLite C API uyumu ve dosya biçimi kontratı README'de ilan edilir ([libSQL README Compatibility](https://github.com/tursodatabase/libsql/blob/main/README.md)) (satıcı beyanı — ölçülmedi). Motor kodu C kökenli fork olduğu için bu, "SQLite'ın Rust sürümü" değil "SQLite fork'unun Rust sürücüsü"dür. Önceki araştırma §3.5 bunu ayrıntılı değerlendirmişti ([alternatives §3.5](./2026-12-08-sqlite-alternatives.md)); burada tekrarlanmıyor.

### 6.2 Slate ile çevrilmiş SQLite (slate-sqlite) — transpile, yeniden yazım değil

- Slate, C'yi Rust'a çeviren bir transpiler'dır; kendi sunumunda SQLite çevirisi bir "trophy case" örneğidir ([Slate README](https://github.com/Takashiidobe/slate/blob/main/README.md)).
- slate-sqlite reposu kendini "üretilmiş çeviri çıktısı, Slate kullanımına örnek" diye tanıtır; hedef x86_64 Linux/glibc, nightly Rust + zlib/readline/ncurses gerekir; çıktı hem shell hem C ABI'li `libsqlite_generated.so`'dur ([slate-sqlite README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md)).
- Doğrulama beyanı sınırlıdır: `select1.test`, `main.test`, `mptest`, `threadtest3` geçtiği söylenir ([slate-sqlite README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md)) (satıcı beyanı — ölçülmedi). Tam TCL suite beyanı dokümanda yoktur.
- Genel C2Rust ailesi için de geçerli ilke: transpiler çıktısı "unsafe ve unidiomatic, daha uzun bir göçün ilk adımı"dır ([C2Rust README](https://github.com/immunant/c2rust/blob/master/README.md)). Üretilmiş kod, elle yazılmış Rust yeniden yazım değildir; bakımı ve platform kapsamı çeviri aracına bağlıdır. KumoBot'un Windows/native hedefinde aday değildir.

### 6.3 WASM derlemeleri — motor hâlâ C

- SQLite projesinin kendi WASM projesi, `sqlite3`'ü modern tarayıcılarda kullanmayı sağlayan WASM/JS API'lerini dokümante eder; derleme Emscripten üzerinden anlatılır ([SQLite WASM index](https://sqlite.org/wasm/doc/trunk/index.md)). Bu, C motorunun WASM'a derlenmesidir.
- `sqlite-wasm-rs`, aynı sayfanın "Related Works" listesinde `wasm32-unknown-unknown` için Rust SQLite **binding**'i olarak geçer ([SQLite WASM index](https://sqlite.org/wasm/doc/trunk/index.md)). rusqlite da wasm hedefinde `ffi-sqlite-wasm-rs` ile bu binding'e bağlanır ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)).
- Ayrım: Turso/graphitesql/rsqlite-wasm gibi Rust motorlarının WASM hedefi sunması başkadır; resmi sqlite-wasm ve sqlite-wasm-rs binding'i başkadır. İkincisi C motorunu taşır, birincisi taşımaz.

---

## 7. KumoBot bağlamında değerlendirme

KumoBot profili önceki araştırmadan devralınıyor, burada tekrarlanmıyor: `rusqlite 0.43 bundled` (SQLite 3.54.1), tek `Arc<Mutex<Connection>>` + `spawn_blocking`, WAL + `foreign_keys` pragma'ları, v1–v6 kendi kendini onaran migration disiplini, kopya tablo + trigger'lı FTS5 deseni ve `MATCH` + `bm25()` sıralaması, tek-transaction değişmezleri ([alternatives §1](./2026-12-08-sqlite-alternatives.md)). Her adayın bu dört desene göre durumu:

| Aday | FTS5 trigger+MATCH+bm25 | v1–v6 migration (ALTER/table_info/tx) | Tek Mutex bağlantı deseni | Transaction değişmezleri | rusqlite drop-in? |
|---|---|---|---|---|---|
| **Turso** | ❌ FTS5 yok; tantivy `fts_match/fts_score`, experimental ([COMPAT](https://github.com/tursodatabase/turso/blob/main/COMPAT.md), [FTS docs](https://docs.turso.tech/sql-reference/functions/fts)) | Kısmen: `table_info` ✅, `foreign_keys` ✅, `ALTER TABLE` ✅; plain `VACUUM` 🚧 ([COMPAT](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)) | Async API: `Mutex+spawn_blocking` yerine await deseni gerekir ([Rust binding README](https://github.com/tursodatabase/turso/blob/main/bindings/rust/README.md)) | `BEGIN/COMMIT` ✅; aynı bağlantıda ikinci write `SQLITE_BUSY` boşluğu var ([COMPAT](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)) | Hayır — "benzer ama async" ([binding README](https://github.com/tursodatabase/turso/blob/main/bindings/rust/README.md)) |
| **graphitesql** | İddia var: FTS5 `MATCH/bm25`, shadow tablolar ([README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md)) (satıcı beyanı — ölçülmedi) | İddia var: `ALTER` trigger/view propagation dahil ([ROADMAP §3](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)) (satıcı beyanı — ölçülmedi) | Thread-confined `Connection` modeli kayıtlı; Mutex+spawn_blocking uyumu doğrulanmadı ([ROADMAP](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)) | İddia var ([ROADMAP §3](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md)) (satıcı beyanı — ölçülmedi) | Hayır — kendi `execute/query` API'si, C ABI non-goal ([README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md)) |
| **FrankenSQLite** | İddia var: FTS5 BM25 canlı ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)) (satıcı beyanı — ölçülmedi) | Hibrit durum: fallback yolları açık ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)) | Nightly toolchain; hibrit fallback ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)) | İddia var; certification hâlâ gating ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)) | Hayır — kendi `fsqlite::Connection` API'si ([README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md)) |
| **cursor/minisqlite** | ❌ `CREATE VIRTUAL TABLE` parser'da reddediliyor ([README](https://github.com/cursor/minisqlite/blob/main/README.md)) | Trigger/FK/savepoint var; `journal_mode` bağlantı ömründe sabit ([README](https://github.com/cursor/minisqlite/blob/main/README.md)) | Süreç-içi koordinasyon, OS kilidi yok ([README](https://github.com/cursor/minisqlite/blob/main/README.md)) | `BEGIN/COMMIT/savepoint` var ([README](https://github.com/cursor/minisqlite/blob/main/README.md)) | Hayır — 4 metotluk API, prepared statement yok ([README](https://github.com/cursor/minisqlite/blob/main/README.md)) |
| **prsqlite** | Beyan yok ([README](https://github.com/kawasin73/prsqlite/blob/main/README.md)) | Beyan yok | WIP/hobi, stabil değil ([README](https://github.com/kawasin73/prsqlite/blob/main/README.md)) | Beyan yok | Hayır |
| **rsqlite-wasm** | "basic" fts5 modülü iddiası ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)) (satıcı beyanı — ölçülmedi) | Trigger/savepoint iddiası ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)) | WAL stub (rollback journal'da çalışır), flock yok ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)) | İddia var ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)) | Hayır — kendi `Database` API'si ([README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md)) |
| **Slate-sqlite** | C motorundan çevrildiği için teorik; beyan sınırlı testlerle ([README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md)) (satıcı beyanı — ölçülmedi) | Linux x86_64/glibc + nightly hedefi ([README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md)) | Bu makinede sınıf dışı (generated örnek) | Sınırlı test beyanı | C ABI var ama araç zinciri uyumsuz ([README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md)) |

Desen desen okuma:

- **FTS5 deseni (trigger + MATCH + bm25):** Bugün birebir koruyabilen, dokümanı buna elverişli tek iddia graphitesql ve FrankenSQLite'ta var; ikisi de 0.x ve kendi dokümanlarında hibrit/geçiş durumu beyan ediyor. Turso deseni bilinçli olarak kırıyor (tantivy). minisqlite yapısal olarak reddediyor. prsqlite ve rsqlite-wasm'da desen ya yok ya da "basic" düzeyinde beyanla sınırlı. Bu, önceki araştırmanın Turso bulgusunun ([alternatives §3.5](./2026-12-08-sqlite-alternatives.md)) bağımsız adaylara genişlemiş hâlidir.
- **v1–v6 migration disiplini:** KumoBot'un mekanizması `PRAGMA table_info` korumalı, transaction içinde, ada denetimli ([alternatives §1.3](./2026-12-08-sqlite-alternatives.md)). Turso ve minisqlite `table_info` + `ALTER` yüzeyini beyan ediyor; fark, migration'ların *davranışının* (örn. başarısız ALTER'da rollback, bağımlı trigger/view propagation) her motorda yeniden doğrulanması gerekecek olması. Doküman incelemesiyle "korunuyor" demek mümkün değil; bu araştırmada hiçbir motor koşturulmadı.
- **Tek Mutex bağlantı:** Turso async olduğu için desen doğrudan taşınamaz, API yeniden yazılır. graphitesql'in thread-confined modeli ve diğerlerinin `Connection` sahiplik modelleri, `spawn_blocking` içine alma biçimini her adayda ayrıca belirler; dokümanda drop-in uyumu beyan eden aday yok.
- **Transaction değişmezleri:** `append_assistant_tool_turn` gibi tek-tx çok-satır yazmalar, adayların hepsinde *beyan* düzeyinde karşılık buluyor; ama aynı-bağlantı write statement boşluğu (Turso) gibi kendi COMPAT istisnaları, değişmezlerin regresyon testiyle yeniden kanıtlanmasını şart koşuyor. Önceki araştırmanın "sıfır riskli lift-and-shift yoktur" hükmü ([alternatives §7](./2026-12-08-sqlite-alternatives.md)) burada da geçerli.

Ek not: DuckDB gibi Rust binding'li başka motorlar bu sorunun konusu değildir; kendi formatında OLAP motorudur ve önceki araştırmada ayrıca ele alınmıştır ([alternatives §3.6](./2026-12-08-sqlite-alternatives.md)).

---

## 8. Hüküm

**(1) "SQLite'ın Rust sürümü" var mı?**

- Resmi anlamda **hayır**. SQLite projesi motoru ANSI-C olarak sürdürüyor, başka dilde yeniden kodlama planı olmadığını ilan ediyor, Rust'ı ancak şartlı bir gelecek olasılığı olarak anıyor ([whyc.html](https://sqlite.org/whyc.html), [features.html](https://sqlite.org/features.html)).
- Bağımsız yeniden yazım anlamında **evet**: Turso başta olmak üzere birden çok Rust motoru, SQLite dosya biçimi ve SQL lehçesi uyumluluğu iddiasıyla var (satıcı beyanı — ölçülmedi); her birinin kendi COMPAT/limitasyon dokümanında istisnaları yazılı.
- Binding anlamında soru yanıltıcıdır: `rusqlite`/`sqlx` "Rust sürümü" değildir; motor C'dir, `bundled` bile C kaynağını derler ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)).

**(2) KumoBot için `rusqlite bundled` yerine geçecek düzeyde mi?**

**Hayır.** Hiçbir aday bugün dört koşulu birden sağlamıyor: (i) FTS5 trigger+`MATCH`+`bm25` deseninin birebir korunması, (ii) 1.0-olgunluğu kendi beyanıyla, (iii) bilinen lisans, (iv) `Mutex+spawn_blocking` desenine ya da bilinçli bir async yeniden yazıma hazır olgun API. En yakın adaylar bile tek tek eleniyor: Turso FTS5'i dışlıyor ve 1.0 değil; graphitesql 0.1.x ve mimari geçişte; FrankenSQLite hibrit + nightly + rider lisanslı; minisqlite FTS5'i yapısal reddediyor ve lisanssız; prsqlite hobi/WIP; rsqlite-wasm WAL stub'lı ve tarayıcı odaklı; slate-sqlite üretilmiş örnek ve Linux/glibc hedefli.

**(3) Fikri değiştirecek tetikleyiciler**

- Turso 1.0 ilan eder **ve** COMPAT tablosunda SQLite FTS5 desteği ❌'den ✅'ye geçerse;
- graphitesql 1.0'a ulaşır, VDBE geçişi tamamlanır ve ROADMAP kapanışı ilan edilirse;
- FrankenSQLite hybrid fallback'leri kapatıp stable toolchain'e geçer ve rider lisansı kalkar ya da lisans durumu netleşirse;
- minisqlite lisans yayımlar, `publish` açar ve `CREATE VIRTUAL TABLE`/FTS5 desteği eklerse (şu an yapısal red);
- SQLite projesi `whyc.html`'deki önkoşulların gerçekleştiğini ilan edip resmi Rust portu duyurursa (bu, tanımı A'ya taşır ve her şeyi değiştirir);
- KumoBot tarafında FTS5 deseninden vazgeçme kararı (örn. tantivy'ye geçişin kabulü) veya C toolchain'siz derleme baskısı gibi bir gereksinim değişirse — bu, önceki araştırmanın tetikleyici listesiyle ([alternatives §8](./2026-12-08-sqlite-alternatives.md)) birlikte okunmalıdır.

Bunlardan hiçbiri bugün gerçekleşmiş değil. Bu araştırma doküman incelemesidir; adaylardan hiçbiri bu makinede derlenmedi, koşturulmadı veya benchmark edilmedi.

---

## Kaynaklar (birincil)

- SQLite resmi: [Why Is SQLite Coded In C](https://sqlite.org/whyc.html) · [Features Of SQLite](https://sqlite.org/features.html) · [SQLite WASM index](https://sqlite.org/wasm/doc/trunk/index.md) · [FTS5 Extension](https://sqlite.org/fts5.html)
- Turso: [README](https://github.com/tursodatabase/turso/blob/main/README.md) · [COMPAT.md](https://github.com/tursodatabase/turso/blob/main/COMPAT.md) · [Rust binding README](https://github.com/tursodatabase/turso/blob/main/bindings/rust/README.md) · [FTS dokümanı](https://docs.turso.tech/sql-reference/functions/fts) · [Feature status](https://docs.turso.tech/feature-status) · [Limbo duyurusu (2024-12-10)](https://turso.tech/blog/introducing-limbo-a-complete-rewrite-of-sqlite-in-rust)
- graphitesql: [README](https://github.com/KarpelesLab/graphitesql/blob/master/README.md) · [ROADMAP](https://github.com/KarpelesLab/graphitesql/blob/master/ROADMAP.md) · [Cargo.toml](https://github.com/KarpelesLab/graphitesql/blob/master/Cargo.toml)
- FrankenSQLite: [README](https://github.com/Dicklesworthstone/frankensqlite/blob/main/README.md) · [LICENSE](https://github.com/Dicklesworthstone/frankensqlite/blob/main/LICENSE)
- cursor/minisqlite: [README](https://github.com/cursor/minisqlite/blob/main/README.md) · [Cargo.toml](https://raw.githubusercontent.com/cursor/minisqlite/main/Cargo.toml)
- prsqlite: [README](https://github.com/kawasin73/prsqlite/blob/main/README.md)
- rsqlite-wasm: [README](https://github.com/Brainwires/rsqlite-wasm/blob/main/README.md) · [LIMITATIONS.md](https://github.com/Brainwires/rsqlite-wasm/blob/main/LIMITATIONS.md)
- libSQL: [README](https://github.com/tursodatabase/libsql/blob/main/README.md)
- Binding'ler: [rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md) · [docs.rs sqlx::sqlite](https://docs.rs/sqlx/latest/sqlx/sqlite)
- Transpile: [Slate README](https://github.com/Takashiidobe/slate/blob/main/README.md) · [slate-sqlite README](https://github.com/Takashiidobe/slate-sqlite/blob/main/README.md) · [C2Rust README](https://github.com/immunant/c2rust/blob/master/README.md)
- Önceki araştırma (atıf): [2026-12-08-sqlite-alternatives.md](./2026-12-08-sqlite-alternatives.md) §1, §3.5–§3.6, §7–§8
