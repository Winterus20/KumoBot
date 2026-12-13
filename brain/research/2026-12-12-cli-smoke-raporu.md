# CLI ACP stdio smoke raporu — 2026-12-12

Makinede kurulu/kurulabilir CLI'ların varlık, sürüm ve ACP/app-server initialize yoklaması. Login komutları **koşulmadı**; oturum/model akışı denenmedi. `initialize` yanıtları 15 sn, model listeleri 20 sn timeout ile koşuldu; süreçler yanıt/timeout sonrası ağaç hâlinde öldürüldü (artık süreç kalmadı).

## Yöntem ve ortam notları

- Varlık: `where.exe` + `Get-Command`. Varsayılan PATH'de yalnız `opencode` (bun) bulundu.
- Aktif Node symlink'i `C:\nvm4w\nodejs` → `v22.19.0`; bu kurulumda `npm`/`corepack` **yok**. Kurulumlar `C:\Users\Yigit\AppData\Local\nvm\v22.22.2` altındaki npm 10.9.7 ile, PATH'e `v22.22.2` + `C:\Users\Yigit\AppData\Roaming\npm` öne eklenerek yapıldı.
- `cline` (3.0.76) ve `kilo` (7.7.7) zaten `C:\Users\Yigit\AppData\Roaming\npm` altında kuruluymuş; o dizin PATH'de olmadığı için `where` bulamadı. Yeniden kurulum gerekmedi.
- `command-code@1.96.1` ve `@openai/codex` (codex-cli 0.177.3) bu koşuda `npm i -g` ile kuruldu; shim'leri `v22.22.2` kökünde.
- ACP isteği (cline/command-code/kilo/opencode): NDJSON tek satır — jsonrpc 2.0, id 1, method initialize, params: protocolVersion 1, clientCapabilities fs.readTextFile/writeTextFile true + terminal false, clientInfo kumo-smoke 0.1.0.
- Codex ACP kullanmaz. `codex app-server` (varsayılan stdio) için istek şekli, binary'nin kendi ürettiği şemadan doğrulandı: `codex app-server generate-json-schema --out <DIR> --experimental` → `v1/InitializeParams.json`; params: clientInfo (name/title/version) + capabilities.experimentalApi=false. `codex app-server --help` beklenen yardımı vermedi: `Error: stdin is not a terminal` (`codex help app-server` çalışıyor).
- `opencode` iki yerde: varsayılan PATH'deki bun v2.5.1 (yoklamada kullanılan) ve Roaming\npm\opencode.exe 1.18.27. PATH'e Roaming öne eklenirse 1.18.27 öne geçer.

## Sonuç tablosu

| CLI | bulundu/kuruldu | sürüm | ACP initialize sonucu (metod + yanıt özeti) | models döndü mü | hata metni (aynen) | hüküm |
|---|---|---|---|---|---|---|
| cline | Kuruluydu (Roaming\npm\cline.cmd, PATH dışı) | 3.0.76 | OK `cline --acp` 1325 ms: protocolVersion 1, agentInfo cline 3.0.76, loadSession true, image prompt; authMethods: cline, cline-pass, openai-codex | Hayır — models komutu yok; denenen `cline config` exit 1 | `error: interactive mode requires a TTY (stdin/stdout must both be terminals)` | Canlı doğrulandı (tam yolla). Preset PATH kullanıyorsa Roaming\npm PATH'e eklenmeli. |
| command-code | Bu koşuda kuruldu (npm i -g command-code@latest, v22.22.2 kökü) | 1.96.1 | OK `command-code acp` 2193 ms: protocolVersion 1, agentInfo Command Code 1.96.1, loadSession true, mcp http, session list/resume/close; authMethods: command-code-cli | Evet — `--list-models` exit 0, başlık: Available models, 116 models | — | Canlı doğrulandı; v22.22.2 PATH'e eklenmeli ya da preset tam yol kullanmalı. |
| cmdc | command-code paketinin aliası (bin: cmd, cmdc, command-code, commandcode) | 1.96.1 | Ayrı koşulmadı; command-code acp ile aynı binary | command-code satırına bakınız | — | Not: `cmd` bini Windows cmd.exe ile çakışır; preset `cmdc`/`command-code` kullanmalı. |
| kilo | Kuruluydu (Roaming\npm\kilo.cmd, PATH dışı) | 7.7.7 | OK `kilo acp` 3229 ms: protocolVersion 1, agentInfo Kilo 7.7.7, loadSession true, mcp http+sse, session close/fork/list/resume; authMethods: kilo-login | Evet — `kilo models` exit 0, 411 satır model | — | Canlı doğrulandı (tam yolla). PATH uyarısı cline ile aynı. |
| codex | Bu koşuda kuruldu (npm i -g @openai/codex, v22.22.2 kökü) | codex-cli 0.177.3 | OK ama ACP değil: `codex app-server` 1694 ms; result: userAgent kumo-smoke/0.177.3 (Windows 10.0.26100; x86_64) unknown (kumo-smoke; 0.1.0), codexHome C:\Users\Yigit\.codex, platformFamily windows, platformOs windows; yanıtta jsonrpc alanı yok | Hayır (bu kapsamda) — models CLI komutu yok; app-server model/list ayrı metot, tek-initialize kapsamı gereği gönderilmedi | `codex app-server --help` → `Error: stdin is not a terminal` | Transport canlı ama protokol ACP değil; preset codex'i ACP sanarsa initialize uyuşmaz, ayrı app-server şeması gerekir. |
| claude | Bulunamadı | — | Koşulamadı | Hayır | `INFO: Could not find files for the given pattern(s).` | Kurulum görev gereği zorlanmadı; canlı doğrulama yok. |
| ori | Bulunamadı | — | Koşulamadı | Hayır | `INFO: Could not find files for the given pattern(s).` | Aynı: kurulum zorlanmadı, canlı doğrulama yok. |
| opencode | Kuruluydu (varsayılan PATH: .bun\bin\opencode.exe) | v2.5.1 (ayrıca Roaming'de 1.18.27) | OK `opencode acp` 1340 ms: protocolVersion 1, agentInfo OpenCode 2.5.1, loadSession true, mcp http, session additionalDirectories/close/delete/fork/list/resume; authMethods: opencode-login | Evet — `opencode models` exit 0, 218 satır model | — | Canlı doğrulandı ve varsayılan PATH'ten bulunan tek CLI. Hangi kopyanın çözüleceği PATH sırasına bağlı. |

## Genel hüküm

- **5/5 initialize canlı yanıt verdi** (cline, command-code, kilo, opencode ACP; codex app-server). Süre aralığı 1325–3229 ms; 15 sn timeout'a takılan yok.
- KumoBot preset'i bu makinede **tam yol ile canlı doğrulanabilir**. Preset yalnızca PATH çözümlemesi kullanıyorsa önce PATH düzeltilmeli: varsayılan PATH'te yalnız opencode (bun) var; cline/kilo Roaming\npm'de, command-code/codex v22.22.2 kökünde kurulu ve ikisi de PATH dışı.
- Codex istisna: ACP değil app-server JSON-RPC. Initialize parametre şekli (clientInfo+capabilities, protocolVersion yok) ve yanıtı (userAgent/codexHome/platformFamily/platformOs; zarfta jsonrpc yok) ACP'den farklı.
- Uçtan uca sohbet bu yoklamayla **doğrulanmadı**: ACP yanıtları login gerektiren authMethods döndürdü ve görev gereği login koşulmadı. Sonraki canlı adım için kullanıcının her CLI'da bir kez login olması gerekir.
- claude ve ori bu makinede yok; kapsam dışı bırakıldılar, kurulum zorlanmadı.

## Ham kanıt

- Yoklama betiği ve tam JSON sonucu koşu sırasında temp altına yazıldı (repo dışı): acp-probe.mjs ve acp-probe-results.json. Kalıcı kanıt istenirse o dosyalar brain/research altına kopyalanmalı.
