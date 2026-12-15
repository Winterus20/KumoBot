# Akış (A) ve Anlık Komut Grameri (B): KumoBot için tasarım planı

Tarih: 2026-12-15. Yöntem: yalnız kod okuma (`turn_loop.rs`, `streaming.rs`, `tool_exec.rs`, `policy.rs`, `computer_gate.rs`, `decision_drive.rs`, kumo-provider SSE dosyaları, `kumo-mcp/computer_middleware/schema.rs`, `kumo-store/messages.rs`). Freefall referansı: `brain/research/2026-12-15-freefall-mimarisi.md`. Kod yazılmadı; daemon ve koşan A/B ölçüm turu ellenmedi.

> Briefin satır numaraları bayat. Bugün doğru olanlar: `stream_with_retry` **turn_loop.rs:762**, sıralı araç döngüsü **turn_loop.rs:1111-1195**, karar kancası **turn_loop.rs:599-634**. Bu rapor güncel satırları kullanır.

## 0. Bugünkü hat, tek bakışta

| Adım | Dosya:satır | Ne yapıyor |
|---|---|---|
| İstek kurulur | turn_loop.rs:640-693 | bağlam + araç listesi + `ProviderRequest` (`tool_choice` kapanış turunda `None`) |
| Akış çağrısı | turn_loop.rs:762 / streaming.rs:82-188 | `stream_chat` ayrı task içinde; mpsc(64); drenaj döngüsü streaming.rs:107-132 |
| Delta birikimi | kumo-provider/src/types.rs:187-241 | metin `text` alanına, `ToolCallDelta` index başına `arguments_raw` alanına eklenir |
| Akış biter | streaming.rs:128 + 134-147 | task join; `StreamAccumulator` döner |
| Çağrı listesi | types.rs:243-265 | BTreeMap = index sırası; parse edilemez args için `Value::String` yedeği |
| stop_reason kapıları | turn_loop.rs:790-831 | kesilmiş tur/çağrı burada **yürütülmeden** reddedilir |
| on_after_model | turn_loop.rs:833-875 | plugin `tool_calls` listesini `Modify` ile değiştirebilir |
| Sıralı yürütme | turn_loop.rs:1111-1195 | tek tek `execute_single_tool_with_goal`; iptal kontrolü 1130 |
| Tek transaction | turn_loop.rs:1197-1213 / kumo-store/messages.rs:108-125 | assistant satırı + tüm tool satırları atomik |

Bugün hiçbir şeyin tur bitmeden çalışmamasının üç sebebi: (i) drenaj ile yürütme aynı task içinde sıralı, (ii) yürütme `stream_with_retry` döndükten sonra başlıyor, (iii) assistant+tool tek transaction olduğu için sonuç ancak tur sonunda yazılabiliyor.

## 1. Özellik A: argüman tamamlanınca (tur bitmeden) yürütme

### 1.1 Veri yolu, satır nereden okunur

- **OpenAI uyumlu:** `openai/sse.rs:161-181`. Her `delta.tool_calls[]` elemanı index, id, function.name, function.arguments parçasını **ayrı chunk** olarak yayar; kapanış `finish_reason: "tool_calls"` ile gelir (sse.rs:184-186).
- **Anthropic:** `anthropic/sse.rs:130-143` (`content_block_start`) id+name verir, args boş; 158-169 (`input_json_delta.partial_json`) parçaları yayar.
- **Birikim:** types.rs:208-228. `arguments_raw` string olarak büyür; tamamlanma sinyali bugün üretilmiyor.
- **Tespit kuralı:** bir index için `arguments_raw` `serde_json` ile **obje olarak** parse oluyorsa argüman kapandı. Kısmi prefix (`{"a":1` gibi) parse olmaz; kapanıştan sonra fazladan bayt gerçek sağlayıcıdan gelmez. Ayrıca name dolu olmalı ve id, `into_tool_calls` ile **aynı** kuralı (`call_{idx}` yedeği) üretmeli; yoksa erken çalışan çağrının `tool_call_id` değeri tur sonundaki kimlikle eşleşmez ve transaction (1197-1213) reddeder.
- Boş argüman da boş obje olarak parse eder; ayırt edici kural **en az bir `arguments_delta` geldi VE parse obje** olmalı, yoksa `content_block_start` anında erken yürütme başlar.

### 1.2 Nereye girer (6 nokta, satır ile)

| # | Dosya:satır | Değişiklik |
|---|---|---|
| 1 | kumo-provider/src/types.rs:202-241 | `push` yanına saf bir tamamlanma sorgusu (additive API; `into_tool_calls` ile aynı id/kimlik kuralı) |
| 2 | kumo-agent/src/streaming.rs:107-132 | drenaj döngüsü: tamamlanan çağrı gelince yürütmeyi **ayrı task** olarak başlat, drenaja devam et; sonuç oneshot/JoinHandle ile toplanır |
| 3 | streaming.rs:150 | retry kuralı: `class.is_retryable() && !emitted_visible` ifadesine **ek olarak** `!any_tool_executed` (risk A4) |
| 4 | turn_loop.rs:762-769 | `stream_with_retry` sonucu artık önceden çalışmış sonuçları da taşır |
| 5 | turn_loop.rs:1111-1195 | döngü, önceden çalışmış çağrıyı **yeniden çalıştırmaz**; sıra ve iptal semantiği korunur |
| 6 | turn_loop.rs:790-831, 1040-1077, 1088-1099 | kesilme / kapanış turu / breaker çıkışları: önceden çalışmış sonuçlar **önce persist** edilir, sonra tur kapanır |

Yürütmeyi ayrı task içine almanın gerekçesi: onay kapısı (`policy.rs:1243-1342`) **kullanıcı kararına kadar bekler**. Drenaj aynı task içinde dursa mpsc (64) dolar, sağlayıcı HTTP okuması bloke olur ve akış asıl olarak yavaşlar. Ayrı task içinde onay beklenirken akış devam eder; Freefallın ikinci satır yazılırken ilk tıklama olmuş durumunun bizdeki eşdeğeri budur. `TurnContext` `Clone` ve `Send` (lib.rs:214-224), iptal paylaşımlı `CancelToken` (lib.rs:187-212); spawn edilebilirlik hazır.

### 1.3 Zamanlama kuralı (sıra bozulmadan)

- **Katı index sırası:** yalnız listedeki bir sonraki index erken çalıştırılabilir; kendisinden küçük bir index bitmemişse beklenir. Bugünkü davranış (1111-1195) zaten bu sıradır; paralel çalıştırma yeni bir davranış olurdu (aynı mesajdaki iki tıklamanın görsel sırası anlamlıdır).
- **Kapanış turu yok:** `closing_turn` (turn_loop.rs:545) ve son adımda erken yürütme kapalı.
- **İptal:** her erken çağrı, `ctx.cancel` paylaşıldığı için `computer_gate.rs:2053-2096` ve 2164-2176 iptal/take-over dallarıyla aynı biçimde kesilir; fark yok.
- **Hangi araçlar erken:** P0 içinde yalnız onay istemeyecek çağrılar. Karar, mevcut kapı fonksiyonunun kopyası değil **aynısı** ile ön kontrol edilir: `policy.rs:624` `computer_action_gate_with_target` (level, tool, args, hedef adı) sonucu `AutoAllowAudited` ise erken başlat, `RequireApproval` ise tur sonuna bırak. Bu bir **zamanlama** ön kontrolüdür, izin değil: içerideki gerçek kapı (policy.rs:1098-1203) her hâlükârda çalışır ve tek karar mercii olmaya devam eder.

### 1.4 Koruma: onay / sert sınıf / audit / untrusted değişmiyor

Erken yürütme aynı `execute_single_tool_with_goal` yolunu (tool_exec.rs:37) kullanır. Dolayısıyla `on_before_tool` (43-71), şema doğrulama (76-92), yüzey reddi (401-406), mod/preflight (417-432), onay ve audit (441-444 / policy.rs:1098-1203), sürücü kapısı (504-532 / computer_gate.rs:2014) ve `<untrusted_content>` sarması (668-669) aynen işler. Erken yürütme güvenlik modeline bir şey eklemez, bir şey kaldırmaz.

### 1.5 Kırılma riskleri (briefin (a)-(d) maddeleri dâhil)

| # | Risk | Neden | Önlem |
|---|---|---|---|
| A1 (a) | Aynı mesajda çok çağrı, sıra bozulması | sağlayıcı index değerleri karışık donebilir | katı index sırası; küçük index bitmeden büyük çalışmaz |
| A2 (b) | Onay beklerken akış durur | bugün onay yürütmenin içinde ve aynı task içinde bekliyor | yürütme ayrı task, drenaj devam; onay kartı model yazarken çıkar (UI riski: kullanıcı iki işi aynı anda görür, canlı doğrulama gerekir) |
| A3 (c) | Yetim sonuç / yetim eylem | eylem gerçekleşti ama transaction tur sonunda; tur düşerse satır yok | (i) her erken sonuç için `journal_step` (turn_loop.rs:771-788 deseni), (ii) kesilme/kapanış/breaker çıkışlarında `complete_tool_results` + `append_assistant_tool_turn` **önce** (streaming.rs:20-48 ve 51-74 desenleri), (iii) bilgisayar eyleminin audit satırı zaten kalıcı (policy.rs:1213-1241), kurtarma için iz kalır |
| A4 | Retry ile çift yürütme | akış koptu, yeniden deneme gelir, araç zaten çalıştı | retry koşuluna `!any_tool_executed` (streaming.rs:150) |
| A5 | on_after_model plugin listeyi değiştirir | 833-875 `Modify` yolu | kumo-hooks içinde bu nokta için hook varlığı sorgusu yok (queries.rs yalnız `list_plugin_tools`); additive sorgu eklenir ve hook varsa erken yürütme kapanır (fail-safe) |
| A6 | Kesilmiş turda eylemler | 798-831 bugün yürütme yok varsayıyor | önceden çalışan varsa önce persist, sonra `Truncated` dön |
| A7 | Identical-batch breaker bir tur geç kalır | imza akış bittikten sonra (1080) hesaplanıyor | aynı batch ikinci kez geliyorsa erken yürütme **prefix imza** ile kesilir: her tamamlanan çağrı, önceki batchin aynı prefixi ile karşılaştırılır |
| A8 | Ölçüm iddiası bozulur | `model_ms` ve `tool_ms` artık kesişir; turn_loop.rs:45-64 dokümanı duvar saatinin nereye gittiğini vaat ediyor | doküman güncellenir + bench alanı (`overlap_ms` veya `first_tool_start_offset_ms`); toplam = model + araç iddiası bırakılır |
| A9 | Olay sırası (UI) | `ToolCallStart` assistant satırı yazılmadan emit edilir | olay kimliği monoton; canlı turda doğrulanır |
| A10 | `turn_had_tool_call` erken | 877-879 boş yanıt koruması | erken yürütmede de set edilir |

### 1.6 Test planı

1. **Provider birimi (types.rs):** args iki chunk içinde gelir, tamamlanma yalnız ikinci chunkta; `{}` tek chunkta; kısmi JSON hiç; id yoksa `call_{idx}` eşleşmesi `into_tool_calls` ile birebir.
2. **SSE birimi:** mevcut `lib.rs:104-136` testindeki parçalı tool_call dizisine tamamlanma iddiası eklenir (openai ve anthropic).
3. **Gecikmeli mock:** `MockTurn` (kumo-provider/src/mock.rs:13-98) bugün chunkları beklemeden yazıyor (184-189). Additive alan/ctor ile chunk 1, bekleme, chunk 2 senaryosu; test, araç sonucunu akış bitmeden görür.
4. **Uçtan uca (kumo-agent/src/tests.rs hattı):** `MockProvider` + `SurfaceExternalTools` (tests.rs:355) + `SharedComputerControl` (tests.rs:4039 deseni). Doğrulanacaklar: (a) sıra korunur, (b) iptal edilen turda yürüyen eylem persist edilir, (c) provider hatası retry etmez, (d) breaker erken yürütmeyi kapatır, (e) Açık modda veya risk low iken erken çalışır, onay isteyen modda tur sonuna kalır.
5. **Regresyon:** mevcut 2150 test; özellikle `usage_meter` (tests.rs:538) ve `turn_completed` (617, 644) sayaçları değişmemeli.

### 1.7 Büyüklük

| Parça | Tahmin (satır) |
|---|---|
| types.rs tamamlanma API + testler | 40 + 60 |
| streaming.rs eşzamanlı drenaj + retry kuralı | 130 |
| turn_loop.rs 6 noktada cerrahi düzenleme | 120 net |
| kumo-hooks hook-varlığı sorgusu | 15 |
| mock gecikmeli tur | 30 |
| **Toplam** | **yaklaşık 400 satır** (+ 5-6 test dokunuşu), P0 ~2-3 gün |

### 1.8 Dürüst beklenti

Kazanç, tamamlanan çağrıdan **sonra** modelin ne kadar daha yazdığı ile sınırlı. Tek çağrılık yanıtta args genelde son chunklarda biter; geriye yalnız `finish_reason` ve usage kalır, yani onlarca ms. Asıl kazanç: (i) çok adımlı yanıtlarda erken tıklama, (ii) araç gecikmesinin sonraki turun bağlam kurulumuyla örtüşmesi, (iii) onay kartının model hâlâ yazarken çıkması. Freefalldaki gibi bir kat hız iddiası bu yapıya taşınamaz; A tek başına **ölçülmesi gereken küçük bir kazançtır** ve ölçüm zemini P0-A ile zaten kuruldu (`model_ms`, `tool_ms`).

## 2. Özellik B: anlık komut grameri (model çağrısı yok)

### 2.1 Yer: karar katmanının birebir paraleli

Bugün `decision_drive` (turn_loop.rs:599-634) tam olarak şunu yapıyor: model çağrısından önce, turun ilk adımında, kapıdan geçen sentetik bir eylem ve sonucu kalıcı assistant+tool transaction olarak yazılıyor (decision_drive.rs:860-918). Anlık gramer aynı iskeleti kullanır; tek farkı kararın modelden değil, **kullanıcının kendi cümlesinden** gelmesi.

| # | Dosya:satır | Değişiklik |
|---|---|---|
| 1 | yeni `crates/kumo-agent/src/fast_intent.rs` | saf ayrıştırıcı (metin -> niyet) ve `AgentLoop::fast_step` (`decision_step` ikizi) |
| 2 | turn_loop.rs:591-598 (karar bloğunun hemen öncesi) | `iteration == 0` ve `delegation_depth == 0` iken `fast_step` denenir |
| 3 | decision_drive.rs:415-428 deseni | hedef `computer-` sunucusu, botun kendi `mcp_servers` allowlistinden seçilir; başka sunucu adreslenemez |
| 4 | turn_loop.rs:991-1035 deseni | terminal bitiş: bizim ürettiğimiz tek satır yanıt assistant satırı olarak yazılır, `OnTurnEnd`, `maybe_compact` ve `TurnCompleted` aynı sırada çağrılır |
| 5 | lib.rs:79-120 ve kumod/src/options.rs:80-98 | aç/kapa anahtarı (`AgentConfig` alanı; proto değişikliği gerekmez) |
| 6 | lib.rs:251-270 (`AgentLoopInner`) | yalnız "again" için son niyet slotu (per-bot, TTL li) |

Neden `turn_entry::start_turn` değil: orada `TurnContext` ve per-bot kilit hazır ama journal/turn kaydı, audit için `turn_id` ve iptal kaydı tur içinde doğuyor (turn_entry.rs:97-175). Turu atlayan bir hızlı yol denetim satırını `turn_id` değerinden yoksun bırakırdı.

### 2.2 Gramer ve araç eşlemesi (güvenlik sınıfıyla)

| Komut | Araç (MCP adı) | Argüman | Bugünkü kapı sonucu | Karar |
|---|---|---|---|---|
| `scroll up/down [N]` | `scroll` | `direction`, `repeat` (middleware, schema.rs:201-233) | `requires_resolved_target` listesinde değil (policy.rs:601-607); Otomatik modda risk beyanı yoksa **sorar** | **P0.** Kullanıcı metni açık talimat olduğu için `risk:"low"` beyanı burada meşru; sert sınıf yok |
| `next/previous tab` | `hotkey` (`ctrl+tab` / `ctrl+shift+tab`) | `keys` | `requires_resolved_target` listesinde; hedef adı çözülemezse Otomatik modda **sorar** | **P1.** Son tıklama varsa `note_last_interaction` (computer_gate.rs:2213-2217) hedefi okur, o zaman sessiz geçer |
| `press <key>` | `press_key` | `key` | `requires_resolved_target` listesinde | **P1**, yalnız tek tuş beyaz listesi (Enter, Tab, Escape, oklar, PageUp/PageDown, F1-12); kombinasyon ve Win/Alt+F4 reddedilir |
| `zoom in/out` | yok | yok | bizim `zoom` aracı **ekran görüntüsü yakınlaştırma** (okuma sınıfı; mod.rs:75, wait_scroll.rs:2478), uygulama zoom değil | **Yapılmayacak** (bkz. §4) |
| `click` (çıplak) | `click` | hedef yok | `requires_resolved_target` listesinde, hedef yok, yani **sorar**; ayrıca ham koordinat yazma ve tıklama kapıda reddedilir (`COORDINATE_REFUSAL`, computer_gate.rs:2124-2126) | **P0 içinde reddedilir.** click <etiket> ancak son okumadaki elemanla çözülürse anlamlı; o iş zaten karar katmanının kapalı küme işi (decision_drive.rs:430-452) |
| `type ...` | `type_text` | `element_token` + `text` | `element_token` yoksa kapı **doğrudan reddeder**; hedef duyarlıysa (`is_password`) reddeder (2115-2136) | **P1/P2**, yalnız son okumadan çözülen Normal alan; asla parola/şifre sınıfı, asla sır |
| `open <app>` | `launch_app` | `app` (middleware argümanı sürücüye **aynen** geçiriyor, actions.rs:143-145) | `hard_class_for_tool` sınıf **üretmez** (policy.rs:375-379); Otomatik modda risk low beyanıyla **sessiz geçebilir** | **P2 ve asla risk beyanı yok** (her zaman onay). Süreç başlatma kod yürütme yüzeyidir |
| `again` | son niyetin tekrarı | yok | yok | **P2.** Bayat hedef riski; kapının taze-okuma kilidi ve take-over kuralları (computer_gate.rs:2098-2102) fail-closed korur |

Ayrıştırıcı kuralları (P0 sertliği): tam eşleşme (tüm metin komut), ek talimat varsa **modele düşer** (scroll down ve sayfayı özetle eşleşmez), Türkçe karşılıklar (aşağı kaydır, yukarı kaydır, sekmeye geç, yaz, aç), sayı ile tekrar (3 kez veya x3) ve makul sınır (en fazla 10). `regex` kumo-agent içinde zaten bağımlılık (Cargo.toml:24) ama düz string işlemleri tercih edilir.

### 2.3 Terminal mi, modele devam mı

- **Terminal (varsayılan):** eşleşme tam ve eylem kapıdan geçtiyse tur tek satır yanıtla kapanır (0 model çağrısı). Yanıt metni **araç sonucundan türetilir** (örneğin `post-state: observed-changed` satırı aynen taşınır), uydurulmaz.
- **Reddedildiyse de terminal:** kapının kendi ret metni yanıt olur; kullanıcı ne olduğunu görür, model gerekmez.
- **Belirsizse model:** eşleşme tam değil, birden çok niyet, ya da sunucu/sürücü yoksa hiçbir şey yapılmaz ve akış bugünkü gibi modele gider (decision_drive.rs:727-755 NotApplicable/Fallback deseninin aynısı).
- **Güvenlik ağı:** `run_turn` ve `start_turn` sözleşmesi (turn_entry.rs:14-64) değişmez; `SendMessageResponse` aynı kalır, istemci tur bitti olayını normal alır.

### 2.4 Koruma

- **Onay:** aynı `require_computer_action_approval` (policy.rs:1098-1203). Hızlı yol yeni bir kapı **eklemez**; yalnız `risk` beyanını, kullanıcının kendi metnine dayanarak ve **kapalı bir düşük-risk kümesi için** verir.
- **Sert sınıf:** eleman adı sınıfı (policy.rs:395-398) ve araç sınıfı (375-379) olduğu gibi çalışır; hızlı yol sınıfı **düşüremez**, yalnız sınıf yok + hedef çözüldü + risk low durumunda sessiz geçer.
- **Audit:** aynı tablo (policy.rs:1213-1241). Provenance ayrımı yeni kolon istemez: sentetik `tool_call_id` değeri **`fast_`** öneki taşır (karar katmanının `decision_` kuralı, decision_drive.rs:120 ve devamı) ve `tracing` satırında `driver="fast"` yazar.
- **`<untrusted_content>`:** sonuç zaten yüzey sonucu olarak sarılır (tool_exec.rs:668-669). Hızlı yolun kendi yanıt metni bizim metnimizdir; araç çıktısından gelen kısım sarmalıyla birlikte taşınır.
- **Prompt cache:** assistant ve tool satırları mesaj sonuna eklenir; sistem öneki dokunulmaz (ADR 0004).
- **Esc / iptal / take-over:** değişmez (`cancel_turn` control.rs:417-433; park ve epoch computer_gate.rs:2057-2096).

### 2.5 Kırılma riskleri

| # | Risk | Önlem |
|---|---|---|
| B1 | Yanlış eşleşme, kullanıcının istemediği eylem | tam eşleşme zorunlu; P0 kümesi yalnız scroll; `KUMO_FAST_INTENT=0` ve config anahtarı |
| B2 | Hızlı yolun onay atlama gibi okunması | risk beyanı yalnız açık düşük-risk kümesinde; `launch_app`, `type`, `click` beyan **etmez**; tek karar mercii kapı kodu olarak kalır |
| B3 | Kullanıcı metninden araç argümanına enjeksiyon | metin yalnız `text`, `app`, `keys` gibi alanlara **sınırlı** kopyalanır; JSON kaçışı ile çözülür; `text` audit satırında zaten maskelenir (policy.rs:1158) |
| B4 | Terminal turun model bağlamını bozması | assistant+tool transaction (decision_drive.rs:887-902 deseni) ve terminal assistant satırı; yapısal geçerlilik testleri (kumo-store/tests/messages.rs:233-338) |
| B5 | `again` ile bayat hedef | kapının taze-okuma kilidi ve epoch (computer_gate.rs:2088-2102); TTL (örneğin 60 sn veya aynı pencere koşulu) ve yalnız argümansız niyetler |
| B6 | Yanıt metninin şişmesi veya sır sızması | araç çıktısı zaten `post-state` özetli; yanıt uzunluğu sınırlı; `text` asla yanıta dökülmez |
| B7 | İki yönlü yetki (model ve gramer) çelişkisi | gramer yalnız `iteration == 0` ve tur başında; sonrası model |
| B8 | Protokol ve ts-rs maliyeti | `AgentConfig` (Rust içi) kullanılır; `ComputerConfig` alanı (proto, ts-rs, `apps/kumo-ui/src/generated/`) **eklenmez**; eklenmesi ayrı karar gerektirir |

### 2.6 Test planı

1. **Saf ayrıştırıcı:** her komut için niyet; ek talimatlı cümle `None`; Türkçe biçimler; `click` ve `zoom` `None`; sayı sınırı; boş ve çok uzun metin.
2. **Eşleme testi:** niyet -> `(tool_name, args)` tablosu; adlar `kumo_proto::COMPUTER_TOOL_ALLOWLIST` (mcp.rs:310-352) ile **doğrulanır**; yazım hatası sürücüde reddedilir.
3. **Kapı etkileşimi (harness gerektirmeyen saf test):** `computer_action_gate_with_target` üç mod için beklenen verdict: Açık auto, HerŞeyiSor ask, Otomatik + low auto, Otomatik + beyansız ask.
4. **Uçtan uca:** `MockExternalTools` veya `SurfaceExternalTools`, `SharedComputerControl` ve `FakeProvider` (computer_gate.rs:2866 deseni). Doğrulanacaklar: (a) `ModelProvider` **hiç çağrılmaz** (`MockProvider` kayıtlı istekler boş), (b) tek assistant+tool transaction yazıldı, (c) audit satırı `fast_` önekli `tool_call_id` ile, (d) onay reddedilirse yanıt ret metni, (e) belirsiz komutta model çağrılır.
5. **Regresyon:** `decision_drive` testleri (aynı `iteration == 0` bölgesi) ve `non_progress` / breaker testleri.
6. **Canlı:** gerçek sürücüyle `scroll down`; süre, audit satırı ve UI yanıtı (Definition of Done canlı maddesi).

### 2.7 Büyüklük

| Parça | Tahmin (satır) |
|---|---|
| `fast_intent.rs` (ayrıştırıcı + `fast_step`) | 200-240 |
| turn_loop bağlantısı + terminal bitiş yardımcısı | 40-60 |
| config (`AgentConfig` + kumod seçeneği) | 15 |
| testler | 200-260 |
| **Toplam** | **yaklaşık 450-550 satır**, P0 ~2 gün |

## 3. Katmanlı plan (ikisi birlikte)

| Katman | İçerik | Test | Risk | Bağımlılık |
|---|---|---|---|---|
| **P0-A0** | types.rs tamamlanma API | provider birimi | düşük | yok |
| **P0-A1** | gecikmeli mock + streaming eşzamanlı drenaj | uçtan uca | orta | A0 |
| **P0-A2** | turn_loop altı nokta: sıra, persist-first çıkışlar, retry kilidi | uçtan uca + regresyon | **yüksek** (transaction) | A1 |
| **P0-A3** | hook-varlığı sorgusu + breaker prefix koruması + ölçüm alanı | birim | orta | A2 |
| **P0-B0** | saf ayrıştırıcı (bağlantısız) | birim (hızlı, risksiz) | düşük | yok |
| **P0-B1** | `fast_step` + terminal bitiş, yalnız `scroll` | uçtan uca | orta | B0 |
| **P1** | `press_key` beyaz listesi, tab geçişi, son okumadan `type_text` (Normal alan) | uçtan uca + kapı | orta | B1 |
| **P2** | `again`, `open <app>` (onay zorunlu, bot allowlist), ölçüm genişletmesi | canlı | yüksek | P1 |
| **Yapılmayacak** | `zoom`, çıplak `click`, serbest metin yürütme | yok | yok | yok |

Sıra önerisi: B0 paralel, A0-A1-A2 sıralı, sonra B1. İki özellik farklı dosyalara yazdığı için (A: kumo-provider, streaming, turn_loop; B: fast_intent, config) iki ayrı yazıcıyla paralel gidebilir, ancak `turn_loop.rs` tek yazıcıya aittir.

## 4. Yapılmayacaklar (Freefallda var, bizde anlamsız veya tehlikeli)

1. **Ham piksel koordinatı** (Freefall koordinatı yalnız `find` ile bulunan hedefin yanında kabul ediyor). Bizim kapı koordinat tıklamasını ve yazmasını zaten reddediyor (`COORDINATE_REFUSAL`, computer_gate.rs:2124-2126) ve hedefleme `element_token` ile tazelik üzerine kurulu; koordinatı geri getirmek hedefleme modelini baştan yazmak demek.
2. **`zoom in/out` komutu.** Bizim `zoom` aracı ekran görüntüsü yakınlaştırması (okuma sınıfı); uygulama veya tarayıcı zoom işi `hotkey` işidir ve hedef çözümü gerektirir. Aynı ada farklı anlam yüklemek sessiz yanlış eylem üretir.
3. **Çıplak `click`.** Hedef yok, kapı sorar ya da reddeder; imlecin olduğu yere tıkla bizim güvenlik modelinde yok. click <etiket> ise karar katmanının kapalı küme işi; ikinci bir çözümleyici yazmak iki başlılık üretir.
4. **Odak alanı belirsizken `type`.** Kapı, `element_token` metadatası olmadan duyarlılığı sınıflandıramadığı için yazmayı reddediyor (2115-2136). Odaktaki alana yaz bunu delen bir istisna olurdu; parola alanı riski tam burada.
5. **Ses, menü çubuğu, macOS izinleri, Esc iki kez global durdurma.** Platforma özgü; bizde iptal (`cancel_turn`) ve take-over var. Global kısayol dinleyicisi işletim sistemi düzeyinde bir yetkidir, sessizce eklenmez.
6. **Dry-run / Guide / Background dördüncü modu.** Bizde üç mod, sert sınıf ve take-over zaten var; dördüncü mod durum matrisini çarpar ve sözleşmeye dokunur.
7. **Planlayıcı metnini ayrıştırıp eylem üretmek.** Freefallın satır satır hızı, modelin serbest metin yazmasına dayanıyor. Bizde eylem kanalı yapılandırılmış `tool_calls`; serbest metni eyleme çevirmek, modelin yazdığı her cümlenin çalışabilmesi demektir (enjeksiyon ve onaysız eylem yüzeyi). B yalnızca **kullanıcının kendi tur metnini** ayrıştırır.
8. **Anlık grameri MCP aracı olarak dış ajanlara açmak.** İkinci bir yetki yüzeyi; dış ajan zaten araç çağrısı üretebiliyor ve gramer ancak kullanıcı cümlesinde anlamlı.
9. **Ekrana sürekli kare akışı** (ScreenCaptureKit muadili). Bizde talep üzerine okuma, `revision` ve tek post-okuma var; sürekli akış IPC ve CPU maliyeti getirir, taze-okuma ve tek post-okuma değişmezini bozar.
10. **Freefallın tek koşuluk 736 ms ve 2.619 ms sayısını hedef koymak.** Kendi ölçümümüz tur, model ve araç sayaçlarıdır; altı saatin tamamı (dispatch, uygulama, geri bildirim) sürücü içinde ve sürücü ayrı crate, yani P0 kapsamı dışı.
11. **Dexter ve işaretçi modeli.** Freefallın point hattı; ayrı bir araştırma konusu, bu iki özelliğin parçası değil.

## 5. Uygulamadan önce netleşmesi gereken kararlar

1. **Hızlı yolun `risk` beyan yetkisi:** kullanıcının kendi cümlesi, Otomatik modda low beyanı sayılır mı? Öneri: yalnız kapalı küme (scroll, P1 içinde tab anahtarı), geri kalanı asla. Aksi hâlde Otomatik modda her hızlı komut onay sorar ve hız kazancı kaybolur.
2. **Terminal turun kullanıcı deneyimi:** kaydırdım biçiminde tek satır yeterli mi, yoksa kısa bir durum satırı (post-state) da gösterilsin mi?
3. **A içinde hangi araçlar P0:** öneri yalnız onay istemeyecek çağrılar; onay isteyen eylemler erken çalışsın mı, yoksa tur sonunda mı kalsın (onay kartının akış sırasında çıkması UI tarafında kafa karışıklığı üretir).
4. **Protokol alanı:** hızlı gramerin bot bazında kapatılabilmesi için `ComputerConfig` alanı (proto ve ts-rs) mı, süreç düzeyi anahtar mı? Öneri: P0 süreç düzeyi, P1 içinde bot alanı (proto değişikliği onaya tabi).
5. **A için ölçüm alanı:** `overlap_ms` mi, `first_tool_start_offset_ms` mi; bench raporunda hangisi okunacak.