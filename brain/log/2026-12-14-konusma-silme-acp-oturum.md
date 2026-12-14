# 2026-12-14 — Konuşma temizleme: harici (ACP) oturumu da sıfırlanıyor

**Belirti:** "Konuşmayı temizle"ye basıldıktan sonra agent eski konuşmayı hatırlamaya devam ediyordu.

## Teşhis — üç ayrı bağlam kanalı incelendi

1. **Mesajlar + compaction özeti — zaten doğru sıfırlanıyordu.** `clear_bot` mesajları arşivliyor (`archived_at`), aktif liste arşivi dışlıyor; `update_bot_compaction(None, None)` özeti NULL'lıyor.
2. **Hafıza + vault — tasarım gereği korunuyor (değiştirilmedi).** Temizleme önce aktif mesajlardan olguları `chat_fact` olarak uzun vadeli hafızaya flush ediyor; sonraki turda pinned notlar koşulsuz, ilgili hafıza kayıtları FTS recall ile, arşivlenmiş mesajlar vault aramasıyla (en fazla 5 isabet × 500 karakter) prompt'a geri girebiliyor; `recall_history` aracı da arşivi buluyor. Bu davranış 2026-12-09 kararının parçası ("memory korunur"); beklenen davranış "tam unutma" ise ayrı bir iş gerekli.
3. **Harici (ACP) oturum — gerçek kaçak.** `clear_bot`, `external_sessions` kaydına ve cached ACP sürece hiç dokunmuyordu; `Db::delete_external_session` store'da var ama üretimde çağıransızdı. Sonraki harici tur aynı süreçte `session_resume` ya da yeni süreçte kayıtlı oturumu `load_or_new_session` ile sürdürüyordu — harici agent konuşmanın tamamını kendi tarafında hatırlıyordu.

Copilot ve Codex yolları kontrol edildi: ikisi de tur başına yeni oturum açıyor (`copilot/turn.rs` `create_session`; `codex_appserver/mod.rs` `thread/start`), yani kaçak yalnız kalıcı süreçli ACP yollarında (OpenCode, Antigravity vb.).

## Düzeltme (`fix/clear-external-session`, 5 dosya)

- `ExternalAgentManager::invalidate_external_session` (yeni): cached ACP süreci mevcut `evict_persistent_acp` ile düşürür (sink detach + yetenek kapılı `session/close` + terminate), sonra `external_sessions` kaydını siler.
- `AgentLoop::invalidate_external_session` (yeni): manager yoksa no-op; RwLock zehirliyse poison recovery ile manager'ı yine de alır (sessiz no-op yerine).
- `clear_bot`: flush → arşiv → compaction sıfırlama sırasının son adımı olarak geçersizleştirmeyi çağırır.
- Rune onay kartı metni dürüstleşti: "…konuşması arşivlenecek; botun hafızası korunur. Emin misiniz?"

## Verifier bulgusu ve düzeltme turu (code-reviewer, tek tur)

Karar: `NEEDS_IMPROVEMENT`. Blocker: **TOCTOU yarışı** — handler'ın `is_turn_active` kontrolü ile `flush_bot_facts` await'i arasında başlayan bir tur, kilitsiz invalidate tarafından süreç ortasında kesilebilirdi; turun retry/persist'i eski oturumu diriltebilirdi (cache ya da kayıt olarak). Düzeltme: `invalidate_external_session` artık per-bot kilidi (`bot_lock`, turlar da aynı kilit altında koşar) altında evict + silme yapıyor; doc comment'teki yanlış güvenlik öncülü ("handler kontrolü korur") kaldırıldı. Minor poison-recovery de alındı. Cache-eviction için unit assert atlandı: `AcpClient` sahte kurgulanamıyor (tek ctor gerçek spawn; alanlar `pub(super)`) — mevcut fake-ACP lifecycle harness'ı hâlâ "pending port".

## Doğrulama (kapı, tek koşu)

- `cargo test --workspace`: **2069 passed / 0 failed / 5 ignored**; clippy `-D warnings` temiz; wasm32 `kumo-rune` check PASS; `kumod` build PASS.
- Yeni testler PASS: `invalidate_external_session_deletes_stored_record` (kumo-external), `bot_chat_clear_invalidates_external_session` (kumo-server) + mevcut clear testi.
- Drift aşaması yerelde kırmızıydı ama içerik diff'i boş: `cargo test -p kumo-proto` ts-rs çıktılarını yeniden yazınca Windows çalışma ağacında 110 dosya EOL/stat kirli göründü (proto değişmedi). `git restore apps/kumo-ui/src/generated` ile temizlendi; Linux CI'da bu kirlilik oluşmaz.
- **Canlı doğrulama:** gerçek harici ACP turu (opencode binary + model) bu oturumda koşulmadı. Kanıt: gerçek manager + handler + aynı DB ile entegrasyon testleri ve tam süit. İlk gerçek harici kullanıcı turunda "temizle → agent eski konuşmayı bilmiyor" teyidi yapılmalı.

## Bölme notu

`crates/kumo-external/src/manager.rs` 1739 impl satırı (1200+ planlı bölme eşiği aşıldı). Bu işte bölme yapılmadı (sıcak alan). Dal iner inmez saf refactor dalı önerisi: sorumluluk kümeleri `run_bot_turn` gövdesi / model-probe listeleme / computer bootstrap / ACP oturum yaşam döngüsü; `pub use` facade ile public yollar aynı kalır.

## Açık kalan

- Kaçak 1 (hafıza + vault geri beslemesi) tasarım kararı olarak duruyor; "tam sıfırlama" istenirse ayrı iş (flush'u kaldırmak + vault'u arşivden ayırmak + pinned politikası).
- `.gitattributes` ile generated ağaçta `eol=lf` pin'i yereldeki drift gürültüsünü kaldırır — ayrı küçük iş adayı.
