# Aktif Uygulama Planı: Kumo Computer Engine v2 (Kilitli)

**Tarih:** 2026-12-15  
**Durum:** `locked — Faz 0 uygulamasına hazır`  
**Tam Mimari Şartname:** [2026-12-15-computer-engine-v2-plan.md](brain/research/2026-12-15-computer-engine-v2-plan.md)  
*(Önceki Freefall yamaları v3 ve yamalı `decision_drive`/`goal_step` parçaları, iki paralel kod denetçisi + `egm-design` düşmanca mimar denetimi sonrası bu birleşik plana devredilmiştir.)*

## Kilitli 4 Faz (Özet)

| Faz | Kapsam | Zorunlu Canlı Kapı |
|---|---|---|
| **Faz 0 — Temizlik, Named Pipe & Tek Kapı** | ~4.500 satır ölü/duplike kod sökümü; döngüsüz `kumo-computer` DAG; ACL+nonce korumalı Named Pipe IPC (`\\.\pipe\kumod-computer-<pid>`, 180 sn `/api` timeout dışı); `CodexAppServer` dahil ACP/Copilot tek onay + tek v22 audit pass-through; `Vm` fail-closed; overlay PID filtresi; ortak `instant` + ACP `<system-update>` enjeksiyonu; `Six Clocks` JSONL baseline. | Native + ACP (+ Codex): `scroll down` ~1 ms (`<system-update>` ACP'ye geçer), `AskAll`'da 408 yok + **tek** onay kartı + **tek** audit satırı, `list_windows` 0 overlay, baseline tablosu. |
| **Faz 1 — 4 Semantik Araç, `browser-` Routing & Settle** | Model yüzeyinde **yalnız 4 araç** (`computer_act`/`find`/`check`/`say`, 28 eski araç gizlenir); UFO2 predicate + `Unverified` tekrar yasağı; `browser-` Playwright/CDP ortak yönlendirme; aktif-tur DXGI/WGC `ChangeGate` + akıllı settle; pure-Rust `windows-rs` `DriverPort` geçişi. | Hesap Makinesi + çok adımlı tarayıcı görevi (Native & ACP), çift UIA yürüyüşü 1'e iner, duvar saati düşüşü ölçülür. |
| **Faz 2 — Kalibre `Decider` & Verified Replay Cache** | `LocalHeuristic` + `GeminiDecisions` (opt-in `gpt-6-luna`); **sıralı** 200 ms `step_done` pre-check (çift fatura yok); `HardClass`-önce ≤24 aday `resolve_target`; `verify-before-store` + salt-okunur UIA predicate'li **Action Replay Cache**. | Tekrarlı görevlerde Replay Cache hit (0 LLM), `decider_hits > 0`, yanlış tık 0, A/B raporu. |
| **Faz 3 — 4 Uçuş Modu, Streaming & Rune UI / Gizlilik** | Tek toplu `kumo-proto` + `ts-rs` (`Drive` hibrit varsayılan, `Background`, `Guide` mutasyon araçsız + overlay vurgu, `DryRun`); güvenli read streaming dispatch; `bot_panel/computer.rs` bölünmesi + 3 frontend skill + `egress_summary()` + canlı header pill. | 4 uçuş modu canlı kanıtı, Rune geniş/dar PNG & `--tree` PASS, final Native/ACP Six Clocks bench. |
| **Faz 4 — Opsiyonel (Ayrı Onay)** | `VisualGrounder` (`Dexter-1 0.8B` / `Jev Box`) + `LiveSession` (`Gemini Live` / `OpenAI Realtime`). | Canvas tıklama veya canlı sesli oturum kanıtı. |

## Çalışma Disiplini
- **Dal:** `feat/computer-engine-v2` (onaylı büyük iş — `AGENTS.md`).
- **Kural:** Subagent'lar yalnız `-Fast -Package <crate>`; faz bitiminde tek kapı (`clippy` + `nextest` + `doctest` + `build` + `drift` + `wasm32`) + **zorunlu canlı masaüstü doğrulaması**.
