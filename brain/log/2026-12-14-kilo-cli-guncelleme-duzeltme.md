# Kilo CLI güncelleme düzeltmesi (2026-12-14)

## Sorun

Sağlayıcılar → Kilo Code → "CLI güncelle" hata verdi: güncelleme bitmiş
görünüyor ama `kilo` doğrulanmış güncel duruma gelmemiş; çıktıda Scoop
manifesti 404 (`ScoopInstaller/Main/.../bucket/kilo.json`).

## Kök neden (canlı doğrulandı)

- KumoBot, kilo güncellemesinde `kilo upgrade` çalıştırıyordu.
- `kilo upgrade` kurulum yöntemini kendi algılıyor; Windows'ta npm kurulumuna
  rağmen scoop seçiyor. Scoop'ta `kilo` kurulu değil ve Main bucket'ta
  `kilo.json` yok → 404.
- `kilo upgrade --method npm` de denendi: sessizce exit 1.
- Aynı işi doğrudan npm tarifiyle koşmak çalışıyor: 47 sn'de 7.7.7 → 7.8.40.

## Düzeltme

- `crates/kumo-provider/src/install.rs`: `acp_kilocode` artık
  `upgrade_command: None` — güncelleme kendi kendini güncelleme yerine
  mevcut npm tarifini `@latest` ile yeniden koşuyor (codex rayıyla aynı desen).
- `crates/kumo-provider/src/install/tests.rs`: kilo için `upgrade_command`
  None olduğunu sabitleyen assertion eklendi.

## Doğrulama

- `.\scripts\check.ps1 -Fast -Package kumo-provider` PASS.
- `cargo nextest run -p kumo-provider` (hedefli 2 test) PASS.
- Canlı: doğrudan npm tarifiyle kilo 7.7.7 → 7.8.40 oldu; `kilo --version`
  doğruladı. KumoBot üzerinden güncelleme düğmesi, yeni derlemeden sonra
  aynı yolu koşacak.

## Genelleştirme: global yöntem kuralı (aynı gün)

Kullanıcı kararı: her zaman global yöntem seçilsin. Kapsam soruldu, seçim:
"konuma göre global". Uygulama:

- npm -g tarifli raylar — kilo, cline, command-code, codex — güncellemede
  self-upgrade yerine global npm tarifini `@latest` ile yeniden koşuyor
  (`upgrade_command: None`); kural `InstallSpec::upgrade_command` doc'unda.
- cline ve command-code da bu tura dahil edildi (`cline update` /
  `command-code update` kaldırıldı).
- opencode tek istisna: çok-yöntemli global kurulum (bun/curl/npm/pnpm…),
  `opencode upgrade`'in yöntem listesinde scoop yok ve bu makinede çözülen
  kopya bun global olduğu için npm zorlaması gölgelenmiş ikinci kopya
  bırakırdı (~/.bun/bin, %APPDATA%\npm'den önce çözülüyor). Kendi
  upgrade'i çözülen kopyayı güncelliyor.
- Script rayları (agy/grok/cursor) ve manual-only ori değişmedi: global
  npm paketleri yok, vendor yolu tek unattended yol.

Doğrulama: `check.ps1 -Fast -Package kumo-provider` PASS; hedefli nextest
3/3 PASS (latest_version_sources, both_cli_rails, upgrade_args). Canlı
mekanizma kilo üzerinden bu oturumda kanıtlandı (aynı npm kod yolu);
cline/command-code için ayrıca canlı güncelleme koşulmadı.
