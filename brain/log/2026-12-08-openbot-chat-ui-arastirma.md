# 2026-12-08 — OpenBot Sohbet UI Araştırması

## Amaç

`nightly-labs/openbot` deposundaki sohbet (conversation) bölümünün mimarisini birincil kaynaklardan çıkarmak; KumoBot `ChatView` ile kıyaslanabilir bir araştırma kaydı bırakmak.

## Yapılanlar

- OpenBot `main` ağacında sohbet yüzeyi haritalandı: paylaşılan UI (`packages/ui/src/features/conversation/`) + Electron renderer wiring (`src/renderer/src/features/conversation/`).
- Shell (`ConversationView` = Header + Timeline + Composer + side panels/threads), `AgentMessage` / `MessageKind` modeli, TanStack tabanlı `createChatVirtualizer`, kelime bütçeli `streamingReveal`, contentEditable `ComposerEditor`, FIFO `QueuePanel` ve thread sekmeleri kaynak satırlarından doğrulandı.
- KumoBot `ChatView.tsx` ile farklar ve düşük riskli alınabilecek dilimler not edildi.
- Araştırma belgesi: [research/openbot-chat-ui.md](../research/openbot-chat-ui.md).

## Sonuç

Kod değişikliği yok; yalnızca `brain/` araştırma + dizin/durum/günlük güncellemesi. OpenBot PolyForm Noncommercial — desen öğrenme, kopyalama yok.
