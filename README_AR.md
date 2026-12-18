# ArabizerRS v1.0

تطبيق تعريب ألعاب الفيديو لنظام Windows مكتوب بلغة **Rust** (إعادة بناء نظيفة مستوحاة من المعمارية الهندسية لتطبيق مقباس دون نسخ أي كود أو ملفات ثنائية خاصة).

## الحزم الست داخل المشروع (Workspace Crates)
- `crates/core`: النماذج (`models.rs`)، تشكيل العربية وعكس RTL (`arabic.rs`)، حماية الوسوم (`tags.rs`)، وفحص الجودة الآلي (`qa.rs`).
- `crates/db`: قاعدة بيانات SQLite (`lib.rs`) + الجداول الإضافية (`extended.rs`: `adaptive_cache`, `mod_folders`, `mod_patches`, `learned_shapes`) والإحصاءات والبحث والتصدير إلى JSON.
- `crates/engines`:
  - `scanner.rs`: اكتشاف الألعاب المثبتة تلقائياً من Steam و Epic Games و GOG Galaxy و Xbox.
  - `paradox.rs`: ملفات `*_l_english.yml`.
  - `rpgmaker.rs`: محرك RPG Maker MV / MZ (`www/data/*.json` و `data/*.json`).
  - `renpy.rs`: سكريبتات Ren'Py (`game/*.rpy`) مع استخراج المتحدث والاختيارات ونصوص `_("...")`.
  - `unreal.rs`: ملفات Unreal `.po` و StringTable `.csv` مع تخطّي `.pak` و `.locres` بأمان.
  - `generic.rs`: ملفات XML (`<entry name="...">`) و JSON و Gettext `.po`.
  - `backup.rs`: نسخ احتياطي واستعادة عبر بصمة SHA-256.
- `crates/providers`:
  - Ollama محلي (`http://localhost:11434`)
  - Google Gemini REST API
  - `openai.rs`: OpenAI و Azure OpenAI وأي واجهة متوافقة (vLLM / LM Studio / DeepSeek / Groq) مع `retry_with_backoff`.
  - `dpapi.rs`: تشفير وفك تشفير مفاتيح API عبر Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`).
- `crates/overlay`: بنية نظام الترجمة الفورية على الشاشة (`OverlayConfig`, `OcrBox`, `Pipeline`, `TranslationCache`) لتنسيق الالتقاط ← OCR ← الترجمة ← التخزين المؤقت ← الرسم.
- `crates/app`: واجهة سطر الأوامر (`arabizer-rs`).

## أوامر البناء والتشغيل (PowerShell)
```powershell
cargo build --release
.\target\release\arabizer-app.exe scan
.\target\release\arabizer-app.exe detect "C:\Games\MyGame"
.\target\release\arabizer-app.exe extract "C:\Games\MyGame" --shape-rtl
.\target\release\arabizer-app.exe translate 1 --provider ollama --model qwen2.5:7b --limit 50
.\target\release\arabizer-app.exe stats 1
.\target\release\arabizer-app.exe search 1 "Start" --limit 20
.\target\release\arabizer-app.exe qa 1
.\target\release\arabizer-app.exe export 1 translations.json
.\target\release\arabizer-app.exe protect-key "YOUR_API_KEY"
.\target\release\arabizer-app.exe apply 1
.\target\release\arabizer-app.exe restore 1
```

## ملاحظات مهمة
- لتشغيل Gemini: ضع `GEMINI_API_KEY` في متغيرات البيئة.
- لتشغيل OpenAI: ضع `OPENAI_API_KEY`.
- لتشغيل Azure OpenAI: ضع `AZURE_OPENAI_API_KEY` ومرّر `--base-url` و `--model <deployment>`.
- لم يُختبر البناء بـ `cargo` داخل بيئة التوليد لعدم توفر مترجم Rust فيها، لكن جميع ملفات TOML و Rust تم التحقق من بنيتها وأقواسها وتطابق التواقيع.
