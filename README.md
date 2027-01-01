# iTzParsa ASR — تبدیل گفتار به متن آفلاین

سلام! من **پارسا آقابیک زاده**‌ام، مهندس شبکه و مشاور فناوری اطلاعات سازمان ها.
این ابزار رو برای خودم و رفقام ساختم تا هر جا که دارن تایپ می‌کنن،
به‌جای تایپ کردن حرف بزنن و متن خودش سر جای کرسر نوشته بشه.

- **کاملاً آفلاین** — هیچ صدایی از کامپیوترت بیرون نمی‌ره، اینترنت لازم نیست
  (فقط بار اول مدل دانلود می‌شه)
- **فارسی و انگلیسی**
- **بدون GPU** — روی همه نسخه های ویندوز قابل اجراست.
- موتور تشخیص گفتار: [TinyASR](https://github.com/dkaraush/tinyasr) تلگرام،
  مدل سبک INT4 (حدود ۳۵ مگابایت برای هر زبان)

نسخه‌های مک و اندروید هم به‌زودی اضافه می‌شن.

## نصب و اجرا (ویندوز)

1. فایل `itzparsa-asr.exe` رو از بخش Releases دانلود کن.
2. اجراش کن. بار اول مدل فارسی خودش دانلود می‌شه (حدود ۳۵ مگ).
3. هر جا خواستی متن بنویسی کلیک کن، بعد **Ctrl+Alt+D** رو بزن و حرف بزن.
4. دوباره **Ctrl+Alt+D** رو بزن؛ متن تشخیص‌داده‌شده همون‌جا پیست می‌شه.

برای انگلیسی:

```powershell
itzparsa-asr.exe --lang en
```

تبدیل یک فایل صوتی WAV به متن:

```powershell
itzparsa-asr.exe voice.wav fa
```

## ساخت از سورس

```powershell
# Rust لازم است: https://rustup.rs
cargo build --release
# خروجی: target\\release\\itzparsa-asr.exe
```

## سازنده

**پارسا آقابیک زاده — Parsa Aghabik Zadeh**
مهندس شبکه و مشاور فناوری اطلاعات (Switching & Routing, Wireless, Security,
Reporting & Dashboards) — CCNP · CCNA Security · MTCNA · MTCRE

- وب‌سایت: https://iparsa.in
- لینکدین: https://www.linkedin.com/in/parsaagbz/

## اعتبار و لایسنس

کد این پروژه با لایسنس MIT منتشر شده؛ ببین [LICENSE](LICENSE).

موتور تشخیص گفتار و مدل‌ها از پروژه متن‌باز
[TinyASR](https://github.com/dkaraush/tinyasr) (تلگرام) با لایسنس
Apache-2.0 استفاده شده؛ جزئیات در [NOTICE.md](NOTICE.md).
