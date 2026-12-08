---
title: OpenBot Sohbet (Conversation) UI — Nasıl Kurulmuş
date: 2026-12-08
status: active
tags: [ui, bots, memory, provider]
---

# OpenBot Sohbet (Conversation) UI — Nasıl Kurulmuş

## Soru / Amaç

`nightly-labs/openbot` masaüstü uygulamasında sohbet bölümü (agent conversation pane) mimari olarak nasıl ayrılmış; mesaj listesi, streaming, composer, thread/queue ve yan paneller hangi katmanlarda çözülmüş; KumoBot `ChatView` için hangi parçalar örnek alınabilir?

## İncelenen Birincil Kaynaklar

- [nightly-labs/openbot](https://github.com/nightly-labs/openbot) — erişim/inceleme tarihi: 2026-12-08 (`main`)
- `packages/ui/src/features/conversation/` — paylaşılan SolidJS sohbet UI paketi
- `src/renderer/src/features/conversation/` — Electron renderer bağlama katmanı
- `packages/ui/src/data.ts` — `AgentMessage` / `MessageKind` modeli
- `packages/contracts/src/ipc-conversation-messages.ts` — IPC sözleşme yüzeyi
- `packages/ui/src/features/conversation/createChatVirtualizer.ts` — sanal liste
- `packages/ui/src/features/conversation/streamingReveal.ts` — streaming reveal
- `packages/ui/src/features/conversation/ComposerEditor.tsx` — zengin composer
- `src/renderer/src/features/conversation/ConversationView.tsx` — shell kompozisyonu
- `src/renderer/src/features/conversation/WorkspaceConversation.tsx` — workspace veri bağlama
- KumoBot: [apps/kumo-ui/src/components/ChatView.tsx](../../apps/kumo-ui/src/components/ChatView.tsx)

## Doğrudan Gözlemler (Kanıtlı)

### 1. İki katmanlı ayrım (presentational UI ≠ host wiring)

OpenBot sohbeti tek bir “ChatPage” değil; iki katmana bölünmüş:

| Katman | Konum | Rol |
| :--- | :--- | :--- |
| Paylaşılan UI | `packages/ui/src/features/conversation/*` | SolidJS bileşenleri: bubble, timeline satırı, composer editor, virtualizer, header, queue, threads |
| Desktop host | `src/renderer/src/features/conversation/*` | IPC / store / turns / agents bağlamı; `WorkspaceConversation` → `Conversation` → `ConversationView` |

Mobilde paralel bir `apps/mobile/src/features/chat/` yüzeyi var; masaüstü sohbetinin “asıl” referansı `packages/ui` + `src/renderer` çifti.

### 2. Shell kompozisyonu: Header + Timeline + Composer + yan yüzeyler

`ConversationView` ana sohbet panelini sabit bir dikey stack olarak kuruyor:

1. `ConversationHeader` — ajan avatar/ad, thread sekmeleri, `ProviderModelPicker`, pin’ler, remote-desktop
2. `ConversationTimeline` — sanallaştırılmış mesaj akışı + aktivite satırı + unread banner/divider
3. `ConversationComposer` — taslak, ekler, kuyruk, waits, voice, send
4. İsteğe bağlı `ConversationThread` (yan thread), `ConversationPanels` (settings / browser / file preview side panel)

Layout CSS (`.conversation-panel`) flex column; mesaj sütunu `clamp(1440px, 65vw, 1920px)` ile ortalanıyor; side panel dock/overlay/split modları class flag’leriyle yönetiliyor.

### 3. Mesaj modeli düz “role+content” değil; zengin timeline öğesi

`AgentMessage` (`packages/ui/src/data.ts`):

- Kimlik / tur: `id`, `turnId`, `author: "you" | "agent"`, `body`, `time`/`createdAt`
- Akış: `streaming?`, `animate?`
- Tür: `MessageKind` = `text | thinking | exchange | question | action-marker | plan | subagents | memory-changes | near-payment | error`
- Zengin yükler: `attachments`, `voiceRecording`, `imageGeneration`/`videoGeneration`, `questionPrompt`, `uiBlock`, `plan`, `subagents`, `memoryChanges`, `trace`, `citations`, `reactions`
- Sistem işaretleri: `actionMarker` (skill lifecycle, model-switch, context-reset, routine-run, marketplace-suggestion, MCP sign-in, …)

Yani “sohbet listesi” aynı zamanda onay kartı, plan, alt-ajan, rutin ve sistem olaylarının timeline’ı.

### 4. Satır render: `ChatMessageRow` + `MessageBody` ayrımı

- `ChatMessageRow`: hizalama (user end / agent start), avatar gutter, bubble variant, reaksiyonlar, pin, context menu, steps slot
- `MessageBody` (`MessageRendering.tsx`, ~1400 satır): markdown blokları, kod/önizleme, tablo, görsel galeri, uzun mesaj kısaltma (`20_000` karakter üstü collapse; önizleme `3_000`), reply quote, streaming reveal context
- Kullanıcı mesajında “yalnızca görsel” ise bubble gizlenebiliyor; ajan mesajı her zaman bubble içinde

### 5. Sanallaştırma + “stick to latest” birinci sınıf

`createChatVirtualizer` TanStack `Virtualizer` sarmalayıcısı:

- `anchorTo: "end"`, `followOnAppend: "auto"`, scroll-end eşiği `80px`
- ≤100 satırda static / progressive draw (önce son 10 satır, sonra frame başına 5 eski satır); >100’de tam virtualize
- Seçim (text selection) görünen aralık dışına taşsa bile seçili satırlar `rangeExtractor` ile canlı tutuluyor
- Eski geçmiş sınırı: ilk görünür satır üstte + scrollTop düşükse `onLoadOlder`
- Direct DM (`DirectConversation`) aynı virtualizer + `ChatScrollRail` mini-haritasını kullanıyor

`ConversationTimeline` / `AgentThreadView` satırları `translateY` ile konumlanan `.virtual-chat-row` DOM’u.

### 6. Streaming: ham append değil, kelime bütçeli reveal

`streamingReveal.ts`:

- Hedef metin uzadıkça `nextStreamingReveal` kelime regex’i ile bütçe harcayarak gösterir
- Minimum ~120 char/s + backlog catch-up; streaming bitince kalanı tamamlar
- Trail chunk’ları ile markdown blok kuyruğunda “kuyruk animasyonu” mümkün

KumoBot’taki gibi ayrı “aktif tur overlay” yerine mesaj kaydının kendisi `streaming: true` ile aynı satırda büyüyor.

### 7. Gruplama ve zaman işaretleri

`chat-grouping.ts`:

- Aynı gönderici + (aynı `turnId` veya ≤5 dk pencere) → `continuesSenderRun` (avatar/zaman bastırma)
- `CHAT_TIME_GAP_MS = 1 saat` ve gün ayırıcıları (`dayMarkerLabel`) timeline’da ayrı satır

### 8. Composer: contentEditable + token’lar, düz textarea değil

`ComposerEditor`:

- DOM tabanlı zengin editör (`composer-dom` / `composer-tokens`)
- Mention (`@agent`), skill, MCP, browser tab, thread, quote, attachment token’ları
- Paste/selection API’leri; send shortcut (Enter / Ctrl+Enter tercihi)
- Renderer `ConversationComposer` bunun üstüne: draft persistence (localStorage), upload store, queue edit, awaiting replies, requests inbox, context usage meter, voice morph, sign-in/usage notices, send control (stop / queue / send)

### 9. FIFO kuyruk ve thread’ler sohbet UX’inin parçası

- `QueuePanel` composer üstünde; ajan meşgulken mesajlar kuyruğa girer (pause/cancel/reorder/edit)
- `threads/` altında `AgentThreadView`, `ThreadTabs`, `BranchDivider`, hold metinleri (`usage-limit`, `agent-busy`, …)
- Header’daki thread sekmeleri + yan `ConversationThread` paneli; ana timeline’dan ayrı task/thread conversation snapshot’ı

### 10. Controller / store parçalama

Renderer tarafında tek god-component yok:

- `conversation-controller.ts` — draft’lar, voice, pending sends, attachment uploads, side panel state
- `conversation-scope` — view’a enjekte edilen birleşik API
- `stores/*` — activity, scroll, queue, composer, panels, voice, search, pins, …
- `WorkspaceConversation` — agents/turns/channels/servers/providers context’lerini `Conversation` props’una projekte eden ince orkestrasyon (~700+ satır prop wiring)

### 11. İkinci sohbet yüzeyi: Direct (insan–insan)

`DirectConversation.tsx` ajan timeline’ından ayrı; team presence, typing, unread banner, basit bubble + textarea. Aynı virtualizer/rail altyapısını paylaşır.

## Çıkarımlar ve Öneriler

> Aşağıdakiler gözleme dayalı mimari çıkarım; KumoBot ADR’si değildir.

1. **KumoBot bugün:** `ChatView.tsx` (~733 satır) tek React yüzeyi — mesaj listesi + tool card + streaming overlay + approval bar + düz textarea + header `ProviderModelPicker`. Sanallaştırma, thread, queue UI, action-marker timeline, zengin composer yok.
2. **OpenBot’tan alınabilecek ilk dilimler (düşük risk → yüksek değer):**
   - Mesaj satırı / body ayrımı (`ChatMessageRow` + markdown body)
   - Stick-to-bottom + “scroll to latest / new message tally”
   - Streaming’i ayrı overlay yerine kalıcı mesaj satırında `streaming` bayrağıyla büyütme
   - Composer üstü **queue** ve **approval/question kartlarını** timeline veya composer stack’e gömme (ayrı amber bar dışında)
   - Uzun araç çıktıları / mesajlar için collapse + “show more”
3. **Bilerek ertele:** contentEditable mention composer, ChatScrollRail, side-panel split browser dock, reaction/pin protokolü — OpenBot’un team/IPC sözleşmesine sıkı bağlı; KumoBot v0.1 proto’su henüz bu yüzeyi taşımıyor.
4. **Mimari ders:** UI paketini (görünüm) host wiring’den (oturum/WS/store) ayırmak; KumoBot’ta `kumo-ui` bileşenleri + `useKumoStore` zaten benzer bir çizgide — sohbet büyürken `ChatView`’ı `ConversationHeader` / `Timeline` / `Composer` alt bileşenlerine bölmek OpenBot deseniyle uyumlu.
5. **Lisans uyarısı:** OpenBot PolyForm Noncommercial; kod kopyalamadan desen/öğrenme seviyesinde kalınmalı.

## Doğrulanmamış Noktalar

- Canlı OpenBot masaüstü uygulamasında scroll/streaming hissi UI üzerinden ölçülmedi (yalnızca kaynak kod + CSS okundu).
- Host → agent runtime’ın mesaj projeksiyonu (`app-message-projection`, turn event → `AgentMessage`) satır satır izlenmedi; timeline’ın “hangi event hangi kind’e düşer” tablosu eksik.
- Mobil `apps/mobile/src/features/chat` ile desktop parity oranı doğrulanmadı.
- OpenBot’un WebSocket/IPC event şeması ile KumoBot `event_id` cursor modeli birebir eşleştirilmedi.
