# Denetim — Codex app-server bölgesi (2026-12-12)

- Kapsam: crates/kumo-external/src/codex_appserver/ (mod/client/events/tests), crates/kumo-external/src/manager.rs Codex dispatch, crates/kumo-proto ProviderKind/ProviderAuthKind::CodexAppServer, crates/kumo-server/src/handlers/providers.rs Codex kolları, crates/kumo-agent support/delegation/reroute Codex kolları, crates/kumo-provider katalog codex_appserver girişi, ADR 0006 koşulları.
- Yöntem: read-only statik denetim; ilgili dosyalar satır satır okundu, git diff HEAD ve git status çıkarıldı. Kod değiştirilmedi, test koşulmadı; bulgular kod okumasına dayalıdır.
- Git notu: crates/kumo-external/src/codex_appserver/ henüz untracked, yani git diff HEAD bu dizini kapsamıyor; denetim çalışma ağacındaki dosyalar üzerinden yapıldı. apps/kumo-ui/src/generated/ProviderKind.ts ve ProviderAuthKind.ts çalışma ağacında codex_app_server değerini içeriyor (regen mevcut).

## Bulgular

### BLOCKER-1 | Windows npm .cmd shim'de terminate grandchild süreci öldürmüyor
- **Önem:** BLOCKER | **Dosya:** [client.rs:313-317](crates/kumo-external/src/codex_appserver/client.rs) + [command.rs:141-158](crates/kumo-external/src/acp/command.rs) + [install.rs:325-334](crates/kumo-provider/src/install.rs)
- **Sorun:** terminate() yalnızca doğrudan çocuğu (cmd.exe) kill+wait ediyor; npm codex.cmd shim'i alt süreç olarak node çalıştırdığı için grandchild node süreci yetim kalıyor.
- **Neden sorun (senaryo):** Önerilen kurulum yolu npm global kurulum (InstallSpec), yani varsayılan Windows yolu shim üzerinden. Her turn sonunda cmd.exe ölür ama node codex süreci yaşamaya devam edebilir: workspace'de yazmaya devam eder, stdout pipe'ını açık tutar (reader task'ı da sızdırır), kota harcamaya sürebilir. Native codex.exe kurulumunda geçerli değildir.
- **Önerilen fix:** Windows'ta süreci process group/job object ile başlatıp grupça öldürmek (ör. CREATE_NEW_PROCESS_GROUP + taskkill /T veya Job Object JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE), ya da shim yerine gerçek node girişini çözüp doğrudan spawn etmek.

### BLOCKER-2 | Agent abort yolu Codex cleanup'ını atlıyor; cancel yarışı ve bayat aktif kayıt
- **Önem:** BLOCKER | **Dosya:** [external_turn.rs:137-141](crates/kumo-agent/src/external_turn.rs) + [mod.rs:246-251](crates/kumo-external/src/codex_appserver/mod.rs) + [client.rs:313-317](crates/kumo-external/src/codex_appserver/client.rs) + [manager.rs:696-698](crates/kumo-external/src/manager.rs)
- **Sorun:** Asıl cancel yolu önce turn/interrupt gönderip sonra ext_task.abort() çağırıyor; abort, run_turn future'ını await noktasında düşürdüğü için remove_active ve zamanaşımlı terminate().await (kill+wait) satırları hiç çalışmıyor.
- **Neden sorun (senaryo):** Kullanıcı turn'ü iptal eder; spawn'lanmış interrupt task'ı ile abort düşen future yarış halindedir — child kill_on_drop ile öldürülür ama wait yapılmaz, BLOCKER-1'deki grandchild ayrıca yetim kalır, active map'teki kayıt sonsuza dek bayat kalır ve sonraki cancel_turn çağrıları ölü handle'a yazıp true döner (sahte "iptal edildi"). Aynı mekanizma delegation'daki 15s timeout future düşürmede ve daemon shutdown'da da geçerli (shutdown() yalnızca copilot'u kapatıyor).
- **Önerilen fix:** Cleanup'ı future düşüşüne dayanıklı yapmak: run_turn gövdesini RAII guard (Drop'ta remove_active + kill) ya da abort'a dayanıklı ayrı bir supervising task ile sarmak; interrupt gönderiminin abort'tan önce tamamlanmasını beklemek (veya response beklemek); shutdown()'da aktif Codex child'larını da terminate etmek.

### MAJOR-1 | Cancel kayıt öncesi pencerede ve boş turn_id ile etkisiz
- **Önem:** MAJOR | **Dosya:** [mod.rs:172-244](crates/kumo-external/src/codex_appserver/mod.rs) + [mod.rs:108-131](crates/kumo-external/src/codex_appserver/mod.rs)
- **Sorun:** Aktif kayıt turn/start response'undan sonra ekleniyor; turn_id unwrap_or_default ile boş bırakılabiliyor ve kayıt yine de yapılıyor.
- **Neden sorun (senaryo):** Initialize/thread/turn-start adımları (her biri 60s bütçe; toplam ~120s'ye kadar) sürerken cancel_turn false döner, süreç iptal edilemez. Response'da turn.id eksik/boş gelirse cancel boş turnId ile gönderilir, sunucu reddeder, hata yalnızca warn! loguna düşer; turn ya deadline'a (600s) kadar sürer ya da yalnızca agent abort'una (BLOCKER-2) emanet kalır.
- **Önerilen fix:** Kaydı thread oluşturulur oluşturulmaz yapmak; boş turn_id durumunda turn'ü hata ile bitirmek (thread/start'taki missing-id davranışı gibi); cancel öncesi pencerede en azından client handle üzerinden terminate yolu açmak.

### MAJOR-2 | Server-request (onay) yollarında takılma riski: doğrulanmamış decline şekli, erken event, yoksayılan send hatası
- **Önem:** MAJOR | **Dosya:** [mod.rs:362-409](crates/kumo-external/src/codex_appserver/mod.rs) + [external_turn.rs:415-417](crates/kumo-agent/src/external_turn.rs)
- **Sorun:** Onay decline cevabı decision: decline şekliyle gönderiliyor (kod yorumu şeklin UNVERIFIED olduğunu kabul ediyor), ApprovalNeeded event'i decline'dan önce gönderiliyor ve agent tarafında bu event tamamen yutuluyor; decline send'inin sonucu let _ ile yok sayılıyor; ApprovalGate hiç kullanılmıyor.
- **Neden sorun (senaryo):** approvalPolicy: never ile genelde gelmemesi beklenir ama yükseltilmiş komut/dosya değişikliği onayları gelirse: şekil yanlışsa sunucu cevabı reddeder/yoksayar ve turn onayı bekler durumda asılı kalır; ya da decline yazımı başarısız olursa (pipe dolu/kapalı) sessizce yutulur ve sunucu sonsuza dek bekler — 600s deadline bu await'lerde uygulanmadığı için takılma deadline'ı da aşar. Event'in agent'ta yutulması "yüzeye çıkarma" iddiasını da boşa çıkarır.
- **Önerilen fix:** Gerçek şemayı generate-json-schema ile doğrulayıp decline şeklini sabitlemek; send hatasını yüzeye çıkarmak (fail-fast terminate); mümkünse ApprovalGate'i ACP kolundaki gibi bağlamak veya "gate yok, her zaman decline" kararını event'siz netleştirmek.

### MAJOR-3 | Aynı botta eşzamanlı turn manager katmanında korumasız
- **Önem:** MAJOR | **Dosya:** [manager.rs:307-322](crates/kumo-external/src/manager.rs) + [mod.rs:94-104](crates/kumo-external/src/codex_appserver/mod.rs) + [mod.rs:249](crates/kumo-external/src/codex_appserver/mod.rs)
- **Sorun:** ACP kolunda per-bot FIFO bot_lock kullanılırken Codex kolunda kilit yok; register_active HashMap'e koşulsuz overwrite yapıyor, remove_active bot_id ile koşulsuz siliyor.
- **Neden sorun (senaryo):** Manager'ı doğrudan çağıran herhangi bir yol (gelecekteki kod, test, bypass) iki turn'ü aynı bot için eşzamanlı başlatırsa ikinci kayıt birinciyi ezer; birinci bitince koşulsuz remove ikinci turn'ün cancel kaydını siler ve iki süreç aynı cwd'de (workspace-write) çakışarak yazabilir. Agent katmanındaki per-bot kilit ve token-supersede bugün bunu örtüyor, ancak BLOCKER-2 abort penceresinde eski süreç canlı kalabildiği için fiili eşzamanlılık yine oluşabiliyor.
- **Önerilen fix:** Codex koluna da bot_lock eklemek (ACP kolundaki desen); remove_active'i turn kimliğiyle koşullu yapmak (kayıt yalnızca kendi entry'sini silebilmeli).

### MAJOR-4 | Timeout zincirinde timeoutsuz await'ler: wedged binary HTTP'yi ve turn'ü süresiz asabilir
- **Önem:** MAJOR | **Dosya:** [mod.rs:415-425](crates/kumo-external/src/codex_appserver/mod.rs) + [client.rs:313-317](crates/kumo-external/src/codex_appserver/client.rs) + [providers.rs:393-404](crates/kumo-server/src/handlers/providers.rs) + [mod.rs:320-325](crates/kumo-external/src/codex_appserver/mod.rs)
- **Sorun:** Turn deadline yalnızca event recv'inde uygulanıyor; tx.send().await bloklamaları ve terminate() içindeki child.wait().await timeoutsuz. Server tarafında list_codex_models / test_codex çağrılarının etrafında da timeout yok.
- **Neden sorun (senaryo):** Takılmış/yavaş codex binary'sinde model/list HTTP handler'ı süresiz bekler; terminate() içindeki wait, kill'e rağmen kapanmayan süreçte turn'ü ve shutdown'ı süresiz bloklar; 64 kapasiteli event kanalında geri-basınç oluşursa deadline kontrolü send await'leri süresince atlanır.
- **Önerilen fix:** terminate() wait'ine süre sınırı (ör. 5s sonra vazgeç + log); server handler'larında liste/test çağrılarına timeout; event send'lerinde deadline'ı da kapsayan select deseni.

### MAJOR-5 | Katalog: binary kurulu ama login yok kullanıcı InstallCli adımına düşüyor
- **Önem:** MAJOR | **Dosya:** [build.rs:571](crates/kumo-provider/src/catalog/build.rs) + [build.rs:719-730](crates/kumo-provider/src/catalog/build.rs)
- **Sorun:** available = codex_bin.is_some() && codex_in olduğu için binary var ama signed-out durumda available=false oluyor; apply_setup_state bunu has_bin = entry.available ile okuyup ProviderSetupStep::InstallCli veriyor.
- **Neden sorun (senaryo):** Codex kurulu, yalnızca codex login yapılmamış kullanıcı UI'da "CLI eksik, kur" adımını görür; npm reinstall döngüsü sorunu çözmez. ProviderSetupStep içinde Codex için "kendi login'ini yap" adımı olmadığından durum doğru temsil edilemiyor; status_detail metni doğru olsa da adım semantiği yanlış yönlendiriyor.
- **Önerilen fix:** Codex kolunda has_bin kontrolünü available yerine binary varlığından yapmak ve signed-out durumunu InstallCli'dan ayrı bir adıma (veya mevcut adımlardan hazır metinli bir duruma) bağlamak.

### MAJOR-6 | Reroute kota çelişkisi: koşulsuz connected ama hiç kota gözlemi yok (ölü hedef kolu)
- **Önem:** MAJOR | **Dosya:** [reroute.rs:54-60](crates/kumo-agent/src/reroute.rs) + [manager.rs:641-674](crates/kumo-external/src/manager.rs) + [events.rs:186-196](crates/kumo-external/src/codex_appserver/events.rs)
- **Sorun:** Reroute, Codex'i koşulsuz "connected" sayıyor ancak probe_rail_quota içinde codex kolu yok ve Codex Usage event'leri quota alanı (remaining_pct/reset_at/unlimited) taşımadığı için codex rail için hiç quota gözlemi yazılmıyor.
- **Neden sorun (senaryo):** Kota reroute'unda hedef seçimi has_room şartına bağlı olduğundan codex hedefi pratikte hiç seçilemez (ölü kol); buna karşılık manuel switch_model ile codex rail'ine geçiş canlıdır ve binary/login durumu hiç doğrulanmadan aynı "connected = true" kabulüyle çalışır — binary yok/login yokken bile rota codex'e çevrilebilir, sonraki turn spawn/login hatasıyla düşer.
- **Önerilen fix:** Ya codex için gerçek bir kota gözlem kaynağı eklemek ya da tablodaki hedef kolunu bilinçli olarak kaldırmak; her durumda reroute/switch kabulünde katalogdaki available (binary+login) durumunu koşul yapmak.

### MAJOR-7 | Command output delta'ları asistan transkriptini kirletiyor
- **Önem:** MAJOR | **Dosya:** [events.rs:223-229](crates/kumo-external/src/codex_appserver/events.rs) + [external_turn.rs:144-155](crates/kumo-agent/src/external_turn.rs)
- **Sorun:** item/commandExecution/outputDelta bildirimleri OutputChunk Stdout olarak eşleniyor; agent tarafı OutputChunk'ta stream alanını yok sayıp her parçayı kalıcı asistan metnine (assistant_text) ekliyor.
- **Neden sorun (senaryo):** Codex'in çalıştırdığı komutların (test çıktısı, derleme logu vb.) ham çıktısı asistanın final cevabının içine karışarak kalıcı konuşma geçmişine yazılır; kullanıcı cevabı kirli görür, sonraki turn'ler de bu kirli bağlamı taşır.
- **Önerilen fix:** Command output delta'larını ToolActivity özetine eşlemek veya agent tarafında stream ayrımını korumak (araç çıktısı asistan metnine girmemeli).

### MINOR-1 | model/list tek sayfa, nextCursor yok sayılıyor, cache yok
- **Dosya:** [mod.rs:411-425](crates/kumo-external/src/codex_appserver/mod.rs) + [events.rs:309-314](crates/kumo-external/src/codex_appserver/events.rs)
- **Sorun:** Liste limit: 100 ile tek sayfa çekiliyor; nextCursor parse edilmiyor (kod bunu UNVERIFIED diye açıkça not ediyor), her çağrıda taze süreç spawn ediliyor (Copilot'taki cache deseninin karşılığı yok).
- **Neden sorun:** Model sayısı 100'ü aşarsa liste sessizce kırpılır; delegation model doğrulaması olmayan modeli yanlışlıkla "listede yok" diye işaretleyebilir. Sık katalog/list çağrıları süreç churn'u yaratır.
- **Önerilen fix:** Cursor parametre adını şemadan doğrulayıp sayfalamayı tamamlamak; Copilot desenindeki gibi kısa süreli cache + auth hatasında invalidate.

### MINOR-2 | NDJSON reader: hatalı UTF-8/IO'da sessiz bitiş ve sınırsız satır; string-id'li response düşürme
- **Dosya:** [client.rs:213-242](crates/kumo-external/src/codex_appserver/client.rs) + [client.rs:95-109](crates/kumo-external/src/codex_appserver/client.rs)
- **Sorun:** Reader döngüsü while let Ok(Some(line)) deseninde; geçersiz UTF-8 veya IO hatasında döngü sessizce biter ve bekleyenler "process exited" hatası alır (süreç canlı olabilir). Satır uzunluğunda üst sınır yok. Response id'si sayısal değilse (ör. string) classify_message mesajı düşürür ve istek 60s timeout'a kadar asılı kalır.
- **Neden sorun:** Parçalı satır akışı BufReader::lines() tarafından doğru bufferlanıyor (bu kısım sağlam); ancak tek bozuk satır tüm reader'ı öldürüp hatayı yanlış teşhis eder, newline'sız devasa satır belleği şişirir.
- **Önerilen fix:** Reader hatasını loglayıp pending'lere gerçek sebebi bildirmek; satır uzunluğu üst sınırı; string id'leri de kabul edip eşlemek veya en azından debug loglamak.

### MINOR-3 | Token-usage parse: alan önceliği gölgeleme riski ve output-only şişirme
- **Dosya:** [events.rs:146-197](crates/kumo-external/src/codex_appserver/events.rs)
- **Sorun:** find_u64 önce params köküne, sonra usage, sonra tokenUsage'e bakıyor; kökteki herhangi bir eşleşen alan iç içe gerçek değeri gölgeliyor. Toplam token yalnızca totalTokens yazımıyla aranıyor. Output-only event geçerli sayılıp agent tarafında calls sayacını artırıyor.
- **Neden sorun:** Şema doğrulanmamış olduğundan bu tahminler yanlış yerleşirse metre yanlış sayı gösterir. cached > input durumu saturating_sub ile korunmuş (iyi taraf).
- **Önerilen fix:** Şema dump'ından gerçek alan yollarını sabitlemek; holder önceliğini iç içe gerçek yapıya göre düzeltmek.

### MINOR-4 | Secret yüzeyleri: stderr ve sunucu hata mesajları verbatim, daemon env tamamı child'a miras
- **Dosya:** [client.rs:196-206](crates/kumo-external/src/codex_appserver/client.rs) + [client.rs:292-302](crates/kumo-external/src/codex_appserver/client.rs) + [mod.rs:440-446](crates/kumo-external/src/codex_appserver/mod.rs) + [client.rs:181](crates/kumo-external/src/codex_appserver/client.rs)
- **Sorun:** Child stderr satırları debug loguna aynen yazılıyor; sunucu hata mesajı aynen API/UI'a taşınıyor; spawn'a boş env map verildiği için daemon'ın tüm environment'ı (envs üzerine ekleme = miras) codex sürecine ve onun çalıştırdığı shell komutlarına geçiyor.
- **Neden sorun (senaryo):** ADR 0006'nın doğrudan token yolu yok (aşağıdaki olumlu notlara bkz.) ancak codex stderr'i cihaz kodu/login URL'si, hata mesajları hesap/patika bilgisi içerebilir; daemon host environment'ında başka provider sırları varsa bunlar codex'in çalıştırdığı komutların ortamına da sızar. Command özetleri ToolCallStart üzerinden DB'ye de yazılıyor.
- **Önerilen fix:** stderr logunda kırpma/redaksiyon; hata mesajlarını UI'a taşımadan önce sınıfına göre genel metne indirgemek; child env'ine allowlist (PATH, HOME/USERPROFILE, APPDATA, SystemRoot, CODEX_HOME vb.).

### MINOR-5 | Terminal error bildirimi sonrası 600s'ye kadar bekleme; completed guard boş id'lerde devre dışı
- **Dosya:** [events.rs:283-298](crates/kumo-external/src/codex_appserver/events.rs) + [mod.rs:301-317](crates/kumo-external/src/codex_appserver/mod.rs)
- **Sorun:** willRetry=false error bildirimi Failed event'ine çevriliyor ama döngü turn/completed beklemeye devam ediyor. Thread/turn guard'ları id eksikse devre dışı kalıyor.
- **Neden sorun:** Sunucu completed göndermeden alive kalırsa turn deadline'a kadar asılı kalır (agent tarafında last_error kayıtlı olsa bile). Tek-turn süreçte yanlış eşleşme riski düşük ama guard'ın sessizce kapanması savunma derinliğini azaltıyor.
- **Önerilen fix:** !willRetry error'da kısa bir tamamlama penceresi sonrası turn'ü hata ile bitirmek; guard id'lerini turn/start response'unda zorunlu kılmak (MAJOR-1 ile birlikte).

### MINOR-6 | Sandbox/approval/effort sabit ve doğrulanmamış; provider_config yok sayılıyor
- **Dosya:** [mod.rs:158-165](crates/kumo-external/src/codex_appserver/mod.rs) + [mod.rs:222-224](crates/kumo-external/src/codex_appserver/mod.rs)
- **Sorun:** approvalPolicy: never ve sandbox: workspace-write sabit kodlanmış; kullanıcının acp_sandbox ayarı Codex kolunda hiç okunmuyor. effort değeri modelin desteklediği effort'larla karşılaştırılmadan olduğu gibi gönderiliyor.
- **Neden sorun:** Kullanıcı sandbox'ı kapatmak istese de Codex workspace-write ile çalışır; geçersiz effort sunucu hatası olarak geri döner (hata metni aynen yüzeye çıkar, MINOR-4).
- **Önerilen fix:** acp_sandbox ayarını Codex kolunda da uygulamak; effort'u parse edilmiş destek listesiyle doğrulamak.

### MINOR-7 | Auth probe cache'i Codex kollarında temizlenmiyor (300s bayat katalog)
- **Dosya:** [providers.rs:393-404](crates/kumo-server/src/handlers/providers.rs) + [providers.rs:528-531](crates/kumo-server/src/handlers/providers.rs) + [auth_probe.rs:25](crates/kumo-provider/src/auth_probe.rs)
- **Sorun:** Copilot/ACP kollarındaki auth-failure'da cache temizleme Codex kollarında yok; codex_signed_in sonucu 300s cache'leniyor.
- **Neden sorun:** Kullanıcı terminalden login/logout yaptıktan sonra katalog kartı 5 dakikaya kadar yanlış Ready/değil gösterir; canlı hatada da kimse cache'i düşürmez.
- **Önerilen fix:** Copilot kolundaki desen gibi auth-benzeri hata mesajında clear_probe_cache() çağırmak.

### MINOR-8 | Katalog semantiği tutarsızlıkları: reroute default_model, supports_tools sabit
- **Dosya:** [reroute.rs:192-198](crates/kumo-agent/src/reroute.rs) + [build.rs:580](crates/kumo-provider/src/catalog/build.rs) + [events.rs:354-366](crates/kumo-external/src/codex_appserver/events.rs)
- **Sorun:** Reroute tablosundaki codex default_model: auto iken canlı katalog default_model: None veriyor (yorumdaki mirror iddiasının aksine). Switch sonrası doğrulama autoyu canlı listede arar ve her seferinde yanlış uyarı üretir. parse_codex_models tüm modellere supports_tools: Some(true) ve context_window: None, is_free: false yazıyor.
- **Neden sorun:** Katalog/code semantik ayrışması UI ve log gürültüsü yaratır; supports_tools'un sabiti, araç desteklemeyen model iddiasını doğrulatır.
- **Önerilen fix:** Tek kaynakta default_model birleştirmek (autonun listede olmadığı doğrulamada hariç tutmak); alanları şemadaki gerçek karşılıklarıyla doldurmak veya None bırakmak.

### MINOR-9 | Binary resolve ve spawn cwd'de sessiz fallback'ler
- **Dosya:** [catalog.rs:104-127](crates/kumo-provider/src/catalog.rs) + [command.rs:133-137](crates/kumo-external/src/acp/command.rs)
- **Sorun:** resolve_cli_binary uzantısız dosyayı (candidate.is_file) Windows'ta .exe/.cmd uzantılı kardeşlerinden önce seçiyor. spawn_acp_child working_dir yoksa sessizce current_dir'de başlatıyor; Codex kolunda thread_params yine verilen cwd'yi gönderdiği için süreç cwd ile thread cwd'si ayrışabiliyor.
- **Neden sorun:** PATH'te uzantısız shim bulunan Windows ortamlarında spawn doğrudan başarısız olur; olmayan cwd'de hata mesajı yanıltıcı olur.
- **Önerilen fix:** Windows'ta uzantılı adayları önce denemek; olmayan cwd için erken ve net hata döndürmek.

### MINOR-10 | Smoke test spawn/initialize hatalarını yutuyor (false green)
- **Dosya:** [tests.rs:270-294](crates/kumo-external/src/codex_appserver/tests.rs)
- **Sorun:** Binary varsa bile spawn veya initialize hatası eprintln! + return ile testi geçiyor sayıyor.
- **Neden sorun:** Codex kurulu bir CI/ortamda el sıkışma kırılırsa test yeşil kalır, regresyon gizlenir.
- **Önerilen fix:** Binary mevcutken initialize hatasını failure yapmak; ortam yokluğu ile bozuk kurulumu ignore/özellik bayrağıyla ayırmak.

## ADR 0006 koşul uyumu

| Koşul | Durum | Kanıt |
|---|---|---|
| ~/.codex/auth.json okunmaz, token vault'a yazılmaz | **Uyumlu** | Codex yolunda auth.json okuma yok; login probe yalnızca codex login status exit code'una bakıyor ([auth_probe.rs:269-276](crates/kumo-provider/src/auth_probe.rs)). vault_candidates_for_provider Codex için boş ([catalog.rs:225-227](crates/kumo-provider/src/catalog.rs)), reroute adayı da boş ([reroute.rs:301](crates/kumo-agent/src/reroute.rs)), katalog vault_key_name: None ([build.rs:565](crates/kumo-provider/src/catalog/build.rs)). Initialize params'ında credential olmaması testle korunuyor ([tests.rs:56-66](crates/kumo-external/src/codex_appserver/tests.rs)). |
| KumoBot login akışı sunmaz | **Uyumlu** | Server Codex kolları yalnız list/test ([providers.rs:393-404](crates/kumo-server/src/handlers/providers.rs), [providers.rs:528-531](crates/kumo-server/src/handlers/providers.rs)); katalog device_sign_in_available: false ([build.rs:558](crates/kumo-provider/src/catalog/build.rs)). |
| Tek kullanıcı / tek makine | **Uyumlu (yapısal)** | Daemon yerel süreç modeli; çoklu bot aynı kullanıcının login'ini paylaşıyor, uzaktan sunum yolu yok. |
| Token sızıntısı (dolaylı yüzeyler) | **Kısmen** | Doğrudan token yolu bulunamadı; dolaylı yüzeyler MINOR-4'te toplandı (stderr verbatim log, hata metni aynen API'de, env mirası). |

## Olumlu taraflar (güven skorunu yukarı çekenler)

- NDJSON framing: BufReader::lines() parçalı satırları doğru bufferlıyor; boş/garbage satırlar loglanmadan atlanıyor (secret log açısından iyi) — [client.rs:74-82](crates/kumo-external/src/codex_appserver/client.rs), [client.rs:213-218](crates/kumo-external/src/codex_appserver/client.rs).
- Request başına 60s timeout ve pending temizliği var; stdout kapanınca bekleyenler anında fail ediliyor (reader yolunda) — [client.rs:278-291](crates/kumo-external/src/codex_appserver/client.rs), [client.rs:233-241](crates/kumo-external/src/codex_appserver/client.rs).
- Turn deadline var (send await'leri hariç) — [mod.rs:262-286](crates/kumo-external/src/codex_appserver/mod.rs). Delta hiç gelmediyse completed metni fallback olarak kurtarılıyor — [mod.rs:318-327](crates/kumo-external/src/codex_appserver/mod.rs).
- Thread/start, eksik thread.id ve turn/start hata yollarında terminate yapılıyor (abort/panic hariç) — [mod.rs:172-196](crates/kumo-external/src/codex_appserver/mod.rs).
- parse_codex_models: hidden eleniyor, slug dedup var, displayName/efforts/modalities doğru eşleniyor — [events.rs:309-369](crates/kumo-external/src/codex_appserver/events.rs).
- Spawn argümanları sabit (app-server --listen stdio://), argüman enjeksiyonu yüzeyi yok — [client.rs:48-54](crates/kumo-external/src/codex_appserver/client.rs).
- Proto tarafı tutarlı: snake_case codex_app_server Rust ve generated TS'de aynı — [bot.rs:17-24](crates/kumo-proto/src/bot.rs), [bot.rs:78-84](crates/kumo-proto/src/bot.rs). Pricing katmanı abonelik rail'ine fiyat uydurmuyor (None) — [pricing.rs:201-203](crates/kumo-provider/src/pricing.rs).
- Decline yönü fail-closed (onay gelirse reddetme niyeti doğru tarafta; sorun şekil/zamanlama doğrulamasında, MAJOR-2).

## Güven skoru

**55/100.** Çekirdek hat (NDJSON framing, initialize timeout, model parse, ADR auth sınırı) sağlam ve büyük ölçüde testli. Zayıflık yaşam döngüsünde: Windows .cmd shim grandchild yetimi, abort-tabanlı cancel'ın cleanup'ı atlaması ve timeoutsuz await zinciri, süreç + cancel güvenilirliğini düşürüyor. Onay yolu nitelik olarak yanlış şekle ve ölü yüzeye emanet. Preview protokol riski (ADR 0006 Sonuçlar) ile birlikte bu bölge "çalışıyor ama sertleştirilmemiş" durumunda; BLOCKER'lar özellikle Windows/npm kurulumunda düzeltmeden canlıya çıkılmamalı.

## Test boşlukları

1. Parçalı NDJSON: reader'ın byte-ortası bölünmüş satırı birleştirdiği uçtan uca test yok (yalnız parse_line birim testi var).
2. Geçersiz UTF-8 satırında reader davranışı ve pending hata sebebi testi yok.
3. String-id'li response, geç (timeout sonrası) response ve bilinmeyen response id'leri için test yok.
4. Initialize zaman aşımı ve thread/start / turn/start timeout yolları için test yok.
5. Cancel: kayıt öncesi pencere, boş turn_id, interrupt send hatası ve abort-drop sonrası cleanup (remove_active/terminate/wait) için test yok — BLOCKER-2'nin regresyon testi özellikle gerekli.
6. Windows .cmd shim altında terminate'in grandchild'ı da öldürdüğü süreç ağacı testi yok (BLOCKER-1).
7. Aynı botta eşzamanlı iki turn: active kayıt overwrite/remove yarışı için test yok.
8. Server-request: decline şekli, send hatası ve ApprovalNeeded event akışı için test yok.
9. model/list sayfalama: nextCursor dolu response ve pagination parametreleri için test yok (fixture yalnız null cursor içeriyor).
10. Token usage: usage/tokenUsage iç içe holder'ları, total_tokens yazımı ve output-only event için test yok.
11. Command output delta'larının transkripte karışmadığı entegrasyon testi yok (MAJOR-7).
12. Katalog: signed-out durumda setup_step semantiği (InstallCli tuzağı) için test yok; codex_signed_in cache'inin Codex kollarında invalidate yolları testsiz.
13. Smoke testin spawn/initialize hatalarında failure vermesi yerine yalnızca ortam yokluğunda atlanması gerekir (MINOR-10).
14. error (!willRetry) sonrası completed gelmezse turn'ün deadline'a kalmadan bittiği test yok.
15. Çalışan codex binary'si ile gerçek turn smoke'u yok (bilinçli olarak kota harcamamak için model/list'te bırakılmış; en azından CI'da opt-in canlı smoke önerilir).
