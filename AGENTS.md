# KumoBot — Agent Talimatları (Single Source of Truth)

Tüm ajanlar için tek bağlayıcı kural kaynağıdır. Uzun vadeli hafıza `brain/` altında yaşar; ayrıntılar burada tekrarlanmaz.

**Proje Aşaması:** v0.1 MVP çekirdeği (`9181464`: 5 Rust crate, `kumo-ui` React PWA, Tauri v2 kabuğu, 2 Luau eklentisi); güncel çalışma ağacı durumu için [brain/state.md](brain/state.md) esas alınır.

## Oturum Başı Okuma Rotası (30 sn)
1. [brain/state.md](brain/state.md) — aktif faz, doğrulama durumu, açık kararlar.
2. [brain/index.md](brain/index.md) — tüm ADR, spec, araştırma ve günlük kayıtları.
3. `AGENTS.md` — bağlayıcı kurallar ve teslim kriterleri (bu dosya).
4. [brain/lessons.md](brain/lessons.md) — tekrar edilmemesi gereken dersler.
5. Yalnızca görevle ilgili `brain/decisions/`, `brain/specs/` ve `brain/research/` dosyaları.

## Mimari Özet ve Katı Kısıtlar
- **Workspace:** `crates/kumo-proto` (donmuş DTO + `ts-rs` -> `apps/kumo-ui/src/generated/`), `crates/kumo-luau` (`mlua` Luau sandbox + `kumo.*`), `crates/kumo-core` (mikro-çekirdek), `crates/kumod` (7/24 daemon), `crates/kumo-cli` (`kumo`), `apps/kumo-ui` (Web/PWA/Tauri UI).
- **Frozen Contract:** `kumo-proto` alan/serde değişikliğinde `cargo test -p kumo-proto` ile `apps/kumo-ui/src/generated/` yenilenir.
- **Tauri Exclusion:** `apps/kumo-desktop/src-tauri` kök `Cargo.toml` dışında tutulur.
- **Prompt Cache Integrity:** Dinamik hafıza, eklenti listesi veya bot kadrosu system prompt başına yazılmaz; `<system-update>` olarak mesaj sonuna eklenir.
- **Secret Boundary:** Luau düz metin sır okumaz; `{{secret:name}}` yalnızca `http_domains` doğrulaması sonrası `kumo.http` ağ sınırında enjekte edilir.
- **Luau Isolation:** Her eklenti kendi izole `mlua::Lua` VM/aktöründe çalışır (`sandbox(true)`, bellek/CPU limiti); VM Tokio task'ları arasında paylaşılmaz.
- **External Gate & SSOT:** Harici araç/CLI ajanları yalnızca standart stdio JSON-RPC 2.0 (`MCP`/`ACP`) kullanır; istemciler `kumod` üzerindeki `event_id` cursor ve idempotent `approval_id`/`action_id` uçlarını izler.

## Frontend Skill Kuralı
- `apps/kumo-ui` altında herhangi bir frontend değişikliği yapmadan **önce** şu 4 skill'i tek tek yükle ve kurallarına uy: `frontend-design`, `vercel-react-best-practices`, `web-design-guidelines`, `ui-ux-pro-max` (kaynak: `.agents/skills/`).

## Komutlar (Windows PowerShell 5.1)
PowerShell 5.1'de `;` kullanın ve `$LASTEXITCODE` kontrol edin.
```powershell
cargo test -p kumo-proto
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/kumo-ui build
.\scripts\check.ps1
```

## Derleme/Test Hızı (ajan kuralları)
- **Önce dara:** Düzenleme döngüsünde `-Fast -Package <crate>` (yalnız check); commit öncesi `-Medium` (check+test); tam kapı (`check.ps1` varsayılanı: test+clippy+drift) yalnız push/teslim öncesi.
- **Test koşucusu:** `cargo nextest run -p <crate>` varsayılan (paralel, yavaş-test raporu `.config/nextest.toml`); **doctestler nextest'te koşmaz** → `cargo test -p kumo-proto` ayrıca.
- **İzleme:** Editörde `bacon [check|test|clippy]` (`bacon.toml`); manuel komut beklemeden hata/test sonucu.
- **Erken patlatma:** Aynı anda yalnız **bir** cargo derlemesi; kuyruk (`Blocking waiting for file lock`) görürsen bekle, paralel cargo başlatma. `kumo-client`/`kumo-rune` derlemeleri `target/.cargo-lock`'ta seri.
- **İncremental disiplini:** `kumo-proto`'ya `mtime` dokunuşu bile tüm workspace test binary'lerini yeniden linkler (ölçüldü: 60,1 sn → şimdi 27,8 sn); DS'yu yalnız alan değişince derle, ayrıca `cargo` komutunu tekrar koşmada ısrar etme.
- **Profil/linker (değiştirme):** `Cargo.toml` `[profile.dev] debug=1` + bağımlılıkta `debug=false` + `split-debuginfo="unpacked"` + `build-override opt-level=3`; `.cargo/config.toml` MSVC `linker=rust-lld`; makine geneli sccache (`~/.cargo/config.toml`) — bu ayarlar fingerprint'e bağlı, biri değişince tek tam derleme kaçınılmaz.
- **Test stratejisi:** Yeni testlerde `#[serial]` kaçının (paralelliği bozar — repoda şu an 0); yavaş test görürsen fixture/DB kurulumunu küçült, nextest slow raporunu (30+ sn) hedef al.
- **Sistem (C paketi, uygulanmadı — kullanıcı/admin):** Defender istisnası veya Dev Drive; ayrı kayıt `brain/log/2026-12-10-derleme-hizi-arastirmasi.md`.

## Çalışma Sınırları (3-Tier Boundaries)
- **Always do:** Oturum başında `brain/state.md` oku; sonunda `brain/state.md` güncelle, `brain/log/YYYY-MM-DD-<konu>.md` ekle ve `brain/index.md` tazele. Yeni hata/mimari dersi `brain/lessons.md` sonuna ekle. Epistemik sınırı koru; dış iddialarda birincil kaynak URL/dosya yolu ver.
- **Ask first:** Yeni workspace crate'i veya harici bağımlılık ekleme; `brain/decisions/` altına `status: accepted` ADR yazma veya mevcut kararı supersede etme; kırıcı `kumo-proto` API değişikliği veya `AGENTS.md` kapsam genişletmesi.
- **Never do:** `brain/decisions/` ve `brain/log/` dosyalarını geriye dönük değiştirme/silme (append-only); çalıştırılmamış testi geçti diye raporlama; `AGENTS.md` dosyasını 80 satır üstüne şişirme.

## Definition of Done
- [ ] Değişiklik kapsam içinde tamamlandı ve tasarım/kod gerçekliği çarpıtılmadı.
- [ ] İlgili teknik doğrulamalar çalıştırıldı (`cargo test`/`clippy`, UI build veya belge link/`git status` kontrolü).
- [ ] `brain/state.md` güncel durumu yansıtıyor.
- [ ] `brain/log/YYYY-MM-DD-<konu>.md` eklendi ve `brain/index.md` güncellendi.

## Hızlı Harita
- [README.md](README.md) · [docs/11-mvp-implementation-plan.md](docs/11-mvp-implementation-plan.md) · [brain/state.md](brain/state.md) · [brain/index.md](brain/index.md) · [brain/README.md](brain/README.md)
