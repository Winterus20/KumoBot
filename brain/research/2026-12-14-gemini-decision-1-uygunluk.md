# Gemini Decision 1 + KumoBot computer use uygunluğu (2026-12-14 ek not)

Kapsam: sahibi isteği üzerine ana araştırmanın ekidir ([decision-model-dis](2026-12-14-computer-use-decision-model-dis.md) + [decision-model-repo](2026-12-14-computer-use-decision-model-repo.md)). Kod değişikliği yok; DB ölçümü salt-okunur bakıldı (sırlar hariç).

## 1. DB'den ölçülen (kendi canlı turları, `data/kumo.db`)

- Bugünkü büyük test turu: başladı 21:25:12, **175,4 sn**, `completed` (bot `Kumo Prime`, ACP harici, `gemini-4-hydrogen`).
- Dün gece üç tur: 116,9 / 111,1 / 102,1 sn; önceki akşam iki tur: 179,0 / 173,4 sn. Yani tipik bilgisayar görevi **~2-3 dakika**.
- `computer_action_audit` 62 satırın tamamı `open` modda `auto_allow` (onay bekleme maliyeti bu turlarda sıfır). Çağrı aralıklarında iki küme: **~1,7-3 sn taban** (sürücü dönüşü + yerel tur) ve sık **8-13 sn model turları**; iki yerde 64 sn ve 104 sn'lik uzun düşünmeler.
- Uyarı: 62 audit satırının tamamı tek `turn_id` altında (geceyi kapsıyor) — harici ACP yolunda `turn_id` bağlantısı güvenilmez; aralıklar yalnız zaman kümesi olarak okundu, tura bağlanmadı.
- DB'de `gemini-decision-1` kaydı **yok**: karar modeli KumoBot'tan koşulmamış; ölçülen maliyet mevcut ACP model turlarının maliyeti.

## 2. Gemini Decision 1 birincil sayılar (Google doküman/blogu, erişim 2026-12-14)

- Decisions API, model `gemini-decision-1` (v1beta, Kasım 2026): tek prefill geçişinde ≤1000独立 soru; **çıktı tokenı 0**; **150-250 ms uçtan-uca** (≤16K token girdide tipik; model içi medyan 50-100 ms); soru sayısı 1→100 gecikmeyi neredeyse sabit tutuyor.
- Fiyat: **$0,10 / 1M girdi tokenı** (ücretsiz katman da var); her soru kendi talimatı kadar token ekler.
- Soru tipleri: `noul` (evet/hayır olasılığı 0,01-0,99), `choice` (2-255 seçenek, olasılıklar + güven), `score` (rubrik). Her cevap `confidence` taşır; düşük güvende fallback/eskalasyon doküman önerisi.
- Sınırlılıklar: fonksiyon çağırma yok, bilgisayar kullanımı yok (yalnız puanlama), konuşma geçmişi girdisi yok (metne serileştir), önbellek/batch yok, sorular birbirini görmez.

Kaynaklar: https://aistudio.google.com/docs/models/gemini-decision-1 · https://aistudio.google.com/docs/decisions-api · https://blog.google/innovation-and-ai/technology/developers-tools/gemini-decisions-api/

## 3. KumoBot'a oturma (karar katmanı olarak, sürücü olarak değil)

Decision 1 **plan yapamaz, metin üretemez, araç çağıramaz** — kapalı seçenek kümesinde puanlar. Hız kolu burası: ana modelin tur başına verdiği işin içindeki **rutin, kapalı kümeli mikro kararlar**.

Uygun demet (tek çağrıda, paralela yakın maliyet):
- `next_action` (choice): o ankiobservation (UIA ağaç metni + hedef) karşısında aday eylem/eleman seçenekleri. Seçenek üst sınırı 255; `get_window_state` varsayılan `max_elements=250` ile uyumlu.
- `screenshot_needed` (noul): fotoğrafsız devam mı.
- `state_changed` (noul): post-read tam okumasının yerine ucuz predicate — **dikkat:** element_token tazeliği kaynağı tam okumadır; bu soru yalnız "devam edilebilir mi" kapısı olarak kullanılmalı, token kaynağı yapılmamalı.
- `continue_batch` (noul/choice): chunk içinde mi kal, ana modele mi dön.

Kapı kuralları (pazarlık yok):
- `confidence` eşiği altında (örn. kalibrasyonla bulunan eşik) eylem **ana modele** döner; eşik altı isabet oranı prototipte ölçülür.
- Sert sınıf (gönder/öde/sil) ve onay kararı decision model'e **asla** verilmez; onay kapısı deterministik kalır. Decision yalnız hız kararı verir, izin vermez.
- Yalnız **geri alınabilir rutin eylemler** decision ile koşulur; geri alınamazlarda ana model + onay zorunlu.
- Ekran metni Google'a gider → opt-in ayar + vault'ta anahtar şart; varsayılan kapalı.

Kapsama sınırı: katman yalnız **native sağlayıcı yolunda** çalışır. Harici ACP ajanı (bugünkü test yolu) kendi döngüsünü sürer; proxy araya karar sokamaz. Yani kazanç yüzeyi = native botlar; ACP botlarında mevcut batch disiplini tek kol.

Hız hesabı (DB aralıklarıyla, gösterge): model turu kümeleri 8-13 sn; decision çağrısı ~0,2 sn + yerel sürücü. Rutin adımlarda adım başı ~10× sınıfı kazanç mümkün; toplam görev kazancı, adımların ne kadarının rutin + confidence isabet oranına bağlı — ikisi de canlıda ölçülmedi.

## 4. Ölçüm prototipi önerisi (uygulamadan önce)

1. Native botta kısa görev kümesinde (bench 14 görevden kısa 9'u) decision katmanı yalnızca **öneri** üretsin, eylemi yine ana model yapsın; öneri↔gerçek eylem uyumu ve confidence dağılımı loglansın (canlı masaüstüne yan etkisiz ölçüm).
2. İsabet oranı ve eşik kalibrasyonu çıkarsa canlı moda geç; çıkmazsa katman kapanır, maliyet yalnız prototip ölçümü olur.
3. Karşılaştırma: adım/sn + başarı, decision'lı/desesiz aynı görevlerde; bench şemasına `model_ms_total`, `decision_calls`, `decision_hit_rate` alanları.

Açık riskler: girdi büyüdükçe gecikmenin 16K üstü davranışı dokümanda ölçüsüz; araç-seçim isabeti bağımsız ölçümlerde kusursuz değil (confidence gate bu yüzden şart); v1beta sözleşme riski.
