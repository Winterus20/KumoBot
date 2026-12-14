# MCP klon süreçleri: tembel başlatma + boşta uyutma (idle eviction) - test kalıpları ve emsaller
Tarih: 2026-12-14. Kapsam: yalnız okuma/arama (cargo/build/test koşulmadı). Taban yol: C:\Users\Yigit\Documents\KumoBot\ (tüm satır referansları bu tabana göre repo-görelidir).

## 1. Test harness: node_mock, gerçek çocuk süreç, canlılık doğrulama
### 1.1 Mock helper imzaları (her test modülü kendi kopyasını tanımlar, ortak helper yok)
- `node_mock_with(id: &str, script: &str) -> McpServerConfig` : `crates/kumo-mcp/src/manager.rs:1300-1309`. command `node`, args `[-e, script]`, enabled true.
- `node_mock(id: &str) -> McpServerConfig` : `manager.rs:1265-1267`, `node_mock_with(id, IMAGE_MOCK_JS)` kısayolu.
- `node_mock_config(id: &str) -> McpServerConfig` : `crates/kumo-mcp/src/lib.rs:139-148`, aynı desen kendi `MOCK_MCP_JS` (echo + crash_now) ile ayrı kopya.
- Inline config: `crates/kumo-mcp/src/client/transport.rs:307-317`, `ENV_ECHO_JS` ile doğrudan McpServerConfig (command node, args -e).
- Script sabitleri: `IMAGE_MOCK_JS` manager.rs:1199-1236, `GWS_MOCK_JS` :1242-1263, `HIDDEN_TOOLS_MOCK_JS` :1273-1298, `BROWSER_TOOLS_MOCK_JS` :1314-1337. readline stdio JSON-RPC stubları; tanınmayan tool `REACHED-DRIVER` döner (gate testleri bunu sürücüye ulaşmadı kanıtı sayar).
- Sahte sürücü ailesi: `fake_driver_config` / `fake_dying_driver_config`, `computer_registration.rs` testleri (~2214-2245), KUMO_MOCK_TOOLS envli node script; ölüm senaryosu için ayrı yardımcılar.

### 1.2 Gerçek spawn zinciri
Test `add_or_update_server(node_mock(...))` çağırır, `McpManager::add_or_update_server` (`manager.rs:209-282`) üzerinden `McpClient::connect` (`client/transport.rs:19-169`) çalışır: `Command::new("node")`, `env_clear()` + `sanitized_child_env` allowlist (transport.rs:34-40), `kill_on_drop(true)`, spawn (:42-45), reader/stderr `tokio::spawn` (:63-146), zorunlu `initialize` handshake (:162-166, hata olursa `kill_sync`). Yani mock testler gerçek OS çocuk süreci ve gerçek handshake kullanır, sahte transport yok.

### 1.3 Canlılık ve ölüm doğrulama helperları (hepsi hazır)
- `McpClient::is_alive` : `client/transport.rs:175-190`, AtomicBool + `child.try_wait()` çift kontrol.
- `McpClient::kill_sync` : `client/transport.rs:193-215`, Drop-güvenli senkron sonlandırma (alive=false, reader/stderr abort, `child.start_kill()`, pending düşür).
- `McpClient::shutdown` (async) : `client/transport.rs:217-245`, `kill().await` + `wait().await` ile reap.
- `McpServerScope` Drop : `manager.rs:46-69`, scope düşünce `kill_sync`. `McpClientInner` Drop : `client/mod.rs:57-81`, aynı desen client seviyesinde.
- Manager `list_servers` liveness sweep : `manager.rs:322-354`, Connected + ölü ise Error durumuna alıp scope=None, tools.clear, index rebuild yapar. Yan etki: `get_server` de bunu çağırır (:356-361).
- `shutdown_all` : `manager.rs:874-896`, tüm scope kayıtlarını registryden alıp `shutdown().await` çağırır, eviction async öldürme şablonu.
Ölüm kanıtı emsali (birebir): `lib.rs:213-228` `mcp_scope_drop_kills_child_process`: connect, `assert!(client.is_alive())`, `McpServerScope::new(client.clone())`, `drop(scope)`, sonra `assert!(!client.is_alive())` ve çağrı `ProcessExited` döner. `McpClient` clone ucuzdur ve aynı `Arc<McpClientInner>` paylaşır (`client/mod.rs:46-55,83-88`), test client kopyasını tutup ölümü manager üzerinden izleyebilir.
Eksik olanlar: manager seviyesinde `is_alive(server_id)`, `pid()` ve `last_used` accessorı yok. `ManagedServer` (`manager.rs:71-77`) yalnız config/status/scope/tools/error_message taşır, zaman damgası alanı yok. Aynı-modül testleri `manager.inner.read().await` ile içeriğe erişebilir (emsal `manager.rs:1710-1725`, tool_index assert). Manager dışı testlerde `get_server().status` tek pencere; fakat liveness sweep yan etkisi yüzünden ölü ile evict edilmiş durum `get_server` üzerinden ayırt edilemez (bkz. Bölüm 7).

### 1.4 Süre ve yarış desenleri
- Tokio zamanı pause/advance hiçbir yerde yok: `time::pause`, `advance`, `start_paused` grep sonucu 0 (tüm repo). Mocklar gerçek süreç olduğu için pause zaten işlemezdi.
- Baskın desen gerçek süre + kısa timeout: `McpManager::with_timeout(Duration::from_secs(5))` (`manager.rs:1341,1372` vb.), lib testleri 5 sn ve 2 sn (`lib.rs:152,198`).
- Ölüm bekleme emsali: `computer_registration.rs:2420-2428`, dying shim spawn sonrası `sleep(300ms)`, sonra `get_server` ile Error ve tools boş assert. Tek sabit sleep; poll-loop başka crate testlerinde var (örn. `kumo-client/src/ws/tests.rs:171-175`).
Önerilen test kalıbı: idle timeout 100-300 ms yap, deadline içeren poll döngüsüyle scope boşalmasını veya klon client üzerinde ölü durumu bekle (tek sleep yerine), sonra `call_tool` ile respawn kanıtı al: aynı echo cevabı dönmeli ve eski client hâlâ ölü olmalı. Crash senaryosundan farkı assertionda kilitlenmeli: crash Error + tools temizlenmiş bırakır (`lib.rs:179-185`), eviction kaydı ve tools bilgisini korumalı.

## 2. Kodtabanı emsalleri: reaper, idle, sweep, evict
### 2.1 Periyodik döngü: tek gerçek örnek
`crates/kumod/src/lifecycle/background.rs:17-55` `spawn_quota_ticker(state) -> JoinHandle`: `tokio::spawn` + `tokio::time::interval(300s)`, ilk ticki atlar (:19-20, boot anında probe etmesin), loop içinde hatayı yutup loglar ve devam eder. Handle `RunningDaemon` içinde tutulur (`lifecycle.rs:31`), `start_daemon` içinde spawn edilir (`lifecycle.rs:125`), shutdown sırasında abort edilir (`lifecycle.rs:72-77`, `mcp_manager.shutdown_all()` çağrısından önce :78). Repo genelinde `tokio::time::interval` başka yerde yok, periyodik temizlik döngüsü deseni yalnız bu.

### 2.2 Eviction (kayıttan düşür + süreci öldür) emsali
`crates/kumo-external/src/manager.rs:376-434`: `evict_cached_acp` cache remove yapar, `evict_persistent_acp` sink detach + capability-gated `session/close` (2 sn timeout) + `client.terminate()` zincirini uygular. Önce cacheten düşürme kuralı yorumda açık: nothing may resolve to this process again (:414-416). Tetik idle değil politika imzası değişikliği (`manager.rs:826,866,874,931-994`, `mcp_scope.rs:299-341`). Test penceresi emsali: `cached_acp_client_for_test` ve `evict_acp_for_restart_for_test` (`manager.rs:367-394`), aynı client nesnesi reuse, eski client ölü evict kanıtı; idle testine aynen taşınır.

### 2.3 Sweep emsalleri (hepsi tek seferlik veya boot, hiçbiri periyodik değil)
- Browser clone restart sweep: `kumod/src/bootstrap.rs:333-346` çağırır, gövde `kumo-server/src/handlers/bots.rs:689` `sweep_browser_clones`. `tokio::spawn` fire-and-forget, handle tutulmaz, başarısızlık per-bot WARN.
- Computer clone restart sweep: `bootstrap.rs:356-367`, gövde `bots.rs:778` `sweep_computer_clones`. Aynı desen.
- Computer session boot sweep: `bootstrap.rs:320-331`, oturumları Off durumuna çeker, süreç başlatmaz.
- History retention prune: `kumod/src/lifecycle.rs:84-101` (çağrı `bootstrap.rs:219`), bootta tek seferlik, `RETENTION_DAYS=7` const, running work never does guardı. Idle eviction guardına (aktif tur varken öldürme) düşünsel emsal.
- Orphan computer daemon sweep: `kumo-mcp/src/computer_registration.rs:1320-1336`, direct modda no-op boot sweep.
- Audit compaction: `kumo-store/src/computer_audit.rs:276` `sweep_computer_action_audit(cutoff)`, kesim (cutoff) parametreli tek seferlik temizlik fonksiyonu imza emsali.

### 2.4 Idle ve son-aktivite emsalleri
- VM (sözleşme var, uygulama stub): `crates/kumo-computer/src/supervisor.rs:31-33` `VmSpec.suspended_after_idle: Duration`, trait `sleep/wake` :96-99, stub hiçbir zaman davranmıyor (:158-168, sweep never ran). Test fixture değeri 600 sn (:180). Tasarım tetiği: `brain/research/2026-12-12-computer-use-faz-d-kontrat.md:158`, son başarılı sürücü çağrısından beri geçen süre suspended_after_idle değerini aşarsa sleep, aktif tur veya park (holder==User) varken uyku yok.
- note_driver_ok deseni (canlı): `kumo-security/src/computer_control.rs:101` per-bot `last_driver_ok_at: Option<Instant>`, yazma :345-347, okuma :350-352. Aynaları `kumo-server/src/computer/session.rs:951,1168,1177` ve `kumo-agent/src/computer_gate.rs:708-709`. Managera per-server `last_call_at: Option<Instant>` eklemek bu idiomun kopyası olur (kayıt noktası başarılı call_tool dönüşü).
- TTL cache yok: ttl/TTL grep altında manager ve client tarafında isabet yok. OnceLock kullanımları yalnız cache ve epoch (`kumo-external/src/acp/permission.rs:44`, `kumod/src/computer_overlay/lock.rs:411`), background task üreten OnceLock emsali yok. `McpClient` içinde reader/stderr spawnları var (`transport.rs:63,137`) ama periyodik hiçbir şey yok, managerda da Instant tabanlı alan hiç yok (grep 0).

## 3. Timeout sabitleri ve env yapılandırma emsalleri
### 3.1 Mevcut sabitler
`crates/kumo-mcp/src/manager.rs:43-44`: `DEFAULT_REQUEST_TIMEOUT = 30s` (`new()` bunu kullanır :153-155), `COMPUTER_REQUEST_TIMEOUT = 120s` (computer- prefixli sunucularda connect timeoutu yükseltir :242-248, koşul request_timeout >= DEFAULT_REQUEST_TIMEOUT). Client tarafında istek başına uygulanır: `client/rpc.rs:152` `tokio::time::timeout(self.request_timeout, rx)`.

### 3.2 İki env deseni (ikisi de canlı)
A) kumod clap - DaemonOptions (operatör ayarı): `kumod/src/main.rs:9-102` her knob `#[arg(long, env="KUMO_...", default_value_t=...)]`, süreler u64 saniye (KUMO_APPROVAL_TIMEOUT_SECS=300 :46, KUMO_SHUTDOWN_GRACE_SECS=10 :79, KUMO_TURN_WALL_CLOCK_SECS=900 :56), `DaemonOptions` alanları (`kumod/src/options.rs:13-46`, süreler yine *_secs: u64), `main.rs:199-219` alan alan kopya, `options.rs:80-116` agent_config ve server_limits çevirileri.
B) Kütüphane-içi env fallback (sayı): `kumo-agent/src/turn_loop.rs:42-77`. DEFAULT_MAX_NON_PROGRESS_FAILURES=3 const artı NON_PROGRESS_FAILURES_ENV sabiti (:46) artı env_non_progress_threshold parse-or-None (:59-63) artı saf resolve fonksiyonu (:68-77, config sonra env sonra const; process env dokunmadan test edilebilir). Yeni idle sabiti için en yakın emsal bu.
B2) Kütüphane-içi env (yol, fail-closed): `kumo-mcp/src/browser_registration/resolution.rs:28` BROWSER_MCP_ENV=`KUMO_PLAYWRIGHT_MCP`, legacy `KUMO_BROWSER_MCP_CLI` :35, okuma :273-274. Yalnız yol override semantiği, sayılı süre için desen değil.

### 3.3 Yeni idle-timeout nereye yakışır (öneri)
- Sabit: `manager.rs:43-44` yanına `DEFAULT_IDLE_TIMEOUT` (değer aralığı adayları için Bölüm 6: cua 5 dk oturum süresi, VM 600 sn emsali).
- Tesisat A istenirse: `kumod/src/main.rs` alanına `KUMO_MCP_IDLE_TIMEOUT_SECS` clap alanı + `DaemonOptions.mcp_idle_timeout_secs` + `bootstrap.rs:168` manager geçişi. Fakat `McpManager::new()` ve `with_timeout()` çağrı sayısı crate genelinde 15ten fazla (testler + kumo-server handlerları). Kurucuyu değiştirmek yerine setter deseni daha ucuz: `set_computer_holder_guard` (`manager.rs:169-173`) gibi `set_idle_timeout()` + bootstrap tek satır wiring (`bootstrap.rs:261-276` emsali). İkinci kurucu `with_timeout_and_idle` de mevcut `with_timeout` (:157) yanına eklenebilir.
- Tesisat B (daha küçük yüzey): manager içinde const + turn_loop.rs:59-77 tarzı saf resolve fonksiyonu, kumod alanına hiç dokunmaz.
- Sıfır semantiği emsali: concurrency limitte 0 sınırsız demek (`options.rs:32` yorumu, `main.rs:59-60`). Idle için 0 = hiç uyutma tutarlı olur.

## 4. McpManager kuruluşu ve yeni parametre yolu
- Kuruluş: `kumod/src/bootstrap.rs:168` `let mcp_manager = McpManager::new();`, sonra `ExternalAgentManager::with_mcp_manager(Arc::new(mcp_manager.clone()))` (:177), `agent_loop.set_external_tools(Arc::new(mcp_manager.clone()))` (:204), `AppState.mcp_manager` (:286). Kurucu imzası bugün yalnız `new()` ve `with_timeout(Duration)` (`manager.rs:152-165`), request_timeout alanı :131.
- Post-construction wiring emsali: holder guard ve caption sink `bootstrap.rs:261-276` içinde `mcp_manager.set_computer_holder_guard(...)` ile bağlanır (`manager.rs:167-182`). Yeni idle parametresi aynı kapıdan setter ile geçebilir, kurucu değişmezse kumo-server ve testlerdeki 15ten fazla çağrı noktası dokunulmaz.
- Kapalı (clap) yolu seçilirse zincir: `kumod/src/main.rs` KumodArgs alanı, `main.rs:199-219` DaemonOptions kopyası, `options.rs` alan + Default (:48-72), `bootstrap.rs:168` setter veya kurucu. `DaemonOptions{..Default::default()}` kullanan testler (`bootstrap.rs:399-431`, `options.rs:123-175`) yeni alanla kırılmaz.
- Reaper sahibi iki seçenek: (i) manager-içi task, `McpManager` alanına JoinHandle eklenir (mevcut yapıda yok, `manager.rs:129-136`), abort noktası `shutdown_all` (:874-896) olur. (ii) kumod `lifecycle/background.rs` içinde `spawn_quota_ticker` ikizi task, handle `RunningDaemon` alanına eklenir (`lifecycle.rs:31,124-125`), abort `lifecycle.rs:75-77` sırasına girer. Manager Clone ucuz Arc tutuculu (:128-136) olduğu için (ii) `Arc<McpManager>` clone ile sorunsuz çalışır.

## 5. Dosya boyutları (Modül Bölme Standardı: impl = ilk #[cfg(test)] öncesi satır)
Ölçüm PowerShell ile ilk cfg(test) satır numarası alınarak çalıştırıldı (2026-12-14).
- `crates/kumo-mcp/src/manager.rs`: toplam 1822, impl 991, ilk cfg(test) :992. 800+ bandı (bölme önerisi eşiği aşılmış), 1200 altı.
- `crates/kumo-mcp/src/client/mod.rs`: toplam 108, impl 108, cfg(test) yok. İnce facade (Drop + tipler).
- `crates/kumo-mcp/src/client/transport.rs`: toplam 350, impl 247, ilk cfg(test) :248.
- `crates/kumo-mcp/src/client/rpc.rs`: toplam 360, impl 291, ilk cfg(test) :292. McpClient toplam impl yaklaşık 646 satır, zaten 3 dosyaya bölünmüş.
- `crates/kumo-mcp/src/browser_registration.rs`: toplam 1045, impl 379, ilk cfg(test) :380. Sorunsuz; ayrıca `browser_registration/resolution.rs` alt modülü ayrı dosya.
- `crates/kumo-mcp/src/computer_registration.rs`: toplam 2610, impl 1528, ilk cfg(test) :1529. 1200+ planlı bölme eşiği zaten aşılmış (önceden var olan durum, bu iş orada kod eklememeli).
Sonuç: idle eviction (reaper + last_call_at + respawn kapısı, tahmini 150-250 impl satırı) manager.rs dosyasını 991den yaklaşık 1150-1250 bandına taşır. Plan aşamasında manager/idle alt modülüne ayırma kararı şimdiden verilmeli ya da iş sonrası 800+ önerisi raporla sunulmalı. Test tarafı: manager testleri 830 satır (992-1822), 1500 eşiği altı.

## 6. brain ve docs notları (klon yaşam döngüsü, bellek, idle)
brain altında idle, uyut, reap, klon belleği ve tembel anahtarlarıyla grep: MCP klon idle eviction konusuna dair doğrudan not veya TODO yok (isabetler avatar idle-stop gibi ilgisiz konular). En yakın kayıtlar:
- `brain/research/2026-12-12-computer-use-faz-d-kontrat.md:122,158,160,163`: VM için suspended_after_idle tasarımı. Son başarılı çağrı tetiği, aktif tur ve park guardı, restart anında süreç başlatmayan sweep. MCP klonlarına taşınacak düşünsel şablon burası; ancak VM yolu stub durumunda (`supervisor.rs:107-169`).
- `brain/research/2026-12-13-computer-use-arac-optimizasyon.md:456-461,499`: external proxy sürücüyü ilk izinli istekte lazy spawn eder (native manager yolu aksine kayıt anında eager spawn yapar). Cua tarafında 5 dk idle sonrası oturum biter ve tokenlar geçersizleşir; yani computer klonunu 5 dakikadan uzun canlı tutmak oturum korumasına yaramaz, her durumda ilk çağrı taze observation ister. Satır 499 bu pencereyi hız optimizasyonu olarak listeler (5 dk idle penceresinde süreci yaşatma seçeneği).
- `brain/research/2026-12-13-computer-use-plan-degerlendirme.md:265`: native yolda oturum aktivasyonu ilk driver çağrısından zaten önce koşar, lazy-spawn ısınması yalnız proxy yolu için geçerli. Yol ayrımı yapılmadan plan yazmayın uyarısı ile birlikte okunmalı.
- Kod kanıtı: `crates/kumo-mcp/src/browser_registration.rs:300-327` Isolated profil dizini reused, never cleared yorumu taşır ve sign-in continuity store olarak tanımlanır. Süreç öldürme disk profilini silmez; kayıp canlı sayfalar ve oturum durumu olur. `crates/kumo-mcp/src/proxy.rs:878-884` relay yolu zaten lazy spawn yapar, yapılacak iş native manager yolundadır.

## 7. Kritik tasarım çakışması ve açık sorular
### 7.1 Status ve index çakışması (en kritik bulgu)
`McpServerStatus` donmuş proto enumudur: Connected, Disconnected, Starting, Error (`crates/kumo-proto/src/mcp.rs:19-24`, ts-rs exportlu; varyant eklemek kırıcı proto değişikliği ve generated yenileme demektir). Eviction sonrası kayıt bu dört varyanttan birine oturmalı:
- Disconnected seçilirse: `rebuild_tool_index` yalnız Connected sunucuları indexler (`manager.rs:99-124`), `list_tool_defs` de öyle (:429-431). İlk çağrıda respawn, index lookup yolundan (`resolve_tool_client` :500-534) önce yapılmalı, aksi halde ToolNotFound döner.
- Connected + scope None seçilirse: bir sonraki `list_servers` veya `get_server` çağrısındaki liveness sweep (:327-343) kaydı anında Error durumuna ve tools temizlenmiş hale çevirir. Kayıt koruma hedefi sessizce bozulur, sweep yoluna evicted ayrımı öğretilmeli (örn. scope None artı last_call_at dolu ise evicted, hata değil).
- İki yan kapı da Connected + scope varsayar: pasif frame capture `call_computer_frame_raw` (:613-658) ve iç probe `call_computer_internal_tool` (:689-750). Frame çağrıları periyodik previewdır; aktivite sayılırlarsa eviction hiç tetiklenmez ya da her frame respawn doğurur. Plan bu iki kapının eviction ilişkisini açıkça kararlaştırmalı (örn. frame ve probe aktivite sayılmaz ve evicted durumda respawn etmez).
- Respawn maliyeti: `add_or_update_server` içindeki connect + tools/list zinciri (`manager.rs:242-281`) yeniden koşulmalı. Computer tarafında 120 sn connect timeoutu (:242-248) ve middleware state sıfırlanması (`clear_computer_middleware` :184-188,191 ve add_or_update başında :211) ilk çağrı latency değerini belirler. `remove_server` middleware temizler (:307); eviction anında snapshot ve revision stateinin düşeceği varsayılmalı ya da bilinçli korunmalı, karar planın.

### 7.2 Açık sorular (plan tartışmasında cevaplanmalı)
1. Kapsam: yalnız browser- ve computer- prefixli klonlar mı, tüm sunucular mı? Prefix kontrolü emsali var (:242 starts_with computer-, :110). Genel MCP sunucuları da aynı registryde; varsayılan açık olursa mevcut test managerları (alpha ve beta idli) etkilenir.
2. Zaman referansı: son başarılı çağrı mı (note_driver_ok emsali), son deneme mi, kayıt anı mı?
3. Varsayılan süre ve sıfır eşittir kapalı semantiği; reaper periyodu (örn. idle bölü 4) ve ilk tick atlama (background.rs:19-20 emsali).
4. Browser klonunda canlı sayfa kaybı kabulü: profil diski korunur (`browser_registration.rs:312-316`) ama açık sayfalar gider, ürün kararı.
5. Reaper sahibi: manager-içi task mı, kumod lifecycle/background mı (Bölüm 4)?

## 8. Özet hüküm
- Test harness hazır: node_mock ailesi + gerçek spawn + is_alive/kill_sync/shutdown + scope-drop emsali (`lib.rs:213-228`) eviction testinin üç ayağını da (spawn, ölüm, respawn) bugün yazılabilir kılıyor. Eksik olan yalnız manager seviyesi last_call_at ve durumu alanı ile evicted durumunu ayırt eden assertion noktası.
- Reaper emsali kısmi: periyodik döngü şablonu yalnız `spawn_quota_ticker` (`kumod/src/lifecycle/background.rs:17-55`); evict artı terminate zinciri `kumo-external/src/manager.rs:376-434` içinde var ama tetiği zaman değil politika değişikliği; idle tetiği yalnız VM sözleşmesinde tanımlı ve stub (`supervisor.rs:107-169`). Desenler mevcut, bileşenlerin birleşimi yeni iş.
- Dosya boyutları: manager.rs 991 impl (800 bandı aşılmış, iş 1200 sınırına yaklaştırır, bölme kararı planda), computer_registration.rs 1528 impl (zaten 1200+ eşiğinde, dokunma), browser_registration.rs 379 impl (rahat), McpClient üç dosyada toplam yaklaşık 646 impl.
