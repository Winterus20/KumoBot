---
title: Computer Use Rakip Fark Analizi — KumoBot ile 2026 Birincil Kaynak Karşılaştırması
date: 2026-12-13
status: research
tags: [core, security, mcp, acp, bots, ui]
---

# Computer Use Rakip Fark Analizi (2026-12-13)

## Soru / Amaç

Önceki günün master planındaki (`2026-12-12-computer-use-master-plan.md`) rakip tablosunu bayat saymadan,
her ekseni **birincil kaynak** (resmî doküman / resmî duyuru / resmî repo) ile yeniden ölçmek:
bilgisayar kimin, izolasyon, erişilebilirlik ağacı mı piksel mi, sandbox/VM, insan devralma/onay,
çoklu ajan paralelliği, benchmark (adım bütçesiyle), fiyat/erişilebilirlik, platformlar.

**Kural:** ikincil blog bu dosyada kanıt değildir. Metinden çıkarılamayan sayı "doğrulanmadı" yazılır.
Koşulsuz tek sayı benchmark iddiası yapılmaz; her puan adım bütçesi / sürüm / çaba ayarıyla birlikte verilir.

## Yöntem

- Birincil sayfalar 2026-12-13'te çekildi (aşağıdaki Kaynaklar bölümü).
- KumoBot tarafı yalnız `brain/state.md` Computer Use maddeleri + `brain/log/2026-12-13-*.md`
  günlüklerinden alındı; kod tahmini yok.
- "doğrulanmadı" = birincil kaynak metninde bulunamadı (görsel grafik içi sayı, adım bütçesi eksik vb.).

## KumoBot'un Güncel Hâli (2026-12-13, state + günlükler)

| Konu | Durum | Kanıt |
|---|---|---|
| Faz A (tarayıcı modu), Faz B (kapı), Faz C (native sürücü köprüsü + Devral/Esc/kare) | Kapandı; PR #26 squash merge + `v0.1.0-pre-alpha.9` | [state.md](../state.md) satır 11, 21 |
| Faz D3 görsel girdi borusu | Kapandı: ephemeral, store'a yazılmaz, fail-closed yetenek kapısı, varsayılan kapalı (bot opt-in `visual_input`) | [state.md](../state.md) satır 19; [master plan Wave 3](2026-12-12-computer-use-master-plan.md) |
| Faz D4 VM | Yalnız iskelet: `kumo-computer` crate + supervisor stub (fail-closed) + `VmSessionInfo`/`VmPower`. **VM provision yok** | [2026-12-13-faz-d-hazirlik günlüğü](../log/2026-12-13-computer-use-faz-d-hazirlik.md) |
| D1/D2 (gerçek VM) | Kapıda bekliyor: Hyper-V rolü kurulu değil, admin oturumu + ≥50 GB boş alan (C:'de 22 GB) | aynı günlük, SPIKE-D satırı |
| Sürücü topolojisi | `mcp --direct` tek süreç (daemon kavramı kalktı); 63 araç, Calculator post-state canlı PASS | [state.md](../state.md) satır 19 |
| Otomatik başlatma | Bot bilgisayar aracı kullanınca oturum kendiliğinden açılır; tur sonu `Off`'a iner; manuel Başlat butonları kalktı | [2026-12-13-computer-otomatik-baslatma günlüğü](../log/2026-12-13-computer-otomatik-baslatma.md) |
| Devral + girdi kilidi + odak | `WM_LBUTTONDOWN` anında devral (40/34 ms ölçümü), `Esc` acil devral, ayrı hook iş parametresi, `win_focus` gerçek ön-plan doğrulaması; canlı Windows PASS, fiziksel girdi yutma yalnız insan eliyle doğrulanır | [2026-12-13-computer-use-devral-kilit-odak günlüğü](../log/2026-12-13-computer-use-devral-kilit-odak.md) |
| Middleware + senkron | Ortak `computer_middleware`; küçük sayaç `ui_tree_revision`; `get_window_state` `content_only`/`exclude_offscreen`; sentetik `batch_actions`; kullanıcı kontroldeyken proxy tüm bilgisayar araçlarını bloklar | [state.md](../state.md) satır 15 |
| Bot geri bildirim araçları | Pano okuma/yazma allowlist'e açıldı (yazma = mutasyon), `compact` okuma modu, `wait_for_window`, `list_screens` (fiziksel DPI), caption → anlatım balonu, `scroll_into_view` son-okuma screenshot'ı; dal `feat/computer-feedback-tools` (yerel commit) | [2026-12-13-bot-geri-bildirim-araclari günlüğü](../log/2026-12-13-bot-geri-bildirim-araclari.md) |
| CAPTCHA politikası | Kullanıcı kararı: bot kademeli dener (Kademe 1-2 kendisi, Kademe 3 üçüncü taraf varsayılan kapalı opt-in, Kademe 4 insana devreder). Bu bir **politika kararıdır; canlı uygulama kanıtı günlüklerde yok** | [master plan CAPTCHA bölümü](2026-12-12-computer-use-master-plan.md) |
| OSWorld / eşdeğer benchmark puanı | **Doğrulanmadı** — KumoBot için birincil kaynakta koşullu puan yok | — |
| Platformlar | Canlı doğrulama Windows'ta PASS. macOS/Linux canlı kanıtı **doğrulanmadı** (sürücü cua tarafında çok platformlu, KumoBot tarafında kanıt Windows) | [state.md](../state.md) satır 11 |

Bağlam (master plandan, değişmedi): bot bilgisayarı ayarı = Kapalı / Tarayıcı / Bilgisayarım / Sanal Makine;
varsayılan izin Rahat; `<system-update>` üzerinden provenance; her eylemde post-state doğrulama
(cua tıklaması `effect=unverifiable` olduğu için başarı post-ekran durumuyla ölçülür).

## Ana Karşılaştırma Matrisi (özet)

| Sistem | Bilgisayar kimin? | A11y ağacı / piksel | Paralellik | En güncel koşullu benchmark |
|---|---|---|---|---|
| Anthropic Claude (API + Code/Cowork) | API: senin ortamın; ürün: gerçek masaüstün | API: piksel (screenshot/zoom) | Üründe 1 oturum kilidi | Sonnet 4.5 OSWorld-Verified %61,4 (100 adım); Opus 5.5 OSWorld 2.1 %81,8 partial |
| OpenAI Codex (ChatGPT app) | Gerçek masaüstün | Piksel (screenshot) | Çoklu ajan ürün yönü; masaüstü tek | GPT-5.3-Codex OSWorld-Verified %64,7 (xhigh) |
| Google Gemini 2.5 CU / Mariner | API: senin tarayıcın/VM'in; Mariner: senin Chrome'un | Piksel (screenshot + URL) | Mariner: 10 göreve kadar paralel | Mariner WebVoyager %83,5 (Aralık 2024, tek ajan); Gemini 2.5 CU sayıları grafik içi — doğrulanmadı |
| Microsoft Copilot Vision / Copilot Studio CUA | Vision: senin ekranın (görür, tıklamaz); Studio: senin makinen / Cloud PC havuzu | Vision: görsel; Studio: her adımda screenshot | Cloud PC havuzu otomatik ölçek | **Doğrulanmadı** (birincil OSWorld puanı yok) |
| CUA (trycua) | Sürücü: senin gerçek makinen; Spaces/Lume: VM'ler | **İkisi birden**: piksel + UIA/AX/AT-SPI ağacı | Sürücü başına oturum; Spaces çoklu imleç | **Doğrulanmadı** (Cua Bench kendi görevleri için) |
| MausBot / OpenMausBot | Seçimlik: bu bilgisayar / yerel VM / bulut / kendi VPS'in | CUA sınırı + canlı ekran | Bot + sohbet başına yer seçimi | **Doğrulanmadı** |
| OpenBot (CopilotKit) | Linux konteyner (tarayıcı+shell); masaüstü varsayımı yok | Chromium DOM + shell (masaüstü piksel değil) | Paylaşılan / kişi başına / bot başına (Isolated) | **Doğrulanmadı** |
| Grok Bot | Hesabına ait **tek paylaşılan bulut bilgisayarı** | Bulut ekranı (piksel akışı) | Bot başına ekran, paralel; ekran ≠ güvenlik sınırı | **Doğrulanmadı** |
| **KumoBot** | Gerçek makinen (Bilgisayarım) / tarayıcı / VM iskeleti (henüz provision yok) | **Ağaç öncelikli** (`get_window_state`) + post-state screenshot; görsel girdi opt-in | Bot başına kimlik (`computer-<8>`); aynı masaüstünde çok bot paralelliği **doğrulanmadı** | **Doğrulanmadı** |

Her satırın ayrıntısı ve kaynak URL'si aşağıdaki sistem bloklarındadır.

## Sistem Blokları

### 1) Anthropic — Claude Computer Use (API) + Claude Code / Cowork (ürün)

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | API: model doğrudan bağlanmaz; senin container/VM'in çalıştırır. Ürün: kullanıcının gerçek masaüstü | https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool ; https://code.claude.com/docs/en/computer-use |
| İzolasyon / sandbox | API referansı Docker + Xvfb sanal ekran; "dedicated VM or container with minimal privileges" önerisi. Ürün (CLI): gerçek masaüstü, sandbox değil — engelleyici uyarı metniyle | aynı iki URL |
| A11y / piksel grounding | API tamamen piksel: `computer_toolset_20260801` 17 üye (screenshot, zoom, left_click koordinatla...). Koordinatlar screenshot piksel uzayında. Ürün de screenshot yolu | https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool |
| İnsan devralma / onay | API: sonuçları classifier tarar, injection şüphesinde modele "gerçekten sen mi istedin" dedirtir; sonuçsal eylemlerde insan onayı önerilir. Ürün CLI: uygulama başına oturum onayı (`Allow for this session`), kategori seviyeleri (view-only / click-only / full), sentinel uyarılar, `Esc` durdurur, tek oturum kilidi | aynı iki URL |
| Çoklu ajan paralelliği | Ürün CLI: **aynı anda tek oturum** bilgisayar kilidini tutar; ikinci oturum hata alır. API tarafı paralellik **doğrulanmadı** | https://code.claude.com/docs/en/computer-use |
| Benchmark (koşullu) | Sonnet 4.5: OSWorld-Verified **%61,4** — metodoloji: resmî OSWorld-Verified çerçevesi, **100 max adım**, 4 koşunun ortalaması. Opus 5.5: OSWorld 2.1 **%81,8 partial** (tablo etiketi "partial"; adım bütçesi sayfada yazmıyor → **doğrulanmadı**). Sonnet 4.6 OSWorld grafiği yalnız görsel → sayı **doğrulanmadı** | https://www.anthropic.com/news/claude-sonnet-4-5 ; https://www.anthropic.com/claude-opus-5-5 ; https://www.anthropic.com/news/claude-sonnet-4-6 |
| Fiyat / erişilebilirlik | Sonnet 4.6 $3/$15 (girdi/çıktı, M token); Opus 5.5 $4/$20, cache read $0,20. Ürün computer use: Pro/Max/Ultra (CLI dokümanı); Cowork/Code/Dispatch duyurusu 23 Mar 2026 | https://www.anthropic.com/news/claude-sonnet-4-6 ; https://www.anthropic.com/claude-opus-5-5 ; https://code.claude.com/docs/en/computer-use ; https://claude.com/blog/dispatch-and-computer-use |
| Platformlar | API: senin ortamın (Linux referans). Ürün CLI: **macOS 14+ only**; Desktop: macOS + Windows | https://code.claude.com/docs/en/computer-use |

### 2) OpenAI — Codex Computer Use (ürün) + API + (eski) Operator/CUA

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | Ürün: kullanıcının gerçek masaüstü (ChatGPT desktop app, Work/Codex). API: senin driver'ın / partner sandbox (Browserbase, Daytona, E2B...) | https://developers.openai.com/codex/computer-use ; https://developers.openai.com/api/docs/guides/tools-computer-use |
| İzolasyon / sandbox | Ürün: uygulama onayları + OS izinleri ayrı katmanlar; terminal ve ChatGPT'nin kendisi otomatize edilemez. API örnekleri izole runtime + driver allowlist'i | aynı iki URL |
| A11y / piksel | Screenshot + mouse/keyboard (piksel). macOS'ta Screen Recording + Accessibility izinleri "görmek ve tıklamak için" istenir; a11y **ağacı modele girdi olarak sunulduğu birincil metinde yazmıyor** → ağaç iddiası doğrulanmadı | https://developers.openai.com/codex/computer-use |
| İnsan devralma / onay | Uygulama başına izin promptu, "Always allow" listesi, hassas eylemde ek izin; görev her an durdurulabilir / devralınabilir. Windows: ön planda çalışır, fareyi kapar. macOS: arka plan + **Locked Use** (kilitliyken geçici açma, yerel giriş algılanırsa yeniden kilitleme) | https://developers.openai.com/codex/computer-use |
| Çoklu ajan paralelliği | Codex app blogu "çok ajanı paralel yönetme"yi ürün yönü olarak anlatır; masaüstü computer use'un aynı makinede eşzamanlı çok oturumu **doğrulanmadı** | https://openai.com/index/introducing-gpt-5-3-codex/ |
| Benchmark (koşullu) | GPT-5.3-Codex: OSWorld-Verified **%64,7 (xhigh)**; GPT-5.2-Codex %38,2, GPT-5.2 %37,9 (aynı tablo). Adım bütçesi blogda yazmıyor → **doğrulanmadı**. Tarihsel: CUA (Ocak 2025) OSWorld %38,1 — güncel ürün puanı yerine geçmez | https://openai.com/index/introducing-gpt-5-3-codex/ ; https://openai.com/index/computer-using-agent |
| Operator / ChatGPT Agent durumu | Birincil OpenAI sayfası: Operator 17 Tem 2025'te ChatGPT agent'a tam entegre oldu, bağımsız site kapanıyor. 2026'da agent modunun kaldırıldığına dair ikincil iddialar var ama bu dosyada kanıt sayılmadı → güncel durum **birincil kaynakta doğrulanmadı** | https://openai.com/index/introducing-operator |
| Fiyat / erişilebilirlik | Codex computer use: desteklenen bölgelerde ChatGPT Work + Codex (ücretli planlar). API: Responses token ücreti, screenshot = image input | https://developers.openai.com/codex/computer-use ; https://developers.openai.com/api/docs/guides/tools-computer-use |
| Platformlar | Ürün: macOS + Windows. Linux masaüstü ürün **doğrulanmadı** | https://developers.openai.com/codex/computer-use |

### 3) Google — Gemini 2.5 Computer Use (API) / Project Mariner

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | API: senin loop'un çalıştırır — "build your own agent loop locally with Playwright or in a cloud VM with Browserbase". Mariner: senin Chrome sekmen (deneysel uzantı) | https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ ; https://blog.google/technology/google-deepmind/google-gemini-ai-update-december-2024 |
| İzolasyon / sandbox | API'de sandbox senin sorumluluğun (Playwright/Browserbase VM önerisi). Modelin kendisi iade eder, istemci uygular | https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ |
| A11y / piksel | Piksel döngüsü: girdi = istek + screenshot + aksiyon geçmişi (+ URL function response olarak). Çıktı UI aksiyonu (click/type...). A11y ağacı girdi olarak **yazmıyor** | aynı URL |
| İnsan devralma / onay | Model yanıta onay isteği gömebilir (ör. satın alma); adım başına, model dışı per-step safety service; CAPTCHA aşma gibi yüksek riskli eylemlerde reddetme/onay belirtme geliştirici ayarı | aynı URL |
| Çoklu ajan paralelliği | Mariner (I/O 2025): **aynı anda 10 göreve kadar** ajan sistemi. Bu, Mariner ürününe ait sayıdır; Gemini 2.5 CU API paralelliği **doğrulanmadı** | https://blog.google/technology/google-deepmind/gemini-universal-ai-assistant |
| Benchmark (koşullu) | Mariner: WebVoyager **%83,5** — "tek ajan kurulumu" (Ara 2024). Gemini 2.5 CU: Online-Mind2Web / WebVoyager / AndroidWorld grafikleri ve Browserbase koşusu (~%70+ doğruluk, ~225 sn gecikme grafik alt metninde) — adım bütçesi ve tam sayılar metinde yok → sayısal ayrıntı **doğrulanmadı**. Desktop OS kontrolü için optimize değil (blog açık yazar) | https://blog.google/technology/google-deepmind/google-gemini-ai-update-december-2024 ; https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ |
| Fiyat / erişilebilirlik | Gemini 2.5 CU: public preview (AI Studio + Vertex AI). Mariner güncellemesi: ABD'de Google AI Ultra aboneleri | https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ ; https://blog.google/technology/google-deepmind/gemini-universal-ai-assistant |
| Platformlar | Tarayıcı öncelikli, mobil UI'da güçlü; **desktop OS seviyesinde optimize değil** | https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ |

### 4) Microsoft — Copilot Vision (tüketici) ≠ Copilot Studio Computer Use (kurumsal)

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | Vision: senin gerçek ekranın, ama **ajan değil** — Microsoft açık yazar: "doesn't act for you... won't click, type, or scroll". Studio CUA: üç yer — hosted browser (Edge), Cloud PC pool (Windows 365 for Agents), kendi Windows makinen (Power Automate kaydı) | https://support.microsoft.com/en-us/microsoft-365-copilot/get-started-vision-microsoft-365-copilot ; https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use ; https://learn.microsoft.com/en-us/microsoft-copilot-studio/configure-where-computer-use-runs |
| İzolasyon / sandbox | Studio: ajan sandbox'ı içinde Microsoft-hosted bulut tarayıcı; Cloud PC Entra-joined + Intune kayıtlı. Kendi makinen için "dedicated machines" + least-privilege önerisi | https://learn.microsoft.com/en-us/microsoft-copilot-studio/agents-experience/computer-use-overview ; https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use |
| A11y / piksel | Studio: her adımda screenshot al, analiz et, uygula döngüsü (piksel). Vision: paylaşılan ekranı gerçek zamanlı analiz (sesli sohbet içinde) | https://learn.microsoft.com/en-us/microsoft-copilot-studio/guidance/agent-tools ; https://support.microsoft.com/en-us/microsoft-365-copilot/get-started-vision-microsoft-365-copilot |
| İnsan devralma / onay | Studio: human supervision ayarı — zararlı talimat algılanırsa Outlook üzerinden gözden geçiren kişiye gider, yanıt gelmezse süre sonunda run durur. Kimlik bilgileri: maker-provided veya end-user; Power Platform şifreli veya Azure Key Vault | https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use |
| Çoklu ajan paralelliği | Cloud PC pool: iş yüküne göre otomatik ölçeklenen havuz. Eşzamanlı ajan sayısı sınırı **doğrulanmadı** | https://learn.microsoft.com/en-us/microsoft-copilot-studio/configure-where-computer-use-runs |
| Benchmark | Birincil OSWorld puanı **doğrulanmadı** (Microsoft sayfalarında yok) | — |
| Fiyat / erişilebilirlik | Studio computer use Mayıs 2026'da GA: adım başına **5 Copilot Credits**, premium modelde 15. Modeller: OpenAI CUA + GPT-6 Sol (GA), Claude Sonnet 4.5 (GA), Sonnet 4.6 / Opus 4.6 (experimental, premium). Cloud PC pool test sohbetinde faturalandırılmaz, tenant başına 50 saat ücretsiz kotası sayfada yazar. Vision: Copilot lisansı veya M365 Personal/Family/Premium | https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use ; https://learn.microsoft.com/en-us/microsoft-copilot-studio/use-cloud-pc-pool ; https://learn.microsoft.com/en-us/microsoft-copilot-studio/whats-new |
| Platformlar | Studio hedef makine: Windows (kendi makinen / Cloud PC). Vision: Windows/web masaüstü paylaşımı + mobil kamera | https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use ; https://support.microsoft.com/en-us/microsoft-365-copilot/get-started-vision-microsoft-365-copilot |

### 5) CUA — trycua/cua (cua-driver + Lume + Spaces + Bench)

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | cua-driver: **senin gerçek makinen** (VM gerekmez, standalone). Lume: Apple Silicon'da yerel macOS/Linux VM. Spaces: kendi makinelerindeki VM'ler veya kendi bulut hesabın (AWS/GCP/Modal) | https://github.com/trycua/cua |
| İzolasyon / sandbox | SDK sandbox'ları: lokal VM/konteyner, gVisor konteyner örneği (`cua sb create ubuntu`). Spaces oturumları Keyvault üzerinden onay sonrası erişim | https://github.com/trycua/cua |
| A11y / piksel | **İkisi birden, birincil kaynakta açık:** pencere pikselleri + UIA/MSAA ağaçları + AX/AT-SPI; piksel tıklamada önce UIA hit-test, canvas/WebGL'da Win32 girdiye düşüş; sentetik ajan imleci gerçek fareden ayrı boyanır | https://github.com/trycua/cua/blob/main/blog/inside-windows-computer-use.md ; https://github.com/trycua/cua/blob/main/blog/inside-linux-computer-use.md |
| İnsan devralma / onay | Spaces: "Multiplayer — her birinizin kendi imleci; adım at, sonra geri ver". Sürücü katmanında onay modeli sürücüye değil üst ajan/ürüne ait → sürücüye özgü onay **doğrulanmadı** | https://github.com/trycua/cua |
| Çoklu ajan paralelliği | Spaces çoklu imleç/çoklu ajan aynı masaüstü. Sürücü oturum sayısı sınırı **doğrulanmadı** | https://github.com/trycua/cua |
| Benchmark | Cua Bench kendi görev/trajectory sistemi; birincil OSWorld puanı **doğrulanmadı** | https://github.com/trycua/cua |
| Fiyat / erişilebilirlik | Repo lisansı MIT (Spaces + Driver Bench: FSL-1.1-MIT, 2 yıl sonra MIT). Spaces: bireysel ücretsiz, Pro $18/ay, Teams $30/koltuk/ay | https://github.com/trycua/cua |
| Platformlar | Driver: macOS, Windows, Linux. Lume VM: Apple Silicon. Spaces uygulaması: macOS 26+ (installer) | https://github.com/trycua/cua |
| Not | Deprecated paketler listesi uzun ve `cuabot` "known security issues — do not run" uyarısıyla işaretli; pin + checksum disiplini (KumoBot Faz C kararı) bu yüzden doğru yön | https://github.com/trycua/cua |

### 6a) MausBot / OpenMausBot

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | Bot başına açık seçim: **Bu bilgisayar / Yerel VM / Boat bulut / Kendi VPS'in**. Aynı bot, sohbet başına farklı yerde çalışabilir (Advanced mode) | https://docs.openmausbot.com/docs/computers |
| İzolasyon | Tablo açık: Bu bilgisayar = **None**; Yerel VM = konteyner masaüstü; Bulut = hosted remote desktop; VPS = SSH üstü hardened konteyner. Yerel kontrol "bundled CUA boundary" üzerinden | https://docs.openmausbot.com/docs/computers ; https://docs.openmausbot.com/docs/computers/local-computer |
| A11y / piksel | Canlı Screen paneli + CUA sınırı yazar; grounding detayı (ağaç oranı) doküman sayfasında **doğrulanmadı** | https://docs.openmausbot.com/docs/computers |
| İnsan devralma / onay | Sign-in kartı: bot şifre istemez; **Take control** ile insan girer, **Done** ile iade. Kaydedilmiş/1Password girişinde `fill_login` — MausBot yazar, bot parolayı görmez. Preview ≠ izin vurgusu açık | https://docs.openmausbot.com/docs/computers |
| Çoklu ajan paralelliği | Her bot/sohbet kendi yerinde **aynı anda** çalışabilir (doküman örneği: aynı bot bir sohbette yerel, diğerinde bulut) | https://docs.openmausbot.com/docs/computers |
| Benchmark | **Doğrulanmadı** | — |
| Fiyat / erişilebilirlik | Bu dosyada birincil fiyat sayfası çekilmedi → **doğrulanmadı** | — |
| Platformlar | Windows PC / Mac ödünç verme + lend akışı dokümanda; Linux VPS BYO. Tam platform matrisi **doğrulanmadı** | https://docs.openmausbot.com/docs/computers |

### 6b) OpenBot (CopilotKit)

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | OpenBot'un **Linux konteyneri** (Chromium + shell + `/workspace`). "Masaüstü uygulaması" varsayımı yok; Windows masaüstü bilgisayarı deneysel ve kapalı (blog açık yazar) | https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer ; https://github.com/CopilotKit/OpenBot |
| İzolasyon | Merdiven: masaüstünde **paylaşılan tek konteyner** (tüm botlar) → ekip sürümünde kişi başına → Isolated bot kendi token'ıyla tek konteyner; `COMPUTER_RUNTIME=runsc` (gVisor) opsiyonu. Paylaşılan mod Kubernetes değerlendirmesinde "PoC only" diye işaretli, bir botun komutu diğerinin dosyasını okuyabilir uyarısı README'de | https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer ; https://github.com/CopilotKit/OpenBot |
| A11y / piksel | Masaüstü piksel grounding yok; tarayıcı (Chromium profil/bot) + shell. Yani eksen rakiplerden farklı: "kendi bilgisayarı" = tarayıcı bilgisayarı | https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer |
| İnsan devralma / onay | Tek gateway: hedefi çöz → politika (Cedar) → audit yaz → çalıştır. Fail-closed üç kuralı. Gönder/sil/paylaş/postala/öde = her zaman sorar; login/2FA/CAPTCHA'da insan sürer, CAPTCHA **asla çözülmez**, yalnız uzunluk loglanır | https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer |
| Çoklu ajan paralelliği | Aynı gateway üzerinden birden çok bot; izolasyon modu seçimine bağlı (paylaşılan/kişi/Isolated) | https://github.com/CopilotKit/OpenBot |
| Benchmark | **Doğrulanmadı** | — |
| Fiyat / erişilebilirlik | Uygulama şablonu MIT; **CopilotKit Intelligence ayrı lisanslı** (yerel kişisel kullanım ücretsiz lisans, k8s değerlendirme trial, production lisanslı). OpenBot for Business erken erişim | https://github.com/CopilotKit/OpenBot |
| Platformlar | Masaüstü istemci: Mac (arm64 + Intel) + Windows x64; web, iOS, Android, Slack, Teams ön yüzleri; backend Kubernetes (EKS/AKS/GKE) veya tek Docker imajı | https://github.com/CopilotKit/OpenBot |

### 6c) Grok Bot (xAI)

| Eksen | Bulgu | Birincil kaynak |
|---|---|---|
| Bilgisayar kimin | Hesaba ait **kalıcı tek bulut bilgisayarı**; tüm botlar aynı makineyi paylaşır (çerez/oturum/dosya/CLI kimlikleri ortak) | https://docs.grok.com/grok-bot/computer-and-apps |
| İzolasyon | Kullanıcılar arası donanım izolasyonu sıkı; **botlar arası sınır yok** — her botun kendi ekranı var ama ekranlar "separate work surfaces, not separate security boundaries" diye açık yazar | https://docs.grok.com/grok-bot/computer-and-apps |
| A11y / piksel | Bulut ekranı akışı (canlı önizleme); ağaç/piksel oranı dokümanda **doğrulanmadı** | https://docs.grok.com/grok-bot/computer-and-apps |
| İnsan devralma / onay | Canlı önizlemede devralma; SSO/passkey/**geçilemeyen CAPTCHA**/başka cihaz onayı/QR/banka doğrulamasında bot bilgisayarı insana devreder. Vault kör doldurma: bot değeri görmez. Yerel bilgisayar ayrı politika: varsayılan her komutta sor | https://docs.grok.com/grok-bot/computer-and-apps |
| Çoklu ajan paralelliği | Birkaç bot kendi ekranında **paralel** çalışabilir; tek bot tek ekranda tek computer-use görevi koşar | https://docs.grok.com/grok-bot/computer-and-apps |
| Benchmark | **Doğrulanmadı** | — |
| Fiyat / erişilebilirlik | Bu çalışmada birincil fiyat sayfası çekilmedi → **doğrulanmadı** | — |
| Platformlar | Bulut bilgisayarın OS'i dokümanda yazmıyor → **doğrulanmadı**. Yerel taraf: Mac/Windows bilgisayarı ayrı politika | https://docs.grok.com/grok-bot/computer-and-apps |

## Benchmark Karşılaştırması (koşullarıyla)

| Sistem / model | Skor | Benchmark + sürüm | Adım bütçesi | Kaynak |
|---|---|---|---|---|
| Claude Sonnet 4.5 | %61,4 | OSWorld-Verified | 100 max adım, 4 koşu ortalaması | https://www.anthropic.com/news/claude-sonnet-4-5 |
| Claude Opus 5.5 | %81,8 **partial** | OSWorld **2.1** (Verified değil) | **Doğrulanmadı** (sayfada yazmıyor) | https://www.anthropic.com/claude-opus-5-5 |
| GPT-5.3-Codex | %64,7 | OSWorld-Verified | **Doğrulanmadı** (blog tablosunda yok; "xhigh" çaba ayarı) | https://openai.com/index/introducing-gpt-5-3-codex/ |
| OpenAI CUA (tarihsel, Oca 2025) | %38,1 | OSWorld (orijinal) | Adım bütçesi grafikte değişken; tek sayı koşulsuz verilemez | https://openai.com/index/computer-using-agent |
| Project Mariner (Ara 2024) | %83,5 | WebVoyager (tarayıcı görevi) | Tek ajan kurulumu (adım sayısı yazmıyor) | https://blog.google/technology/google-deepmind/google-gemini-ai-update-december-2024 |
| Gemini 2.5 Computer Use | Grafik içi (Online-Mind2Web ~%70+, ~225 sn) | Web/mobil kontrol benchmark'ları | **Doğrulanmadı** | https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/ |
| Microsoft Studio CUA / Vision | — | — | — | **Doğrulanmadı** (birincil puan yok) |
| CUA / MausBot / OpenBot / Grok Bot / KumoBot | — | — | — | **Doğrulanmadı** |

Uyarı: OSWorld-Verified ≠ OSWorld 2.1 ≠ orijinal OSWorld. %81,8 partial (2.1) ile %64,7 Verified'i
doğrudan "X, Y'den 17 puan önde" diye okumak yanlış olur; sürüm + adım bütçesi + çaba ayarı aynı olmayınca
sıralama kurulmaz. Bu dosya bu yüzden koşulsuz sıralama vermez.

## En Büyük Farklar (büyüklüğüyle)

### Fark 1 — Model yeteneği ekseni: KumoBot'un puanı yok, frontier modellerin var

- En güncel doğrulanabilir koşullu sayılar: Sonnet 4.5 %61,4 (100 adım, 4 koşu) ve GPT-5.3-Codex %64,7 (xhigh).
- KumoBot tarafında birincil OSWorld puanı **yok** (bkz. KumoBot tablosu). Fark burada sayısal değil, **kanıt asimetrisi**:
  rakip model skorunu ilan ediyor, KumoBot canlı field kanıtı (63 araç, Calculator post-state) veriyor.
- Etki: ürünün "hangi modelle koştuğu" KumoBot'ta kullanıcı seçimi (çok-sağlayıcılı mimari); skor,
  KumoBot'un kendi ölçümü değil kullanılan modelin public skoru olur. Kendi mini görev setiyle koşullu ölçüm yapılmadan
  bu eksende fark iddiası kurulamaz (master plan ölçüm disipliniyle aynı hüküm).

### Fark 2 — "Bilgisayar kimin" ekseni: üç farklı felsefe, KumoBot MausBot tarafına yakın

- **Gerçek masaüstün:** Claude (ürün), Codex, KumoBot Bilgisayarım, MausBot "Bu bilgisayar" (izolasyon: None).
- **Bulut/sandbox bilgisayar:** Grok Bot (hesaba tek paylaşılan bulut), MausBot bulut/VPS, OpenBot konteyneri,
  Microsoft Cloud PC pool, Gemini API loop'u (senin Browserbase VM'in).
- **İkisi de seçimlik:** yalnız MausBot dört yerleşimi bot/sohbet başına sunuyor (yerel VM dahil).
- KumoBot'un yeri: Bilgisayarım canlı (gerçek makine) + Sanal Makine **iskelet** (provision yok, Hyper-V spike kapıda).
  Yani bu eksende KumoBot, MausBot'un 4 yerleşiminden 1,5'ine sahip; bulut/VPS yerleşimi Faz E'de, ayrı kararla gelir.

### Fark 3 — Grounding ekseni: KumoBot + CUA ağaçlı, frontier ürünler piksel

- Anthropic API, OpenAI ürün/API, Gemini 2.5 CU ve Microsoft Studio: birincil metinde **piksel/screenshot döngüsü**.
- KumoBot (cua-driver üstünden) ve CUA'nın kendisi: **ağaç + piksel birlikte**; KumoBot'ta ağaç birincil
  (`get_window_state`, `ui_tree_revision`), screenshot post-state doğrulamada + opt-in görsel girdide.
- Büyüklük iddiası kurulamaz (KumoBot OSWorld puanı yok) ama mimari fark yapısal: ağaç tarafı canvas'ta kör,
  piksel tarafı profesyonel yoğun ekranda grounding'de zayıf (master plan literatür özeti). KumoBot'un
  `compact` + `scroll_into_view` screenshot zinciri ve perception catalog'u (henüz yayımlanmadı — günlük) bu
  eksenin canlı parçaları.

### Fark 4 — İnsan kontrolü ekseni: KumoBot'un Devral mekaniği rakiplerde birebir yok

- Ortak desen: SSO/passkey/CAPTCHA/banka adımında bot durur, insan yapar (Claude, Grok, MausBot, OpenBot hepsi).
- KumoBot'un üstüne koydukları (günlük kanıtlı): ekran üstü **alt-orta Devral hapı** (`WM_LBUTTONDOWN`, 40/34 ms),
  donanım `Esc` acil devral, ayrı hook iş parametresiyle girdi kilidi, `bot_driving` dışındaki durumlarda kilitlememe,
  odağı doğrulanmış `win_focus`. Rakiplerin birincil dokümanında bu düzeyde mekanik detay **yok** (toggle'ın
  kendisinin KumoBot kararı olduğu master planda açıkça yazıyor).
- Karşı fark: rakiplerde **CAPTCHA asla çözülmez**. KumoBot kararı bilinçli sapma (bot kademeli dener);
  politika kararı var, canlı uygulama kanıtı yok. Bu eksende fark = politika farkı, kanıt farkı değil.

### Fark 5 — İzolasyon dürüstlüğü ekseni: "ekran ≠ sınır"u açık yazanlar vs. bot-başına-sınır vaadi

- Grok Bot ve OpenBot (shared mode) kendi dokümanında açık yazar: paylaşılan bilgisayarda botlar birbirinin
  dosyasına/oturumuna erişebilir; ekran güvenlik sınırı değildir.
- MausBot "Bu bilgisayar = izolasyon None" diye tabloya yazar.
- KumoBot: bot başına `computer-<8>` kimlik + holder kilidi var; aynı gerçek masaüstünde **çok botun eşzamanlı
  paralelliği ve botlar arası sınır iddiası doğrulanmadı**. Sanal Makine (gerçek sınır) henüz iskelet.
- Büyüklük: bu eksende önde olan "en izole" değil, **sınırını doğru ilan eden**. KumoBot'un ilan dili
  (iskelet olduğu, D1/D2 kapıda olduğu) bu dürüstlük sınıfına giriyor; ama ürün iddiası olarak
  "her bota kendi bilgisayarı" cümlesi VM provision gelmeden kurulamaz.

### Fark 6 — Fiyat/erişilebilirlik desenleri (sayılarla)

| Desen | Örnek | Kaynak |
|---|---|---|
| Token başına API | Sonnet 4.6 $3/$15, Opus 5.5 $4/$20 (M token) | https://www.anthropic.com/news/claude-sonnet-4-6 ; https://www.anthropic.com/claude-opus-5-5 |
| Adım başına kredi | Microsoft Studio: 5 Copilot Credits/adım (premium 15) | https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use |
| Abonelik içi | Claude ürün: Pro/Max/Ultra; Codex: Work/Codex ücretli planlar; Mariner: ABD Ultra | https://code.claude.com/docs/en/computer-use ; https://developers.openai.com/codex/computer-use ; https://blog.google/technology/google-deepmind/gemini-universal-ai-assistant |
| Açık lisans + kendi altyapın | cua-driver MIT; OpenBot şablonu MIT ama Intelligence ayrı lisanslı; MausBot/Grok/KumoBot fiyat **doğrulanmadı** | https://github.com/trycua/cua ; https://github.com/CopilotKit/OpenBot |

## Hangi Rakip Hangi Eksende Önde

| Eksen | Önde olan | Gerekçe (birincil) |
|---|---|---|
| Koşullu benchmark (doğrulanabilir, güncel) | Anthropic + OpenAI (model bazında) | 100 adım %61,4 / xhigh %64,7 — ikisi de ham sayı değil, koşullu (bkz. Benchmark tablosu) |
| API olgunluğu (piksel toolset) | Anthropic (17 üyeli toolset + classifier) ve OpenAI (driver SDK + partner sandbox'lar) | https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool ; https://developers.openai.com/api/docs/guides/tools-computer-use |
| Tarayıcı paralel görevi | Google Mariner (10 görev) | https://blog.google/technology/google-deepmind/gemini-universal-ai-assistant |
| Kurumsal bulut PC yönetişimi | Microsoft (Cloud PC pool + Entra/Intune + human supervision) | https://learn.microsoft.com/en-us/microsoft-copilot-studio/configure-where-computer-use-runs |
| Açık sürücü ekosistemi | CUA (MIT sürücü, Lume, Bench, Spaces) | https://github.com/trycua/cua |
| Yerleşim seçimi esnekliği | MausBot (4 yerleşim + sohbet başına override) | https://docs.openmausbot.com/docs/computers |
| Açık workspace + tek gateway politikası | OpenBot (MIT şablon + Cedar gateway + audit) | https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer |
| Kalıcı paylaşılan bulut bilgisayarı + paralel ekranlar | Grok Bot | https://docs.grok.com/grok-bot/computer-and-apps |
| Gerçek masaüstünde insan kontrol mekaniği | **KumoBot (bu ölçekte kanıtlı)** | [günlük](../log/2026-12-13-computer-use-devral-kilit-odak.md) |
| Ağaç + post-state doğrulama mimarisi | **KumoBot + CUA** (ürün frontier'ı piksel) | https://github.com/trycua/cua/blob/main/blog/inside-windows-computer-use.md |

## KumoBot Nerede Önde / Geride (özet hüküm)

**Önde (kanıtlı):**
1. Devral/girdi kilidi/odak mekaniği — rakiplerin dokümanında bu detay yok; KumoBot'ta canlı Windows kanıtı + sayılar var.
2. Ağaç öncelikli + post-state doğrulama — frontier ürünler piksel döngüsünde; KumoBot cua üstünde ağacı birincil kullanıyor.
3. Otomatik başlatma + tur sonu iniş + holder senkronu — manuel başlat/durdur butonu olmayan akış.

**Geride (kanıtlı):**
1. Benchmark kanıtı yok — frontier modeller koşullu puan ilan ediyor.
2. VM/bulut yerleşimi yok — D4 iskelet, D1/D2 spike kapısında (≥50 GB + admin); MausBot/Grok/OpenBot/Microsoft'ta ürünleşmiş.
3. Çoklu ajan paralelliği bu dosyada **doğrulanmadı** — Mariner 10 görev, Grok paralel ekranlar, Microsoft Cloud PC pool ilan ediyor.
4. perception catalog upstream bekleniyor (günlük) — CUA tarafında da aynı durum; KumoBot ipucu satırıyla yaşıyor.

## Doğrulanmayan Noktalar

- Claude Sonnet 4.6 ve Sonnet 5 OSWorld sayıları: birincil sayfada grafik/görsel içi; metin sayısı çıkarılamadı.
- Opus 5.5 OSWorld 2.1 %81,8 partial: adım bütçesi ve "partial" kapsamı sayfada tanımlı değil.
- GPT-5.3-Codex %64,7: adım bütçesi blogda yok.
- Gemini 2.5 CU tam benchmark sayıları: grafik + ayrı PDF; bu çalışmada metin olarak çıkarılamadı, adım bütçesi yok.
- ChatGPT Agent / Atlas güncel durumu: birincil OpenAI sayfasında 2026 durumu metin olarak yok (Operator entegrasyon notu 2025 tarihli); ikincil iddialar kanıt sayılmadı.
- Microsoft OSWorld puanı, MausBot/OpenBot/Grok/KumoBot OSWorld puanı: birincil kaynak yok.
- MausBot fiyatı, Grok Bot fiyatı, Grok bulut bilgisayarının OS'i: doğrulanmadı.
- CUA sürücü oturum/ajan paralellik sınırı, OpenAI masaüstü eşzamanlı oturum sayısı, Claude API paralel loop: doğrulanmadı.
- KumoBot macOS/Linux canlı kanıtı, çok-monitör, çok bot aynı masaüstü paralelliği: doğrulanmadı (günlükler açık kalem olarak yazar).

## Kaynaklar (birincil)

- Anthropic API computer use toolset: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- Anthropic Claude Code computer use dokümanı: https://code.claude.com/docs/en/computer-use
- Anthropic Sonnet 4.6 duyurusu: https://www.anthropic.com/news/claude-sonnet-4-6
- Anthropic Sonnet 4.5 duyurusu (OSWorld metodolojisi): https://www.anthropic.com/news/claude-sonnet-4-5
- Anthropic Opus 5.5 sayfası (OSWorld 2.1 tablosu): https://www.anthropic.com/claude-opus-5-5
- Anthropic Dispatch + computer use duyurusu: https://claude.com/blog/dispatch-and-computer-use
- OpenAI Codex computer use dokümanı: https://developers.openai.com/codex/computer-use
- OpenAI API computer use rehberi: https://developers.openai.com/api/docs/guides/tools-computer-use
- OpenAI GPT-5.3-Codex duyurusu (OSWorld-Verified tablosu): https://openai.com/index/introducing-gpt-5-3-codex/
- OpenAI Computer-Using Agent (tarihsel CUA skorları): https://openai.com/index/computer-using-agent
- OpenAI Operator sayfası (entegrasyon notu): https://openai.com/index/introducing-operator
- Google Gemini 2.5 Computer Use duyurusu: https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/
- Google Gemini 2.0 / Mariner duyurusu: https://blog.google/technology/google-deepmind/google-gemini-ai-update-december-2024
- Google I/O 2025 Mariner çoklu görev: https://blog.google/technology/google-deepmind/gemini-universal-ai-assistant
- Microsoft Copilot Vision destek sayfası: https://support.microsoft.com/en-us/microsoft-365-copilot/get-started-vision-microsoft-365-copilot
- Microsoft Copilot Studio computer use (Learn): https://learn.microsoft.com/en-us/microsoft-copilot-studio/computer-use
- Microsoft computer use çalışma yerleri: https://learn.microsoft.com/en-us/microsoft-copilot-studio/configure-where-computer-use-runs
- Microsoft Cloud PC pool kullanımı: https://learn.microsoft.com/en-us/microsoft-copilot-studio/use-cloud-pc-pool
- Microsoft Copilot harness computer use: https://learn.microsoft.com/en-us/microsoft-copilot-studio/agents-experience/computer-use-overview
- Microsoft agent tools rehberi (screenshot döngüsü): https://learn.microsoft.com/en-us/microsoft-copilot-studio/guidance/agent-tools
- trycua/cua reposu: https://github.com/trycua/cua
- CUA Windows iç mimari yazısı: https://github.com/trycua/cua/blob/main/blog/inside-windows-computer-use.md
- CUA Linux iç mimari yazısı: https://github.com/trycua/cua/blob/main/blog/inside-linux-computer-use.md
- MausBot computers dokümanı: https://docs.openmausbot.com/docs/computers
- MausBot local computer sayfası: https://docs.openmausbot.com/docs/computers/local-computer
- OpenBot sandbox blogu (v1.2.12): https://www.copilotkit.ai/blog/give-an-ai-agent-its-own-computer
- OpenBot reposu: https://github.com/CopilotKit/OpenBot
- Grok Bot computer ve apps dokümanı: https://docs.grok.com/grok-bot/computer-and-apps

### KumoBot içi kaynaklar

- [brain/state.md](../state.md) (Computer Use satırları)
- [2026-12-12-computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md)
- [2026-12-13-computer-use-faz-d-hazirlik günlüğü](../log/2026-12-13-computer-use-faz-d-hazirlik.md)
- [2026-12-13-computer-otomatik-baslatma günlüğü](../log/2026-12-13-computer-otomatik-baslatma.md)
- [2026-12-13-computer-use-middleware-ve-senkron günlüğü](../log/2026-12-13-computer-use-middleware-ve-senkron.md)
- [2026-12-13-computer-use-devral-kilit-odak günlüğü](../log/2026-12-13-computer-use-devral-kilit-odak.md)
- [2026-12-13-bot-geri-bildirim-araclari günlüğü](../log/2026-12-13-bot-geri-bildirim-araclari.md)
