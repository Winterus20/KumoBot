# Vizyon, Hafıza/Sıkıştırma ve Açık Kaynak Referanslar

> **Durum (2026-12-11):** Tarihî tasarım belgesi (2026-12-07). Çekirdek ilkeler geçerlidir; güncel uygulama durumu için [brain/state.md](../brain/state.md).

## 1. Ürün Vizyonu: Self-Hosted Grok Bot / Dots / Duet

2026 sonbaharında Grok Bot (xAI ve Cursor), ChatGPT Dots (OpenAI) ve Claude Duet (Anthropic) klasik sohbet penceresinden çıkıp **kendi sürekli açık bilgisayarıyla arka planda 7/24 çalışan dijital asistan** modeline geçti. Bizim hedefimiz bu deneyimi tek şirketin bulutuna ve aboneliğine kilitlemeden **self-hosted** (kullanıcının kendi PC'si veya VPS'i) ve **eklenti açıklığıyla** sunmak.

Bu üç üründen alınacak en iyi fikirler:
- **Grok Bot'tan:** Her biri ayrı role sahip bot ekipleri (Team Bots), kod yazmadan bir işi tek sefer gösterip tekrarlanabilir yeteneğe çevirme (**Teach-a-task**) ve kullanıcı cihazı kapatınca da arka planda çalışan ortam.
- **ChatGPT Dots'tan:** Arka planda hedef takibi, tarayıcı/iş akışını canlı izleme ve devralabilme, PC veya sunucu arasında esnek erişim.
- **Claude Duet'ten:** Kullanıcı yazmadan sabah brifingi ve taslak hazırlayan proaktif akış; mesaj atma, silme veya ödeme gibi geri dönüşsüz her adımda zorunlu **onay kapısı**.

## 2. Hafıza ve Sonsuz Akış (Compaction) Tasarımı

Asistan hissini veren iki ana parça **kalıcı hafıza** ve context penceresini tıkamadan sürdüren **sıkıştırmadır**:

1. **Ham geçmiş asla silinmez:** Konuşma mesajları ve araç çıktıları arkada (örneğin SQLite içinde) ham haliyle saklanır. Modele giden pencere yalnızca vitrindir; sıkıştırma eski mesajları vitrinden alıp yerine yoğun özetini koyar.
2. **Büyük araç çıktıları erken budanır:** Pencereyi sohbet değil uzun dosya okuma ve terminal çıktıları doldurur. Eski turlardaki uzun çıktılar kısa özet/duruma indirilip tam hali diskte tutulur.
3. **Sıkıştırmadan önce hafızaya süzme:** Eski mesajlar daraltılmadan hemen önce içlerinden kalıcı olanlar (tercihler, alınan kararlar, proje kuralları) uzun süreli hafızaya ayıklanır; özet içinde eriyip gitmez.
4. **Sabit özet şablonu:** Düz özetleme yerine **aktif hedef, alınan kararlar, dosya yolları, açık hatalar ve son birkaç ham mesaj** mutlaka korunur.
5. **Detaya geri inebilme:** Özet yetersiz kaldığında botun eski ham konuşmalarda arama yapıp ilgili bölümü geri çekebileceği bir arama aracı bulunur.

## 3. İncelenen Açık Kaynak Rust Projeleri ve Alınacak Dersler

1. **`RightNow-AI/openfang`:** Rust Agent OS; **Tauri 2.0** masaüstü (`openfang-desktop`), `openfang-cli` daemon, SQLite + vektör hafıza, `SKILL.md`, 25 MCP şablonu, OAuth2 PKCE ve otonom görevler (Hands). Tauri + Rust daemon mimarisi için birebir referans.
2. **`moltis-org/moltis`:** Tek binary Rust kişisel ajan sunucusu; kanallar, ses, hafıza, zamanlayıcı ve `moltis-mcp-agent-bridge` + `moltis-plugins` katmanı. Tedarik zinciri riski nedeniyle eklenti mağazası yerine **yerleşik çekirdek + MCP köprüsü** seçilmiş.
3. **`opencrust-org/opencrust`:** Modüler crate ayrımı (`gateway`, `channels`, `db` SQLite + `sqlite-vec`, `plugins` Wasmtime sandbox, `agents`).
4. **`zeroclaw-labs/zeroclaw`:** ~3.4 MB binary, <5 MB RAM, <10 ms açılış; Rust trait'leri ile modüler değiştirilebilirlik için iyi örnek.
5. **`nearai/ironclaw`:** Güvenlik odaklı Rust + WASM araç sandbox'ı; API anahtarlarını yalnızca sınırda enjekte ederek LLM bağlamına sızmasını önlüyor.
6. **`The-Geek-Freaks/NEOTH` ve `thClaws/thClaws`:** Yerel daemon + WASM/hook/MCP + çok katmanlı hafıza ve onay kapısı örnekleri.

## 4. Hermes Agent Mimarisinden Çıkarılan Dersler

- **Dar çekirdek, yetenek kenarda:** Hermes'te tur döngüsü, oturum kaydı, sıkıştırma, izin kapısı ve prompt önbellek disiplini (konuşma ortasında prompt/tool değiştirilmez) çekirdekte yerleşik; platformlar, model sağlayıcıları, hafıza sağlayıcıları ve yetenekler (`SKILL.md`) dış eklenti/katalogda.
- **Büyümeyi engellemek:** Zamanla pek çok hafıza ve 3. parti entegrasyon bakım yükü nedeniyle çekirdekten sökülüp dış eklenti kataloğuna taşınmış.
- **İzolasyon seçeneği:** Varsayılan hızlı iç yükleme (`in_process`), istenirse ayrı yan süreçte çerçeveli JSON protokolü (`host` modu) ile güvenli izolasyon sağlanıyor.
