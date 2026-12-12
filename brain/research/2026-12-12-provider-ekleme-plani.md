# Saglayici Ekleme Plani — 6 Saglayici Sentezi (2026-12-12)

> Kaynak brief'ler: [openrouter](2026-12-12-provider-openrouter.md) · [chatgpt](2026-12-12-provider-chatgpt.md) · [claude](2026-12-12-provider-claude.md) · [cline](2026-12-12-provider-cline.md) · [kilocode](2026-12-12-provider-kilocode.md) · [commandcode](2026-12-12-provider-commandcode.md)
> Kural (kullanici karari, 2026-12-12): birden fazla resmi yol varsa IKISI de eklenir; kullanici istedigi yolla giris yapar. Her yol ayri katalog girisi. CLI'in kendi auth dosyasini kullanan yollarda sir vault'a TASINMAZ; kullanici o CLI'a kendi girer.

## Ozet tablo

| Saglayici | Yol A (API key / vault) | Yol B (CLI / abonelik) | Ek yol |
|---|---|---|---|
| OpenRouter | OpenAiCompat, S | Ori CLI, ACP dogrulanmadi (M/L) | OAuth PKCE login (A icinde), Anthropic wire config (Faz-2 ops.) |
| ChatGPT | OpenAI API key — katalogda var, S | Codex CLI + app-server, M-L (yeni ProviderKind) | SIWC kendi OAuth (L, sonra) |
| Claude | Anthropic API — katalogda var, S (+usage paneli M) | Claude Code CLI aboneligi, ACP adaptoru, M-L | headless fallback (B icinde ikinci sinif) |
| Cline | Cline API key / ClinePass, OpenAiCompat, S-M | cline --acp preset, M | BYOK yalniz Cline icinde (KumoBot yonetmez) |
| Kilo Code | Gateway API, OpenAiCompat, S | kilo acp preset, M-L (Windows bug) | Gateway OAuth 2.1, M-L (C) |
| CommandCode | Provider API rail, canli test sonrasi S-M | command-code acp preset, M | — |

## Faz 1 — S isler (API anahtar yollari, proto degisikligi yok)

1. **OpenRouter A**: id=openrouter, OpenAiCompat, base https://openrouter.ai/api/v1, vault openrouter_api_key (aday kodda hazir), install_state=NotRequired, probe GET /api/v1/key, modeller GET /api/v1/models (fiyat/baglam/supported_parameters hazir gelir), default_model openrouter/free taslagi. Per-key limit uyarisi UI'da.
2. **Kilo Code A**: id=kilocode, OpenAiCompat, base https://ai-gateway.kilo.ai/api/v1, vault key; /models kimliksiz oldugu icin available yalniz key varken true; 401/402/403/429 hata esleme.
3. **OpenAI A belirginlestirme**: mevcut open_ai_compat etiketini 'OpenAI (API Key)' yap, default_model + pricing tazele. ChatGPT aboneligi ile karisma yok.
4. **Anthropic A dogrulama**: canli key smoke (GET /v1/models + tek POST /v1/messages), anthropic-version pinini (2023-06-01) sonucuna gore koru/guncelle. Usage paneli (Admin key + Analytics beta) ayri is olarak Faz 1.5.

## Faz 2 — M isler (ACP presetler, sira onerisi)

5. **CommandCode B once**: kod eklemeden AcpPreset::Custom ile sifir-kod smoke (acp_command=command-code, args=acp). Gecerse AcpPreset::CommandCode + katalog/install(npm)/login probe (command-code status). Windows binary sirasi: command-code -> cmdc (cmd shell cakismasi).
6. **Cline B**: AcpExternal preset, cline --acp; KESINLIKLE --auto-approve yok. Login kullanicinin kendi cline auth'u; KumoBot yalniz varligi sorar. BYOK yonetimi YOK (sir siniri).
7. **Claude B**: acp_claude_code girisi, spawn = claude-agent-acp adaptoru (claude --acp YOK — mevcut test taslagi gecersiz, duzeltilmeli). Install: winget install Anthropic.ClaudeCode + adaptor release arsivi (yeni install tarifi: arsiv acma). Login probe: claude auth status (kota harcamaz). Proto varyanti oncesi gecici Custom secenegi degerlendirilir. Konum: yalniz 'kendi makinesinde kendi login'i' (ToS bolumu asagida).

## Faz 3 — kosullu / dogrulama kapili isler

8. **Codex B**: CodexAppServer yeni ProviderKind + CopilotSdk deseninde ozel stdio istemcisi (codex app-server). KAPI: AGENTS 'yalniz stdio MCP/ACP' kuralina protokol istisnasi karari gerekir (stdio JSON-RPC ama MCP/ACP semasi degil). Login: kullanicinin codex login'i; vault'a token tasinmaz.
9. **Kilo B**: kilo acp girisi hazir tasarim; KAPI: Windows stdio session/prompt hatasi (issue #10768) guncel surumde yeniden test. npm shim spawn eleme gerekir.
10. **OpenRouter Ori B**: KAPI: ori'nin stdio ACP modu yerel surumde dogrulanmali. Dogrulanmazsa girisi yalniz install/status meta girdisi olarak tutmak mi, kosmasiz ACP iskeleti mi — karar dogrulama sonrasi.
11. **CommandCode API rail + Cline API rayi**: ikisi de S-M ama canli test kapili (CommandCode: model-basi endpoint + tool-calling; Cline: X-Response-Format: openai header destegi + /api/v1/models tutarsizligi).
12. **Kilo C OAuth 2.1 + Claude usage paneli + SIWC**: opsiyonel; CIMD barindirma / admin key karari gerekir.

## Karar gereken acik sorular

1. **Codex istisnasi**: app-server'in AGENTS stdio MCP/ACP kuralina istisna olarak onaylanmasi (ADR'a yazilir) — evet mi?
2. **Claude B ToS konumu**: Agent SDK docs onaysiz claude.ai login'ini urunde yasakliyor; Help Center (Eyl/Eki 2026) abonelik limitinden cizildigini yaziyor. Yol B yalniz 'kullanici kendi makinesinde kendi login'i ile kosar' konumuyla mi sunulacak? Nihai hukum kullanicida.
3. **Siralama onayi**: Faz 1 (4 S isi) ile baslayip her faz sonunda canli smoke ile mi ilerleyelim?
4. **Ori B kapisi**: dogrulama denemesi (yerel ori kurup ACP modu testi) ilk Faz-3 isi olarak plana alinmali mi?

## Ortak uzak riskler

- Abonelik tokenini auth dosyasindan cekip dogrudan API'ye basmak hicbir yolda yapilmaz; her CLI kendi login'iyle kosar.
- Limitsiz API key sizmasi: OpenRouter/Kilo A yollarinda per-key limit uyarisi sart.
- Windows: npm shim spawn, cmd adi cakismasi (CommandCode), plaintext auth dosyalari (Ori) — her preset kendi probe'uyla dogrulanacak.
- Prompt cache: harici CLI'lar kendi system prompt'unu kesfediyor (Cline ornegi); KumoBot <system-update> disiplini ACP yolunda korunacak.

## Saglayici-basina yasak fiiller (genel liste YOK; her saglayicinin kendi ToS'u esastir)

> Kullanici notu (2026-12-12): 'asla yapilmayacaklar' saglayicidan saglayiciya degisir; her saglayicinin hukmu kendi legal arastirmasindan gelir. Ortak tek prensip: kullanici kendi kimligiyle, kendi makinesinde, yerel kosar; sirlar vault'a taslinmaz.

| Saglayici | YASAK fiiller (kendi hukumunden) | IZINli konum (kosullariyla) | Hukum kaynagi |
|---|---|---|---|
| Anthropic | Abonelik login'ini pazarlanan ozellik yapmak; UI'da Anthropic login akisi sunmak; token/credential toplamak-saklamak-iletmek; barindirilan/uzak daemon | Yerel + unmodified binary + kullanici kendi login'i + KumoBot credential'a dokunmaz (RISKLI gri alan olarak konumlanir) | [claude-legal](2026-12-12-provider-claude-legal.md) NET ONERI |
| OpenAI (Codex) | auth.json'dan token cekip dogrudan backend-api'ye basmak; token'i paylasmak/re-serve etmek; auth.json'i commitlemek/ticket'a yapistirmak | Kullanici kendi codex login'i + resmi codex app-server child; tek kullanici/tek makine; limit circumvention yok (ADR 0006) | [codex-legal](2026-12-12-provider-codex-legal.md) |
| xAI (Grok) | Barindirilan cok-kullanici sunumu (hesap kiralama/satis + odeme karsiligi cikti sitesi); XAI_API_KEY set edilirse abonelik havuzu yerine API bakiyesi yanar (kullanici aydinlatmasi sart) | Abonelik + kullanici kendi grok login'i ile CLI/ACP EDILEBILIR: resmi ACP modu IDE/SDK/harness/custom apps icin tanimli, AUP yasagi yalniz 'unauthorized' otomasyona; kosullar: unmodified binary, credential'a sifir dokunus, yerel-tek-kullanici, included first-party modeller, pazarlamama | [grok-legal](2026-12-12-provider-grok-legal.md) NET ONERI + [grok-limits](2026-12-12-provider-grok-limits.md) |
| Cursor | AUP genis 'bots / metering circumvent' ifadeleri gri alan; token vault'a taslinmaz | Resmi ACP registry preset + kullanici login'i; probe binary'ye dayanir | [cursor](2026-12-12-provider-cursor.md) bolum 5 |
| Cline | Cline ToS 1.2(d): baskasinin hesabi/parola paylasimi | Kullanici kendi 'cline auth' ile; KumoBot BYOK yonetmez | [cline](2026-12-12-provider-cline.md) bolum 5 |
| CommandCode | Terms: kisi basina tek hesap (ayrinti brief bolum 5) | Kullanici kendi command-code login'i veya kendi vault key'i env ile | [commandcode](2026-12-12-provider-commandcode.md) bolum 4-5 |
| Kilo Code | BYOK anahtarlari Kilo sunucusunda saklanir (kullanici farkindaligi sart); CLI auth dosyasi vault'a taslinmaz | Gateway API key (vault) veya kullanici kendi 'kilo auth login' | [kilocode](2026-12-12-provider-kilocode.md) bolum 4-5 |
| OpenRouter | Limitsiz key sizmasi (per-key limit); Ori plaintext auth dosyasi riski | API key vault'ta + OAuth PKCE secenegi; Ori yalniz kullanici kendi terminalinde | [openrouter](2026-12-12-provider-openrouter.md) bolum 4-5 |

Kural: her yeni saglayici icin once kendi legal hukmu yazilir (kaynakli), sonra katalog konumu belirlenir; hukum gelmeden katalogda 'baglanabilir' olarak sunulmaz.

## Kullanici kararlari (2026-12-12)
4. Grok limit hukmu (2026-12-12, brain/research/2026-12-12-provider-grok-limits.md): abonelikle 'grok login' yapan kullanici CLI/ACP'yi API kredisi harcamadan koltugun haftalık havuzuyla kullanir (EVET, kosullu: cached_token oturumu, XAI_API_KEY unset, ucretli plan, dahil modeller). ACP preset abonelik havuzunu harcar; API key yolu ayri havuz.

1. Siralama: Faz 1 ile basla (onay verildi).
2. Codex istisnasi: EVET — codex app-server icin ADR'li istisna; CopilotSdk deseninde ozel stdio istemcisi, vault'a token tasinmaz.
3. Claude B konumu: 'daha guclu garanti arastir' secildi — Yol B plana ALINMADAN once legal tarafi netlestirilecek (ayri derin arastirma: brain/research/2026-12-12-provider-claude-legal.md). Anthropic API yollari (A) bu karardan bagimsiz ilerler. -> ARASTIRMA TAMAM (2026-12-12): hukum RISKLI gri alan; 'temiz/savunulabilir' konum yok. Dar kosullar saglanirsa (yerel, unmodified binary, kullanicinin kendi login'i, KumoBot credential'a dokunmaz/login sunmaz) savunulabilir sayilabilir; abonelik login'ini urun ozelligi yapmak / UI'da login akisi sunmak YASAK tarafinda. Ayrinti: brain/research/2026-12-12-provider-claude-legal.md NET ONERI bolumu.