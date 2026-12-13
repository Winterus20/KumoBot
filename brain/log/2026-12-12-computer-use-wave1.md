# 2026-12-12 — Computer Use Wave 1 (Faz B kalıntıları + risk düzeltmeleri)

**Tarih:** 2026-12-12  
**Faz:** Computer Use Wave 1 (Faz B kalıntıları + risk düzeltmeleri)  
**Durum:** Tamamlandı (kod); push/PR sorusu açık

---

## Amaç

Faz A sonrası kalan Faz B işlerini ve risk düzeltmelerini kapatmak: RCE-eşdeğeri araç yasağı üç yüzeyde, ComputerAction onay kapısı, kalıcı Playwright profil/ikili çözümü, compaction/route provenance ve ACP sıfır-spawn resume fallback; ayrıca cua + iç risk araştırmalarını kapatıp Faz C kontratına kapı vermek ([kontrat v3.1](../research/2026-12-12-computer-use-faz-c-kontrat.md)).

---

## Yapılanlar

1. **B1 + B1-wire + B1-wirefix + 2:** RCE-eşdeğeri araçlar (kapalı küme + kelime-segmenti desen + camelCase) üç yüzeyde yasak; fail-closed keşif; politika imzası v4; native homoglif reddi (nonascii marker); Copilot ComputerAction eşlemesi. Native kapı Faz A'da, ACP/Copilot bağlaması bu wave'de kapandı. Desen katmanı heuristik — bilinçli sınır: genel sunucu keşif penceresi (7b) kabul edilmiş risk.
2. **B4 + B4-fix:** ComputerAction onay kapısı: Rahat = audit'li otomatik, Sor/Şiki = her eylemde onay; `always` asla yazılmaz (üç katman); ACP explicit-none + sole-always fallback dışlama; tespit sertleştirme (çıplak önek / case / title-verb / yaprak). Sor ≡ Şiki bugün özdeş (dürüst not).
3. **B2 + B2-wire + B2-fix + 2 + fix2:** kalıcı profil dizini sözleşmesi testli; **Real profil uygulandı fail-closed** (platform yolu, kilit reddi unix'te / Windows'ta WARN, sessiz izole yok); ikili çözümü (env otoriter `KUMO_PLAYWRIGHT_MCP` + legacy alias WARN → pinli 0.0.87 → MANIFEST'li sibling → PATH; node/Chrome yoksa fail-closed); Playwright kalıcı kurulum `data/tools/playwright-mcp-0.0.87` (MANIFEST.json kalıcı kanıt, alpha zincir riski).
4. **P1 + P1-fix + P1-fix2 + P1-fix3:** compaction `updated_at` koruması; route provenance parmak izi (ayar-only yazımlar route'u düşürmez; saat geri adımı `!=`); ACP sıfır-spawn `load→resume→new` fallback.
5. **Risk araştırmaları:** [cua kapanış araştırması](../research/2026-12-12-computer-use-risk-kapanisi.md), [iç riskler kapanış planı (V-R2 düzeltmeleri dahil)](../research/2026-12-12-ic-riskler-kapanis-plani.md).
6. **Dal durumu:** eşzamanlı oturum `fix/avatar-hop-akiciligi`'nde çalışmış; Wave 1 `feat/computer-use`'a taşındı (commit `fea6cd1` avatar dalında kaldı). Bu wave'in commit'i: `990ee70` (`feat/computer-use`, yerel).

---

## Doğrulama ve Kanıtlar

- **Kapı:** 1327 workspace test 0 kırık, clippy `-D warnings` temiz, fmt temiz, ts-rs drift yok.
- **Commit:** `990ee70` (`feat/computer-use`, yerel; push/PR sorusu açık).
- **Spike / kurulum yolları:** Playwright kalıcı kurulum `data/tools/playwright-mcp-0.0.87` + `MANIFEST.json`; cua-driver spike kanıtı `%LOCALAPPDATA%\Temp\opencode\cua-spike` (Faz A günlüğü).
- **Risk hükümleri:** cua Store bounded full-trust MSIX PASS, AppContainer ölçülmedi, `list_windows` display kapısı → keşif EnumWindows ile O-8'e, sağlık probu `status` değil izinli call, daemon'u KumoBot başlatır. İç riskler: V-R2 düzeltmeleri dahil (`/messages` tüm mesajları döner, compaction iki çağıranlı, bump listesi düzeltildi).

---

## Açık Kalanlar / Sıradaki Adım

- **Canlı resume smoke'u hâlâ yapılmadı** (tek kalan saha kanıtı; P1'in ACP fallback'i kod+testle kapandı, canlı kanıtı yok).
- AppContainer ölçümü ve çok-monitör testleri yapılmadı.
- 7b genel sunucu keşif penceresi kabul edilmiş risk (desen katmanı heuristik).
- `call_tool` savunması C1'e devredildi.
- **Sıradaki adım:** Wave 2 — Faz C C1 (standart tier; tren C2+C4+C3, O-1..O-12; kapılar B1/B2/B4/P1 merge — BL2/B1-wire/B4/P1 artık commit'li: `990ee70`). Bkz. [kontrat v3.1](../research/2026-12-12-computer-use-faz-c-kontrat.md), [master plan](../research/2026-12-12-computer-use-master-plan.md).
- Push/PR sorusu açık (yerel commit `990ee70`).
