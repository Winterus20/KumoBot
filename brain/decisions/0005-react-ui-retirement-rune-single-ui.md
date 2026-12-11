---
id: 0005
status: accepted
created: 2026-12-11
valid_from: 2026-12-11
tags: [ui]
supersedes: null
---

# 0005 — React UI ve Tauri'nin Kalıcı Emekliliği: Tek UI Rune (Native + Wasm)

Bu ADR, [0001](0001-rust-microkernel-and-override-hooks.md)'in istemci/UI maddesini (Karar #2: `apps/kumo-ui` Web/PWA + `apps/kumo-desktop` Tauri istemcileri) **kısmen** supersede eder. 0001'in mikro-çekirdek, override kanca pipeline'ı ve PluginScope kararları aynen geçerlidir; supersedes alanının boş bırakılması bu yüzden bilinçlidir.

## Bağlam

- 2026-12-07'deki v0.1 MVP çekirdeği (`9181464`) arayüzü React 19 + TypeScript + Vite + Tailwind PWA (`apps/kumo-ui`) ve Tauri v2 kabuğu (`apps/kumo-desktop`) olarak kurmuştu ([0001](0001-rust-microkernel-and-override-hooks.md), [docs/03](../../docs/03-dil-ve-mimari-tradeoff.md)).
- 2026-12-09'daki Rust UI alternatifleri taraması ([2026-12-09-rust-ui-alternatives.md](../research/2026-12-09-rust-ui-alternatives.md)) "cam" kısıtının kalktığını ölçtü; mevcut yığın sıfırlandığı senaryoda Rune 94 puanla birinci çıktı (GPUI/WaterUI 79, Vizia 75) ve geçiş için 1 haftalık spike ön koşulu konuldu.
- 2026-12-10'da Rune geçişi uygulandı: native Rune binary (`apps/kumo-rune`, pin `cb9bbfa`) + `crates/kumo-client` (HTTP/WS/cursor), React/PWA ve Tauri silindi, `kumo-server` statik dağıtımı söküldü ([state.md](../state.md) 2026-12-10 maddeleri).
- Aynı gün wasm32 web hedefi eklendi: aynı görünümler tarayıcıda koşuyor, statik sunum `KUMO_UI_DIR` ile opt-in (`scripts/web-build.ps1`, varsayılan kapalı).
- Geçiş sonrası birkaç hafta boyunca belgelerde ve betiklerde "React dönebilir mi?" sorusu açık kaldı (`scripts/dev.ps1` ve `deploy/Dockerfile` hâlâ React derlemeye çalışıyordu; Docker build kırık, `--ui-dist` ölü bayrağı her iki deploy dosyasında da vardı).

## Karar

1. **React UI ve Tauri kalıcı olarak emekli edildi; geri gelmeyecek** (kullanıcı kararı, 2026-12-11). Yeni bir React/PWA veya Tauri arayüzü bu ADR supersede edilmeden açılamaz.
2. **Tek UI `apps/kumo-rune`'dur:** native masaüstü binary'si (Windows/Linux) ve aynı görünümlerin opt-in wasm32 web paketi. Mobilde dar ekran (<600 pt) düzeni + wasm paketi kullanılır.
3. **`apps/kumo-ui/` uygulama kodu taşımaz:** altında yalnız `kumo-proto`'nun `ts-rs` çıktısı (`src/generated/`) yaşar; yeni uygulama kodu yazılmaz.
4. **Deploy/dev akışları Rune/wasm varsayar:** `kumod` statik sunumu yalnızca `KUMO_UI_DIR` ortam değişkeniyle açılır (bayrak yoktur); betik ve Docker akışları Node/pnpm içermez.

## Gerekçe

- Geçiş sonrası kanıt: Rune native + wasm tek kod tabanından iki hedefi de besliyor; pnpm/Node toolchain bağımlılığı kalktı, kurulum/cross-build yüzeyi daraldı.
- Rune pin'i (`cb9bbfa`) ile upstream dev dalı dondurulmuş durumda; kumo-proto sözleşmedi donmuş kaldığı için UI değişimi daemon sözleşmesini etkilemiyor.
- Alternatiflerin hiçbiri (aşağıda) aynı anda native + wasm + tek kod tabanını o tarihteki kanıt düzeyiyle sunmuyordu.
- Kararın kalıcılığını açıkça ilan etmek, "React'i geri getirip onaralım" kısayolunu kapatır; kırık deploy akışları doğru yoldan (Rune/wasm'a çevirerek) onarıldı (2026-12-11, commit `f66922f`).

## Alternatifler

- **React UI'ı paralelde tutmak:** İki arayüzün bakım/toolchain maliyeti; Rune geçişi sonrası çift tutmanın gerekçesi kalmadı. Reddedildi.
- **Tauri kabuğuna dönüş:** WebView kabuğu + ayrı TS katmanı; native Rune varken ek katman gerekçesiz. Reddedildi. Yeniden değerlendirme tetikleyicisi: Rune'un bakımsız kalması veya pinli rev'in kullanılamaz hâle gelmesi — o durumda yeni ADR ile.
- **Leptos / Dioxus:** 2026-12-09 taramasında ağırlıklı skorlarda önde değildi (Dioxus watch-list'te kaldı; Leptos gelecek pilot adayı olarak not edildi). Rune spike'ı ve geçişi sonrası bu alternatiflerin kapısı kapandı; yeniden değerlendirme ancak Rune tarafında yukarıdaki tetikleyicilerden biri oluşursa.
- **NSH (nsh.dev):** [nsh-native-shell-fit.md](../research/nsh-native-shell-fit.md) analizinde KOŞULLU-HAYIR (pre-release churn, o tarihte PWA boşluğu). Olgunlaşırsa aday listesine yeniden girer; bu ADR tek başına onu yasaklar — mevcut tek-UI kararını yerinden oynatacak olgunluk ayrı ADR ister.

## Sonuçlar ve Kısıtlar

- **Etkilenen alanlar:** `apps/kumo-rune` (tek UI), `apps/kumo-ui/src/generated/` (yalnız ts-rs çıktısı), `crates/kumo-server` (`KUMO_UI_DIR` opt-in sunumu), `deploy/Dockerfile`, `deploy/kumod.service`, `scripts/dev.ps1`, `scripts/check.ps1` (pnpm adımı kaldırıldı), `AGENTS.md` frontend skill kuralı (React skill'i kural dışı).
- **Doğrulanması gerekenler:** İlk gerçek `docker build` + `dev.ps1` koşumu kullanıcı makinesinde (bu ADR yazıldığında statik denetim yapılmıştı); wasm paketinin canlı tarayıcı oturumuyla etkileşimli doğrulaması.
- **Yeniden değerlendirme tetikleyicileri:** Pinli Rune rev'inin bakımsız kalması, wasm32 hedefinin kaldırılması, Rune lisansında değişiklik. Bunlardan biri olursa karar yeni bir ADR ile supersede edilir; bu dosya geriye dönük düzenlenmez.
