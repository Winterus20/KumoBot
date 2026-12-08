# SQLite'tan Daha İyisi Var mı? — KumoBot İçin Veritabanı Araştırması

**Tarih:** 2026-12-08
**Soru:** KumoBot için SQLite'tan daha iyi bir veritabanı adayı var mı?
**Yöntem:** Her aday yalnızca birincil kaynaklardan (resmi dokümantasyon, resmi repo README'si, tasarım belgeleri) incelendi. **Bu makinede benchmark yapılmadı.** Satıcı/sağlayıcı performans rakamları geçtiği yerde `(ölçülmedi)` diye işaretlendi; bu belgedeki hiçbir hız iddiası bu makinede doğrulanmamıştır. Göç süresi aralıkları da **ölçülmemiştir** — kod büyüklüğünden türetilmiş kestirimlerdir (§7).

**Kısa hüküm:** Bugünün KumoBot'u için hayır. SQLite (rusqlite `bundled`) doğru varsayılan olmaya devam ediyor; geçişi haklı çıkaracak ölçülebilir bir baskı (bkz. §8'deki tetikleyiciler) henüz yok. Kazananlar senaryoya göre değişiyor: çok kullanıcılı sunucuda PostgreSQL, analikte DuckDB (yerine değil, yanına), vektörde ihtiyaca göre katmanlı çözüm (§5). Kriterden türetme yöntemiyle (§2) listede olmayan 5 aday/katman daha incelendi; ana hüküm değişmedi (§4 sonu ve §8).

---

## 1. KumoBot'un Gerçek SQLite Profili (kod tabanından)

Değerlendirme muhayyel bir yükle değil, mevcut kodla yapıldı. Kaynaklar: `Cargo.toml`, `crates/kumo-core/src/store/`, `crates/kumod/src/lib.rs`, `deploy/`, [ADR 0004](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md).

### 1.1 Bağlantı modeli: tek süreç, tek bağlantı, tek kilit

- Bağımlılık: `rusqlite = { version = "0.43", features = ["bundled"] }` (`Cargo.toml:32`). `bundled`, SQLite'ı kaynaktan derleyip binary'ye gömer; sistemde ayrı SQLite kurulumu gerekmez. rusqlite README'si de `bundled`'ı "kendi SQLite veritabanını kontrol eden çoğu program için doğru seçim" diye önerir ve 0.43.0 / libsqlite3-sys 0.40.0'ın **SQLite 3.54.1** gömdüğünü söyler ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)).
- `Db`, tek bir `Arc<Mutex<Connection>>` tutar (`crates/kumo-core/src/store/mod.rs:214-216`). Tüm async çağrılar `Db::call` üzerinden `tokio::task::spawn_blocking` ile bu tek bağlantıyı sırayla kullanır (`mod.rs:246-257`).
- Sonuç: KumoBot'ta pratikte SQLite'ın "tek yazıcı" kısıtı, `Mutex` nedeniyle zaten süreç içinde de tekilleştirilmiş durumda. İkinci bir süreç aynı dosyayı açmıyor; `kumod` açılışta yarım kalan turları kapatıyor (`reconcile_interrupted_turns`, `crates/kumod/src/lib.rs:297-307`).

### 1.2 Dayanıklılık ayarları

`configure_pragmas` (`crates/kumo-core/src/store/schema.rs:339-345`):

| PRAGMA | Değer | Not |
|---|---|---|
| `foreign_keys` | `ON` | Migration'lardaki `ON DELETE CASCADE` zinciri buna dayanır |
| `busy_timeout` | `5000` (ms) | — |
| `journal_mode` | `WAL` | Dosya dışı çalışmada; bellek içi test DB'sinde kapalı |
| `synchronous` | `NORMAL` | ⚠️ Bkz. aşağı |

⚠️ **Önemli nüans (`synchronous=NORMAL`):** SQLite resmi WAL dokümantasyonu, `NORMAL` altında writer'ın commit'te WAL'ı diske sync etmediğini (sync'in checkpoint'e kaldığını), dolayısıyla güç kaybında son commit'lerin dayanıklı olmayıp geri alınabileceğini söyler; `FULL` ise her commit'te sync yapar ([SQLite WAL dokümantasyonu §2.3](https://sqlite.org/wal.html)). Yani KumoBot'un `turn_journal` kurtarma varsayımı ("adım kaydedildiyse kalıcıdır") güç kaybı anında `NORMAL` ile zayıflar. Bu bir motor değişikliği gerektirmez; `FULL`'a almak tek satırlık bir ayardır ama her commit'e fsync maliyeti bindirir (ölçülmedi).

### 1.3 Şema: v1–v6, 14 tablo + 2 FTS5 sanal tablosu

`crates/kumo-core/src/store/schema.rs` içindeki migration'lar:

| Sürüm | İçerik |
|---|---|
| v1 | `bots`, `sessions`, `messages`, `messages_fts` (FTS5), `memories`, `memories_fts` (FTS5), `approvals`, `events`, `plugin_kv`, `usage_records` + FTS trigger'ları |
| v2 | `bots.provider_config_json` |
| v3 | `turn_journal`, `turns`, `tool_policies`; `usage_records.cache_creation_tokens` |
| v4 | `shell_jobs` (arka plan shell işleri) |
| v5 | `usage_quota_observations`; `usage_records`'a `cost_known`, `usage_estimated`, `meter_source`, `cache_creation_tokens` |
| v6 | `bots.appearance_json` |

Migration mekanizması yalnızca sürüm numarasına değil kaydedilmiş **ada** da bakar ve her `ALTER TABLE ADD COLUMN`'ı `PRAGMA table_info` korumalı uygular (`schema.rs:370-478`) — dallanma sırasında sürüm çakışması yaşamış bir projenin kendi kendine onaran şema disiplini. Herhangi bir göç, bu mekanizmanın ve v1–v6 geçmişinin muadilini yeniden kurmak zorunda.

### 1.4 FTS5 kullanımı: kopya tablo + trigger deseni

- `messages_fts` ve `memories_fts`, içerik kopyası tutan ayrı FTS5 sanal tabloları; `messages_ai/au/ad` ve `memories_ai/au/ad` trigger'ları senkron tutuyor (`schema.rs:69-123`). Bu desen, SQLite dokümantasyonunun "external content" tabloları için önerdiği trigger yaklaşımının aynısıdır ([FTS5 dokümantasyonu §4.4.3](https://sqlite.org/fts5.html)).
- Arama: `messages_fts MATCH ?1` + `INNER JOIN messages` + `ORDER BY bm25(messages_fts)` (`mod.rs:1869-1872`, `mod.rs:2004-2007`). Sorgu metni `build_fts5_query` ile temizleniyor (`mod.rs:1811-1859`).
- ADR 0004 bu kararı kilitlemiş durumda: ham geçmiş silinmez, `rusqlite` (`bundled`) harici kurulum olmadan tek binary içinde FTS5 sağlar ([ADR 0004 §Karar-2](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)).

### 1.5 Transaction kullanımı: kritik değişmezler

- `append_assistant_tool_turn`: assistant mesajı + tüm tool sonuçlarını **tek transaction**'da yazar; eşleşmeyen `tool_call_id` reddedilir (`mod.rs:407-423`). Bu, "yetim tool_call" sınıfını yapısal olarak imkânsız kılıyor — herhangi bir göçte bu atomiklik birebir korunmalı.
- `create_bot` / `update_bot`: `is_primary` tekilliği transaction içinde (`mod.rs:1225`, `1424`).
- `transition_approval_atomic`: `pending -> yeni durum` atomik geçişi (`mod.rs:696-710`).
- Migration'lar transaction içinde uygulanır (`schema.rs:388-407`).

### 1.6 JSON: SQL'de değil, Rust'ta çözülüyor

`*_json` kolonları (`enabled_plugins_json`, `provider_config_json`, `appearance_json`, `tool_calls_json`, `payload_json`, `value_json`, `raw_json`) `TEXT` olarak saklanıp Rust tarafında `serde_json` ile ayrıştırılıyor (`mod.rs` genelinde). Kodda `json_extract` / `->>` benzeri SQL JSON fonksiyonu kullanımı **yok** (arandı, eşleşme bulunamadı). Yani JSON sorgu gücü bugün kullanılmıyor — göçte bu boyut kayıp değil, ama gelecekte `json_extract`'e ihtiyaç duyulursa SQLite tarafında hazır ([SQLite JSON fonksiyonları](https://sqlite.org/json1.html); 3.38.0'dan beri varsayılan derlemede, 3.45.0+ JSONB biçimiyle).

### 1.7 Hacim profili: ne saklanıyor, ne silinmiyor

| Veri | Tablo | Büyüme deseni |
|---|---|---|
| Konuşma geçmişi (ham) | `messages` (+ FTS kopyası) | **Silinmez** (ADR 0004); budama yalnızca `is_pruned` bayrağı |
| Uzun süreli hafıza | `memories` (+ FTS kopyası) | Bot başına birikir |
| Tur jurnali (adım adım) | `turn_journal`, `turns` | Her turda birden çok satır; eski kayıtlar budanabilir (`prune_journal_before`) |
| Kullanım kayıtları | `usage_records` (model çağrısı başına 1), `usage_quota_observations` | Çağrı sayısıyla doğrusal |
| Olay günlüğü (cursor log) | `events` | Her olay 1 satır; istemciler `event_id` cursor'ıyla izler |
| Bot profilleri + provider config | `bots` | Küçük, az satır |
| Eklenti durumu | `plugin_kv` | Eklenti başına key-value |
| Onaylar, tool politikaları, shell işleri | `approvals`, `tool_policies`, `shell_jobs` | Düşük hacim |

Sırlar SQLite'ta **değil**: Vault ayrı bir `vault.json` dosyası (`crates/kumod/src/lib.rs:309-311`). ADR 0004'ün ve projenin sır sınırı bunu koruyor; hiçbir aday bu sınırı gevşetmemeli.

Ölçülen bir veritabanı boyutu repoda yok; "bugün kaç MB" bu araştırmada **ölçülmedi**. Tasarım gereği ham geçmiş silinmediği için boyut monoton artar — bu, §8'deki tetikleyicilerin ana eksenlerinden biri.

### 1.8 Dağıtım: tek binary, tek süreç, aynı origin PWA

- Tek dosya: `<data-dir>/kumo.db` (`crates/kumod/src/lib.rs:293`).
- Docker: tek servis (`kumod`), `/data` volume; compose dosyasında veritabanı yan servisi yok (`deploy/docker-compose.yml`). Runtime imajı yalnızca `kumod` + `kumo` binary'leri ve UI dist'i (`deploy/Dockerfile:22-24`).
- systemd: tek unit, `ReadWritePaths=/var/lib/kumobot` (`deploy/kumod.service:12,26`).
- PWA aynı origin'den `kumod` tarafından servis ediliyor; ayrı bir veritabanı sunucusu yok (`brain/state.md` yerel çalıştırma notu).

---

## 2. Kriterden Aday Keşfi ve Değerlendirme Boyutları

> **Yöntem düzeltmesi (kullanıcı geri bildirimi):** Araştırma promptundaki isim listesi (PostgreSQL, Turso, DuckDB, RocksDB, sled, Redb, LMDB, SurrealDB) tek başına anchor bias yaratırdı: araştırmacı listede verilenlere odaklanır, kriterden türetilebilecek seçenekleri kaçırır. Bu yüzden adaylar önce §1'deki ihtiyaç profilinden türetilen kriter sınıflarından keşfedildi; prompt listesi yalnızca bir başlangıç kümesi sayıldı. Keşifte bulunan yeni adaylar §3.9–§3.13'te aynı boyutlarla puanlandı ve §4'teki tablo genişletildi (§4 sonundaki dürüstlük notuna bakın).

### 2.1 Kriter listesi (§1 profilinden türetme)

| # | Kriter | KumoBot kanıtı |
|---|---|---|
| K1 | **Gömülülük:** aynı süreçte çalışma, ayrı sunucu süreci yok | `kumod` tek binary, Docker tek servis, systemd tek unit, PWA aynı origin (§1.8) |
| K2 | **Transaction dayanıklılığı:** çok satırlı atomik yazma, crash sonrası bütünlük | `append_assistant_tool_turn` tek tx, tur jurnali, migration tx'leri (§1.5); WAL + `synchronous` ayarı (§1.2) |
| K3 | **İlişkisel SQL:** JOIN, FK cascade, cursor log | `bots/sessions/messages/events` ilişkileri, `events_since(event_id)` (§1.7) |
| K4 | **Tam-metin arama:** senkron indeks, `MATCH` + `bm25` sıralama | FTS5 sanal tabloları + trigger'lar, `search_messages/search_memories` (§1.4) |
| K5 | **Tek dosya yedek / denetlenebilirlik:** kullanıcı/ajan CLI ile inceleyebilir, kararlı biçim | `<data-dir>/kumo.db` (§1.8); WAL yedek ihtiyatı ayrıca §6.2 |
| K6 | **Rust binding olgunluğu:** derleme sürtünmesiz (tercihen C++ toolchain'siz), async desene uyum | `rusqlite 0.43 bundled`, `Mutex + spawn_blocking` (§1.1) |
| K7 | **Migration maliyeti:** v1–v6 şema + FTS + sorgu desenlerini koruma | `schema.rs` migration zinciri ve kendi kendini onarma mekanizması (§1.3) |
| K8 | **JSON yükü:** `*_json` blob'larının saklanması (SQL içinde sorgu bugün yok, §1.6) | Rust `serde_json` ile parse; SQL JSON gücü bonus sayılır, şart değil |

### 2.2 Kriter sınıflarından aday türetme

| Sınıf | Kriter karşılığı | Bu sınıftan incelenenler |
|---|---|---|
| **A. Gömülü SQL motorları** | K1+K2+K3+K4'ün hepsini tek motorda verme vaadi | SQLite, libSQL (fork), Turso (yeniden yazım), DuckDB (gömülü ama OLAP), **SQLCipher (keşif: aynı motorun şifreli varyantı, §3.11)** |
| **B. Gömülü KV depoları** | K1+K2; K3/K4 yok → ikincil indeksleri uygulama yazar | RocksDB, sled, Redb, LMDB/heed, **Fjall (keşif: saf-Rust LSM, §3.10)** |
| **C. Gömülü doküman/graf veritabanları** | K1; K3'ün yerine kendi sorgu modeli | SurrealDB, **CozoDB (keşif: Datalog + graf + HNSW, §3.9)** |
| **D. İstemci-sunucu RDBMS'ler** | K2+K3'ün tavanı; K1'i bilerek feda eder | PostgreSQL, MySQL/MariaDB, **rqlite (keşif: SQLite tabanlı dağıtık/HTTP sunucusu, §3.12)** |
| **E. Tek-amaçlı motorlar ve "SQLite + katman" hibritleri** | K4/K5/analitik/vektör eksenlerinden biri; tek başına DB adayı sayılmaz | Arama: tantivy (kütüphane), Meilisearch (sunucu, bu düzeltmeyle birincil kaynaktan doğrulandı, §3.14); vektör: sqlite-vec, pgvector, libSQL native; analitik: DuckDB yan kanal; yedek/replikasyon: **Litestream (keşif, §3.13)** |

Sınıf E'deki hiçbir öğe tek başına DB adayı olarak puanlanmadı; "SQLite + katman" hibriti olarak sınıflandı. Aynı şekilde **sqlx** bir motor değil bağlamadır (§3.2) ve **SQLCipher** motor değişimi değil varyanttır (§3.11).

### 2.3 Keşif sonuçları (özet; detay §3.9–§3.14)

| Yeni aday/katman | Sınıf | Neden kriterlere girdi | Başlık hükmü |
|---|---|---|---|
| **CozoDB** | C | Gömülü, ilişkisel, MVCC, HNSW vektör + FTS (v0.7) iddiası | Datalog sorgu modeli + pre-1.0 kararsızlığı bugünkü SQL yüküne uymaz (§3.9) |
| **Fjall** | B | Saf Rust LSM KV; RocksDB'nin C++'sız muadili adayı | KV: K3/K4 yok; tek süreç kısıtı da var (§3.10) |
| **SQLCipher** | A (varyant) | rusqlite `bundled-sqlcipher` yolu; şifreleme kriteri | Aynı motor; kazanç şifreleme, kayıp CLI denetlenebilirliği (§3.11) |
| **rqlite** | D | SQLite semantiğini koruyup dağıtık HA sunan tek-binary yol | Çok-düğümlü senaryoda anlamlı; bugünkü tek-süreç profiline sunucu maliyeti (§3.12) |
| **Litestream** | E (katman) | K5'in WAL'lı hâlini çözen hazır yol: WAL değişikliklerini artımlı replike eder | Motor değil, yan süreç; §6.2'deki yedek bulgusuna doğrudan cevap (§3.13) |
| Meilisearch (yeniden doğrulama) | E (katman) | Eski metinde "doğrulanmadı" notu vardı | Artık birincil kaynaklı: kendi kendine barındırılan arama sunucusu motoru; ikinci süreç (§3.14) |

---

Bu araştırma şu yedi boyutu ve göç maliyetini kullanır:

1. **Gömülülük/dağıtım** — tek binary'ye gömme, ayrı süreç/sunucu gerekip gerekmediği, kurulum ağırlığı, yedekleme kolaylığı.
2. **Dayanıklılık** — transaction/ACID garantileri, WAL/crash güvenliği, bozulma (corruption) riski.
3. **Eşzamanlılık** — tek yazıcı kısıtının KumoBot desenine (tek daemon süreci, çok oturum) uyumu; çok süreçli senaryoda davranışı.
4. **Sorgu gücü** — SQL, JOIN, FTS5 ve alternatifleri (tantivy/meilisearch, sqlite-vec), JSON desteği.
5. **Rust bağlamı olgunluğu** — binding kalitesi, async uyumu, bakım durumu.
6. **Denetlenebilirlik** — kullanıcı/ajan dosyayı `sqlite3` CLI vb. ile inceleyebilir mi; dosya biçimi kararlılığı.
7. **Göç maliyeti** (ayrıca §7) — mevcut şema + FTS5 + sorgular + transaction desenlerini taşıma kalemleri.

---

## 3. Adaylar

### 3.1 SQLite (referans)

SQLite'ın kendi çerçevesi net: ayrı sunucu süreci yok, veritabanı dosyasını doğrudan süreç okur/yazar; kurulum ve yönetim yükü sıfır ([SQLite Is Serverless](https://sqlite.org/serverless.html)). `whentouse` sayfası SQLite'ı açıkça "istemci/sunucu motorlarıyla doğrudan kıyaslanamaz, farklı sorunu çözer" diye konumlar ve seçim listesinde "veri ayrı makinede mi? → istemci/sunucu; çok eşzamanlı yazıcı mı? → istemci/sunucu; terabaytlar mı? → istemci/sunucu; **aksi hâlde → SQLite**" der ([Appropriate Uses For SQLite](https://sqlite.org/whentouse.html)). KumoBot bu listenin "aksi hâlde" koluna giriyor: veri uygulama ile aynı makinede, tek daemon süreci yazıyor, boyut tek dosyalık ölçekte tasarımlanmış.

- **Dayanıklılık:** Atomik commit, güç kaybında bile bütünlüğü korur; yarıda kalan transaction otomatik geri alınır ([Atomic Commit](https://sqlite.org/atomiccommit.html)). WAL okuyucuyu yazıcıyı bloklamaz, tek yazıcı vardır (§2.2) ve her süreç aynı makinede olmak zorundadır ([WAL dokümantasyonu](https://sqlite.org/wal.html)).
- **Boyut sınırları:** Varsayılan sayfa boyutunda ~17,5 TB tavan ilan ediliyor — KumoBot ölçeğinin kat kat üstü; pratik sınır dosya sistemi ([Limits](https://sqlite.org/limits.html)). *(Satıcı beyanı; bu makinede ölçülmedi.)*
- ⚠️ **İki dürüst uyarı:**
  1. **WAL-reset bug'ı:** 3.7.0–3.51.2 arası sürümlerde, iki+ bağlantı aynı anda yazarken/checkpoint yaparken nadir bir veri yarışı bozulmaya yol açabiliyordu; 3.51.3'te düzeltildi ([WAL dokümantasyonu §11](https://sqlite.org/wal.html), [How To Corrupt §8.1](https://sqlite.org/howtocorrupt.html)). KumoBot'ta iki bağımsız koruma var: (a) gömülü sürüm 3.54.1 (düzeltmenin üstünde), (b) tek `Mutex`'li bağlantı — desen zaten tek bağlantı.
  2. **`synchronous=NORMAL`:** Bkz. §1.2. Güç kaybında son transaction'lar kaybolabilir (veri bozulması değil, dayanıklılık kaybı) ([WAL §2.3](https://sqlite.org/wal.html)).
- **Yedekleme — "tek dosya" iddiasının düzeltmesi:** WAL aktifken yalnızca `kumo.db`'yi kopyalamak güvenli değildir: `-wal` dosyası committed transaction'ları tutar; dosyalar ayrılırsa veri kaybı/bozulma olabilir ([WAL §4](https://sqlite.org/wal.html), [How To Corrupt §1.2–1.4](https://sqlite.org/howtocorrupt.html)). Güvenli yollar: `VACUUM INTO`, backup API veya `sqlite3_rsync`, ya da işlemsiz anda üç dosyayı (`.db`, `-wal`, `-shm`) birlikte kopyalamak ([How To Corrupt §1.2](https://sqlite.org/howtocorrupt.html)).
- **Denetlenebilirlik:** Dosya biçimi 3.0.0'dan (2004) beri tanımlı ve kararlı ([Database File Format](https://sqlite.org/fileformat2.html)); `sqlite3` CLI ile `.schema`, `PRAGMA integrity_check` her zaman açık. Ajan/kullanıcı dosyayı doğrudan inceleyebilir.

### 3.2 sqlx — motor aynı, geçiş sayılmaz

sqlx bir veritabanı motoru değil, SQLite dahil çok motora bağlanan async Rust istemcisidir; SQLite sürücüsü `libsqlite3-sys` üzerinden yine C SQLite kütüphanesini kullanır ([sqlx README](https://github.com/launchbadge/sqlx/blob/main/README.md)). Dolayısıyla sqlx'e geçiş **motor değişimi değildir**; şema, FTS5, WAL, dosya biçimi aynen kalır. Kazancı async/pool/derleme-zamanı sorgu denetimi olurdu, kaybı: ADR 0004 sqlx'i "offline derleme makro yükü" nedeniyle reddetmişti ([ADR 0004 §Alternatifler](../decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md)) ve mevcut `Mutex + spawn_blocking` deseni yerine pool/async desen kurmak gerekir. Bu araştırmada sqlx bir aday motor olarak puanlanmadı; yalnızca not düşüldü.

### 3.3 PostgreSQL

- **Dağıtım:** "Süreç başına kullanıcı" istemci/sunucu modeli: postmaster supervisor'ı bağlantı başına backend süreci açar ([How Connections Are Established](https://www.postgresql.org/docs/current/connect-estab.html)). Yani KumoBot'a ikinci bir süreç (ve Docker'da ikinci servis, systemd'de ikinci unit) demek. ADR/dağıtım sadeliği açısından en büyük maliyet kalemi budur.
- **Eşzamanlılık:** MVCC ile okuma yazmayı bloklamaz, yazma da okumayı bloklamaz; çok kullanıcılı eşzamanlılıkta referans çözümdür ([Concurrency Control §13.1](https://www.postgresql.org/docs/current/mvcc-intro.html)).
- **Sorgu gücü:** Tam metin arama çekirdekte: `tsvector`/`tsquery`, GIN indeksi, `ts_rank` sıralaması, otomatik güncelleme trigger'ları ([Full Text Search](https://www.postgresql.org/docs/current/textsearch.html)). FTS5'teki `MATCH + bm25` deseninin karşılığı var ama sözdizimi ve trigger tasarımı yeniden yazılır. JSONB + GIN ile SQL içinde JSON sorgulama, SQLite'taki `*_json TEXT` deseninden güçlüdür.
- **Vektör:** Çekirdekte değil; **pgvector** uzantısı gerekir. pgvector, kesin ve yaklaşık (HNSW/IVFFlat) arama, çok uzaklık ölçüsü ve hibrit (FTS + vektör) aramayı desteklediğini söyler ([pgvector README](https://github.com/pgvector/pgvector/blob/master/README.md)). *(Satıcı beyanları; ölçülmedi.)*
- **Rust:** sqlx postgres sürücüsü saf Rust'tır (sıfır `unsafe`) ([sqlx README](https://github.com/launchbadge/sqlx/blob/main/README.md)).
- **Denetlenebilirlik:** `psql` ile sorgulanır ama veri dizini insan-okunur taşınabilir tek dosya değildir; yedek `pg_dump` mantıksal veya fiziksel klondur.

### 3.4 MySQL / MariaDB

- **Dağıtım:** PostgreSQL gibi ayrı sunucu süreci gerektirir; MariaDB mimari dokümantasyonu sunucu + depolama motorları (örn. InnoDB) katmanını anlatır ([MariaDB Architecture](https://mariadb.com/docs/server/architecture)). SQLite'ın kendi kıyas sayfası MySQL'i de istemci/sunucu ailesinde sayar ([whentouse](https://sqlite.org/whentouse.html)).
- **Sorgu gücü:** InnoDB transaction'ları ve FULLTEXT indeksleri vardır; ancak KumoBot'un ihtiyaçları PostgreSQL'deki JSONB/pgvector olgunluğunun MariaDB karşılığını gerektirmez; bu araştırmada MariaDB'nin tam-metın/vektör durumu birincil kaynaktan ayrıca doğrulanmadı **(doğrulanmadı)**.
- PostgreSQL'e karşı belirgin bir KumoBot avantajı yok; "sunucuya geçilecekse" kolunda zayıf aday.

### 3.5 Turso ve libSQL — iki farklı proje, karıştırma

Turso tarafında 2026 itibarıyla **iki ayrı şey** var, birincil kaynaklar bunu açıkça ayırıyor:

**(a) libSQL (fork).** SQLite'ın açık katkılı fork'u; aynı dosya biçimi ve API, tam geriye uyum vaat eder; gömülü replika ve uzak erişim ekler ([libSQL README](https://github.com/tursodatabase/libsql/blob/main/README.md)). Kendi README'si dürüstçe söyler: libSQL, SQLite'ın **tek yazıcı modelini miras alır** ([libSQL README](https://github.com/tursodatabase/libsql/blob/main/README.md)). Yerleşik vektör tipi ve DiskANN indeksi (`libsql_vector_idx`, `vector_top_k`) sunar ([AI & Embeddings](https://docs.turso.tech/features/ai-and-embeddings)). Rust sürücüsünde yerel `core` özellikleri C derleyicisi ister; yalnızca `remote` özelliği derleyicisizdir ([Rust Reference](https://docs.turso.tech/sdk/rust/reference)).

**(b) Turso Database (yeniden yazım).** Rust'ta sıfırdan, SQLite uyumlu (SQL lehçesi, dosya biçimi, C API) ama 1.0'a henüz ulaşmamış bir motor: README FAQ'ı "üretimde kullanılıyor ama 1.0 değiliz; bağımsız yedekleyin" der ve uyumluluğun %100 olmadığını söyler ([Turso README FAQ](https://github.com/tursodatabase/turso/blob/main/README.md)). MVCC ile eşzamanlı yazmayı (`BEGIN CONCURRENT`) vaat eder; çakışmada transaction geri alınıp tekrar denenmelidir ([Concurrent Writes](https://docs.turso.tech/tursodb/concurrent-writes)). Performans rakamları satıcı beyanıdır **(ölçülmedi)**.

- ⚠️ **FTS5 kırılması (göç için yük taşıyan bulgu):** Turso yeniden yazımı FTS3/4/5'i **desteklemez** (`❌ No`); yerine tantivy tabanlı kendi sözdizimini (`CREATE INDEX ... USING fts`, `fts_match()`, `fts_score()`) sunar ([Turso COMPAT.md](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)). Deneysel özellik olarak listelenir ([Turso README](https://github.com/tursodatabase/turso/blob/main/README.md)). KumoBot'un trigger + `MATCH` + `bm25()` deseni birebir taşınamaz; arama katmanı yeniden tasarlanır.
- **Olgunluk notu:** Turso dokümantasyonu libSQL ve Turso'yu tabloda ikisini de "production-ready" işaretlerken libSQL README'si Turso'yu "beta" der ([libSQL docs](https://docs.turso.tech/libsql), [libSQL README](https://github.com/tursodatabase/libsql/blob/main/README.md)). Bu çelişki nedeniyle olgunluk, satıcı beyanı olarak değil **belirsiz** olarak kaydedildi.

### 3.6 DuckDB — OLAP, OLTP değil

- Kendi ana sayfası DuckDB'yi "analitik SQL veritabanı" ve "SQL OLAP veritabanı yönetim sistemi" diye niteler ([DuckDB ana sayfa](https://duckdb.org/)).
- **Eşzamanlılık:** Süreç-içi modda tek süreç hem okur hem yazar; çok süreçli yazma yerel biçimde yok — çok süreç için Quack istemci/sunucu protokolü ya da PostgreSQL kataloglu DuckLake gerekir ([Concurrency](https://duckdb.org/docs/2.0/connect/concurrency.html)). Süreç içinde bile aynı satırı güncelleyen iki transaction'dan ikincisi optimistic concurrency ile çakışma hatası alır ([Concurrency](https://duckdb.org/docs/2.0/connect/concurrency.html)). KumoBot'un `append_assistant_tool_turn` gibi "aynı oturuma ardışık yazma" deseni tek süreçte çalışır ama hata-yeniden-deneme tasarımını ister.
- **Sorgu gücü:** OLAP tarafında güçlü (vektörleştirilmiş yürütme, Parquet/CSV/JSON okuma). Tam metin: resmi `fts` uzantısı `PRAGMA create_fts_index` + `match_bm25()` sunar ve "SQLite'ın FTS5'ine benzer" der; indeks `incremental=1` olmadan otomatik güncellenmez ([Full-Text Search Extension](https://duckdb.org/docs/2.0/core_extensions/full_text_search.html)). Yani FTS var ama deseni farklı.
- **Rust:** `duckdb-rs`, rusqlite'a modellenmiş ergonomik sarmalayıcı; `bundled` ile kaynaktan derlenir ([DuckDB Rust Client](https://duckdb.org/docs/2.0/clients/rust/overview.html)). API benzerliği göçü ucuzlatır ama motor OLTP'ye uygun değildir — sonuç: **yerine değil yanına** (analitik yan kanal) adayı.
- **Denetlenebilirlik:** DuckDB CLI var; ama dosya biçimi SQLite değildir, SQLite araçları DuckDB dosyasını doğrudan okuyamaz (DuckDB'nin `sqlite` uzantısı ters yönde okuyabilir — ikinci sınıf bir köprü).

### 3.7 Gömülü KV motorları: RocksDB, sled, Redb, LMDB (heed)

Ortak gerçek: KV motorları **tablo/JOIN/index kavramını vermez**; KumoBot'un ilişkisel yükünün (sessions↔messages↔bots, FTS, cursor log) tamamı uygulama kodunda ikincil indeks bakımı olarak yeniden yazılır. Ayrıca KV'lerin hiçbiri FTS5 eşdeğeri vermez — arama ya elde ya yan katmanla gelir.

- **RocksDB:** LSM tabanlı, çok terabayt ölçeğine uygun, kalıcı KV kütüphanesi ve KV sunucusunun çekirdeği ([RocksDB README](https://github.com/facebook/rocksdb/blob/main/README.md)). Rust bağlaması statik bağlanır ve C++ derlemesi ister; sıkıştırma özellikleri feature ile seçilir ([rust-rocksdb README](https://github.com/rust-rocksdb/rust-rocksdb/blob/master/README.md)). KumoBot ölçeğinde bu ağırlık ve işletim karmaşıklığı (compaction ayarları, dizin biçimi) kazançsız yük olur. Denetlenebilirlik zayıf: SST dosyaları genel araçlarla okunamaz.
- **sled:** Saf Rust gömülü KV; ACID transaction ve karşılaştır-değiştir sunar, 500 ms'de bir otomatik fsync yapar ([sled README](https://github.com/spacejam/sled/blob/main/README.md)). Ama README'nin kendi "known issues" bölümü dürüsttür: **"güvenilirlik birincil kısıtınızsa SQLite kullanın; sled beta'dır"**, disk biçimi 1.0 öncesi değişecektir, çok süreçli yükte LMDB önerilir ([sled README](https://github.com/spacejam/sled/blob/main/README.md)). Bu, sled'ın KumoBot için elenmesi için kendi beyanıdır.
- **Redb:** Saf Rust, ACID, MVCC'li okuyucu/yazıcı, tek dosya, çok süreçli erişim iddiası, kararlı dosya biçimi sözü ([redb README](https://github.com/cberner/redb/blob/master/README.md)). Benchmark tablosu repo'da var ama **(ölçülmedi)** — ayrıca karşılaştırma sled/RocksDB/SQLite'a karşı satıcının kendi koşturduğu bir tablodur. Redb bu grubun KumoBot'a en yakın duranıdır (saf Rust, tek dosya, kararlı biçim) ama yine de JOIN/FTS/SQL yoktur; `plugin_kv`'ye uyarken `messages/sessions/FTS` yüküne uymaz.
- **LMDB (heed):** Bellek eşlemeli B-tree; tüm veritabanı tek mmap, sayfa değişimi copy-on-write, tek aktif yazma transaction'ı, okuyucular kilitsiz, tam ACID ([LMDB dokümantasyonu](http://www.lmdb.tech/doc/)). heed, LMDB'nin minimum overhead'li tipli Rust sarmalayıcısıdır ([heed README](https://github.com/meilisearch/heed/blob/main/README.md)). Dezavantajlar: aynı süreçte iki kez açmak kilidi bozar, uzun okuma transaction'ları sayfa yeniden kullanımını kilitler, uzak dosya sisteminde kullanmayın uyarısı vardır ([LMDB dokümantasyonu, Caveats](http://www.lmdb.tech/doc/)). KV olduğu için ilişkisel yükte yine aynı eleme geçerlidir.

### 3.8 SurrealDB

- **Gömülülük:** Tek Rust binary; gömülü (süreç içi), sunucu veya dağıtılmış küme olarak çalışabilir ([SurrealDB README](https://github.com/surrealdb/surrealdb/blob/main/README.md)). Rust gömmesinde 4.x ile SurrealKV disk motoru C++ gerektirmez ([Embedding — Rust](https://surrealdb.com/docs/reference/rust/embedding)).
- **Sorgu gücü:** Çok modelli: relational, doküman, graf, zaman serisi, coğrafi; yerel tam-metin, vektör ve hibrit arama vaatleri README'de var ([SurrealDB README](https://github.com/surrealdb/surrealdb/blob/main/README.md)). JOIN'siz kayıt bağlantılarıyla graf gezintisi öne çıkar — KumoBot'un ilişkisel sorguları bu modele değil SurrealQL'e yeniden yazılır.
- **Eşzamanlılık sınırı:** Gömülü modda tek süreç veri deposunu açabilir; ikinci süreç aynı yolu (LOCK) kilitli bulur, paylaşım için sunucu modu gerekir ([Embedding — Rust](https://surrealdb.com/docs/reference/rust/embedding)) — SQLite WAL'ın çok süreçli okumasından geride.
- **Lisans notu:** Çekirdek repo BSL 1.1 lisanslıdır ([SurrealDB README](https://github.com/surrealdb/surrealdb/blob/main/README.md)) — projenin MIT tabanlı lisans diliyle uyumu ayrıca gözden geçirilmeli.
- KumoBot'un dümdüz ilişkisel + FTS yükü için çok model gücü kullanılmayan karmaşıklıktır.

### 3.9 CozoDB (keşif — sınıf C: gömülü doküman/graf)

- **Kimliği:** Datalog ile sorgulanan, gömülebilir genel amaçlı **ilişkisel** veritabanı; MVCC transaction'lar, zaman-yolculuğu (time-travel) ilişkileri; depolama katmanı takılabilir (bellek-içi, SQLite, RocksDB, sled, TiKV) ([CozoDB README](https://github.com/cozodb/cozo/blob/main/README.md)). v0.6'da HNSW vektör indeksleri, v0.7'de MinHash-LSH, tam-metin arama ve JSON değer desteği geldiği ilan ediliyor ([CozoDB README](https://github.com/cozodb/cozo/blob/main/README.md)). Performans rakamları (QPS vb.) satıcı beyanıdır **(ölçülmedi)**.
- **KumoBot'a uyum:** Gömülülük (K1) ve transaction (K2) karşılanır; ancak sorgu dili SQL değil **Datalog**'dur (`?[x] := *messages{...}`). K3'teki bütün SQL sorguları (JOIN, `bm25` FTS deseni, `ON CONFLICT` upsert, cursor log) yeniden yazılır. FTS, FTS5 trigger/MATCH deseninin karşılığı değildir.
- ⚠️ **Kararlılık uyarısı (kendi beyanı):** "1.0 öncesi sürümler sözdizimi/API ve depolama uyumluluğu sözü vermez" ([CozoDB README, Status](https://github.com/cozodb/cozo/blob/main/README.md)). KumoBot'un v1–v6 kendi kendini onaran migration disiplini (§1.3) bu vaatsizlikle çatışır.
- **Denetlenebilirlik:** SQLite depolama backend'i kullanılsa bile satırlar memcomparable ikili biçiminde tutulur; "SQLite backend dosyaları olağan şekilde SQL ile sorgulanamaz" diye README açıkça söyler ([CozoDB README, Architecture](https://github.com/cozodb/cozo/blob/main/README.md)). K5 zayıflar.
- **Rust:** Birincil dil Rust'tır (docs.rs/cozo); SQLCipher-benzeri varyant sorunu yoktur ama C++ gerektiren backend'ler (RocksDB) seçilirse derleme yükü geri gelir.

### 3.10 Fjall (keşif — sınıf B: gömülü KV)

- **Kimliği:** Saf Rust, log-yapılı (LSM) gömülü KV motoru; BTreeMap-benzeri API, keyspace'ler arası atomik transaction seçenekleri (optimistic / single-writer), LZ4 sıkıştırma ([Fjall README](https://github.com/fjall-rs/fjall/blob/main/README.md)).
- **Açık sınırları (kendi beyanı):** "İlişkisel veya geniş-sütun veritabanı değildir; sütun ve sorgu dili kavramı yoktur" ve "bir veritabanı ayrı **süreçlerden** paralel yüklenemez" ([Fjall README](https://github.com/fjall-rs/fjall/blob/main/README.md)). Dayanıklılık varsayılanı OS buffer'larına yazar, diske `persist` ile gider ([Fjall README](https://github.com/fjall-rs/fjall/blob/main/README.md)).
- **KumoBot'a uyum:** RocksDB/sled/Redb ile aynı eleme: K1 kısmen, K3/K4 yok. RocksDB'ye göre kazancı saf-Rust derleme sadeliği; KumoBot yüküne kazancı yok. Denetlenebilirlik: genel okuyucu yok (K5 zayıf).

### 3.11 SQLCipher (keşif — sınıf A varyantı, motor değişimi değil)

- **Kimliği:** SQLite fork'u değil, SQLite üzerine 256-bit AES dosya şifrelemesi ekleyen bağımsız fork; anahtar yoksa düz SQLite gibi davranır, `PRAGMA key` ile açılır ([SQLCipher README](https://github.com/sqlcipher/sqlcipher/blob/master/README.md)). rusqlite bunu `bundled-sqlcipher` feature'ı ile gömer ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)).
- **KumoBot'a uyum:** Şema/FTS5/WAL aynı kalır (göç ≈ feature değişimi + anahtar yönetimi). Kazanç: diskte şifreli `kumo.db`. Bedeller: (a) satıcı "%5–15 overhead" iddiası **(ölçülmedi)**; (b) anahtarsız `sqlite3` CLI ile denetim biter — K6/K5'in denetlenebilirlik yarısı kaybolur; büyük sürüm geçişlerinde varsayılan ayarlar eski dosyayı açmayı engelleyebilir ([SQLCipher README, Compatibility](https://github.com/sqlcipher/sqlcipher/blob/master/README.md)). KumoBot'ta sırlar zaten Vault'ta (§1.7); DB şifreleme ancak "cihaz çalınırsa mesaj geçmişi de sırdır" tehdidi tanımlanırsa anlamlı olur — tetikleyici §8'e not edildi.

### 3.12 rqlite (keşif — sınıf D: SQLite tabanlı dağıtık sunucu)

- **Kimliği:** SQLite üzerine inşa edilmiş, tek-binary, Raft ile replike dağıtık RDBMS; HTTP API ile SQL, tam-metin (FTS5) ve JSON desteği SQLite'tan gelir, sqlite-vec gibi uzantılar yüklenebilir ([rqlite README](https://github.com/rqlite/rqlite/blob/master/README.md)).
- **KumoBot'a uyum:** Bugünkü profil için sunucu süreci + HTTP istemci katmanı demektir (K1 kaybı); kazancı çok-düğümlü HA ve sıcak yedeklerdir ([rqlite README](https://github.com/rqlite/rqlite/blob/master/README.md)). KumoBot'un `Mutex + spawn_blocking` yerel erişim deseni (§1.1) HTTP çağrılarına dönüşür; çok-statement atomik istekler API'de vardır ([rqlite README](https://github.com/rqlite/rqlite/blob/master/README.md)).
- **Senaryo yeri:** §5.2'deki çok kullanıcılı/çok makine hükmünde PostgreSQL'e alternatif "SQLite kalmak isteyen sunucu" yolu olarak not edildi; ana kazananı değiştirmedi (aşağı).

### 3.13 Litestream (keşif — sınıf E katmanı: yedek/replikasyon, motor değil)

- **Kimliği:** Bağımsız disaster-recovery aracı: SQLite WAL'ındaki değişiklikleri arka planda izleyip artımlı olarak yerel/uzak depolamaya replike eder ([Litestream README](https://github.com/benbjohnson/litestream/blob/main/README.md)). Durum rozeti `beta`'dır ([Litestream README](https://github.com/benbjohnson/litestream/blob/main/README.md)).
- **KumoBot'a uyum:** Motoru değiştirmez; §6.2'deki "WAL varken tek dosya kopyası güvenli değil" bulgusuna hazır cevaptır. Bedelleri: ikinci süreç (sidecar), kaynak DB'ye `_litestream_lock` tablosu ekler ve şemayı değiştirir; DB artık bayt-bayt aynı değildir ([Litestream README](https://github.com/benbjohnson/litestream/blob/main/README.md)). systemd sertleştirme rehberi sunması KumoBot'un unit desenine uyar ([Litestream README](https://github.com/benbjohnson/litestream/blob/main/README.md)).

### 3.14 Yan katmanlar (motor değil)

- **sqlite-vec:** SQLite uzantısı; `vec0` sanal tablolarında vektör saklama/sorgulama, saf C, bağımlılıksız. README kendisini **pre-v1, kırıcı değişiklikler beklenir** diye işaretler ([sqlite-vec README](https://github.com/asg017/sqlite-vec/blob/main/README.md)). Motor değişmeden vektör ekleme yolu budur — ama ANN indeksi vaadi README'de yok; küçük ölçekte kesin arama desenine uygun, büyürse sınırları ölçülmeli **(ölçülmedi)**.
- **tantivy:** Sunucu değil, Rust kitaplık; Lucene/Elasticsearch'e alternatif arama motoru "kurmak için" kütüphane ([tantivy README](https://github.com/quickwit-oss/tantivy/blob/main/README.md)). KumoBot'ta FTS5'in ötesine geçilecek arama kalitesi (örn. Türkçe morfolojik analiz) gerekirse, motoru değiştirmeden yan indeks olarak kullanılabilir; yazma yoluna indeks senkronizasyonu bilinci gerekir.
- **Meilisearch:** Kendi kendine barındırılabilen (Docker/binary) veya bulut arama **sunucusu**; REST API, typo toleransı, hibrit semantik+tam-metin arama sunar ([Meilisearch README](https://github.com/meilisearch/meilisearch/blob/main/README.md)). Gömülü kütüphane değildir; KumoBot'a ikinci süreç + HTTP istemci demektir. Sharding gibi Enterprise özellikleri ticari lisans ister ([Meilisearch README](https://github.com/meilisearch/meilisearch/blob/main/README.md)). Tantivy'ye karşı farkı hazır sunucu olmasıdır; FTS5'in ötesinde arama kalitesi (typo toleransı vb.) gerekirse "SQLite + Meilisearch" hibriti tantivy'den daha az kodla kurulur ama işletim maliyeti süreç ekler.

---

## 4. Boyut Tablosu (aday × boyut, kazanan/gerekçe)

Hücreler kısaltılmış hükümlerdür; gerekçe metni §3'tedir. `●` güçlü, `◐` orta, `○` zayıf/uygunsuz.

| Aday | 1 Gömülülük | 2 Dayanıklılık | 3 Eşzamanlılık | 4 Sorgu gücü | 5 Rust olgunluğu | 6 Denetlenebilirlik |
|---|---|---|---|---|---|---|
| **SQLite + rusqlite** | ● tek binary, tek dosya | ● atomik commit + WAL+normal ihtiyatı¹ | ◐ tek yazıcı; KumoBot `Mutex` ile zaten tekilleştiriyor | ● SQL+JOIN+FTS5+JSON hazır | ● resmi/olgun `bundled` | ● kararlı biçim (2004–), `sqlite3` CLI |
| **libSQL** | ● fork, aynı gömme; yerel core C ister | ● SQLite mirası | ○ tek yazıcıyı miras alır (kendi beyanı) | ● SQLite + yerleşik vektör | ◐ async istemci; bazı özelliklerde C toolchain | ● aynı dosya biçimi |
| **Turso (yeniden yazım)** | ● süreç içi Rust | ◐ 1.0 değil; yedek uyarısı | ● MVCC eşzamanlı yazma vaadi² | ◐ FTS5 yok, tantivy tabanlı kendi sözdizimi; vektör kesin arama, ANN yol haritasında | ◐ olgunluk beyanları çelişkili (§3.5) | ● SQLite biçimiyle uyum iddiası, COMPAT tablosu |
| **PostgreSQL** | ○ ayrı sunucu süreci + servis/unit | ● MVCC, güçlü ACID disiplini | ● çok kullanıcılı referans | ● FTS çekirdekte + JSONB; vektör pgvector uzantısıyla | ● sqlx saf Rust | ◐ `psql`/dump var; tek dosya taşınabilirliği yok |
| **MySQL/MariaDB** | ○ ayrı sunucu süreci | ● InnoDB ACID | ● eşzamanlı | ◐ FTS var (doğrulanmadı ayrıntısı) | ● olgun | ◐ istemci araçları; taşınabilir tek dosya yok |
| **DuckDB** | ● süreç içi, `bundled` | ◐ analitik odaklı; OLTP deseni değil | ○ tek süreç yazarı; çok süreç Quack/DuckLake ister | ◐ OLAP güçlü; FTS uzantısı var ama deseni farklı | ● `duckdb-rs` rusqlite modelinde | ◐ CLI var; SQLite dosyası doğrudan değil |
| **RocksDB** | ◐ gömülü kütüphane, ağır derleme | ● olgun LSM, WAL | ● çok iş parçacıklı yazma | ○ KV; SQL/JOIN/FTS yok | ◐ C++ derlemesi/link | ○ SST genel araçla okunamaz |
| **sled** | ● saf Rust tek süreç | ○ kendi beyanı: "beta; güvenilirlik için SQLite" | ◐ tek süreç varsayımı | ○ KV | ◐ biçim 1.0 öncesi değişecek (kendi beyanı) | ○ genel araç yok |
| **Redb** | ● saf Rust, tek dosya | ◐ ACID + kararlı biçim sözü | ◐ çok süreç iddiası (README) | ○ KV; SQL/FTS yok | ● bakımlı, kararlı diye beyan | ○ genel okuyucu yok |
| **LMDB (heed)** | ◐ C kütüphane + Rust sarmalayıcı | ● CoW, ACID, kilitsiz okuma | ◐ tek yazıcı; uzun okuma sayfa kilidi | ○ KV | ● uzun ömürlü, tipli sarmalayıcı | ○ mmap biçimi genel araçlarla sınırlı |
| **SurrealDB** | ◐ gömülü veya sunucu; BSL lisans notu | ◐ çok tablolu ACID beyanı | ◐ gömülüde tek süreç depo kilidi | ● çok model + FTS/vektör iddiası (ölçülmedi) | ◐ SDK olgun ama SurrealQL'e geçiş gerekir | ○ tescilli biçim; Studio/sunucu gerekir |
| **CozoDB** *(keşif)* | ◐ gömülü Rust; backend seçimine bağlı | ◐ MVCC tx; pre-1.0 biçim vaatsizliği (kendi beyanı) | ◐ MVCC eşzamanlılık iddiası² | ◐ Datalog (SQL değil); HNSW + FTS v0.6/0.7² | ● birincil dil Rust | ○ SQLite backend bile SQL ile okunamaz (kendi beyanı) |
| **Fjall** *(keşif)* | ● saf Rust gömülü | ◐ tx modları var; varsayılan dayanıklılık OS-buffer | ○ ayrı süreçlerden paralel açma yok (kendi beyanı) | ○ KV; sorgu dili yok (kendi beyanı) | ● saf/güvenli Rust iddiası | ○ genel okuyucu yok |
| **SQLCipher**† *(keşif, varyant)* | ● aynı gömme (rusqlite `bundled-sqlcipher`) | ● SQLite mirası + AES şifreleme | ◐ SQLite ile aynı | ● SQLite aynı (FTS5 dahil) | ● rusqlite yolu hazır | ○ anahtarsız CLI denetimi yok |
| **rqlite** *(keşif)* | ○ ayrı sunucu süreci (tek binary) | ● Raft replikasyon, sıcak yedek | ● çok düğüm HA | ● SQLite SQL + FTS5 + uzantı yükleme | ◐ Go sunucu; Rust tarafı HTTP istemci | ◐ HTTP/CLI var; dosya sunucu içinde |
| **Litestream**† *(keşif, katman)* | ◐ motor değil; yan süreç (beta rozeti) | ● WAL artımlı replikasyon² | — motor değil | — motor değil | — Go aracı | ◐ replika var; kaynak DB'ye `_litestream_lock` ekler |

¹ `synchronous=NORMAL` güç kaybında son commit'leri riske atar (§1.2) — ayar sorunu, motor sorunu değil.
² Satıcı beyanları ve benchmark rakamları **(ölçülmedi)**.
† SQLCipher varyanttır (motor değişimi değil), Litestream katmandır (motor değil); ikisi de "SQLite + …" ailesindendir.

**Boyut kazananları özeti:**

- Gömülülük: SQLite (ve aynı desende libSQL) — bugün `Dockerfile`/`kumod.service`'in tek servis/tek unit sadeliğini koruyan tek aday çifti.
- Dayanıklılık: SQLite bugün yeterli; en yüksek tavan PostgreSQL (sunucu maliyetiyle).
- Eşzamanlılık: Mevcut desene uygunlukta SQLite birebir; genel tavan PostgreSQL.
- Sorgu gücü: KumoBot'un bugünkü yükü için SQLite (SQL+JOIN+FTS5 hazır); güç tavanı PostgreSQL; analitik tavan DuckDB.
- Rust olgunluğu: rusqlite (mevcut) ve sqlx; Turso olgunluğu belirsiz işaretli.
- Denetlenebilirlik: açık ara SQLite — kararlı tek dosya biçimi + CLI.

**Genişletilmiş küme hükmü — ana hüküm değişmedi.** Keşif adaylarının hiçbiri KumoBot profilinde (§2.1: K1 tek süreç + K3 ilişkisel SQL + K4 FTS5 + K6 Rust sadeliği + K7 migration koruması) SQLite'ı geçemedi: CozoDB sorgu dilini (SQL→Datalog) ve biçim kararlılığını kaybettiriyor; Fjall KV sınıfında kalıyor; SQLCipher motoru değiştirmeyip denetlenebilirliği azaltıyor; rqlite sunucu maliyetini geri getiriyor; Litestream motor değil katman (kazancı §6.2 yedeğinde, §8'e işlendi).

> **Dürüstlük notu — isim listesiyle sınırlı kalsaydık neyi kaçırırdık?** Beş somut şeyi: (1) **CozoDB** — gömülü graf/Datalog sınıfının SurrealDB'den farklı, HNSW+FTS'li ikinci üyesi; (2) **Fjall** — C++'sız saf-Rust LSM alternatifi (KV gerekir koşulunda RocksDB sled'den önce denenirdi); (3) **SQLCipher varyantı** — "motor değişmeden şifreleme" seçeneği; (4) **rqlite** — SQLite semantiğini koruyan dağıtık sunucu yolu (§5.2'de PostgreSQL'e ciddi rakip notu); (5) **Litestream** — §6.2'deki WAL yedek bulgusunun hazır çözümü. Ayrıca Meilisearch bu düzeltmeyle "doğrulanmadı" notundan birincil kaynaklı katman hükmüne yükseldi.

---

## 5. Senaryo Hükümleri

### 5.1 "Bugünün KumoBot'u" (tek kullanıcı, tek daemon, PWA aynı origin)

**Kazanan: SQLite (rusqlite `bundled`).** Gerekçe: tek yazıcı kısıtı `Arc<Mutex<Connection>>` ile zaten süreç içinde uygulanıyor (§1.1); FTS5 + trigger deseni çalışıyor (§1.4); transaction değişmezleri (`append_assistant_tool_turn`) testlerle korunuyor (§1.5); dağıtım tek binary/tek volume/tek unit (§1.8). SQLite'ın kendi seçim listesi de bu profili "aksi hâlde → SQLite" diye işaretler ([whentouse](https://sqlite.org/whentouse.html)). Hiçbir aday bu profilde net kazanç sunmuyor; hepsi ya sunucu süreci (PostgreSQL/MariaDB), ya FTS deseni kırılması (Turso), ya OLTP uygunsuzluğu (DuckDB), ya ilişkisel yükü elle yazma (KV ailesi) getiriyor.

### 5.2 "Çok kullanıcılı sunucu" (çok kişi/istemci, merkezi)

**Kazanan: PostgreSQL.** Gerekçe: MVCC ile okuma yazmayı bloklamaz ([§13.1](https://www.postgresql.org/docs/current/mvcc-intro.html)); süreç başına kullanıcı modeli merkezi sunucuya doğal uyar ([connect-estab](https://www.postgresql.org/docs/current/connect-estab.html)); FTS ve JSONB çekirdekte, vektör pgvector ile eklenir ([pgvector](https://github.com/pgvector/pgvector/blob/master/README.md)). SQLite'ın kendi dokümanı da "aynı veritabanına ağ üzerinden çok istemci doğrudan erişiyorsa istemci/sunucu kullanın" der ([whentouse §2](https://sqlite.org/whentouse.html)). libSQL/MariaDB bu senaryoda ikinci sıra olurdu (libSQL tek yazıcı mirası nedeniyle geri düşer). **Keşif notu:** "SQLite semantiğinde kalmak" şartı eklenirse **rqlite** ciddi rakiptir — Raft replikasyonlu tek binary, FTS5 ve uzantı yükleme destekler ([rqlite README](https://github.com/rqlite/rqlite/blob/master/README.md)) — ama yerel `Mutex` erişim deseni HTTP istemcisine döner ve kazananı değiştirmez; kazanan ancak çok yazıcılı eşzamanlılık baskınsa PostgreSQL kalır.

### 5.3 "Analitik/ağır sorgu" (raporlama, büyük taramalar, Parquet/CSV)

**Kazanan: DuckDB — ama ana motor olarak değil, yan kanal olarak.** Gerekçe: DuckDB kendini OLAP diye tanımlar ([ana sayfa](https://duckdb.org/)), çok süreçli yerel yazmayı Quack/DuckLake'e havale eder ([Concurrency](https://duckdb.org/docs/2.0/connect/concurrency.html)). Doğru desen: SQLite OLTP olarak kalır, telemetri/analitik sorguları periyodik döküm (CSV/Parquet/`VACUUM INTO` çıktısı) üzerinden DuckDB'de koşulur. DuckDB'yi ana OLTP yapmak, tek yazarı ve optimistic-conflict deseni nedeniyle tur yazma yolunu riske atar.

### 5.4 "Vektör arama ihtiyacı" (embedding'li hafıza/semantik geri çağırma)

**Kazanan senaryo alt-ölçeğe göre katmanlı:**

- Küçük/yerel ve kesin arama yeterliyse: **SQLite + sqlite-vec** — motor değişmez, `vec0` sanal tablosu eklenir; ancak proje pre-v1'dir, kırıcı değişiklik uyarısı vardır ([sqlite-vec README](https://github.com/asg017/sqlite-vec/blob/main/README.md)). Yük ölçülmedi.
- ANN indeksi (DiskANN) ve SQLite uyumu birlikte istenirse: **libSQL yerleşik vektör** — aynı dosya biçimi, `libsql_vector_idx` + `vector_top_k` deseni ([AI & Embeddings](https://docs.turso.tech/features/ai-and-embeddings)). Tek yazıcı mirası sürer.
- Zaten sunucu modundayken: **PostgreSQL + pgvector** — HNSW/IVFFlat, hibrit FTS+vektör ([pgvector README](https://github.com/pgvector/pgvector/blob/master/README.md)).
- Turso yeniden yazımı vektörde kesin arama sunup ANN indeksini yol haritasına koyar ([Turso README](https://github.com/tursodatabase/turso/blob/main/README.md)) — bu senaryoda ilk seçim değil, izleme adayı.

KumoBot'ta bugün embedding'li bir vektör yolu yok (kod taramasında yalnızca provider model adı eşleşmeleri bulundu); bu senaryo gelecek koşuludur.

---

## 6. Yük Taşıyan Bulgular (dürüstlük notları)

1. **`synchronous=NORMAL` dayanıklılık tercihi:** Güç kaybında son commit'ler geri alınabilir ([WAL §2.3](https://sqlite.org/wal.html)). `turn_journal`'ın kurtarıcı rolü bu pencereye tabidir. Motor değişimi gerekmez; `FULL` kararı hız/dayanıklılık takasıdır (maliyet ölçülmedi).
2. **Yedek "tek dosya" değildir (WAL varken):** `kumo.db` tek başına kopyalanırsa `-wal` içindeki committed transaction'lar kaybolur/bozulma riski doğar ([WAL §4](https://sqlite.org/wal.html), [How To Corrupt §1.2](https://sqlite.org/howtocorrupt.html)). Doğru yedek: `VACUUM INTO` / backup API / `sqlite3_rsync` veya üç dosyalık tutarlı kopya.
3. **WAL-reset bug'ı KumoBot deseninde yok:** Bug, iki+ bağlantının aynı anda yazma/checkpoint yapmasını ister ([WAL §11](https://sqlite.org/wal.html)); KumoBot tek `Mutex`'li bağlantı kullanır ve gömülü SQLite 3.54.1 düzeltmenin üstündedir ([rusqlite README](https://github.com/rusqlite/rusqlite/blob/master/README.md)).
4. **Turso olgunluk beyanları çelişkili:** Dokümantasyon tablosu "production-ready", libSQL README'si "beta" der (§3.5). Bu araştırma ikisini de ölçülmüş olgunluk saymaz.
5. **sled kendi kendini eler:** "Güvenilirlik birincil kısıtınızsa SQLite kullanın; sled beta'dır" ve disk biçimi değişecek beyanı ([sled README](https://github.com/spacejam/sled/blob/main/README.md)).

---

## 7. Göç Maliyeti Kalemleri (ölçülmedi)

Ölçek referansı (yerel ölçüm): `store/mod.rs` 4.271 satır, `schema.rs` 651 satır, ~100 store fonksiyonu, 14 tablo + 2 FTS5 sanal tablosu, v1–v6 migration zinciri, kritik transaction desenleri (§1.5). Aşağıdaki aralıklar bu büyüklükten türetilmiş **kestirimlerdir; ölçülmedi, prototip yapılmadı.**

| Hedef | Ana kalemler | Kestirim (ölçülmedi) |
|---|---|---|
| sqlx (aynı motor) | Binding katmanı değişimi, `call/spawn_blocking` deseninin pool/async'e çevrimi, ADR 0004'ün makro-erişim itirazının çözümü | 2–4 hafta |
| libSQL fork | Async istemci API'sine uyarlama, C toolchain gereksinimi (yerel `core`), FTS5/vector desen doğrulaması | 1–3 hafta |
| Turso yeniden yazım | Async API uyarlaması + **FTS5'ten tantivy sözdizimine arama yeniden tasarımı** + COMPAT boşlukları regresyon testi | 4–8 hafta |
| DuckDB | `duckdb-rs` (rusqlite-benzeri API) + SQL lehçe farkları + FTS uzantısı `incremental` deseni + OLTP risk onayı | 4–8 hafta |
| KV (Redb/LMDB/RocksDB) | JOIN/indeksler/FTS/cursor log'un ikincil indeks bakımı olarak elde yazımı; sorgu desenlerinin yeniden tasarımı | 6–12 hafta |
| PostgreSQL | Yeni sunucu süreci + Docker/servis + sqlx + tsvector trigger'ları + tip/migration eşlemesi + kalıcı işletim yükü | 6–10 hafta (+ kalıcı ops) |
| SurrealDB | SurrealQL'e sorgu yeniden yazımı, veri modeli eşlemesi, lisans gözden geçirmesi | 8–14 hafta |
| CozoDB *(keşif)* | SQL→Datalog sorgu yeniden yazımı, FTS desen değişimi, pre-1.0 uyumluluk riski | 8–14 hafta |
| Fjall *(keşif)* | KV ailesiyle aynı: JOIN/FTS/cursor ikincil indeksleri elle | 6–12 hafta |
| SQLCipher *(keşif)* | rusqlite feature değişimi + anahtar yönetimi; şema aynı | 2–5 gün |
| rqlite *(keşif)* | Yerel erişim→HTTP istemci, sunucu/cluster işletimi | 4–8 hafta (+ ops) |
| Litestream *(keşif, katman)* | Yan süreç kurulumu; motor değişimi yok | 1–3 gün |

Hiçbir kalemde "sıfır riskli lift-and-shift" yoktur: en ucuz görünen libSQL bile FTS5 trigger desenini ve transaction değişmezlerini yeniden doğrulamayı ister.

---

## 8. Öneri ve Fikri Değiştirecek Tetikleyiciler

### Öneri

**SQLite'ta kal.** Başlıca üç eylem motor değişikliği değil, mevcut motorun dürüst işletimidir:

1. `synchronous` kararını gözden geçirin: tur jurnali dayanıklılığı isteniyorsa `FULL`'a geçişi hız ölçümüyle birlikte değerlendirin (ölçülmedi).
2. Yedeği WAL-güvenli yapın: `VACUUM INTO` veya backup API tabanlı tek dosyalık tutarlı yedek rutini (§6.2). Sürekli artımlı replika istenirse keşif adayı **Litestream** yan süreç+kütüphane olarak denenebilir (beta rozeti ve `_litestream_lock` şema etkisi notuyla, §3.13) — motor değişimi değildir, hükmü değiştirmez.
3. Vektör ihtiyacı doğarsa önce **sqlite-vec** ile aynı motor içinde deneyin; ANN gerekirse libSQL'i o günün koşullarıyla yeniden puanlayın (§5.4).

### Tetikleyiciler (ölçülebilir eşikler)

Aşağıdakilerden biri kalıcı ve tekrarlanabilir biçimde görülürse bu araştırmayı yeniden açın:

| Tetikleyici | Ölçüm | Eşik önerisi |
|---|---|---|
| Yazma kilitlenmesi | `Db::call` kuyruk süresi / `SQLITE_BUSY` sayısı (bugün ölçüm yok; önce sayaç eklenmeli) | 5 sn `busy_timeout`'u aşan hatalar haftada birden çok, veya yazma kuyruğu p95 > 250 ms (ölçülmeli) |
| Veri boyutu | `kumo.db` + `-wal` boyutu, `messages` satır sayısı, FTS arama p95 gecikmesi | Dosya > 10 GB veya FTS araması p95 > 200 ms (ölçülmeli) |
| Eşzamanlı süreçler | Aynı `kumo.db`'yi açan yazıcı süreç sayısı | Daimi 2. yazıcı süreç ihtiyacı > 1 hafta |
| Çok kullanıcılı sunucu | Eşzamanlı kimlikli kullanıcı / çok makine dağıtımı | Tek kullanıcı varsayımının ürün kararı olarak kalkması |
| Analitik yük | Telemetri üzerinde koşulan ağır sorguların süresi | OLTP yolundan ayrıştırılmış DuckDB yan kanalının gerekli hâle gelmesi (§5.3) |
| Vektör arama | Embedding'li kayıt sayısı, sorgu gecikmesi/geri dönüş kalitesi | Kesin aramanın yetmediği ölçek + ANN indeksi ihtiyacı (§5.4) |
| Arama kalitesi | FTS5 geri çağırma üzerinde kullanıcı geri bildirimi | Tokenizer/morfoloji yetersizliğinin ölçülebilir kanıtı (tantivy yan katman adayı) |

---

## 9. Kaynaklar (birincil)

**SQLite (resmi dokümantasyon):**
- https://sqlite.org/whentouse.html — uygun kullanım / seçim listesi
- https://sqlite.org/serverless.html — sunucusuz model
- https://sqlite.org/wal.html — WAL, eşzamanlılık, `NORMAL` dayanıklılığı, WAL-reset bug'ı, `-wal` kopyalama uyarısı
- https://sqlite.org/atomiccommit.html — atomik commit
- https://sqlite.org/howtocorrupt.html — bozulma yolları, güvenli yedekleme
- https://sqlite.org/fileformat2.html — kararlı dosya biçimi (3.0.0'dan beri)
- https://sqlite.org/fts5.html — FTS5, trigger/external-content deseni
- https://sqlite.org/json1.html — JSON fonksiyonları/JSONB
- https://sqlite.org/limits.html — boyut sınırları

**Rust bağlamaları:**
- https://github.com/rusqlite/rusqlite/blob/master/README.md — rusqlite 0.43 `bundled`, SQLite 3.54.1
- https://github.com/launchbadge/sqlx/blob/main/README.md — sqlx async, SQLite sürücüsü libsqlite3-sys

**PostgreSQL / MariaDB:**
- https://www.postgresql.org/docs/current/connect-estab.html — süreç başına kullanıcı modeli
- https://www.postgresql.org/docs/current/mvcc-intro.html — MVCC
- https://www.postgresql.org/docs/current/textsearch.html — tam metin arama
- https://github.com/pgvector/pgvector/blob/master/README.md — pgvector (uzantı)
- https://mariadb.com/docs/server/architecture — MariaDB sunucu mimarisi

**Turso / libSQL:**
- https://docs.turso.tech/libsql — libSQL vs Turso Database karşılaştırması
- https://github.com/tursodatabase/libsql/blob/main/README.md — libSQL tek yazıcı mirası beyanı
- https://docs.turso.tech/features/ai-and-embeddings — libSQL vektör/DiskANN
- https://docs.turso.tech/sdk/rust/reference — Rust crate'leri, C toolchain notları
- https://github.com/tursodatabase/turso/blob/main/README.md — Turso yeniden yazımı, FAQ, yol haritası
- https://docs.turso.tech/tursodb/concurrent-writes — MVCC / `BEGIN CONCURRENT`
- https://github.com/tursodatabase/turso/blob/main/COMPAT.md — FTS5 `❌ No`, tantivy tabanlı FTS

**DuckDB:**
- https://duckdb.org/ — OLAP konumlandırması
- https://duckdb.org/docs/2.0/connect/concurrency.html — tek süreç/çok süreç modeli
- https://duckdb.org/docs/2.0/core_extensions/full_text_search.html — `fts` uzantısı, `match_bm25`
- https://duckdb.org/docs/2.0/clients/rust/overview.html — `duckdb-rs`, rusqlite modeli

**Gömülü KV:**
- https://github.com/facebook/rocksdb/blob/main/README.md — RocksDB
- https://github.com/rust-rocksdb/rust-rocksdb/blob/master/README.md — Rust bağlaması
- https://github.com/spacejam/sled/blob/main/README.md — sled (kendi beta/güvenilirlik uyarısıyla)
- https://github.com/cberner/redb/blob/master/README.md — Redb (saf Rust, ACID, kararlı biçim sözü)
- http://www.lmdb.tech/doc/ — LMDB (CoW, tek yazıcı, caveats)
- https://github.com/meilisearch/heed/blob/main/README.md — heed (LMDB Rust sarmalayıcı)

**SurrealDB:**
- https://github.com/surrealdb/surrealdb/blob/main/README.md — çok model, BSL lisans
- https://surrealdb.com/docs/reference/rust/embedding — gömülü mod, tek süreç depo kilidi

**Kriterden keşfedilenler (yöntem düzeltmesiyle eklendi):**
- https://github.com/cozodb/cozo/blob/main/README.md — CozoDB (Datalog, HNSW/FTS, pre-1.0 uyarısı)
- https://github.com/fjall-rs/fjall/blob/main/README.md — Fjall (saf Rust LSM KV)
- https://github.com/sqlcipher/sqlcipher/blob/master/README.md — SQLCipher (şifreli SQLite varyantı)
- https://github.com/rqlite/rqlite/blob/master/README.md — rqlite (Raft replike SQLite sunucusu)
- https://github.com/benbjohnson/litestream/blob/main/README.md — Litestream (WAL artımlı yedek katmanı, beta)
- https://github.com/meilisearch/meilisearch/blob/main/README.md — Meilisearch (arama sunucusu; birincil kaynaktan doğrulandı)

**Yan katmanlar:**
- https://github.com/asg017/sqlite-vec/blob/main/README.md — sqlite-vec (pre-v1 uyarısı)
- https://github.com/quickwit-oss/tantivy/blob/main/README.md — tantivy (kütüphane, sunucu değil)

**Yerel kaynaklar:** `Cargo.toml:32`, `crates/kumo-core/src/store/schema.rs`, `crates/kumo-core/src/store/mod.rs`, `crates/kumod/src/lib.rs`, `deploy/Dockerfile`, `deploy/docker-compose.yml`, `deploy/kumod.service`, `brain/decisions/0004-prompt-cache-integrity-and-sqlite-raw-memory.md`, `brain/state.md`.
