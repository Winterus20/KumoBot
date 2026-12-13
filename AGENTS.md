# KumoBot — Agent Talimatları (Single Source of Truth)

Tüm ajanlar için tek bağlayıcı kural kaynağıdır. Uzun vadeli hafıza `brain/` altında yaşar; ayrıntılar burada tekrarlanmaz.

**Proje Aşaması:** v0.1 MVP çekirdeği (`9181464`) üzerine çoklu-provider kataloğu, modüler crate yapısı (2026-12-09) ve native Rune geçişi (2026-12-10) uygulandı; uygulama **pre-alpha** düzeyindedir (henüz alpha değil, ağır geliştirme altında, kararlılık garantisi yok); güncel durum için [brain/state.md](brain/state.md) esas alınır.

## Oturum Başı Okuma Rotası (30 sn)
1. [brain/state.md](brain/state.md) — aktif faz, doğrulama durumu, açık kararlar (≤20 KB bütçe; aşılırsa eski maddeler `brain/archive/` altına taşınır, changelog maddesi eklenmez). Her işe başlamadan önce `git fetch` + `git status` ile local↔GitHub senkronunu doğrula; ahead/behind veya beklenmedik kirli ağaç varsa işe başlamadan önce bildir.
2. [brain/index.md](brain/index.md) — **tam metni okuma**; yalnız görevle ilgili bölümü ara/outline ile aç (üretilmiş tablolar `scripts/brain-index.ps1` ile yenilenir).
3. `AGENTS.md` — bağlayıcı kurallar ve teslim kriterleri (bu dosya).
4. [brain/lessons.md](brain/lessons.md) — tekrar edilmemesi gereken dersler.
5. Yalnızca görevle ilgili `brain/decisions/`, `brain/specs/` ve `brain/research/` dosyaları.

## Mimari Özet ve Katı Kısıtlar
- **Workspace (16 üye):** `crates/kumo-proto` (donmuş DTO + `ts-rs` -> `apps/kumo-ui/src/generated/`), `crates/kumo-luau`, `crates/kumo-store`, `crates/kumo-security`, `crates/kumo-provider`, `crates/kumo-bots`, `crates/kumo-mcp`, `crates/kumo-hooks`, `crates/kumo-memory`, `crates/kumo-external`, `crates/kumo-agent`, `crates/kumo-server`, `crates/kumo-client`, `crates/kumod`, `crates/kumo-cli`, `apps/kumo-rune` (native UI). Ayrıntı: [README.md](README.md).
- **Frozen Contract:** `kumo-proto` alan/serde değişikliğinde `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilenir.
- **UI Gerçeği:** React/PWA ve Tauri silindi ve geri gelmeyecek; tek UI `apps/kumo-rune`'dur (native + opt-in wasm32 web). `apps/kumo-ui/` altında yalnız `ts-rs` çıktısı (`src/generated/`) yaşar, uygulama kodu yazılmaz.
- **Prompt Cache Integrity:** Dinamik hafıza, eklenti listesi veya bot kadrosu system prompt başına yazılmaz; `<system-update>` olarak mesaj sonuna eklenir.
- **Secret Boundary:** Luau düz metin sır okumaz; `{{secret:name}}` yalnızca `http_domains` doğrulaması sonrası `kumo.http` ağ sınırında enjekte edilir.
- **Luau Isolation:** Her eklenti kendi izole `mlua::Lua` VM/aktöründe çalışır (`sandbox(true)`, bellek/CPU limiti); VM Tokio task'ları arasında paylaşılmaz.
- **External Gate & SSOT:** Harici araç/CLI ajanları yalnızca standart stdio JSON-RPC 2.0 (`MCP`/`ACP`) kullanır; istemciler `kumod` üzerindeki `event_id` cursor ve idempotent `approval_id`/`action_id` uçlarını izler.

## Frontend Skill Kuralı
- `apps/kumo-rune` altında herhangi bir frontend değişikliği yapmadan **önce** şu 3 skill'i tek tek yükle ve [apps/kumo-rune/DESIGN.md](apps/kumo-rune/DESIGN.md) ilkelerine uy: `frontend-design`, `ui-ux-pro-max`, `web-design-guidelines` (kaynak: `.agents/skills/`). `vercel-react-best-practices` kural dışıdır (React UI silindi; skill dizinde durur).

## Komutlar (Windows PowerShell 5.1)
PowerShell 5.1'de `;` kullanın ve `$LASTEXITCODE` kontrol edin.
```powershell
cargo test -p kumo-proto
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
.\scripts\web-build.ps1 -Dev   # isteğe bağlı wasm32 web derlemesi (pnpm gerekmez)
.\scripts\check.ps1
```

## Branch/PR Stratejisi (hibrit)
- Küçük iş (docs, küçük fix): doğrudan `main`. Riskli/büyük iş (yeni crate/bağımlılık, proto/şema değişikliği, büyük refactor): `<feat|fix|docs|refactor|chore>/<konu>` dalı + PR. Dış katkılar her zaman fork PR + CI yeşili + sahip onayı.
- Merge yöntemi squash + auto-merge (repo ayarı; CI yeşil olunca girer), dallar otomatik silinir. `main` koruması PR merge'ünde CI check'lerini şart koşar (docs-only PR'da check koşmaz; sahip admin bypass uygular). Agent PR açmayı ve auto-merge etkinleştirmeyi oturum sonunda sorar; onay olmadan PR açmaz (bkz. Otomatik Commit bölümü).
- Pratik: onaylı büyük işte PR'ı draft erken aç (görünürlük + CI geri bildirimi); devasa işi stacked PR'lara böl. `[skip ci]` yalnız belge/ara kayıt commit'lerinde kullanılır.

## Otomatik Commit (diğer GitHub işlemleri sorulur)
- Agent, görevi doğrulanmış mantıksal adımı tamamlayınca **yalnız yerel commit**'i sormadan atar (küçük iş `main` dalına, büyük/riskli iş `<feat|fix|docs|refactor|chore>/<konu>` dalına). Push, PR açma/güncelleme, merge/auto-merge etkinleştirme, tag, GitHub release, uzaktaki dal silme gibi diğer GitHub işlemleri otomatik kapsamda değildir: agent bunları oturum sonunda tek soruda toplar ('diğer GitHub işlemlerini yapayım mı?') ve bekleyen işlemleri listeler; onay gelmeden yapmaz, onaylananları beklenen sırayla yapar ve sonucu oturum raporunda bildirir. Repo tarafındaki hazır otomasyonlar (squash+auto-merge ayarı, dal otomatik silme, `.github/workflows/dependabot-auto-merge.yml`) onaylı PR akışında aynen çalışır; ancak agent onay vermeden PR açıp bu akışı başlatmaz. Dependabot'ta da merge/kapatma kararı agentın değildir: değerlendirmeyi (kullanım yüzeyi + changelog) hazırlar, oturum sonundaki soruya ekler; allowlist'e crate ekleme de onaya tabidir.
- Ön şart: diff gözden geçirilmiş, ilgisiz değişiklik süpürülmemiş, sır/artefakt yok; koşulmamış test "geçti" sayılmaz. Yarım/bozuk durum yalnız feature branch'ine commitlenir, `main`'e asla. Oturum sonunda doğrulanmış yarım iş bırakılmaz; engel varsa yapılır değil raporlanır.
- Sormadan yapılmaz: yukarıdaki diğer GitHub işlemlerinin tamamı; ayrıca force-push, yeni bağımlılık/crate, kırıcı proto değişikliği, `accepted` ADR, başkasının dalını silme, sonek düşürme/1.0.0 (ADR'a aykırı bayat PR gerekçeli yorumla kapatılabilir).

## Sürümleme
- Tek kaynak kök `Cargo.toml` `workspace.package.version`; üyeler miras alır. Sürüm yalnız etiketlenecek durumda artar: PATCH uyumlu düzeltme, MINOR kırıcı değişiklik/büyük paket (0.x'te kırıcı = MINOR), saf refactor artırmaz. Artış + anotasyonlu tag + GitHub release (pre-release) **oturum sonundaki soruyla** yapılır; onay olmadan sürüm artışı commit'lense bile tag/release atılmaz.
- Etiketler: `v<versiyon>-pre-alpha.N` (şimdi) → alpha kriteri tutunca `-alpha.N` → stabilde soneksiz. Etiket anı (onay sonrası): `main`'e anlamlı kod değişikliği girmiş bir iş paketi merge olduğunda (yalnız belge değişimi etiketletmez); aynı sürümde sayaç artar, kırıcı paket varsa MINOR'a geçilir. Sonek düşürme ve `1.0.0` (yalnız proto sözleşmesi + şema sürekliliği sözü verildiğinde) ayrıca sorulur.
- DB şema sürümü ve Rune pin'i uygulama sürümünden bağımsızdır; biri artarken ötekiler artmak zorunda değildir.

## Modül Bölme Standardı
- **Ölçüm:** impl satırı = ilk `#[cfg(test)] mod ...tests` başlangıcı öncesi fiziksel satır (boş satır dahil; işaret yoksa toplam satır). Test-only dosyalar (`tests.rs`, `*_tests.rs`, `tests/` altı) ayrıca sayılır. Üretilmiş çıktı (`apps/kumo-ui/src/generated/`) ve vendored `.agents/` ölçüme girmez.
- **Eşikler:** impl **800+** → dosyaya dokunan agent iş raporunda bölme önerisi sunar (dosya + impl satırı + eşik/sinyal + sorumluluk kümeleri + bölme haritası + risk). **1200+** → planlı bölme: saf refactor dalı + PR, `pub use` facade ile public yollar aynı, davranış değişmez, özellik değişikliğiyle karıştırılmaz. Eşiği aşan dosyaya impl ekleyen agent ölçümü iş bitiminde yapar; sessizce geçilmez.
- **Boyut tek başına yetmez:** öneriye ek sinyal gerekir — birden çok sorumluluk kümesi, ~400+ satırlık tek fonksiyon/metot, sık çakışma. Tek sorumluluklu ve nadir dokunulan dosya izlenir, bölme dayatılmaz.
- **Test dosyaları:** test-only **1500+** satırsa konu/fake ailelerine göre bölme önerilir (öncelik düşük; ortak fake'ler ortak modda kalır).
- **İstisnalar:** veri/tablo dosyaları (ikon kataloğu, fiyat tablosu, migration listesi, bildirimsel katalog kurucuları) ve donmuş `kumo-proto` DTO dosyaları bölünmez (sözleşme/ts-rs riski). Kök `lib.rs`/`main.rs` ince kalır (<300 impl satırı; mod + re-export).
- **Sıcak alan ertelemesi:** üzerinde aktif iş bulunan dosya (sürmekte olan feature dalı, kirli ağaç) refactor edilmez; öneri "dal iner inmez" notuyla bırakılır. Önce davranış işi biter, sonra saf bölme.

## Derleme/Test Hızı (ajan kuralları)
- **Ucuz katman subagent'ta, görev sırasında (kesin kural):** Subagent yalnız iki şeyi koşar: `cargo check -p <crate>` (`.\scripts\check.ps1 -Fast -Package <crate>`, zorunlu) ve `scripts/ci/**` altına dokunduysa `python -m unittest discover -s scripts/ci` (~2 sn). Geri kalan her şey subagent kapsamı **dışıdır**: `clippy`, `test`/`nextest`, `test --doc`, `build`, `check --all-targets`, wasm32 check, generated drift, tam kapı — zaman kaybı + `target/.cargo-lock` kilidi çakışması üretir. `cargo fmt --check` de dahil değil: repo rustfmt-temiz değil (2026-12-13 ölçümü: 42 hunk kırmızı, 20 sn → sürekli yanlış alarm).
- **Ağır katmanı kapı ajanı koşar, ana ajan değil:** Tüm işler bitince ana ajan **bir kez** ayrı bir kapı ajanı çağırır (`test-runner`, yoksa `general`); bu ajan **tek zincirde** `clippy` + `test` (nextest) + `test --doc` + `build` + `kumo-proto` değiştiyse generated drift + `kumo-rune`/`kumo-client`/`kumo-proto` değiştiyse wasm32 check koşar ve **tek rapor** döner (`check.ps1` varsayılanı: test+clippy+drift; doctest ve wasm32 eklenir). Kapı ajanı, "subagent yalnız ucuz katman" kuralının **tek istisnasıdır**. Ana ajan bu komutları kendi koşmaz; kapıyı parçalara bölüp birden çok ajan çağırmaz, aynı iş için ikinci kez çağırmaz — yalnız kırmızı rapor gelirse onarım sonrası **bir kez** daha çağırır. Edit loop'ta `-Fast -Package <crate>`; commit öncesi en fazla `-Medium` (check+test). Telefonda `-Medium`/tam kapı koşulmaz; yalnız hedefli tek-crate check (bkz. CI maddesindeki ayrım).
- **Ana ajan büyük görevde yalnız orkestrasyon:** Makro işte (2+ dosya veya 3+ adım, yeni crate/özellik, mimari kırılma) ana ajan **kodu kendisi yazmaz ve cargo koşmaz**; işi planlar, subagent'lara böler (her biri tek yazıcı, ucuz `check` ile döner), kapı ajanını çağırır, raporları tek sonuçta birleştirir ve `brain/` kaydını düşer. Mikro işte (tek dosya, ≤3 çağrı) doğrudan kendisi yapar — orkestrasyon tek başına zaman kaybıdır. Rol dağılımı: **plan/böl/birleştir ana ajanda, yazma + ucuz check subagent'ta, ağır kapı kapı ajanında.** Aşama sırası global `AGENTS.md` §10'dadır (brief → paralel araştırma (bulgular dosyaya) → kullanıcıyla plan tartışması → paralel orkestrasyon → **kullanıcıya sorulduktan sonra** verifier → tek kapı ajanı).
- **Test koşucusu:** `cargo nextest run -p <crate>` varsayılan (paralel, yavaş-test raporu `.config/nextest.toml`); **doctestler nextest'te koşmaz** → `cargo test -p kumo-proto` ayrıca.
- **CI:** Push/PR'da GitHub Actions koşar (Linux: `cargo test --workspace` + clippy + generated drift; wasm32'de `kumo-rune` check) — belge-only push'lar (`*.md`, `brain/**`, `docs/**`, `rune-docs/**`, `LICENSE`) CI'ı tetiklemez; kırmızı CI ile merge yok. Cache temizliği günlük `cache-cleanup` workflow'u ile otomatik silinir (kullanılmayan/eski snapshot'lar; `scripts/ci/prune_caches.py`). Yerel/CI ayrımı: sıcak artifact'la tek-crate check, Python script testleri ve kumod smoke'u yerelde (saniyeler); soğuk derleme, wasm32 derlemesi, release paketleri ve full doğrulama CI'da. Telefon/Termux'ta tam workspace derlemesi koşulmaz (ısıtma/pil); yerel sonuç yalnız ön elemedir, merge hükmü her durumda GitHub CI'ındır.
- **İzleme (masaüstünde):** Editörde `bacon [check|test|clippy]` (`bacon.toml`); manuel komut beklemeden hata/test sonucu.
- **Erken patlatma:** Aynı anda yalnız **bir** cargo derlemesi; kuyruk (`Blocking waiting for file lock`) görürsen bekle, paralel cargo başlatma. `kumo-client`/`kumo-rune` derlemeleri `target/.cargo-lock`'ta seri.
- **İncremental disiplini:** `kumo-proto`'ya `mtime` dokunuşu bile tüm workspace test binary'lerini yeniden linkler (ölçüldü: 60,1 sn → şimdi 27,8 sn); DS'yu yalnız alan değişince derle, ayrıca `cargo` komutunu tekrar koşmada ısrar etme.
- **Profil/linker (değiştirme):** `Cargo.toml` `[profile.dev] debug=1` + bağımlılıkta `debug=false` + `split-debuginfo="unpacked"` + `build-override opt-level=3`; `.cargo/config.toml` MSVC `linker=rust-lld`; makine geneli sccache (`~/.cargo/config.toml`) — bu ayarlar fingerprint'e bağlı, biri değişince tek tam derleme kaçınılmaz.
- **Test stratejisi:** Yeni testlerde `#[serial]` kaçının (paralelliği bozar — repoda şu an 0); yavaş test görürsen fixture/DB kurulumunu küçült, nextest slow raporunu (30+ sn) hedef al.
- **Sistem (C paketi, uygulanmadı — kullanıcı/admin):** Defender istisnası veya Dev Drive; ayrı kayıt `brain/log/2026-12-10-derleme-hizi-arastirmasi.md`.

## Çalışma Sınırları (3-Tier Boundaries)
- **Always do:** Oturum başında `brain/state.md` oku; sonunda `brain/state.md` güncelle, `brain/log/YYYY-MM-DD-<konu>.md` ekle ve `scripts/brain-index.ps1` koşarak `brain/index.md` tazele (elle tablo tutma). `brain/state.md` ≤20 KB ve `brain/index.md` ≤15 KB bütçesini koru; aşılırsa eski içeriği aynı oturumda `brain/archive/` altına aynen taşı. Yeni hata/mimari dersi `brain/lessons.md` sonuna ekle. Epistemik sınırı koru; dış iddialarda birincil kaynak URL/dosya yolu ver.
- **Ask first:** Yeni workspace crate'i veya harici bağımlılık ekleme; `brain/decisions/` altına `status: accepted` ADR yazma veya mevcut kararı supersede etme; kırıcı `kumo-proto` API değişikliği veya `AGENTS.md` kapsam genişletmesi.
- **Never do:** `brain/decisions/` ve `brain/log/` dosyalarını geriye dönük değiştirme/silme (append-only); çalıştırılmamış testi geçti diye raporlama; `AGENTS.md`'yi şişirme — yeni kural eklerken özlülüğü koru (eskisini güncelle/sadeleştir); sert satır sınırı yok.

## Definition of Done
- [ ] Değişiklik kapsam içinde tamamlandı ve tasarım/kod gerçekliği çarpıtılmadı.
- [ ] İlgili teknik doğrulamalar çalıştırıldı (yerel: hedefli tek-crate check/test, script testleri, kumod smoke'u; hüküm: CI koşusu; belge-only ise link/`git status` kontrolü).
- [ ] **Canlı doğrulama (her işte zorunlu):** birim test + derleme yetmez — gerçek binary/süreç çalıştırılıp davranış gözle/kayıtla doğrulanır (ekran görüntüsü, süreç/pencere sorgusu, uçtan uca akış). "Testler yeşil" canlıda çalışmayan işi kapatmaz; özellikle UI/overlay/masaüstü özelliklerinde kanıt ekrandan alınır. Doğrulanamayan kısım açıkça "canlı doğrulanmadı" diye raporlanır.
- [ ] `brain/state.md` güncel durumu yansıtıyor.
- [ ] `brain/log/YYYY-MM-DD-<konu>.md` eklendi, `scripts/brain-index.ps1` koşuldu, `brain/state.md` ≤20 KB / `brain/index.md` ≤15 KB bütçesi içinde.

## Hızlı Harita
- [README.md](README.md) · [docs/11-mvp-implementation-plan.md](docs/11-mvp-implementation-plan.md) · [brain/state.md](brain/state.md) · [brain/index.md](brain/index.md) · [brain/README.md](brain/README.md)
