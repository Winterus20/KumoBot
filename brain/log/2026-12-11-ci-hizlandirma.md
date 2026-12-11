# 2026-12-11 — CI affected adımı tek çağrıya indirildi (`fix/ci-single-invocation`)

Kullanıcı sorusu üzerine: PR #19'un test işi 11dk44sn sürdü; adım süreleri incelendi — sürenin ~11 dakikası `cargo nextest + doctests (affected crates)` adımındaydı (13:03:55 → 13:15:00), cache geri yükleme yalnızca ~15 sn'ydi. Kök neden: affected çalıştırma crate'leri tek tek döngüyle derliyordu (`cargo nextest run -p <crate>` + `cargo test -p <crate> --doc`, clippy'de de aynı desen 6dk32sn). Her ayrı `-p` seçimi farklı feature birleşimi ürettiğinden fingerprint'ler kararsız kalıyor, paylaşılan bağımlılıklar tekrar tekrar derleniyor; temel crate'ler (provider/server) değişince etkilenen küme tüm workspace'e yakın olduğu için maliyet katlanıyor.

Düzeltme: affected test ve clippy adımları artık tek cargo çağrısında toplu `-p` listesiyle çalışıyor — feature birleşimi tek, bağımlılık grafı tek paralel geçişte kuruluyor, cache fingerprint'leri ana dal koşularıyla uyumlu kalıyor. Job adları/context'leri aynı (`test (Linux)`, `clippy (Linux)`; branch protection'a dokunulmadı), matrix yok.

Doğrulama: YAML ayrıştırma yerel OK; asıl ölçüm bu PR'ın kendi CI koşusunda (adım süreleri PR #19 ile karşılaştırılacak). Not: sccache hit oranı düşüklüğü (kayıtlardaki %12) değişen temel crate'lerin downstream'ini doğası gereği kaçırdığı için bu desenle birlikte ayrıca izlenmeli; named-context'li shard'lı matrix branch-protection bağlamlarını değiştirdiği için bilinçli olarak alınmadı.

## Ölçüm (PR #20 CI'ı)

- **test (Linux): 11dk44sn -> 4dk50sn**, **clippy (Linux): 6dk32sn -> 3dk19sn**, wasm32 check 26sn. Hepsi yeşil.
- Not: ci.yml değişimi full-run tetiklediği için bu koşu tüm workspace'i tek çağrıyla koştu (nextest adımı 4dk05sn) — PR #19'un etkilenen-küme döngüsünün (11dk05sn) yarısından kısa sürede, üstelik daha geniş kümeyle. Affected koşular bundan sonra bu tavanın altında kalmalı.
- Merge sırasında `main`'deki dağıtım kaydı (`807ca14`, brain-only) ile çakışma çıktı; iki state maddesi de korunarak çözüldü.
- PR #20 merge oldu (`f64edc2`). Merge öncesi ikinci CI koşusunda süreler daha da düştü: test **3dk14sn**, clippy **3dk25sn** (etkilenen küme koşusu). Workflow değişimi uygulama kodu olmadığı için yeni tag atılmadı; web paketi pre-alpha.5'te güncel.
