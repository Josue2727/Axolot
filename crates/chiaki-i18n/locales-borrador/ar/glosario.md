# Glossary — العربية (ar)

Draft translation of Axolot made with AI help. These files live in `locales-borrador/`, not in
`locales/`: the app doesn't load them yet. Native speakers: please check them, and keep every
`{placeholder}` as it is.

## Style

- Register: Modern Standard Arabic, neutral and polite, imperative singular in buttons.
- Console = «جهاز الألعاب»; controller = «وحدة التحكم»; profile = «الملف الشخصي» (but «ملف التعريف» for button-mapping profiles in asignacion.toml); NAT hole punching = «اختراق NAT».
- PlayStation buttons: إكس، دائرة، مربع، مثلث. Sample profile name: «سارة».
- Right-to-left: a RIGHT-TO-LEFT MARK (U+200F) goes before «(» or a {placeholder} that follows Latin text, so it stays on the correct side. Paths use «›»; quotes use «».
- Numbers: Western digits (0–9) as in the source. Units: غيغابايت, ميغابايت, ميغابت/ث, ث (seconds).
- Console menus: official Arabic names from playstation.com (PS5: «الإعدادات» › «النظام» › «اللعب عن بُعد», «تمكين اللعب عن بُعد», «إقران الجهاز»; rest mode: «حفظ الطاقة» › «الميزات المتوفرة في وضع السكون»). Xbox: «الإعدادات» › «الأجهزة والاتصالات» › «ميزات التحكم عن بعد». The PS4 «تمكين اللعب عن بُعد» and its rest-mode options are assumed from the PS5 names: check them on a console.

## Terms

| English | العربية | Key |
| --- | --- | --- |
| Home | الرئيسية | `nav.home` |
| Consoles | أجهزة الألعاب | `nav.consoles` |
| Settings | الإعدادات | `nav.settings` |
| Clips | المقاطع | `barra.clips` |
| Add console | إضافة جهاز | `inicio.agregar_consola` |
| Play | العب | `inicio.jugar` |
| Link | إقران | `inicio.vincular` |
| HDMI capture card | بطاقة التقاط HDMI | `inicio.capturadora` |
| Capture card | بطاقة الالتقاط | `ajustes.capturadora` |
| Controller | وحدة التحكم | `ajustes.control` |
| Accounts | الحسابات | `ajustes.cuentas` |
| Advanced options ({n}) | الخيارات المتقدمة ({n}) | `ajustes.avanzadas` |
| Main | الرئيسي | `perfiles.principal` |
| Guest | ضيف | `perfiles.invitado` |
| TV mode | وضع التلفزيون | `bigpicture.boton` |
| Quick menu | القائمة السريعة | `capture.menu.titulo` |
| Vertical | عمودي | `clips.vertical` |
| In rest mode: it turns on when you play | في وضع السكون: يعمل عندما تلعب | `inicio.linea_reposo` |
| Code | الرمز | `agregar.paso_codigo` |
| Xbox Remote Play | اللعب عن بُعد على Xbox | `settings.extras.section_xbox` |
| Less lag | تأخير أقل | `ajustes.modo_menos_retraso` |
| Streamer mode off | وضع البث متوقف | `plus.streamer.off` |
| It's free and open source. Download it only from its official page … | التطبيق مجاني ومفتوح المصدر. نزّله فقط من صفحته الرسمية ({url})؛ إن… | `info.free_notice` |
