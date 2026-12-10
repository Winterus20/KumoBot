# Sağlayıcılar Sekmesi Yükleme Gecikmesi

**Tarih:** 2026-12-10
**Kapsam:** `crates/kumo-provider` (`auth_probe.rs`, `catalog.rs`), `crates/kumo-server` (`handlers.rs`)
**Şikâyet:** `apps/kumo-rune` Sağlayıcılar sekmesi açıldığında "Sağlayıcılar yükleniyor…" uzun süre ekranda kalıyor (takılmıyor, geç geliyor).

---

## Ölçüm (düzeltme öncesi)

Eski `target/debug/kumod.exe` boş bir veritabanıyla 8799 portunda çalıştırıldı ve `GET /api/providers` zamanlandı:

| Çağrı | Süre |
| :--- | ---: |
| 1 (soğuk) | **10.884 ms** |
| 2 (yenileme) | **8.086 ms** |

Rune istemcisinin `list_providers` zaman aşımı `DEFAULT_TIMEOUT = 10 s` ([api.rs](../../crates/kumo-client/src/api.rs)). İlk çağrı bu sınırın **88 ms** altındaydı; makine yavaşladığında ekran hata durumuna da düşebilirdi.

Tek tek prob maliyetleri (aynı makine):

| Prob | Süre | Not |
| :--- | ---: | :--- |
| `agy usage` | **6.571 ms** | Ağdan kota çekiyor (Antigravity) |
| `gh auth status` | 1.076 ms | GitHub CLI |
| `opencode models` | 265 ms | Node CLI |
| `opencode --version` | 181 ms | Node CLI |

## Kök neden

1. **Sınırsız ve bloklayan süreç probu.** `auth_probe::run_output` `Command::output()` kullanıyordu: zaman aşımı yok, alt süreç öldürülmüyor. Üstelik async `build_provider_catalog` içinden doğrudan çağrıldığı için **tokio worker thread'ini** de blokluyordu.
2. **Önbellek yok.** Katalog her `/api/providers` isteğinde yeniden kuruluyor, dolayısıyla her yenileme tüm probları baştan çalıştırıyordu (8 s).
3. **Sıralı çalışma.** Problar art arda, `latest_cli_version` ağ çağrısı da (3 s tavanlı) onların ardından `await` ediliyordu; maliyet toplanıyordu.

## Düzeltme

| Değişiklik | Dosya | Ne yapıyor |
| :--- | :--- | :--- |
| `run_bounded` | [auth_probe.rs](../../crates/kumo-provider/src/auth_probe.rs) | `PROBE_TIMEOUT = 2500 ms`; süre dolunca `kill`. İki boru ayrı thread'lerde boşaltılıyor (boru tamponu dolup kilitlenmesin) |
| Yerel kimlik kontrolü | aynı | `~/.gemini/oauth_creds.json` içinde dolu `access_token`/`refresh_token` varsa Antigravity "giriş yapmış" sayılır; `agy usage` yalnızca yedek yol |
| TTL önbelleği | aynı | `PROBE_CACHE_TTL = 300 s`; `antigravity_signed_in`, `opencode_lists_models`, `cli_version`, `github_cli_signed_in_user` yanıtları saklanıyor |
| `clear_probe_cache()` | aynı + [handlers.rs](../../crates/kumo-server/src/handlers.rs) | Başarılı kurulum ve tamamlanan giriş sonrası önbellek düşürülüyor; eski "giriş yapılmadı" durumu 5 dakika görünmüyor |
| `antigravity_signed_in_fresh()` | [login.rs](../../crates/kumo-provider/src/login.rs) | Login akışı önbelleği değil taze ölçümü okur (giriş tamamlanması anında görünsün) |
| `spawn_blocking` + `tokio::join!` | [catalog.rs](../../crates/kumo-provider/src/catalog.rs) | Problar runtime dışında ve upstream sürüm kontrolüyle **eşzamanlı**; runtime thread'i artık bloklanmıyor |

## Doğrulama (düzeltme sonrası)

Aynı ölçüm düzeni (boş veritabanı, port 8799, yeni derleme):

| Çağrı | Önce | Sonra |
| :--- | ---: | ---: |
| 1 (soğuk) | 10.884 ms | **1.654–1.890 ms** |
| 2+ (yenileme) | 8.086 ms | **14–16 ms** |

Katalog içeriği değişmedi: `acp_opencode`, `acp_antigravity`, `copilot_sdk` → `ready` + `available: true`; anahtarsız raylar `vault_token`.

Kapılar:

- `cargo test -p kumo-provider` → **79 passed / 0 failed** (0.33 s; düzeltme öncesi bu paket `agy usage` yüzünden saniyelerce bekliyordu)
- `cargo test -p kumo-server` → **36 passed / 0 failed**
- `cargo clippy --workspace --all-targets -- -D warnings` → exit **0**
- `rustfmt --check crates/kumo-provider/src/auth_probe.rs` → temiz
- Yeni testler: `run_bounded_kills_a_probe_that_exceeds_the_deadline`, `run_bounded_reports_none_for_a_missing_binary`, `probe_cache_remembers_hits_and_empty_answers`, `antigravity_creds_path_is_the_gemini_oauth_store`

## Açık kalan

- Soğuk çağrıdaki kalan ~1,7–1,9 s tek seferlik: `gh auth status` + GitHub releases API. Daemon açılışında arka planda katalog ön-ısıtması yapılırsa ilk sekme açılışı da ~0 ms olur; bu dilimde **yapılmadı**.
- `cargo fmt --all -- --check` deposel olarak temiz değil (`kumo-client`, `kumo-rune/src/usage.rs`, `kumo-server/src/lib.rs`, `kumod/src/main.rs` önceden var olan farklar). Bu dilimde yalnızca dokunulan dosya biçimlendirildi.
