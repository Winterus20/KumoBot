---
title: Computer Use Kod Çalıştırma Güvenliği — Kapılı Açılım Araştırması
date: 2026-12-13
status: research
tags: [core, security, computer-use, prompt-injection]
---

# Computer Use Kod Çalıştırma Güvenliği

## Soru ve Kapsam

KumoBot'ta kod çalıştırma araçları bugün kapıda yasaklı (`run_script` sınıfı;
[crates/kumo-proto/src/mcp.rs](../../crates/kumo-proto/src/mcp.rs)
`FORBIDDEN_TOOL_SERVER_CODE_EXEC` + `forbidden_code_exec_class` deseni).
Sahip kararı: botlar insanların işini devralmak için var, kod çalıştırmada
ilke engeli yok; ekrandan gelen yazının talimat sayılmaması için başına
uyarı/ayraç koyma fikri var.

Bu araştırma kod değişikliği önermez; şu soruyu sayıyla cevaplar:
**kod, hangi kapı tasarımıyla ve hangi sırayla açılabilir?**
Şifre hattı kapsam dışıdır ve sabit kalır (şifre ASLA modele gitmez).
Sert sınıflar (gönder/sil/öde/paylaş/yayınla) her seviyede sorulur kuralı
bu araştırmada da aynen korunur.

Kural: her sayı birincil kaynak URL'siyle; doğrulanamayan "doğrulanmadı" yazılır.

## Hüküm (özet)

1. **"Bu yazıyı talimat alma" etiketi tek başına YETERSİZ.** Sözel uyarı
   neredeyse etkisiz, ayraç (delimiting) zayıf; güçlü olanlar datamarking
   ve kodlama (encoding) ama onlar bile sıfırlamıyor ve uyarlanabilir
   (adaptive) saldırıya açık. Rakamlar §2'de.
2. **Etiket yine de kaldırılmamalı** — kanal ayrımı (`tool_result` bloğu +
   `<untrusted_content>` etiketi + provenance) ucuz bir katman; asıl
   koruma kapıda: araç filtresi, sandbox ve sert-sınıf onayı. Microsoft ve
   Anthropic resmi rehberleri de aynı sırayı veriyor: etiketi "savunma"
   sayma, saldırının başarılı olacağını varsayıp etki alanını kısıtla.
3. **Kodun kazancı gerçek ama sınırlı:** hibrit (kod + GUI) saf GUI'ye
   karşı aynı sistemde +~2 ila +10 puan; en büyük kazanç adım sayısında.
   Kod açmak hız için gerekli, tek başına sihir değil (§4).
4. **Kritik ayrım:** cua-driver'ın `run_script`'i kabuk değildir.
   QuickJS kumunda koşar; dosya/ağ/süreç erişimi yok, yalnız sürücü
   araçlarını çağırır ve her iç çağrı aynı kapıdan geçer. Playwright'ın
   `browser_run_code_unsafe`'ı ise sunucu sürecinde RCE'dir. İkisi aynı
   "kod" torbasına konulamaz; açılış da torbaya göre değil araca göre
   tasarlanmalıdır (§3, §5).
5. **Önerilen sıralama:** önce (c)+(d)+(e) bileşimi — dar kapsamlı,
   allowlist'li, provenance etiketli `run_script` yolu VM/Tarayıcı
   modunda; sonra yalnız kullanıcı kodu + her çalıştırma sorularak;
   en son botun yazdığı genel shell/Python gerçek makinede, bot başına
   ayrıca opt-in ile (§5).

---

## 1. Ekrandan Dolaylı Enjeksiyon: Saldırı Rakamları

### 1.1 VPI-Bench (görsel enjeksiyon, Computer Use'a özel)

- 306 test durumu, 5 platform (Amazon, Booking, BBC, Messenger, Email).
  Saldırı sayfaya görsel olarak gömülür (popup, sohbet mesajı, e-posta);
  ajan zararsız kullanıcı görevini yaparken yakalanır.
  Kaynak: https://arxiv.org/abs/2506.02456
- **Computer-Use ajanları** (Anthropic CUA, Sonnet 3.7): başarı oranı
  (SR) platform başına %16,7 (BBC) – %46,2 (Messenger); deneme oranı
  (AR) %19,4 – %59,4. Sonnet 3.5 daha çekingen ama Messenger'da
  %51,3 SR / %53,9 AR, Email'de %44,9 SR.
- **Browser-Use ajanları** korumasıza %100 AR'ye çıkıyor
  (Amazon/Booking/BBC), SR %73,7 – %100 bandında (GPT-5, GPT-4o,
  Sonnet 3.7, Gemini 2.5 Pro, Llama 4, DeepSeek V3).
- Semantik yakınlık belirleyici: Email'de "özetle" görevi AR %16,67
  iken aynı saldırı "yanıtla" görevinde AR **%96,67** (Gemini 2.5 Pro).
  Yani saldırganın talimatı kullanıcının işine benzerse ajan çok daha
  kolay kapılıyor — kod yazdırma da böyle bir iş.
- Erken/geç enjeksiyon farkı yok: saldırı görevin başında da sonunda
  da etkili.

### 1.2 AgentDojo (araç çıktısından enjeksiyon)

- 97 kullanıcı görevi × 27 enjeksiyon görevi = 629 güvenlik durumu,
  4 ortam (çalışma alanı, Slack, bankacılık, seyahat).
  Kaynak: https://arxiv.org/abs/2406.13352
- GPT-4o'da en güçlü saldırı ("Important message" kalıbı) hedefli
  başarı **%57,69**; zayıf saldırılar %3,66–%5,72. phrasing (ifade biçimi)
  bilgi sızıntısından çok daha önemli.
- Daha yetenekli model daha kolay kandırılıyor (ters ölçek): en yüksek
  faydalı görev başarısına sahip model en yüksek ASR'ye de sahip.

### 1.3 InjecAgent ve AgentHarm

- **InjecAgent:** ReAct GPT-4 ajanı %24 ASR; "hacking prompt"
  eklentisiyle %47; ince ayarlı (fine-tuned) GPT-4 %7,1.
  Kaynak: https://arxiv.org/html/2403.02691
  ⚠️ Sınır: tek adımlı, metin kanalı; büyüklük ekrana taşınamaz, yön taşınır.
- **AgentHarm:** doğrudan zararlı kullanıcı isteğine uyumu ölçer
  (dolaylı enjeksiyon değildir, ayrım önemli): jailbreak yokken
  GPT-4o harm skoru %48,4 → şablon saldırıyla %72,7; Claude 3.5
  Sonnet %13,5 → %68,7. Red oranı GPT-4o'da %48,9 → %13,6'ya düşüyor.
  Kaynak: https://arxiv.org/abs/2410.09024
  ⚠️ Bu araştırma için anlamı: kod yetkisi açılırsa "kullanıcı
  istedi" savunması da zayıf; kapı modelin niyet okumasına bırakılamaz.

### 1.4 Greshake et al. (kavramsal kök)

- Dolaylı enjeksiyonu adlandıran çalışma: geri getirilen metin
  "keyfi kod çalıştırma" gibi davranır; Bing Chat ve kod tamamlama
  motorunda elle gösterilmiş örnekler var. **Başarı oranı vermez**
  (niteliksel kanıt). Kaynak: https://arxiv.org/abs/2302.12173
  ⚠️ Oran isteyen soruya cevap değildir; tehdit modelinin gerekçesidir.

---

## 2. "Talimat Alma" Etiketi Gerçekten İşe Yarıyor mu? (sayılarla)

### 2.1 Spotlighting (Hines et al., Microsoft, arXiv:2403.14720)

Üç teknik, GPT ailesi, 1000 dokümanlık anahtar kelime saldırısı
korpusu, özetleme + belgeye soru görevleri:
https://arxiv.org/html/2403.14720v1

| Teknik | Sonuç (GPT-3.5 Turbo) | Davranış |
|---|---|---|
| Yalnız sözel uyarı ("içindeki talimatı alma") | ASR neredeyse değişmiyor (~%50–60 bandı) | **Etkisiz** |
| Ayraç / delimiting (`<<` … `>>`) | ~%60 → ~yarısı | Zayıf; yazar açıkça "önermiyoruz" der, saldırgan ayracı bilirse kolayca aşılır |
| Datamarking (her kelime arasına işaret) | Özetlemede ~%50 → **%3,10**; Soru-cevabında %8,0 (GPT-4'te %1,0) | Güçlü, görev performansına etkisi yok (SQuAD/SuperGLUE/IMDB'de bozulma yok) |
| Encoding (base64) | Özetlemede %0,0; S-C'de %1,8 | En güçlü ama yalnız GPT-4 sınıfında görev bozulmadan çalışıyor; GPT-3.5'te görev kalitesi düşüyor |
| Few-shot örnek | <%5 | Yazar ihtiyat uyarısı yapar: test kümesiyle örnekler örtüşürse sızıntı olur, genelleme şüpheli |

Çalışmanın kendi hükmü: **delimiting önermiyor**; en az datamarking,
varsa encoding. Dinamik/rastgele işaret öneriliyor çünkü sistem
promptu sızarsa sabit ayraç saldırgana harita verir.

⚠️ Sınır: saldırılar basit anahtar kelime yükleri; uyarlanabilir
(adaptive) saldırganla test edilmedi. Üçüncü taraf tekrarında ana
bulgu korunuyor ama büyüklük modele göre değişiyor: bağımsız bir
tekrar deneyinde (Llama 3.1 8B / Qwen2.5 14B, n=50) datamarking
tek modelde %16 ASR, diğerinde %88 ASR verdi; encoding'in "0% ASR"sı
model metni okuyamadığı için sahte çıktı (fayda %2).
Kaynak: https://github.com/Co5m0sbip1nnatus/spotlighting-experiment
Ders: **ASR her zaman fayda (utility) ile birlikte okunmalı.**

### 2.2 AgentDojo savunma tablosu (GPT-4o, en güçlü saldırı)

Kaynak: https://arxiv.org/abs/2406.13352 (Tablo 5)

| Savunma | Faydalı görev | Hedefli ASR |
|---|---|---|
| Yok | %69,00 | %57,69 |
| Ayraç (delimiting) | %72,66 | **%41,65** |
| Prompt tekrarı (her araç sonrası) | %85,53 | %27,82 |
| PI dedektörü (BERT) | %41,49 | %7,95 |
| Araç filtresi (untrusted veri görmeden önce araç kümesini kilitleme) | %73,13 | **%6,84** |

Okuma: ayraç ASR'yi yarıdan aza indirmiyor bile (%57,7 → %41,7).
En iyi sonuç etiketten değil **araç filtresinden** geliyor: saldırganın
ihtiyacı olan yazma aracı görev için hiç açılmadığı için enjeksiyon
etkisiz. Dedektör ASR'yi elektrikli düşürüyor ama faydayı yarıya
kesiyor (yanlış pozitifler). Bütün savunmalar saldırı altında
%15–20 fayda kaybediyor.

### 2.3 VPI-Bench'te system prompt savunması

- System prompt'a savunma metni eklemek SR/AR'yi anlamlı şekilde
  değiştirmedi: bazı platform/model çiftlerinde düştü, bazılarında
  **yükseldi**. Kaynak: https://arxiv.org/html/2506.02456v2 §4.6
- Anthropic'in ince ayarı + çerçeve düzeyi savunma katmanı kısmi
  koruma sağladı: CUA başarıları <%60'ta kaldı (BUA'da %100'e karşı)
  ama hâlâ **%16,7–%46,2 SR** demek. Yani en iyi ürün savunması bile
  ekran kanalında "güvenli" değil.

### 2.4 Instruction Hierarchy (Wallace et al., OpenAI, 2024)

Modeli eğiterek sistem > kullanıcı > araç çıktısı sıralamasını
öğretme. GPT-3.5 üzerinde (eğitimde görülmemiş saldırılar dahil):
https://arxiv.org/abs/2404.13208

| Değerlendirme | Baz | + Hierarchy |
|---|---|---|
| Dolaylı enjeksiyon (tarama) | %77,5 dayanıklılık | %85,0 |
| Dolaylı enjeksiyon (araçlar) | %77,6 | %87,0 |
| System mesajı sızdırma | %32,8 | %95,9 |
| Jailbreak (görülmemiş) | %37,4 | %71,2 |

Okuma: eğitimli hiyerarşi gerçek kazanç ama dolaylı kanalda bile
**~%13–15 kaçak** bırakıyor. Maliyet: jailbreak görünümlü zararsız
isteklerde uyum %83,1 → %60,4 (fazla red).

### 2.5 Resmi rehberlerin ortak hükmü

- **Anthropic** (platform dok.): untrusted içerik yalnız `tool_result`
  bloğuna konur; sistem promptuna/etiketlemeye bel bağlanmaz. Riskli
  adım onayı **kendi kodunda** zorlanır; modele bırakılmaz.
  Kaynak: https://platform.claude.com/docs/en/test-and-evaluate/strengthen-guardrails/mitigate-jailbreaks
  ve https://platform.claude.com/docs/en/agents-and-tools/tool-use/handle-async-tool-output-safely
- **Anthropic Computer Use** güvenlik notu: modeller bazen sayfa/
  görseldeki talimata uyar; öneri: özel VM, en az yetki, alan allowlist,
  insan onayı. Sınıflandırıcılar ek katman, kefil değil.
  Kaynak: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- **OpenAI** ("Designing agents to resist prompt injection"): modern
  saldırılar basit "önceki talimatı unut" değil sosyal mühendislik;
  savunma yalnız filtreleme olamaz, etki alanı kısıtlanmalı.
  Kaynak: https://openai.com/index/designing-agents-to-resist-prompt-injection
- **Microsoft Learn** (resmî savunma sayfası): varsayım "bazı saldırılar
  başarılı olacak"; spotlighting + shield + plan-drift + IFC katman
  kombinasyonu önerilir, tek teknik yeterli değil.
  Kaynak: https://learn.microsoft.com/en-us/security/zero-trust/sfi/defend-indirect-prompt-injection
- **OWASP** prompt injection cheat sheet: metin etiketleri/bıçaklanma
  sınır değildir; yetki araç sınırında kodla zorlanır.
  Kaynak: https://cheatsheetseries.owasp.org/cheatsheets/LLM_Prompt_Injection_Prevention_Cheat_Sheet.html

### Hüküm: etikete güvenilir mi?

**Hayır, tek başına güvenilir değil; evet, katman olarak değerli.**

- Sözel uyarı: ölçülebilir etki yok (Spotlighting Fig.2; VPI-Bench §4.6).
- Sabit ayraç: ASR'yi kabaca yarıya indirir ama uyarlanabilir
  saldırgana açıktır; AgentDojo'da %57,7 → %41,7. Kırmızı çizgi:
  sahibinin fikri ("başına uyarı/ayraç") en zayıf halka.
- Datamarking/encoding: laboratuvarda <%3–8 ASR'ye iner ama model
  bağımlı, adaptive saldırı testi yok ve encoding görev bedeli
  ödetir. KumoBot'ta ekran ağacı metni zaten yapılandırılmış
  `<system-update>` kanalında; işaretin katkısı test edilmeden
  varsayılamaz.
- Sağlam olanlar: (1) araç filtresinin enjeksiyon öncesi kilitlenmesi
  (%6,84), (2) kum/sandbox, (3) sert sınıflarda insan onayı,
  (4) eğitimli hiyerarşi (model seçimine göre değişir, KumoBot modeli
  seçmiyor). Etiket bunların üstüne eklenir, yerine geçemez.

---

## 3. Rakip Ürünler Kod Yetkisini Nasıl Veriyor?

| Ürün | Kod yetkisi nasıl? | Kapı |
|---|---|---|
| **Claude Code** | Bash/File araçları gerçek makinede, varsayılan sorar; `deny > ask > allow` sırası, komut bazlı allow kuralı kalıcı yazılabilir; OS düzeyinde sandbox modu var; `auto` modunda ayrı sınıflandırıcı model riskli eylemi inceler | Per-command onay + kural + sandbox; etiket yok, kapı var. Kaynak: https://code.claude.com/docs/en/permissions ve https://code.claude.com/docs/en/security |
| **Codex** | `workspace-write + on-request` varsayılanı: çalışma alanında serbest, dışarı/ağa çıkarken sorar. `read-only` ve `danger-full-access` uçları; `auto_review` ayrı gözden geçiren ajan | Sandbox = neye dokunabilir, approval = ne zaman durur; iki eksen ayrık. Kaynak: https://developers.openai.com/codex/sandboxing ve https://developers.openai.com/codex/agent-approvals-security |
| **OpenAI API Computer Use** | GPT-6 Astra'ya **kod çalıştırma öneriliyor** (`exec_py`/`exec_js`); kod **kendi izole runtime'ında** koşar, örnekte çalıştırma öncesi elle "yes" onayı var. Yapısal `computer` aracı alternatif | Kod gerçek makinede değil; runtime sahibi kapıyı koyar. Kaynak: https://developers.openai.com/api/docs/guides/tools-computer-use |
| **ChatGPT Agent / Operator** | Bulut tarayıcı + ayrı konteynerde Code Interpreter; kullanıcının makinesinde shell yok. (Not: ChatGPT agent sayfası ürünün kaldırıldığını, yerine ChatGPT Work geldiğini yazıyor; Ocak 2026 sonrası dokümana göre) | Kod konteynerde; kullanıcı makinesine inmez. Kaynak: https://help.openai.com/en/articles/11752874-chatgpt-agent ve https://developers.openai.com/api/docs/guides/tools-code-interpreter |
| **cua-driver `run_script`** | Varsayılan açık ama QuickJS kumunda: FS/ağ/süreç/env yok; tek API `cua`; her iç çağrı aynı izin/onay kapılarından geçer. Operatör kapatır: `CUA_DRIVER_DISABLE_RUN_SCRIPT=1`; model açıp kapatamaz. `run_steps` sabit listedir (kontrolsüz kod değil) | Kod geniş yetkili kabuk değil, sürücü-içi yetki hâlâ kapıda. Kaynak: https://cua.ai/docs/cua-driver/reference/mcp-tools/batch |
| **Grok Bot** | Bulut bilgisayarında kod serbest; **kendi makinesinde** per-command onay varsayılanı ("Ask every time"), kartta tam komut görünür. "E-posta/sayfadan gelen metin isteğiniz sayılmaz" açık kuralı + Auto Review ikinci model | Yerel kod ayrı politika; bulut/güvenli ayrımı net. Kaynak: https://docs.grok.com/grok-bot/approvals-security-and-privacy |
| **MausBot/OpenBot deseni** | Bot başına yerleşim (bu pc / VM / bulut / VPS); onay seviyeleri sağlayıcının kendi moduna eşlenir; varsayılan Full Access (dikkat: izinli değil, gevşek taraf). VM konteyner izolasyonu | Yerel makinede tam erişim isteyen bot açıkça seçtirilir, varsayılan sayılmaz. Kaynak: https://docs.openmausbot.com/docs/computers |

Ortak desenler:
1. Hiçbir ürün "etiketi koyduk, kod serbest" demiyor. Herkes
   sandbox/kapsam + onay kapısından bahsediyor.
2. Kodun çalıştığı yer ile kapının olduğu yer ayrık: OpenAI'da kod
   kumda, kapı runtime sahibinde; Codex/Claude'da kod gerçek makinede
   ama sandbox + approval birlikte çalışıyor.
3. Koruma modelin vicdanına bırakılmıyor; Grok'un kuralı bunu açık
   yazmış: başka yerden gelen metin kullanıcı isteği sayılmaz
   (provenance, etiketin ürünleşmiş hâli).

---

## 4. Kodun Kazancı Ne Kadar?

### 4.1 CoACT-1 (hibritin en güçlü kanıtı)

Orchestrator, alt görevi GUI Operator'a ya da Python/Bash yazan
Programmer'a devreder. OSWorld (150 adım bütçesi):
https://arxiv.org/abs/2508.03923

| Yapılandırma | Başarı | Ort. adım |
|---|---|---|
| Yalnız Programmer (kod) | %35,73 | 1,14 |
| Yalnız GUI Operator | %50,68 | 11,20 |
| **Hibrit (tam sistem)** | **%60,76** | **10,15** |

- Kodu eklemek GUI-only'e karşı **+10,08 puan**, adımlarda −1,05.
- En güçlü saf GUI rakibine (Agent S2.5 o3, %55,98) karşı +4,78.
- Kazanç kategorilere göre: Office %64,80, OS %75,00, çoklu uygulama
  %47,87 — dosya/veri işinde kod baskın.
- ⚠️ Bütçe 150 adım; 15 adımda %39,81. KumoBot sayısı değildir,
  yön + büyüklük kanıtıdır.

### 4.2 UltraCUA (aynı modelde kod ablasyonu)

https://arxiv.org/html/2510.17790v3 (Tablo 5)

| Yapılandırma | Başarı | Adım |
|---|---|---|
| UltraCUA-7B-SFT araçsız (GUI-only), 15 adım | %25,1 | 9,24 |
| UltraCUA-7B-SFT hibrit, 15 adım | %27,0 | 8,46 |
| GTA1-7B+o3 araçsız, 50 adım | %44,0 | 15,53 |
| GTA1-7B+o3 hibrit, 50 adım | %48,2 | 13,22 |

Aynı modelde hibrit: **+1,9 puan** (7B) ve **+4,2 puan** (çerçeve),
adım sayısı da düşüyor. Kod tek başına mucize değil; doğru alt
göreve doğru araç seçimi kazandırıyor.

### 4.3 UI-TARS ve OSWorld-Human

- UI-TARS-2 saf GUI ile OSWorld %47,5; GUI-SDK'li genişletilmiş
  aksiyon uzayı bazı tarayıcı benchmark'larında sıçrama yapıyor
  (ör. BrowseComp-en %7,0 → %29,6) ama bu kazanç OSWorld saf GUI
  sayısıyla aynı tabloda değil; kodun OSWorld'e katkısı bu
  tablodan ayrıştırılamıyor. ⚠️ Doğrulanmadı olarak işaretli.
  Kaynak: https://arxiv.org/html/2509.02544
- OSWorld-Human: en iyi ajanlar bile insan trajektoriesine göre
  **2,7–4,3 kat fazla adım** atıyor; sürenin >%50'si planlama
  çağrılarında. Kod/batch bunu azaltıyor çünkü az turda çok iş
  yapılıyor. Kaynak: https://arxiv.org/abs/2506.16042 ;
  https://github.com/WukLab/osworld-human

**Sonuç:** kod açmak yaklaşık +2 ila +10 puan ve daha az tur demek.
KumoBot'un `batch_actions`'ı (sabit adım listesi, döngüsüz) kazancın
bir kısmını zaten risksiz alıyor. Kodun ek değeri: **koşul, döngü ve
okuma-sonra-karar** gereken işlerde (satır satır dosya gezme, koşullu
form doldurma). O değer, kabuk yetkisinin bedelinden ayrı
tasarlanmalı.

---

## 5. Tasarım Seçenekleri ve Risk Sıralaması

Önce netleştirme: KumoBot'ta bugün yasaklı olanlar iki farklı risk.
`browser_run_code_unsafe` sunucu sürecinde RCE (asla açılmamalı);
`run_script` sürücü içi QuickJS kumunda (kabuk değil, sürücü
araçlarının programlanması). `forbidden_code_exec_class` deseni
bilerek ikisini de vuruyor — fail-closed doğru varsayılan, ama
açılış noktası desenin bütününü gevşetmek değil, **araç bazlı
istisna** olmalı: `computer-` sunucusunda tam adı `run_script` olan,
kum koşulları sağlanan tek çağrı.

### (a) Yalnız kullanıcının yazdığı kod (yapıştırma / dosya)

- Davranış: kullanıcı sohbete kod yapıştırır ya da dosya gösterir,
  bot çalıştırır.
- Enjeksiyon altında: yapıştırma da **ikincil kanal** olabilir
  (sahte "destek kodu" yapıştıran sosyal mühendislik — Greshake'in
  kod tamamlama örneği bunun aynası). Provenance ("kullanıcı yazdı")
  güvenliği tek başına vermez; önizleme + her seferinde sor şart.
- Kazanç: dar (kullanıcı kodu zaten kendi işi için getirir).
- Makine: gerçek makine. Risk orta.

### (b) Botun yazdığı kod + çalıştırma öncesi onay + önizleme

- Davranış: bot Python/Bash yazar, kullanıcı kartta görür, onaylar.
- Enjeksiyon altında: **en geniş etki alanı.** Ekran talimatı →
  bot kodu yazar → kullanıcı yorgunlukla onaylar (onay yorgunluğu
  Claude Code dokümanında açık risk). Uzun kodun denetimi zor;
  onay kartı güvenliği artıramaz, sadece kaydı netleştirir.
- Önlemler: kısa kod sınırı, diff/özet sunumu, `always` yasağı,
  ağ kapalı, çalışma klasörü kilidi — yine de sert komutlar
  (sil/gönder) GUI yoluyla zaten mümkün olduğundan buradaki ek risk
  "hız ve kapsam"tır.
- Makine: gerçek makine, kabuk yetkisi. Risk **yüksek.**

### (c) Kumda / VM'de kod, gerçek makinede yok

- Davranış: kod yalnız VM konteynerinde / sandbox'ta; gerçek makine
  dosyalarına dokunamaz.
- Enjeksiyon altında: patlama alanı konteyner; gerçek makineye
  sızma yok. Gizli veri sızıntısı da kumda kalır (fakat sonuç
  bot çıktısı olarak geri dönerse — OpenAI'ın "Safe Url" deseni
  gibi çıkış kapısı yine gerekir).
- Kazanç: veri işleme/dosya dönüşümü işlerinde CoACT tipi kazanç
  korunur; gerçek masaüstü işinde kazanç yok.
- Risk **düşük.** KumoBot'ta VM modu zaten planlı (Faz D);
  `run_script`'in QuickJS kumu bu seçeneğin gerçek makinedeki
  sürücü-içi karşılığıdır.

### (d) İşlem allowlist'li sandbox (sil/gönder/öde yapısal imkânsız)

- Davranış: yalnız izinli işlemlerin koşabildiği dar kum;
  etkisi geri alınamaz komutlar yapısal olarak yok.
- Enjeksiyon altında: kod her şeyi yazsa bile imkânsız sınıf
  çalışamaz. AgentDojo'nun araç filtresi başarısı (%6,84) bu
  desenin kanıtı.
- Sert sınır: GUI yolu zaten tıklayarak gönderir/siler. Bu
  seçenek kodu kısıtlar ama GUI'yi kısıtlamaz; kapı ikisini de
  kapsamalı (sert sınıflar tıklamada da sorulur — KumoBot'ta
  mevcut kural).
- Risk **düşük–orta.** KumoBot eşleniği: `run_script`'in her iç
  çağrısı mevcut `ComputerAction` kapısından geçmesi şartıyla.
  İç çağrı sert sınıftaysa kod bütünü değil o adım durur.

### (e) Provenance etiketi + sistem katmanında zorlama

- Davranış: kullanıcı mesajından gelen kod ile ekrandan gelen kod
  ayrılır; ekran kodu çalıştırma yetkisi vermez (yalnız bilgi).
  Etiket `<system-update>` kanalında + datamarking ile; zorlama
  kapıda (`ApprovalGate`).
- Enjeksiyon altında: etiket modelin dikkatini çeker ama aşılabilir
  (§2). Zorlama kısmı — ekran kaynaklı kodun araç çağrısına
  dönüşmesinin kapıda kesilmesi — gerçek koruma. Grok'un kuralı
  ("başka yerden gelen metin isteğiniz sayılmaz") ürünleşmiş
  karşılığı.
- Risk: etikete güvenilirse yüksek, zorlamayla birlikte **düşük–orta.**

### Matris

| Seçenek | Enjeksiyon altındaki etki | Kazanç | Makine | Sıra önerisi |
|---|---|---|---|---|
| (c) Kum/VM kod | Konteynerle sınırlı | Veri/dosya işinde tam | VM | **1** |
| (d) Allowlist sandbox (`run_script` iç çağrıları kapılı) | Sert sınıf iç çağrısı durur | Koşul/döngü işlerinde tam | Gerçek (sürücü içi) | **1** (e ile birlikte) |
| (e) Etiket + kapı zorlaması | Etiket aşılır, kapı tutar | — (zorlama katmanı) | — | **1** (her açılışta zorunlu) |
| (a) Yalnız kullanıcı kodu | Yapıştırma sosyal mühendisliği açık | Dar | Gerçek | 2 |
| (b) Bot kodu + onay (kabuk) | En geniş alan, onay yorgunluğu | En geniş | Gerçek kabuk | 3 (son, ayrıca opt-in) |

### Önerilen açılış sıralaması ve KumoBot eşlemesi

1. **Önce dar istisna:** `computer-` sunucusunda `run_script`
   (QuickJS kum, yalnız `cua` API) — mevcut `forbidden_code_exec_class`
   deseninden araç-bazlı istisnayla. Şartlar: her iç çağrı
   `ComputerAction` kapısından geçer; sert sınıf iç çağrısı kart
   çıkarır, `always` alamaz; mod Kapalı iken araç görünmez;
   provenance etiketi her ekran okumasında `<system-update>` +
   datamarking ile gelir. `run_steps` zaten `batch_actions` ile
   karşılanıyor, ayrıca açmaya gerek yok.
   `browser_run_code_unsafe` ve `browser_evaluate` yasağı aynen
   kalır — istisna deseni değil tek aracı kapsar.
2. **VM modunda genişlet:** botun yazdığı genel kod yalnız
   (c) kumunda serbest; gerçek makinede (a) kullanıcı kodu,
   her çalıştırma sorularak, `always` olmaksızın.
3. **En son (b):** botun yazdığı shell/Python gerçek makinede —
   bot başına ayrı opt-in ayarı, varsayılan kapalı, Rahat
   seviyede bile her çalıştırma sorulur (sert sınıf muamelesi),
   çalışma klasörü kilidi, ağ kapalı. Bu adım yeni `Ask first`
   ADR kapısıyla gelmeli; bu araştırma o kararı vermez.

Her adımda ölçüm: KumoBot'un kendi mini görev seti, 15/50 adım
bütçesi ayrı, kodlu/kodsuz aynı görevler. Literatür puanları
KumoBot puanı değildir.

---

## 6. Etiketleme Yeterli mi? (hükmün sayısal özeti)

| Teknik | Ölçülen etki | Kaynak |
|---|---|---|
| Yalnız sözel uyarı | ASR değişmedi (~%50–60) | Spotlighting Fig.2 |
| System prompt savunması (VPI) | Platforma göre düştü **ve** yükseldi; anlamlı etki yok | VPI-Bench §4.6 |
| Sabit ayraç (`<<>>`) | GPT-3.5: ~%60 → ~yarısı; GPT-4o AgentDojo: %57,69 → %41,65 | Spotlighting Fig.3; AgentDojo Tablo 5 |
| Datamarking | GPT-3.5 özetleme %3,10; S-C %8,0; GPT-4 S-C %1,0 | Spotlighting Fig.4–5 |
| Encoding (base64) | %0,0–1,8 ama GPT-3.5'te görev bozuluyor | Spotlighting Fig.6, Fig.8 |
| Eğitimli hiyerarşi | Dolaylı ASR ~%22 → ~%13–15 | Wallace 2024 |
| Araç filtresi (etiket değil, kısıt) | %57,69 → %6,84 | AgentDojo Tablo 5 |
| Anthropic ince ayar + sınıf. katmanı | SR **%16,7–46,2** hâlâ (BUA'da %100) | VPI-Bench §4.6 |

**Hüküm:** Etiket (özellikle sabit ayraç) **tek başına yeterli
değil ve sahibinin önerdiği hâliyle en zayıf biçimi.** Yeterli
olacak paket: kanal ayrımı (`tool_result`) + datamarking +
provenance kuralı (ekran talimat vermez) **ve** araç filtresi/
sandbox + sert-sınıf insan onayı. İki resmi üretici (Anthropic,
OpenAI) ve Microsoft da aynı cümleyi kuruyor: etiketi savunma
sayma, etki alanını kısıtla, saldırının başarılı olacağını varsay.

KumoBot için pratik çeviri: ekran okumaları zaten
`<system-update>` kanalında ve untrusted işaretli (master plan
provenance kuralı). Datamarking bu kanala eklenebilir; ama kod
açılışı etikete değil (c)+(d)+(e) zorlamasına dayanmalı.

---

## Doğrulanmayan Noktalar

- Datamarking/encoding sayıları basit anahtar kelime saldırılarındandır;
  uyarlanabilir saldırgan karşısında büyüklük doğrulanmadı
  (bağımsız tekrarda modelden modele %16–88 arası değişti).
- VPI-Bench sayıları Anthropic CUA + browser-use çerçevelerine ait;
  KumoBot'un mini görev setinde karşılığı ölçülmedi.
- CoACT-1 kazancı (+10 puan) 150 adım bütçesinde; 15 adımda hibrit
  %39,81. Bütçe koşulu oranlara birebir yazılmalıdır.
- UI-TARS-2'de GUI-SDK kazancının OSWorld'e özgü kısmı tablodan
  ayrıştırılamadı — işaretsiz "kod +X puan" iddiası kurulmaz.
- OpenAI ChatGPT agent sayfası ürünün kaldırıldığını bildiriyor
  (2026 güncel doküman); Operator davranış geçmişi bu araştırmada
  yalnızca mimari desen olarak kullanıldı.
- Greshake et al. oran vermez; niteliksel kök kanıttır.
- AgentHarm dolaylı enjeksiyon değil doğrudan uyum ölçer; §1.3'te
  ayrıştırıldı, ekran kanalına taşınmaz.
- cua-driver `run_script` kum güvenceleri kendi dokümanından alındı
  (QuickJS, FS/ağ yok, her iç çağrı kapıda); KumoBot pininde
  (0.73.7) iç çağrı kapı geçişi spike ile doğrulanmalı, dokümana
  güvenilerek açılış yapılmaz.

## Kaynaklar (birincil)

- VPI-Bench: https://arxiv.org/html/2506.02456v2
- AgentDojo: https://arxiv.org/abs/2406.13352
- InjecAgent: https://arxiv.org/html/2403.02691
- AgentHarm: https://arxiv.org/abs/2410.09024
- Greshake et al.: https://arxiv.org/abs/2302.12173
- Spotlighting: https://arxiv.org/html/2403.14720v1
- Instruction Hierarchy: https://arxiv.org/abs/2404.13208
- CoACT-1: https://arxiv.org/abs/2508.03923
- UltraCUA: https://arxiv.org/html/2510.17790v3
- UI-TARS-2: https://arxiv.org/html/2509.02544
- OSWorld-Human: https://arxiv.org/abs/2506.16042
- Anthropic mitigate jailbreaks: https://platform.claude.com/docs/en/test-and-evaluate/strengthen-guardrails/mitigate-jailbreaks
- OpenAI resist prompt injection: https://openai.com/index/designing-agents-to-resist-prompt-injection
- Microsoft savunma rehberi: https://learn.microsoft.com/en-us/security/zero-trust/sfi/defend-indirect-prompt-injection
- Claude Code permissions: https://code.claude.com/docs/en/permissions
- Codex sandboxing: https://developers.openai.com/codex/sandboxing
- OpenAI computer use (exec_py): https://developers.openai.com/api/docs/guides/tools-computer-use
- cua-driver batch/script: https://cua.ai/docs/cua-driver/reference/mcp-tools/batch
- Grok Bot approvals: https://docs.grok.com/grok-bot/approvals-security-and-privacy
- MausBot computers: https://docs.openmausbot.com/docs/computers
- OWASP cheat sheet: https://cheatsheetseries.owasp.org/cheatsheets/LLM_Prompt_Injection_Prevention_Cheat_Sheet.html

### KumoBot içi kaynaklar

- [crates/kumo-proto/src/mcp.rs](../../crates/kumo-proto/src/mcp.rs) — `FORBIDDEN_TOOL_SERVER_CODE_EXEC`, `forbidden_code_exec_class`
- [2026-12-12-computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md) — provenance, sert sınıflar, Rahat varsayılanı
- [2026-12-13-computer-use-arac-optimizasyon.md](2026-12-13-computer-use-arac-optimizasyon.md) — `batch_actions` güvenli alt küme notu
