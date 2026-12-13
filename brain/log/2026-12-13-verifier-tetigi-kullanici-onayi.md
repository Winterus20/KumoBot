# Verifier tetiği kullanıcıya bağlandı + izinli durma noktaları netleşti

**Tarih:** 2026-12-13 · **Tür:** kural (global) · **Kapsam:** `~/.config/opencode/AGENTS.md` §10 aşama 5 + banner; `OPENCODE_CONSTITUTION.md` §2 / Modül D; proje `AGENTS.md` §10 işaretçisi

## Karar
- **Verifier ajanları sormadan çalışmaz.** Paketler `check` ile dönünce ana ajan `question` ile sorar: *hepsini denetle / yalnız riskli paketler / bu turda atla*. Onay → `code-reviewer` (+ hassas pakette `security-auditor`).
- **Atlama sessiz değil.** Kullanıcı atlarsa paket `PASS (verifier atlandı — kullanıcı kararı)` olarak işaretlenir ve oturum raporunda yazılır.
- **Oturum hafızası:** kullanıcı "verifier'ı hep çalıştır" derse aynı oturumda tekrar sorulmaz.
- **İzinli durma noktaları ikiye çıktı:** (1) plan onayı, (2) verifier tetiği. Önceki metin "tek durma noktası" diyordu; ikinci soru noktası eklendiği için banner, §10 aşama 3 ve anayasa §2 buna göre güncellendi.

## Gerekçe
- Verifier ajanları her paket için ayrı token/zaman harcıyor; kullanıcı hangi paketin denetleneceğine karar vermek istiyor.
- "Tek durma noktası" ifadesi verifier tetiğiyle çelişeceği için üç yerde birden düzeltildi; kuralın kendi içinde tutarlı kalması sağlandı.

## Doğrulama
- Düzenlenen dört yer okundu: banner satırı, §10 aşama 3 ve 5, §10 tablo satırı 5, §10 yasaklar, anayasa §2 + Modül D madde 6, proje `AGENTS.md` akış satırı.
- Harness üç dosya için `<system-update>` diff'i verdi → kural oturum içinde yüklendi.
- Kod/derleme değişikliği yok; tam kapı koşulmadı.
