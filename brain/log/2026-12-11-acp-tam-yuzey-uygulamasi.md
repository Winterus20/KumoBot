# 2026-12-11 — ACP tam yüzey uygulaması (Faz 1-5, ekip işi)

[docs/16](../../docs/16-acp-rakip-desenleri-uygulama-plani.md) planındaki ACP tablosunun 15 maddesinin tamamı üç kişilik ekiple (acp-core, acp-events, acp-persistent) uygulandı, lead entegre etti. Dal: feat/acp-full-surface.

## Gelenler

- Çekirdek: capabilities bildirimi/okuma, SessionNewParams (mcpServers + additionalDirectories), session/load/resume/close/delete/fork/list, set_mode, authenticate, prompt_blocks + PromptOutcome (stopReason/usage), hata data, ters istekler (fs/read+write kök hapsli+onaylı, terminal/* onaylı, elicitation/form).
- Olaylar/izin: plan/compaction/notice/user_message/commands/mode/config/session_info/retry + child-session _meta parser; yeni ExternalAgentEvent varyantları; allow_always tool_policies üzerinden (ApprovalGate tool_policy_allows/record_tool_policy).
- Kalıcılık: bot başına kalıcı ACP süreci + FIFO kilit, session_load/resume akışı, external_sessions tablosu (şema v16), MCP passthrough (enabled MCP'ler mcpServers olarak), soft cancel.
- Lead düzeltmeleri: cache-hit'te session_load replay kaldırıldı (canlı session reuseNow), cancel_soft eklendi, tests.rs imzaları güncellendi, şema testleri v16, clippy (items-after-test-module + too_many_arguments allow emsali).

## Doğrulama

- cargo test -p kumo-external: 64/64 (mock ACP entegrasyon testi dahil).
- cargo test -p kumo-store/-security/-mcp: yeşil (store 51).
- cargo check --workspace: yeşil. Clippy değişen crate'lerde temiz; kumo-agent lib-test'teki 2 unused import önceden var (diff boş), dokunulmadı.
- Canlı smoke (opencode 2.5.0): initialize (yeni caps) + session/new + prompt end_turn + usage/inputTokens + available_commands/config_option update'leri + session/load replay + session/close hepsi çalıştı.
- kumo-agent tam testi: kullanıcı tarafından iptal edildi, DOĞRULANMADI (lib derlemesi workspace check'te geçti).

## Kalanlar (planda Faz 6-10)

- Faz 6 scheduler/trigger/webhook (yeni crate kararı onay bekler), Faz 7 SKILL.md/kanal, Faz 8 Connected apps OAuth, Faz 9 taşınabilir takım + prompt ile ajan kurma, Faz 10 bot başına bilgisayar/browser lane.
- Bilinen sınırlar: elicitation form onayı Custom gate üzerinden (özel form UI yok); allow_always kaydı düz Approve + allow_always sunumu ile yazılır; fs confinement TOCTOU'ya karşı yazma öncesi yeniden resolve ile sınırlı.

## Ek (aynı gün): takılı yazıyor düzeltmesi + edge incelemesi

- **Belirti:** Rune'da cevap geldikten sonra yazıyor göstergesi takılı kaldı. **Kök neden:** external_turn döngüsü yalnız kanal kapanınca bitiyor; kalıcı ACP istemcisi reader'daki event sender clone'unu süreç yaşadıkça tutuyordu, kanal hiç kapanmıyordu. **Düzeltme:** AcpClient'a replaceable event sink slotu (set_event_sink); manager her tur başında sink'i bağlar, tur sonunda None yapar, kanal kapanır. Regresyon testi mock ACP testine eklendi (terminate etmeden kanal kapanışı). 64/64 + clippy temiz.
- **Edge incelemesi:** dört avcı alt ajan da sistem hatasıyla düştü (sonuç üretmedi); incelemeyi lead kod yolundan yaptı. Bulgular: (1) DÜZELTİLDİ - taze spawn + session_load replay'i güncel tura tarihçe chunk'ı sızdırıyordu; load öncesi sink detach, prompt öncesi reattach. (2) Çıkış yollarının tamamı detach/terminate kapsıyor (denetlendi). (3) stored_session_id preset+cwd doğruluyor; süreç tur arası ölürse prompt hatası + tek taze retry. (4) Geç update'ler detach sonrası düşer; sonraki tura sızıntı yarışı pratik olarak kapalı (artık risk düşük). (5) allow_always kaydı düz Approve ile yazılıyor (bilinen sınır, pattern tam title). (6) Abort edilen turda sink bir sonraki tura kadar ölü kanala bağlı kalabilir (zararsız, send'ler sessiz düşer).

## Ek 2 (aynı gün): Muse Ember CLI denetimi + düzeltmeler

Not: DSH subagent rotalarında Muse Ember yok (5 provider, hiçbiri içermiyor); model opencode CLI ile subagent olarak çağrıldı (opencode/muse-ember-1.1-free#max). Önceki avcı alt ajanlarının tamamı (9 deneme) sistem hatasıyla düştü; CLI yolu çalıştı.

Bulgular ve lead düzeltmeleri:
- KRİTİK allow_always: tek onay sessizce kalıcı izne dönüşüyor, kısa/jenerik başlık deseni genişliyordu. Düzeltme: desen için en az 8 karakter + jenerik başlık yasağı (kayıt ve fast-path), boş desen eşleşmez, kayıt hatasında warn + allow_once'a düşme.
- KRİTİK hata çıkışlarında detach yoktu. Düzeltme: tüm hata kollarında önce set_event_sink(None) sonra terminate; preset/cwd uyumsuzluğunda evict+terminate; taze spawn detach'li başlar; sink kilit zehirlenmesi warn.
- YÜKSEK session_load sızıntı pencereleri: reader'a aktif oturum filtresi eklendi (sessionId eşleşmeyen update düşer; child-session _meta istisnası korunur). Replay detach'i zaten vardı.
- ORTA cancel biased: external_turn select'ine biased eklendi (cancel her turda önce yoklanır).
- Kalan riskler: DB yazımlarına timeout yok (kilitlenme durumunda iptal gecikebilir), döngüde görev-bitişi dalı yok (detach garantisi yeterli görülüyor), allow_always kayıt semantiği (düz onay = kalıcı) UI'da gerçek always kararı olmadan sürüyor - desen sertleştirildi ama kök semantik Faz 4 UI işine kaldı.
- Doğrulama: cargo test kumo-external 64/64 + kumo-security 6/6; clippy değişen crate'lerde temiz (kumo-agent lib-test'teki 2 unused import önceden var).
