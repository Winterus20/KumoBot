# 2026-12-09 — Tek Sohbet Modeli ve Küçültme (19 Karar)

**Tarih:** 2026-12-09  
**Faz:** v0.1 MVP çekirdeği üzerine küçültme + çalışan e2e agent bot  
**Durum:** Tamamlandı (canlı provider turları ve tarayıcı smoke testi kullanıcı doğrulamasında)

---

## Amaç

Session kavramını tamamen kaldırmak, her botun tek sohbet ekranı olmasını sağlamak ve uygulamayı küçültürken çalışan bir e2e agent botuna odaklanmak. 19 soruluk grill görüşmesi sonrası kullanıcı onayı alındı; iş 4 paralalel iş paketiyle (proto/store, çekirdek servisler, UI, CLI) ekip olarak uygulandı.

## Yapılanlar

- **Domain:** Mesajlar artık doğrudan bot'a bağlı. `sessions` tablosu ve tüm session_id kolonları `bot_id` oldu; proto'da SessionSummary/SessionKind/SessionStatus/CreateSessionRequest/UpdateSessionRequest/CreateSideChatRequest/TransferToParentResponse silindi; ClearSessionResponse yerine ClearChatResponse{bot_id, archived_messages, flushed_memories}; EventEnvelope.bot_id; SessionCompacted -> BotCompacted; health/telemetry active_sessions -> active_bots; SendMessageRequest = {content} (bot path'te). HTTP: tüm `/sessions*` rotaları silindi; `GET|POST /bots/{id}/messages`, `POST /bots/{id}/cancel`, `POST /bots/{id}/clear` eklendi.
- **Migration v13 (bot_single_chat):** Yıkıcı geçiş — messages/memories/approvals/turns/turn_journal/events/usage_records/shell_jobs/quota gözlemleri silinir, sessions drop edilir, messages_fts bot_id'ye döner; bots, provider ayarları, Vault, plugin kayıtları ve tool_policies korunur. Compaction durumu bots.compaction_summary/compacted_up_to_message_id kolonlarında (get_bot_compaction_state/update_bot_compaction). v9/v10 gövdeleri kayıtlı isimler korunarak no-op yapıldı; v11/v12 korundu.
- **UI:** SessionList yerine ui/BotList.tsx (bot satırları, çalışma noktası, bekleyen onay rozeti, Sohbeti temizle, Yeni bot). Rail'den bot avatar şeridi ve Work düğmesi kaldırıldı; Chat rozeti bekleyen onay sayısı. ChatView'dan side chat tamamen silindi; başlık aktif botu gösteriyor. App açılış botu localStorage kumo_ui_active_bot_v1 ile hatırlanıyor, yoksa birincil bot. WorkInspector ve ApprovalCenter silindi; onaylar yalnız akış kartından. Speak/draft/kuyruk anahtarı bot id. Ctrl+Alt+N ve palette yeni-sohbet komutu kalktı, bot başına komutlar eklendi.
- **Çekirdek:** Agent tur kilidi bot bazlı (BotBusy), delegation hedef botun kendi sohbetine görünür yazıyor, memory build pinned/recall/vault bot_id ile, compaction bot kolonlarına; kumo-security ApprovalGate::request_approval tek Option<bot_id> imzası; hooks/Luau payload anahtarları bot_id; kumod e2e senaryoları A-E bot modeline uyarlandı.
- **CLI:** --session/--continue kaldırıldı; --bot <id|name> çözümü (id -> name -> primary -> ilk bot), POST /bots/{id}/messages, /bots/{id}/cancel.
- **Silinenler:** plugins/channel-telegram (bütün dizin). Workflow: Usage, SDUI paneller, Luau eklentileri, MCP, hafıza katmanı, compaction tutuldu. Tauri kabuğu aynen.
- Korunan istisnalar (domain dışı): ProviderLogin session_id (login akışı), telemetry 'session_credits' etiketi, ACP/Copilot wire session adları, v9/v10 migration kayıt isimleri, tool_policies legacy 'session' scope değeri.
- Compaction banner/divider bu dilimde kaldırıldı (BotCompacted no-op kabul edildi); BotProfile'a compaction alanı ekleme kararı entegrasyon sonrası takip işi.

## Doğrulama ve Kanıtlar

- `cargo test -p kumo-proto` -> 71 passed / 0 failed; `cargo test -p kumo-store` -> 46 passed / 0 failed (fresh DB + v12 upgrade testi dahil).
- `cargo test --workspace` -> **420 passed / 0 failed** exit 0 (iki koşuda da).
- `cargo test --test e2e_scenarios` -> 6 passed / 0 failed (senaryo A-E + 1) exit 0.
- `cargo clippy --workspace --all-targets -- -D warnings` -> exit 0.
- `pnpm --dir apps/kumo-ui build` -> exit 0.
- `cargo fmt --all` uygulandı, `cargo fmt --check` exit 0.
- Generated TS: bayat session tip dosyaları silindi, ClearChatResponse.ts eklendi, index.ts senkron; `check.ps1` drift adımının commit öncesi kırmızı olması beklenen davranıştır (drift git status'ta görünür).
- Kapsam kontrolü: kodda SessionList/WorkInspector/ApprovalCenter/createSession/isSideSession/ensure_default_session referansı 0; /sessions URL'si UI'da 0; Telegram dosyası 0. Git diff özeti: 105 dosya, +6578/-5395 (çalışma ağacındaki önceden kirli dosyalar dahil).
- Canlı provider turları (TokenHarbor/OpenCode/Antigravity/Copilot) ve tarayıcı smoke testi bu makinede kimlik bilgisi gerektirdiğinden koşulmadı; kullanıcının doğrulamasına açık.

## Açık Kalanlar / Sıradaki Adım

- Canlı tur doğrulaması: her provider yolunda bir bot oluşturup mesaj -> onaylı araç -> cevap akışı.
- Tarayıcı smoke: BotList tıklama, açılışta son bot hatırlama, Sohbeti temizle, bekleyen onay rozeti.
- Compaction banner/divider geri getirme kararı (BotProfile alanları).
- check.ps1 drift adımı commit sonrası yeşil olmalı.
