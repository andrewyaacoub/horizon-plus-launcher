# إعداد تسجيل Microsoft في Horizon Plus Launcher

هذه الخطوات ينفّذها مسؤول المشروع مرة واحدة. المستخدم لا يحتاج إلى إنشاء تطبيق أو إدخال معرّف
داخل اللانشر. ملف APK المبني من دون الإعداد أدناه يعرض رسالة واضحة، ولا يستطيع تسجيل الدخول
أو بدء اللعبة. إذا تعذّر فتح المتصفّح، يعرض أندرويد تنبيهاً؛ يمكن نسخ رابط Microsoft ورمز الدخول
من الواجهة وفتحهما يدوياً على هذا الجهاز أو جهاز آخر.

1. سجّل تطبيقاً باسم **Horizon Plus Launcher** في [Microsoft Entra](https://portal.azure.com)
   ضمن **App registrations → New registration**. اختر **Personal Microsoft accounts only**.
   تدفّق رمز الجهاز لا يحتاج إلى Redirect URI. فعّل **Authentication → Advanced settings →
   Allow public client flows: Yes**. التطبيق عميل عام؛ لا تنشئ Client Secret.
2. انسخ **Application (client) ID**. اطلب موافقة Minecraft لهذا التطبيق من
   [App ID review](https://aka.ms/mce-reviewappid)، باستخدام رابط مشروعك
   `https://github.com/andrewyaacoub/horizon-plus-launcher` ووصفه الفعلي. ظهور رمز Microsoft
   ونجاح الدخول إليه لا يثبتان موافقة Minecraft. يبقى الوصول إلى Minecraft معطّلاً إلى حين الموافقة.
3. افتح مستودع GitHub ثم **Settings → Secrets and variables → Actions → Variables →
   New repository variable**. الاسم يجب أن يكون `HORIZON_MSA_CLIENT_ID` والقيمة معرّف التطبيق
   من الخطوة السابقة. المعرّف علني وليس كلمة مرور أو سراً؛ لا تضع Client Secret مكانه.
4. شغّل **Actions → Horizon Plus Android APK → Run workflow** بعد وصول هذه التعديلات إلى
   GitHub. مسار البناء يمرّر المتغيّر إلى مترجم Rust ليُضمَّن في ملف APK. تثبيت التطبيق القديم
   من جديد لا يفعّل الدخول؛ يلزم تثبيت الملف المبني بعد إعداد المتغيّر.
5. افحص ملخّص البناء: يعرض حالة إعداد معرّف التطبيق. ثبّت APK على جهاز اختبار، وافتح تسجيل
   Microsoft، وانسخ الرمز أو افتح الرابط، ثم أكمل الدخول بحساب يملك **Minecraft: Java Edition**.
   تحقّق من العودة إلى اللانشر، ظهور الحساب، وإعادة فتح التطبيق للاطمئنان إلى حفظ الجلسة.

للبناء المحلي، مرّر `HORIZON_MSA_CLIENT_ID` في بيئة عملية Gradle قبل البناء. لا يمكن ضبطه داخل
نسخة Android المثبّتة. لا تستخدم معرّف المشغّل الرسمي أو معرّف Horizon الأصلي أو معرّف تطبيق آخر؛
هذا المشروع المشتق يحتاج إلى تسجيله وموافقته الخاصة.

عند حدوث خطأ بعد إدخال الرمز، احتفظ بنص رسالة الخطأ فقط؛ لا تنشر رمز الدخول أو الرموز المميّزة
أو ملف بيانات الحساب. تفاصيل تدفّق المصادقة وحماية الجلسات موثّقة في
[Microsoft account sign-in](microsoft-account.md). تفعيل تسجيل الدخول لا يزيل المتطلبات الأخرى
لتجهيز اللعبة وتشغيلها، كما هي موضّحة في [حالة نسخة Android](horizon-plus-mobile-source.md).
