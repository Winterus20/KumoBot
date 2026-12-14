---
title: Computer Use Araç Yüzeyi Optimizasyonu — KumoBot 44 Araç Hükmü
date: 2026-12-13
status: research
tags: [core, mcp, computer-use, tools]
---

# Computer Use Araç Optimizasyonu (2026-12-13)

## Soru / Amaç

KumoBot'un modele açtığı bilgisayar araç yüzeyi — cua-driver 0.73.7'den seçilen
39 allowlist aracı + 5 sentetik araç = **44 araç** — yeterli mi, fazla mı, az mı?
Hangi araçlar kalsın / birleşsin / gizlensin? Gözlem maliyeti ve aksiyon toplama
(batching) tarafında kanıtlı kazançlar neler?

**Kural:** her sayı birincil kaynak URL'siyle; doğrulanamayan "doğrulanmadı" yazılır.
Tek sayı benchmark iddiası yok; puanlar adım bütçesi / sürüm ile verilir.

## KumoBot'un Gerçek Listesi (koddan)

Kaynak: `COMPUTER_TOOL_ALLOWLIST` (39: 17 Reading + 22 Actions) ve
`COMPUTER_SYNTHETIC_TOOLS` (5) — [crates/kumo-proto/src/mcp.rs](../../crates/kumo-proto/src/mcp.rs).
Sürücü bütünü 63 araç (0.73.7 pini); KumoBot zaten 63 → 39 kesmiş, üstüne 5 sentetik eklemiş.
Middleware: [crates/kumo-mcp/src/computer_middleware/](../../crates/kumo-mcp/src/computer_middleware/)
(`mod.rs`, `schema.rs`, `actions.rs`, `wait_scroll.rs`, `visibility.rs`, `screens.rs`).

Middleware'de bugün zaten olanlar (bu raporun önerilerinden düşülmesi gerekenler):

| Olan | Kanıt (kod) |
|---|---|
| `get_window_state`: `content_only` (tarayıcı chrome atla, bütçe boost), `exclude_offscreen`, `compact` (dekoratif StaticText/Text/Image düşür), boş wrapper sıkıştırma, `[output_hint]` | `schema.rs` get_window_state artırımı; `mod.rs` `CONTENT_ONLY_MIN_MAX_ELEMENTS=1500` |
| Küçük sayaç `ui_tree_revision` (ham 16 basamak → 1,2,3) | `mod.rs` `WindowRevisionMap` |
| `batch_actions`: maks 20 adım / 25 genişletilmiş, `observe_after`, `caption` | `schema.rs` `synthetic_batch_actions_tool_json`; `mod.rs` `MAX_BATCH_STEPS=20` |
| `scroll_into_view`, `wait_for_change`, `wait_for_window`, `list_screens` sentetikleri | `wait_scroll.rs`, `screens.rs` |
| Pano metni 4000 karakter cap ile text katmanına | `mod.rs` `MAX_CLIPBOARD_TEXT_CHARS=4000` |
| `parse_visual_regions` hata ipucu (perception eklentisi kurulu değil) | `mod.rs` `PERCEPTION_HINT` |
| `run_script` / kod çalıştırma araçları kapıda yasak (forbidden katmanları) | `mcp.rs` `computer_surface_forbidden_tool` |

## Hüküm (özet)

**44 sayısı tek başına felaket değil; ama yanlış dağılmış.** Rakip piksel toolset'leri
17–20 üye taşırken KumoBot 44 açıyor; üstelik 44'ün ~17'si modelin iş görevi için
değil, sürücü işletimi (oturum/cursor/teşhis) için. Kanıt, zararın **sayıdan çok
örtüşmeden** geldiğini gösteriyor (bkz. §1). Doğru hamle 44'ü toptan silmek değil:

1. **Model-görünür çekirdek ~24 araç** (aşağıdaki tabloda "kalsın" olanlar).
2. **~17 işletim/teşhis aracı gizlensin** — sürücü hâlâ sunar, middleware/UI
   otomatik kullanır, model seçmez. Sürücü yüzeyi (63) değişmez; sadece modelin
   seçim uzayı daralır.
3. **3 birleştirme**: tıklama üçlüsü → 1, tuş ikilisi → 1.
4. Batch ve gözlem sıkıştırma zaten doğru yolda; eksik: diff dönüşü, varsayılan
   screenshot kapatma, `wait_for_change`'in tam-ağaç poll maliyeti.

Sonuç hedefi: **44 → 24 görünür + gizli işletim havuzu**. Bu, rakiplerin 17–20'sinin
hemen üstü; fazlalık, ağaç araçları (`set_value`, `invoke_menu`), pano ve sentetiklerin
karşılığı olarak gerekçeli.

---

## 1. Araç Sayısı Model Performansını Nasıl Etkiler?

### 1.1 Büyük havuzda seçim doğruluğu çöküyor (ölçülmüş)

- **RAG-MCP (arXiv:2505.03275):** tam MCP havuzu (yüzlerce araç) baseline'ında araç
  seçim doğruluğu **%13,62**; semantik retrieval ile sadece ilgili araçları vermek
  prompt token'ını **%50'den fazla** kesiyor ve doğruluğu **%43,13**'e çıkarıyor
  (3 kattan fazla). Kaynak: https://arxiv.org/abs/2505.03275
  ⚠️ Sınır: bu, yüzlerce araçlık stres havuzudur; KumoBot'un 44'üne büyüklük
  taşınamaz. Yön ve mekanizma (prompt bloat → seçim çöküşü) taşınır, sayı taşınmaz.
- **Less is More (arXiv:2411.15399):** modele sunulan araç sayısını dinamik olarak
  azaltmak (prefetch/top-k) başarı oranını iyileştiriyor; kenar donanımında koşu
  süresi **%70'e**, güç tüketimi **%40'a** kadar düştü. Kaynak:
  https://arxiv.org/abs/2411.15399
  ⚠️ Sınır: küçük/kenar modeller ve API görevleri; büyüklük frontier model +
  masaüstü görevine taşınamaz, yön taşınır.

### 1.2 Anthropic'in kendi ölçümü: tanım token'ı + yanlış seçim

- 5 sunuculu kurulumda 58 araç ≈ **55K token**; Jira eklenince 100K+; Anthropic'te
  optimizasyon öncesi **134K token**'a kadar tanım yükü görülmüş. Varsayılan
  başarısızlık: benzer isimli araçlarda **yanlış araç seçimi ve yanlış parametre**.
  Kaynak: https://www.anthropic.com/research/advanced-tool-use
- **Tool Search Tool** (gecikmeli yükleme, `defer_loading`): tanımlar upfront
  yüklenmez, model ~500 token'lık arama aracıyla on-demand keşfeder.
  Sonuç: bağlam kullanımı **~%85 azalma** (72K tanım → 3-5 ilgili araç ~3K);
  iç MCP değerlendirmesinde Opus 4 **%49 → %74**, Opus 4.5 **%79,5 → %88,1**
  doğruluk. Aynı kaynak: https://www.anthropic.com/research/advanced-tool-use
  Doküman: https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool
- Programmatic Tool Calling: 20+ çağrıyı tek kod bloğunda koşmak 19+ inference
  geçişini eliyor; karmaşık araştırma görevlerinde token **43.588 → 27.297 (%37
  azalma)**, GIA benchmark **%46,5 → %51,2**. Aynı kaynak.
  ⚠️ Bunlar Anthropic iç değerlendirmeleridir; KumoBot'un kendi görev setinde
  ölçülmeden "bizde de %85" denemez.

### 1.3 Önemli nüans: zarar sayıdan çok örtüşmeden gelir

- Unique'in kendi değerlendirmesinde (satıcı araştırması, orta güç):
  gerçekçi büyüme 22 → 110 araçta ilk-araç seçim doğruluğu model başına
  **1 puandan az** değişmiş; ama hedefli eklenen **4 örtüşen araç**, tek araç
  seçiminde **27 puana** kadar düşürmüş ve tam görev doğru cevaplarını yarıdan
  fazlasını götürmüş. Kaynak: https://docs.unique.ai/administrators/research-evaluations/agents-tool-use/tool-overload-evaluations
  ⚠️ Satıcı kaynağı; bağımsız tekrar **doğrulanmadı**. Yine de Anthropic'in
  "benzer isimler = en yaygın başarısızlık" bulgusuyla aynı yöne işaret ediyor:
  https://www.anthropic.com/research/advanced-tool-use

**KumoBot'a çevirisi:** 44 araç frontier modelde sayısal eşikte değil; ama
 örtüşen kümeler (cursor 5 + move + cursor_position, session 4, teşhis 4,
 pencere yönetimi 4) tam da "4 örtüşen araç" sınıfı. Daraltma hedefi sayı
 değil, bu kümelerdir. Ayrıca her araç tanımı her turda bağlama giriyor;
 KumoBot'ta tool listesi oturumda sabit tutulmazsa prompt-cache de bozulur
 — gecikmeli yükleme oturum-başında sabit tier ile yapılmalı, tur içinde
 ekle-çıkar yapılmamalı (Anthropic Tool Search'ün cache'i bozmamasının sebebi
 de deferred araçların baştan hiç yüklenmemesi: aynı kaynak).

## 2. Rakiplerin Eylem Seti Kaç Araç?

| Sistem | Menü boyutu | İçerik (özet) | Birincil kaynak |
|---|---|---|---|
| Anthropic `computer_toolset_20260801` | **17 üye** | screenshot, zoom, left/right/middle/double/triple_click, left_click_drag, mouse_move, left_mouse_down/up, cursor_position, scroll, type, key, hold_key, wait | https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool |
| OpenAI Responses `computer` tool | **9 aksiyon tipi** | click, double_click, drag, move, scroll, keypress, type, wait, screenshot (tek `computer_call` içinde sıralı `actions[]` dizisi) | https://developers.openai.com/api/docs/guides/tools-computer-use |
| OpenAI kod çalıştırma yolu | **1 fonksiyon** | `exec_py` / `exec_js`: model script yazar, dizi tek çağrıda koşar (GPT-6 Astra için önerilen yol) | aynı URL |
| Gemini 2.5 CU (browser) | **~20 komut** | click, double/triple/middle/right_click, mouse_down/up, move, type, drag_and_drop, wait, press_key, key_down/up, hotkey, take_screenshot, scroll, go_back, navigate, go_forward | https://ai.google.dev/gemini-api/docs/computer-use |
| Gemini (mobile/desktop) | ~10–20 (ortama göre) | open_app, list_apps, long_press vb. eklenir/çıkar | aynı URL |
| OSWorld (araştırma ajanları) | **1 kod yüzeyi** | pyautogui Python kodu + WAIT/FAIL/DONE; gerekçe: "prompt'ta aksiyon uzayını tanımlamaya token harcamamak" | https://arxiv.org/abs/2404.07972 (A.3) |
| cua-driver (sürücü bütünü) | KumoBot pininde **63**; güncel dokümanda browser_*/recording dahil daha kalabalık | Platforma özel (Linux mouse_button_down vb.), CLI'dan da çağrılır; `run_steps`: "ONE call'da koş, ilk hatada dur, observe ile değişeni aynı yanıtta ver" | https://cua.ai/docs/cua-driver/reference/mcp-tools |

Okuma:

- Hiçbir frontier ürün **44 ayrı MCP aracı** açmıyor. En kalabalık Gemini (~20);
  OpenAI 9 tip, Anthropic 17 üye. Hepsi piksel + koordinat eksenli; ağaç araçları
  (`set_value`, `invoke_menu`, pano, batch) onlarda yok — KumoBot'un fazlası
  buradan geliyor ve gerekçeli (bkz. §5).
- Ortak desen: **az genel araç + parametre kombinasyonu**. Anthropic'te ayrı
  `left_click`/`right_click` üye ama hepsi aynı şemanın varyantı; OpenAI tek
  `click` tipinde `button` + `keys` parametresi kullanıyor.
  (https://developers.openai.com/api/docs/guides/tools-computer-use)
- cua-driver'ın 63'ü **model menüsü değil, sürücü/CLI yüzeyi**: çok platform +
  otomasyon scriptleri için tam envanter. KumoBot'un 63→39 kesimi bu yüzden
  doğru yön; bu rapor aynı mantığın ikinci dilimi.
  Dokümanda `session` parametresi "sticky değildir, etikettir; ilk çağrı
  implicit oturum açar" diye yazar — modelin `start_session` yönetmesi
  gereksiz karmaşa: https://cua.ai/docs/cua-driver/reference/mcp-tools

## 3. Gözlem Maliyeti Optimizasyonu

### 3.1 A11y ağacı budama: ölçülen kazanç

- **A11y-Compressor (arXiv:2605.00551, ACL SRW 2026):** linearized a11y ağacını
  modal tespit + redundancy reduction + semantik yapılandırma ile sıkıştırmak
  OSWorld'de girdi token'ını **orijinalin %22'sine** indirmiş ve görev başarısını
  ortalama **+5,1 puan** iyileştirmiş. Kaynak: https://arxiv.org/abs/2605.00551
  ⚠️ Tek çalışma, 2026; büyüklük KumoBot'un ağaç biçimine doğrudan taşınamaz
  ama teknikler (gereksiz alan düşürme, modal/popup önceliği, yapısal yeniden
  yazım) taşınabilir.
- KumoBot zaten `compact` + `content_only` + wrapper düşürme yapıyor
  (`schema.rs`). Eksik kalanlar bu çalışmadaki: (a) modal detection — popup/
  dialog varken arkadaki ağacı budamak, (b) semantik gruplama (etiket+değer
  çiftlerini tek satırda), (c) **diff dönüşü** — tam ağaç yerine değişen
  elemanlar (bkz. §3.3).

### 3.2 Screenshot boyutlandırma / crop / zoom

- Anthropic: `zoom` bölgesi full çözünürlükte döner; screenshot küçültülürse
  model koordinatlarını geri ölçeklemek gerekir, aksi halde tıklama kayar.
  Kaynak: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- **Visual Test-time Scaling / RegionFocus (arXiv:2505.00684):** ilk tahmin
  şüpheliyse bölgeye zoom yapıp yeniden tahmin etmek ScreenSpot-Pro'da tüm
  kategorilerde tutarlı iyileşme vermiş; UI-TARS-72B'de %31,7 göreli iyileşme,
  Qwen2.5-VL-72B ile %61,6 tavan raporlanmış.
  Kaynak: https://arxiv.org/html/2505.00684v2
  ⚠️ Göreli % ile puan karıştırılmamalı; Ayrıca statik screenshot benchmark'ıdır.
- KumoBot'ta `zoom` mevcut ve cua dokümanına göre %20 padding ile kırpar:
  https://cua.ai/docs/cua-driver/reference/mcp-tools
  Öneri: piksel tıklamada "önce zoom doğrula" desenini prompt'a yazmak; zoom'u
  gizlemek değil, **varsayılan screenshot'ı kısmak**: `get_window_state`'te
  `include_screenshot` ve `scroll_into_view`'da screenshot varsayılanı
  (schema.rs'de `default: true`) tur başına en pahalı kalem. `batch_actions`
  `observe_screenshot: false` deseni doğru örnek; aynı desen buralara da
  uygulanmalı (ağaç önce, görüntü isteyince).

### 3.3 Diff / state-change bildirimi ve sonuç sıkıştırma

- Anthropic writing-tools rehberi: `concise` yanıt biçimi Slack thread'lerinde
  206 → 72 token (~⅓); pagination/range/filter/truncate önerilir, Claude Code
  araç yanıtlarını varsayılan 25.000 token ile sınırlar.
  Kaynak: https://www.anthropic.com/research/writing-tools-for-agents
- KumoBot uygulaması: `ui_tree_revision` küçük sayaç + `wait_for_change`
  revision/title değişimini poll eder ama dönüş yine tam okuma.
  Öneri: `wait_for_change` ve post-state dönüşünde **tam ağaç yerine değişen
  satırlar diff'i** (eklenen/çıkan/değişen eleman token'ları). Bu, §3.1'deki
  %22 token bulgusuyla aynı aileden; KumoBot'un revision altyapısı hazır.
- Maliyet notu (kodda yazılı): `wait_for_change` poll_ms tabanı 250ms çünkü
  her poll tam `get_window_state` yürüyüşü — 30 sn beklemede ~120 tam yürüyüş
  (`schema.rs` açıklaması). Hafif revision-only probe ayrı iş olarak kodda
  işaretli; diff dönüşü bunu ucuzlatır.

## 4. Aksiyon Toplama (Batching): Adım/Token/Latency Etkisi

- Anthropic batch: model bir yanıtta sıralı aksiyonlar döner, uygulama sırayla
  koşar, ilk hatada durur; batch screenshot ile biterse **bir round-trip
  tasarruf** olur. Kaynak: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- OpenAI: `computer_call.actions[]` sıralı dizi; hepsi koşulup **tek screenshot**
  döner. Kaynak: https://developers.openai.com/api/docs/guides/tools-computer-use
- **CoAct-1 (arXiv:2508.03923):** OSWorld'de **%60,76** başarı, görev başına
  ortalama **10,15 adım** (önde gelen GUI ajanlarında ~15). Farkın kaynağı kod
  çalıştırma (Programmer ajanı Python/Bash) — salt batch değil.
  Kaynak: https://arxiv.org/abs/2508.03923
  ⚠️ Adım bütçesi bağlamı: OSWorld-Verified ailesi; KumoBot kendi 15/50/100
  bütçeli görev setinde ölçmeden sayı taşınamaz.
- KumoBot `batch_actions` (20 adım / 25 genişletilmiş, `observe_after`) bu
  desenin kapılı hâli. Eksik: modelin tek tek çağırmasını engelleyen prompt
  varsayılanı ("bilinen ardışık işi batch'le, observe_after=true ile kapat")
  ve yerel adım/token ölçümü. `run_script` (döngü/koşul) KumoBot'ta bilinçli
  yasak (`mcp.rs` forbidden katmanı); batch bunun güvenli alt kümesi —
  Programmatic Tool Calling kazancının bir kısmı (inference geçişi azaltma)
  batch ile alınıyor, tam programlanabilirlik güvenlik gerekçesiyle alınmıyor.
  Bu takas raporda açık yazılır, gizlenmez.

## 5. Koordinat vs Element-Index: Hata Oranları ve Kimin Gizleneceği

### 5.1 Piksel grounding zayıf, eleman yolu güçlü (ağaç varken)

- OSWorld grounding (Jedi/OSWorld-G, arXiv:2505.13227): ScreenSpot-v2 doymuş
  (~%90) ama OSWorld-G'de en iyi model **%54,1**, ScreenSpot-Pro'da ~%36-39
  bandı. Kaynak: https://arxiv.org/html/2505.13227v1 ;
  https://osworld-grounding.github.io/
  Yani profesyonel/yoğun ekranlarda piksel tahmin hatası baskın risk.
- OSWorld orijinal çalışmasında a11y'li genel model %12,24, screenshot-only
  %5,26 (2024 koşulları) — master plan literatür özetiyle aynı:
  [2026-12-12-computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md)
- KumoBot mimarisi zaten eleman-öncelikli (`element_token` + revision kapısı,
  `check_click_offscreen`, `auto_scroll`). Koordinat yolu canvas/resim
  yüzeylere yedek olarak kalmalı; §3.2'deki zoom-doğrulama bu yedeğin sigortası.

### 5.2 Modele hiç verilmemesi gerekenler (yapısal gerekçe)

Üç küme, kanıt deseniyle birebir örtüşür (örtüşme = seçim hatası, §1.2-1.3):

- **Teşhis/health kümesi** (`check_permissions`, `health_report`,
  `debug_window_info`, `get_guide`): bunlar operatör/middleware probudur.
  Modelin işi "sağlık raporu istemek" değil, görevi yapmak; hata durumunda
  middleware otomatik probe koşup sonucu hata mesajına gömmeli
  (Anthropic'in "hata yanıtı net ve uygulanabilir olsun" ilkesi:
  https://www.anthropic.com/research/writing-tools-for-agents).
- **Session kümesi** (4 araç): cua dokümanı ilk çağrının implicit oturum
  açtığını, etiketin yapışkan olmadığını yazar
  (https://cua.ai/docs/cua-driver/reference/mcp-tools). Oturum yaşam döngüsü
  middleware'in işi; model sadece işini yapar.
- **Cursor kozmetik kümesi** (5 araç): agent-cursor görünümü UI katmanının
  kararı (renk/motion/badge). Modelin 5 kozmetik araçla seçim uzayını
  doldurması saf kayıp; `get_cursor_position` de aynı: eleman akışında
  modelin kendi imleç koordinatını bilmesi gerekmez (drag/scroll hedefleri
  açıktır), `get_desktop_state` başlığına konabilir.

## 6. Şema Tasarımı: Genel+Parametrik vs Çok Özel

- Anthropic define-tools rehberi açık: "Consolidate related operations into
  fewer tools... group them into a single tool with an `action` parameter.
  Fewer, more capable tools reduce selection ambiguity."
  Kaynak: https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools
- Writing-tools makalesi: API'yi aynen saran araçlar yerine **iş akışına uygun
  az araç**; `list_*` yerine `search_*`, toplu bağlam toplayan araçlar;
  namespacing; concise/detailed `response_format` enum'u.
  Kaynak: https://www.anthropic.com/research/writing-tools-for-agents
- OpenAI uç noktası: tek `exec_py` fonksiyonu (kod çalıştırma) — en az seçim
  uzayı, en yüksek esneklik, ama KumoBot'un güvenlik sınırının dışında
  (RCE-equivalent araçlar kapıda yasak). KumoBot'un orta yolu `batch_actions`:
  kod değil, kapılı adım listesi.
  Kaynak: https://developers.openai.com/api/docs/guides/tools-computer-use

**KumoBot'a çeviri:** özel araçları silmek değil, **örtüşen kümeleri tek
parametrik araca toplamak** (tıklama, tuş) ve işletim araçlarını model
uzayından çıkarmak. Açıklama kalitesi de sayı kadar etkili: Anthropic
description iyileştirmelerinin SWE-bench'te dramatik hata azaltması verdiği
aynı makalede yazar (https://www.anthropic.com/research/writing-tools-for-agents);
KumoBot'un schema artırımları (content_only/compact açıklamaları) bu hatta doğru.

---

## 7. Araç Araç Tablo: Kalsın / Birleşsin / Gizlensin (44 araç)

Hüküm dili: **Kalsın** = model görsün. **Birleşsin** = parametreyle tek araca
toplanmış hâli görünsün. **Gizlensin** = sürücüde kalsın, middleware/UI kullansın,
model seçim uzayında olmasın (oturum-başında sabit tier; tur içinde değişmez).

### Reading (17 allowlist + 3 sentetik okuma)

| Araç | Hüküm | Gerekçe (kısa) |
|---|---|---|
| `list_windows` | Kalsın | Pencere keşfi, her görevin girişi; rakip muadili yok ama ağaç akışının şartı |
| `list_apps` | Kalsın | Açılacak uygulamayı bulma; `launch_app` ile çift |
| `get_window_state` | Kalsın (çekirdek) | Ana gözlem; Anthropic screenshot + ağacın birleşimi |
| `get_desktop_state` | Kalsın | Masaüstü kapsamlı okuma, penceresiz anlar |
| `zoom` | Kalsın | Piksel yedeğinin sigortası (§3.2, §5) |
| `get_screen_size` | **Birleşsin** → `list_screens` | Ekran boyutu zaten sentetikte var; ayrı araç saf seçim maliyeti |
| `get_cursor_position` | **Gizlensin** | Eleman akışında gerek yok; gerekirse desktop-state başlığına |
| `get_agent_cursor_state` | **Gizlensin** | Kozmetik küme (§5.2) |
| `check_permissions` | **Gizlensin** | Teşhis; middleware probe'u + hata mesajı (§5.2) |
| `health_report` | **Gizlensin** | Aynı |
| `debug_window_info` | **Gizlensin** | Windows teşhis dump'ı; operatör aracı |
| `get_session` | **Gizlensin** | Session kümesi (§5.2) |
| `list_sessions` | **Gizlensin** | Aynı |
| `verify_state` | Kalsın (koşullu) | Deterministik post-state; ikinci dalgada diff'e kat |
| `get_guide` | **Gizlensin** | Guide metni system/prompt'a gömülür; araç olarak seçim yükü |
| `parse_visual_regions` | **Gizlensin** (şartlı) | Perception eklentisi kurulu değil (`PERCEPTION_HINT`); catalog gelince aç |
| `clipboard_read` | Kalsın | Pano okuma; middleware 4000 cap'li |
| `wait_for_change` (sentetik) | Kalsın | Poll'u middleware yapıyor; diff dönüşüyle ucuzlar (§3.3) |
| `wait_for_window` (sentetik) | Kalsın | Popup/yeni pencere bekleme; ucuz (list_windows poll) |
| `list_screens` (sentetik) | Kalsın | `get_screen_size` emici; çok monitör/DPI |

### Actions (22 allowlist + 2 sentetik eylem)

| Araç | Hüküm | Gerekçe (kısa) |
|---|---|---|
| `click` | **Birleşsin** → `click{button,count}` | OpenAI tek click tipi; Anthropic define-tools konsolidasyon (§6) |
| `double_click` | **Birleşsin** → `click{count:2}` | Aynı |
| `right_click` | **Birleşsin** → `click{button:right}` | Aynı; 3→1, seçim uzayı -2 |
| `drag` | Kalsın | Canvas/slider sürükleme; rakiplerde de ayrı |
| `scroll` | Kalsın | repeat parametresi zaten var (schema artırımı) |
| `type_text` | Kalsın | Eleman odaklı; foreground retry middleware'de |
| `press_key` | **Birleşsin** → `press_key{keys[]}` | OpenAI tek keypress + keys dizisi |
| `hotkey` | **Birleşsin** → aynı | Gemini'de ayrı ama OpenAI deseni kanıtlı; seçim -1 |
| `set_value` | Kalsın | Eleman değeri atama; `type_text`'ten farklı (ağaç yolu) |
| `invoke_menu` | Kalsın | Menü yolu a11y ile; piksel menüden güvenilir |
| `bring_to_front` | Kalsın | Görev odağı; KumoBot odak doğrulamasıyla |
| `launch_app` | Kalsın | Görev girişi |
| `kill_app` | Kalsın (kapılı) | Yıkıcı sınıf; görünürlük + kapı birlikte (gizlemek güvenliği artırmaz) |
| `set_window_frame` | **Gizlensin** | Nadir geometri ayarı; operatör/UI işi |
| `move_cursor` | Kalsın | Hover/canvas için; Anthropic mouse_move muadili |
| `set_agent_cursor_enabled` | **Gizlensin** | Kozmetik küme; UI ayarı |
| `set_agent_cursor_badge` | **Gizlensin** | Aynı |
| `set_agent_cursor_motion` | **Gizlensin** | Aynı |
| `set_agent_cursor_theme` | **Gizlensin** | Aynı |
| `start_session` | **Gizlensin** | Implicit oturum yeterli (cua dokümanı) |
| `end_session` | **Gizlensin** | Aynı |
| `clipboard_write` | Kalsın | Pano yazma, mutasyon sınıfında kapılı |
| `batch_actions` (sentetik) | Kalsın (çekirdek) | §4; varsayılan yol prompt'la |
| `scroll_into_view` (sentetik) | Kalsın | Offscreen hedef; click auto_scroll ile zaten kısmen emiliyor |

### Sayı hesabı

- Gizlenecek: get_cursor_position, get_agent_cursor_state, check_permissions,
  health_report, debug_window_info, get_session, list_sessions, get_guide,
  parse_visual_regions(şartlı), set_window_frame, 4 cursor kozmetiği,
  start/end_session = **16**
- Birleşecek (emilen): get_screen_size (−1), double_click/right_click (−2),
  hotkey (−1) = **4**
- **44 − 16 − 4 = 24 model-görünür araç.** Sürücü 63 araç aynen sunulmaya
  devam eder; middleware gizlileri kendi içinde çağırır.

## 8. Önceliklendirilmiş Optimizasyon Yol Haritası

| # | İş | Etki gerekçesi | Doğrulama (ölçü) |
|---|---|---|---|
| P0 | Teşhis+session+cursor kozmetik kümelerini (16) model uzayından gizle; sağlık/permissions probunu middleware hata yoluna göm | §1.2 yanlış-seçim + §5.2 örtüşme kanıtı; en ucuz, risksiz | Kendi mini görev seti: aynı görevler 44 vs 24 menü ile, adım bütçesi 15/50 ayrı; seçim hatası + token/turn ölç |
| P0 | `parse_visual_regions`'i catalog gelene kadar gizle (hata ipucu zaten var) | Her çağrı boşa tur; §7 tablosu | Çağrı sayacı sıfır; hata yolunda takılan görev yok |
| P1 | Tıklama üçlüsünü `click{button,count}` ve tuş ikilisini `press_key{keys}` yap (eski adlar middleware'de alias kalır, sözleşme kırılmaz) | Anthropic konsolidasyon ilkesi (§6); OpenAI deseni | Parametre-hatası oranı eski adlara göre ölç; batch adımlarında gerileme yok |
| P1 | Batch'i varsayılan yap: prompt'ta "ardışık bilinen iş tek batch + observe_after" kuralı; tek tek çağrı istisna | CoACT adım verimliliği (§4) + Anthropic round-trip tasarrufu | Görev başına adım + inference geçişi sayacı; 15/50 bütçe ayrı rapor |
| P1 | Screenshot varsayılanını kısmak: `scroll_into_view include_screenshot` ve window-state okumalarında ağaç-önce; görüntü isteyince | §3.2 token maliyeti; batch observe deseni zaten doğru | Tur başına image token sayacı |
| P2 | Diff dönüşü: post-state + `wait_for_change` tam ağaç yerine değişen elemanlar | A11y-Compressor %22 token bulgusu (§3.1-3.3) | Aynı görevde token/okuma; doğruluk gerilemezse kalıcı |
| P2 | Modal detection: popup/dialog açıkken arka ağacı buda | A11y-Compressor teknikleri (§3.1) | Popup'lı görevlerde token + başarı ayrı ölç |
| P2 | Hafif revision probe: `wait_for_change`'in tam-ağaç poll'unu ucuz probe'a taşı | Kodda yazılı maliyet notu (§3.3) | Poll başına sürücü süresi; davranış aynı |
| P3 | Deferred/on-demand tier: nadir araçlar (`set_window_frame` vb.) oturum başında opt-in ile açılır, tur içinde değişmez | Tool Search kanıtı (§1.2) ama oturum-sabiti cache'i korur | Tier değişimi yalnız oturum başında; cache invalidation sayacı |

Ölçüm disiplini (master plan ile aynı): her puan adım bütçesiyle (15/50/100
ayrı), kendi mini görev setiyle, parametrik varyasyonlarla. KumoBot'un kendi
OSWorld puanı hâlâ yok — bu raporun hiçbir sayısı KumoBot puanı değildir.

## 9. Hız / Latency: Süre Nereye Gidiyor, Computer Use Nasıl Hızlandırılır?

### 9.1 Tur maliyeti dağılımı: süre model çağrısında

- **OSWorld-Human latency çalışması (arXiv:2506.16042)** ilk uçtan-uca zaman
  ölçümüdür: en iyi ajanlar bile insan trajektoriesine göre **2,7–4,3 kat fazla
  adım** atıyor; görevler dakikalara karşı **onlarca dakika** sürüyor. Zamanın
  yarısından fazlası (bazen ~%75) **planlama** LLM çağrılarında; judging/
  reflection ikinci kalem (%22,5 / %33,6). Adım sayısı arttıkça her adım
  **3 katına kadar** uzayabiliyor (bağlam büyümesi). Kaynak:
  https://arxiv.org/abs/2506.16042
  Çeviri: hızın ana kolu sürücü değil **tur sayısı × tur başına planlama süresi**.
  Aynı gözlemden doğru yapılabilecek aksiyonları gruplamak, çalışmanın kendi
  önerisi: https://arxiv.org/html/2506.16042v2
- Anthropic Programmatic Tool Calling gerekçesi aynı: her API round-trip
  yüzlerce ms–saniye inference; 20+ çağrıyı tek kod bloğunda koşmak 19+ geçişi
  eliyor. Kaynak: https://www.anthropic.com/research/advanced-tool-use
- Rakip hız iddiası (koşullu): Gemini 2.5 CU, Browserbase harness'ında
  Online-Mind2Web ~**%70+ doğruluk, ~225 sn latency** grafiğiyle "en düşük
  latency" ilan ediyor; adım bütçesi ve görev karması grafikte, metin sayısı
  **doğrulanmadı**. Kaynak:
  https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/

### 9.2 Batching: N tur → 1 tur (en büyük kol)

- Anthropic reference `computer_batch`: N mekanik aksiyon = **1 round trip**;
  uzun görevlerde wall-clock ve output token belirgin düşer. Risk: bileşik
  hata — 2. aksiyon 1.'nin görsel sonucuna bağlıysa batch stale varsayımla
  sürüklenir. Öneri: sadece kendi kendine yeten alt aksiyonlar (form doldurma,
  kısayol zinciri, bilinen hedefe scroll+click); keşif/hata-kurtarma değil.
  Kaynak: https://claude.com/resources/articles/best-practices-for-computer-and-browser-use-with-claude
- Anthropic computer-use dokümanı: batch screenshot ile bitmezse son sonuca
  ekstra görüntü eklemek **bir round-trip tasarruf** eder.
  Kaynak: https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- OpenAI: `computer_call.actions[]` sıralı koşulur, **tek screenshot** döner.
  Kaynak: https://developers.openai.com/api/docs/guides/tools-computer-use
- KumoBot karşılığı `batch_actions` (maks 20 adım / 25 genişletilmiş) +
  `observe_after`; eksik hız parçası prompt varsayılanı: "ardışık bilinen işi
  batch'le, tekil çağrı istisna" kuralı + Anthropic'in batch hatırlatma
  nudge'ı deseni (aynı best-practices kaynağı, Periodic reminder nudges).

### 9.3 Gözlem maliyeti: ağaç okuma, screenshot, zoom

- **Screenshot token'ı:** her görüntü ~**1.000–1.800 input token**; 200k bağlam
  100'den az screenshot'ta dolabilir. Önerilenler: cache breakpoint'leri son
  3 tool_result'a gezdirme, eski screenshot'ları **tek tek değil toplu**
  budama (keep 3, interval 25) — prefix byte-sabit kalırsa cache yaşar.
  Kaynak: https://claude.com/resources/articles/best-practices-for-computer-and-browser-use-with-claude
  (Context management bölümü)
- **Ölçek = tek en büyük optimizasyon:** API iç sınırları (Claude 4.6 ailesi:
  uzun kenar 1568px, toplam 1,15MP) aşan görüntü sessizce küçültülür, koordinat
  kayar. Başlangıç önerisi **1280x720**, native 4K gönderme. Aynı kaynak §1.
- cua-driver tarafı: `get_window_state` ağaç + screenshot'ı tek çağrıda döner;
  sadece yeniden indeksleme gerekiyorsa `include_screenshot: false` görüntüyü
  atlar. Perception parse ölçümü: **Windows'ta screenshot başına ~8–9 sn**
  (macOS 2–2,5 sn, Linux 3,5–4 sn) — bu yüzden perception varsayılan yol
  olamaz, zaten KumoBot'ta kapalı/ipuculu.
  Kaynak: https://cua.ai/docs/cua-driver/concepts/how-cua-driver-works
- **Doğrulama maliyeti (cua action ladder):** sadece eleman basamağı sürücüce
  kendi kendini doğrulayabilir (`effect=confirmed`); geri kalanı
  `unverifiable` → doküman "tekrar gözle ve kontrol et" der. Yani post-state
  okuması güvenlik için gerekli ama her mekanik adımda değil, **batch
  sınırında** toplu doğrulama hız/dürüstlük takasıdır (§9.5).
  Aynı kaynak.

### 9.4 Poll maliyeti: tam-okuma yoklaması yerine hafif algı

- KumoBot `wait_for_change` bugün 250ms tabanla **tam `get_window_state`**
  poll eder (kodda yazılı: 30 sn beklemede ~120 tam yürüyüş; hafif read ayrı
  gelecek iş olarak işaretli — `schema.rs`).
- İlke kanıtı (Microsoft UIA dokümanı): UIA event'lerine abone olmak,
  "elemanları sürekli poll etme ihtiyacını ortadan kaldırır", kapsamlı
  dinleme verimliliği artırır.
  Kaynak: https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-eventsforclients
- ⚠️ Doğrulanmadı: cua-driver'ın MCP yüzeyinde event/subscription aracı
  dokümanda yok (araç referansı tarandı:
  https://cua.ai/docs/cua-driver/reference/mcp-tools). Yani KumoBot için
  uygulanabilir ara yol event değil, **revision-only hafif probe**
  (ağaç yürüyüşü yapmadan revision/title karşılaştır) + tam okuma yalnız
  değişimde. Beklenen etki: bekleme süresince sürücü işi ~sıfırlanır; büyüklük
  yerel ölçüm ister.

### 9.5 Taşıma katmanı ve soğuk açılış

- KumoBot yerel gerçekler (koddan):
  - `--direct` tek süreç, daemon yok ([computer_registration.rs](../../crates/kumo-mcp/src/computer_registration.rs) `DIRECT_SHIM_ARGS`).
  - External proxy sürücüyü **ilk izinli istekte lazy spawn** eder, sonra sıralı tek-uçuş relay ([proxy.rs](../../crates/kumo-mcp/src/proxy.rs) ComputerProxyHandler).
  - Ephemeral probe bütçesi sözleşmede **3 sn** (spawn+initialize+call+EOF bu bütçeye sığmak zorunda — `PROBE_CALL_TIMEOUT`).
  - Oturum bot bilgisayarı kullanınca otomatik açılır, tur sonu `Off`'a iner ([state.md](../state.md) satır 13) → soğuk açılış ilk turun kritik yolunda.
- cua tarafı: her bağlantı bir implicit oturum; **5 dk idle sonrası oturum
  biter, eski token'lar geçersizleşir** — keep-warm yoksa ilk çağrı taze
  observation ister. Kaynak (Processes and sessions):
  https://cua.ai/docs/cua-driver/concepts/how-cua-driver-works
- Taşıma gecikmesi ikincil kanıtı (blog ölçümü, işaretli): koşan MCP stdio
  sunucusunda pipe maliyeti "neredeyse sıfır", soğuk spawn bir Node örneğinde
  54,1 ms ölçülmüş. Kaynak: https://flaviocopes.com/mcp-vs-direct-api/
  ⚠️ Tek blog ölçümü; KumoBot'un Rust sürücüsünde sayı taşınamaz. Yön:
  per-call taşıma ucuz, **spawn+initialize+ilk observation** pahalı parça.
  Doğrudan süreç-içi SDK çağrısı (cua `CuaDriver.create()`) spawn'ı eler ama
  yetki kimliği/kumod sınırı desenini değiştirir — hız gerekçesiyle tek başına
  yapılmaz (bkz. cua integration tablosu, aynı how-it-works kaynağı).

### 9.6 Paralellik ve toplu doğrulama trade-off'u

- Paralel mutasyon: cua dokümanı "native input admitted **one action at a
  time**" ve tüm oturumlar tek ekran/focus paylaşır der. Yani **bağımsız
  görünen yazma adımları bile sürücüde serileşir**; paralellik ancak
  farklı pencerelere salt-okumalarda (list_windows, clipboard_read gibi)
  işe yarar ve KumoBot proxy'si de tek-uçuş sıralı relay yapar
  ([proxy.rs](../../crates/kumo-mcp/src/proxy.rs)).
  Kaynak: https://cua.ai/docs/cua-driver/concepts/how-cua-driver-works
- Spekülatif değil, aynı-observation gruplaması: OSWorld-Human'ın önerisi —
  aynı görselden doğru yapılabilen aksiyonlar tek planlama çağrısında
  (§9.1). Bu, KumoBot `batch_actions`'ın tam karşılığı; bağımlı adımda
  (önceki sonucuna bakan) batch yapılmaz (Anthropic bileşik-hata uyarısı, §9.2).
- Post-state toplu doğrulama: her adımda ayrı tam okuma yerine batch sonunda
  tek `observe_after` okuması; geri alınamaz adımlarda (gönder/sil/öde)
  doğrulama adım başına kalır — hız kazancı mekanik zincirde, güvenlik
  kritik adımda korunur. cuanın `confirmed` basamağı (eleman yolu) zaten
  okumasız doğrulama verir (§9.3).

### 9.7 KumoBot için ilk 5 hız optimizasyonu (emin kazanç sırasına göre)

| # | Optimizasyon | Beklenen etki | Kanıt |
|---|---|---|---|
| 1 | **Batch varsayılanı**: mekanik zincirler `batch_actions` + `observe_after=true`; prompt kuralı + hatırlatma nudge | Tur sayısı/task düşer (§9.1: planlama sürenin >%50'si); N aksiyon 1 inference geçişine iner | OSWorld-Human gruplama bulgusu; Anthropic batch (N→1 round trip) — yukarıda |
| 2 | **Screenshot kısmak**: yeniden okumalarda `include_screenshot:false` varsayılanı; görüntü gereken yerde API sınırına ön-küçültme (1280x720 sınıfı) | Tur başına 1.000–1.800 token/işlem maliyeti düşer; yanlış ölçekten retry'lar azalır | Anthropic best practices §ölçek + §context |
| 3 | **Effort/model kademesi**: mekanikte low-or-medium effort / hızlı model, planlamada yükseltme (sağlayıcı destekliyorsa) | Medium ≈ high'ın yarı output token'ı aynı başarı (retry'lı); low, no-thinking'den toplamda ucuz | Anthropic effort tabloları (Claude 4.6/4.7 iç ölçümü; başka sağlayıcıda doğrulanmadı) |
| 4 | **Toplu post-state + hafif wait probe**: batch sonu tek doğrulama; `wait_for_change`'de tam-ağaç poll yerine revision-only probe | Sürücü tam-yürüyüş sayısı ve bekleme CPU'su düşer; A11y-Compressor %22 token bulgusuyla akraba | cua ladder (§9.3) + UIA event ilkesi (§9.4); parap/cache Bölüm 3 |
| 5 | **Isıtma**: spawn+initialize+probe'u ilk araç çağrısından session aktivasyonuna taşı (arka planda); 5 dk idle penceresinde süreci yaşatma seçeneği | İlk tur latency'sinden spawn maliyeti çıkar (sözleşme bütçesi 3 sn'ye kadar ölçülen iş) | KumoBot kodu: lazy spawn ([proxy.rs](../../crates/kumo-mcp/src/proxy.rs)), probe bütçesi ([computer_registration.rs](../../crates/kumo-mcp/src/computer_registration.rs)); cua idle 5 dk kuralı |

Ek (6.): tarihçe budama deseni — görsel girdi açıkken eski kareleri toplu
placeholder ile değiştirme + son tool_result'lara cache breakpoint gezdirme
(Anthropic rolling buffer, §9.3). KumoBot prompt-cache bütünlüğü kuralıyla
uyumlu; ayrı iş kalemi olarak P2'ye yazılır.

## Doğrulanmayan Noktalar

- RAG-MCP / Less-is-More büyüklükleri KumoBot'un 44'üne ve frontier modellere
  doğrudan taşınamaz (yön kanıtı, sayı kanıtı değil).
- Unique örtüşme ölçümü satıcı kaynağı; bağımsız tekrar doğrulanmadı.
- A11y-Compressor tek 2026 çalışması; %22 token +5,1 puan KumoBot biçiminde
  ölçülmedi.
- RegionFocus kazançları statik benchmark + göreli %; canlı görev etkisi
  doğrulanmadı.
- Anthropic Tool Search iç ölçümleri (Opus 4 %49→%74 vb.) kendi MCP
  değerlendirmesidir; KumoBot görev setinde karşılığı ölçülmedi.
- Gemini desktop komut tam listesi bu çalışmada kısmen çekildi; browser ~20
  sayısı tablodan sayıldı, desktop sayısı doğrulanmadı.
- cua-driver güncel dokümandaki araç sayısı sürümden sürüme değişiyor;
  KumoBot pini 0.73.7 = 63 sayısı state/günlük kanıtlıdır, güncel doküman
  sayısı pin için geçersizdir.
- Hız ölçümleri KumoBot'un kendi görev setinde ölçülmedi: OSWorld-Human
  sayıları (2,7–4,3× adım, %50–75 planlama) S2/GTA1 sınıfı ajanlardandır;
  Anthropic effort/token sayıları Claude iç ölçümüdür; MCP spawn 54 ms blog
  ölçümüdür. Gemini ~225 sn grafik alt metnidir, adım bütçesi doğrulanmadı.
- cua-driver MCP yüzeyinde UIA event/subscription aracı dokümanda yok —
  event tabanlı `wait_for_change` uygulanabilirliği doğrulanmadı.

## Kaynaklar (birincil)

- Anthropic computer use toolset (17 üye, batch, zoom): https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- Anthropic define tools (konsolidasyon ilkesi): https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools
- Anthropic writing tools (az+iş-akışı aracı, concise format, token disiplini): https://www.anthropic.com/research/writing-tools-for-agents
- Anthropic advanced tool use (Tool Search %85, %49→%74; PTC %37): https://www.anthropic.com/research/advanced-tool-use
- Anthropic tool search dokümanı: https://platform.claude.com/docs/en/agents-and-tools/tool-use/tool-search-tool
- OpenAI computer use rehberi (9 aksiyon tipi, actions[] batch, exec_py): https://developers.openai.com/api/docs/guides/tools-computer-use
- Gemini computer use dokümanı (browser ~20 komut): https://ai.google.dev/gemini-api/docs/computer-use
- Gemini 2.5 CU duyurusu: https://blog.google/innovation-and-ai/models-and-research/google-deepmind/gemini-computer-use-model/
- RAG-MCP (arXiv:2505.03275): https://arxiv.org/abs/2505.03275
- Less is More (arXiv:2411.15399): https://arxiv.org/abs/2411.15399
- OSWorld (arXiv:2404.07972, pyautogui uzayı): https://arxiv.org/abs/2404.07972
- OSWorld-G / Jedi grounding (arXiv:2505.13227): https://arxiv.org/html/2505.13227v1
- A11y-Compressor (arXiv:2605.00551): https://arxiv.org/abs/2605.00551
- CoAct-1 (arXiv:2508.03923): https://arxiv.org/abs/2508.03923
- Visual Test-time Scaling / RegionFocus (arXiv:2505.00684): https://arxiv.org/html/2505.00684v2
- cua-driver MCP araç referansı: https://cua.ai/docs/cua-driver/reference/mcp-tools
- Unique tool overload değerlendirmesi (satıcı, orta güç): https://docs.unique.ai/administrators/research-evaluations/agents-tool-use/tool-overload-evaluations
- OSWorld-Human latency çalışması (arXiv:2506.16042): https://arxiv.org/abs/2506.16042
- Anthropic computer/browser use best practices (ölçek, effort, batch, cache): https://claude.com/resources/articles/best-practices-for-computer-and-browser-use-with-claude
- Cua Driver nasıl çalışır (ladder, perception süresi, süreç/oturum): https://cua.ai/docs/cua-driver/concepts/how-cua-driver-works
- Microsoft UIA event aboneliği (poll yerine event ilkesi): https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-eventsforclients
- MCP vs direct API (blog ölçümü, ikincil): https://flaviocopes.com/mcp-vs-direct-api/

### KumoBot içi kaynaklar

- [crates/kumo-proto/src/mcp.rs](../../crates/kumo-proto/src/mcp.rs) — allowlist 39 + sentetik 5
- [crates/kumo-mcp/src/computer_middleware/](../../crates/kumo-mcp/src/computer_middleware/) — mod/schema/wait_scroll
- [2026-12-12-computer-use-master-plan.md](2026-12-12-computer-use-master-plan.md)
- [2026-12-13-computer-use-rakip-fark-analizi.md](2026-12-13-computer-use-rakip-fark-analizi.md)
