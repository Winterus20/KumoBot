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

> **2026-12-15 ölçümü:** Aynı anda 4 subagent aynı `target/` üzerinde `check`+`test` koştuğunda aynı bağımlılık grafiği 4 kez derlendi ve dosya kilidinde sıraya girdi; `sccache --show-stats` yerel turda **0 hit** (dev profili `incremental` açık → sccache artımlı derlemeyi cache'leyemez). Kazanç ayarlarda değil, **ilerleyiş şeklinde**: yaz paralel, **derle seri**.

- **Dalga protokolü — yaz paralel, derle seri (kesin kural):** Aynı dalgada N ajan yalnız **dosya yazar**; hiçbiri `test`/`clippy`/`build`/`--all-targets` koşmaz. Dalga kapanınca ana ajan **tek** bir derleme turu (tercihen tek `cargo check -p <değişen set> --lib`) açar; hata çıkan crate'in sahibine döner. Amaç: bugün 4 kez ödenen grafiği 1 kez ödemek.
- **Subagent kapsamı (daraltıldı):** Subagent yalnız (a) yazar, (b) **bitişte en fazla bir** `.\scripts\check.ps1 -Fast -Package <crate>` (ya da `cargo check -p <crate> --lib`) koşar, (c) `scripts/ci/**` altına dokunduysa `python -m unittest discover -s scripts/ci` (~2 sn) koşar. `test`/`nextest`, `--all-targets`, `clippy`, `test --doc`, `build`, wasm32, generated drift subagent kapsamı **dışıdır**. `cargo fmt --check` de yok: repo rustfmt-temiz değil (2026-12-13: 42 hunk kırmızı, 20 sn → sürekli yanlış alarm).
- **Kapı kapsamı — değişen + ters bağımlılık:** Kapı ajanı önce `git diff --name-only` ile değişen crate'leri çıkarır, `cargo metadata` ile **ters bağımlılıkları** ekler ve yiyecekleri yalnız bu küme için koşar; **tam workspace kapısı yalnız PR/CI'da** (ya da 6+ crate değiştiyse). Tam workspace'i her yerel işte koşmak, proje kuralının ("hüküm CI'da") tersine zaman israfıdır.
- **Çift derleme yasak:** `cargo check` ile `cargo clippy` **ayrı artifact** üretir; kapıda ikisini birden koşma — `clippy --no-deps -p <küme> --all-targets -- -D warnings` hem typecheck hem lint yerine geçer. `cargo build --workspace` nextest'ten sonra neredeyse gereksiz: yerelde `cargo build -p kumod --bins` **yalnız canlı duman/çalıştırma yapılacaksa** koşulur (2026-12-23 ölçümü: **57,16 sn**). `test --doc` yalnız doküman örneği olan **değişen** crate'lerde; wasm32 yalnız `kumo-proto`/`kumo-rune`/`kumo-client` değiştiyse.
- **Standart hızlı ilerleme akışı (2026-12-23 ölçümü — ~15 dk → ~1–2 dk):** İlk `clippy` **1 dk 59 sn** (artımlı **5,48 sn**), ilk `nextest` **3 dk 46 sn** (testler **20,3 sn**), `kumod --bins` **57,16 sn**; `kumo-mcp proxy::tests::computer_act_is_holder_gated_and_refuses_non_verbs_without_spawning` tek başına **60,1 sn** (749 testin %95'i).
  1. **Geliştirirken:** yalnız `cargo nextest run -p <değişen>` (`fail-fast = false` → `.config/nextest.toml`, tüm hatalar tek turda çıkar).
  2. **Final kapıda (1 kez):** `cargo clippy --no-deps -p <değişen> --all-targets -- -D warnings`. Ara turlarda `clippy` koşma.
  3. **Canlı çalıştıracaksan:** yalnız o zaman `cargo build -p kumod --bins` (aksi hâlde atla: **-57 sn**).
  4. **Ortak struct alanı eklemeden önce:** `rg "<Struct> \{"` / `batch_search` ile tüm literal'leri aynı dalgada güncelle (**~2 dk** tasarruf).
  5. **Tam workspace kapısı:** yerelde koşma; GitHub CI'a bırak.
- **Ağır katman tek ajan, tek zincir (ana ajan koşmaz):** Tüm paketler `PASS` olunca ana ajan **bir kez** kapı ajanı çağırır (`test-runner`, yoksa `general`); tek rapor döner, parçalara bölünmez. Kırmızıysa onarım sonrası **bir kez** daha. Komutları ana ajan kendi koşmaz.
- **`kumo-proto` tek dokunuş:** Proto'ya `mtime`/alan dokunuşu tüm workspace test binary'lerini yeniden linkler (ölçüldü: 60,1 sn → 27,8 sn/link) ve `cargo test -p kumo-proto` generated TS'i yazar. Bu komut **dalga başına bir kez**; turda tekrar tekrar koşulmaz. Proto değişikliği tek toplu adımda yapılır.
- **Ana ajan büyük görevde yalnız orkestrasyon:** Makro işte (2+ dosya veya 3+ adım, yeni crate/özellik, mimari kırılma) ana ajan **kodu kendisi yazmaz ve cargo koşmaz**; planlar, paketlere böler (tek yazıcı/dosya kümesi), dalga derlemesini tek kanaldan yürütür, kapı ajanını çağırır, raporları birleştirir ve `brain/` kaydını düşer. Mikro işte (tek dosya, ≤3 çağrı) doğrudan kendisi yapar. Sıra global `AGENTS.md` §10'dadır.
- **Test koşucusu:** `cargo nextest run -p <crate>` varsayılan (paralel, yavaş-test raporu `.config/nextest.toml`); doctestler nextest'te koşmaz, ayrı ve kapsamlı koşulur.
- **Erken patlatma:** Aynı anda yalnız **bir** cargo derlemesi. `Blocking waiting for file lock` görürsen bekle; paralel cargo başlatmak dalgayı yavaşlatır, hızlandırmaz. Ajan sayısı arttıkça dosya yazımı paralel, derleme kuyruğu seri kalmalı.
- **CI:** Push/PR'da GitHub Actions koşar (Linux: `cargo test --workspace` + clippy + generated drift; wasm32'de `kumo-rune` check); belge-only push'lar (`*.md`, `brain/**`, `docs/**`, `rune-docs/**`, `LICENSE`) CI tetiklemez; kırmızı CI ile merge yok. Soğuk derleme, wasm32 ve release paketleri CI'da; yerel tur yalnız ön elemedir.
- **İzleme (masaüstünde):** `bacon [check|test|clippy]` (`bacon.toml`) — komut beklemeden sonuç.
- **Profil/linker (değiştirme):** `[profile.dev] debug=1` + bağımlılıkta `debug=false` + `split-debuginfo="unpacked"` + `build-override opt-level=3`; `.cargo/config.toml` MSVC `linker=rust-lld`; sccache makine genelinde açık ama yerel `incremental` turunda 0 hit (faydası CI/soğuk derlemede). Bu ayarlar fingerprint'e bağlı; biri değişince tek tam derleme kaçınılmaz. Hız değişikliği önermeden önce `cargo build --timings` ile ölç.
- **Test stratejisi:** Yeni testlerde `#[serial]` kaçının (paralelliği bozar — repoda şu an 0); yavaş test görürsen fixture/DB kurulumunu küçült, nextest slow raporunu (30+ sn) hedef al.
- **Sistem (uygulanmadı — kullanıcı/admin):** Defender istisnası (`target/`, `%USERPROFILE%\.cargo`) veya Dev Drive; ayrı kayıt `brain/log/2026-12-10-derleme-hizi-arastirmasi.md`.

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
