# Glossary — 한국어 (ko)

Draft translation of Axolot made with AI help. These files live in `locales-borrador/`, not in
`locales/`: the app doesn't load them yet. Native speakers: please check them, and keep every
`{placeholder}` as it is.

## Style

- Register: polite «합니다/하세요» style; buttons use short nouns or verbs (저장, 열기, 다시 시도). Latin brand and product names stay in Latin script (PlayStation, Xbox, OBS, Discord).
- console = «콘솔»; controller = «컨트롤러»; capture card = «캡처 카드»; viewer = «뷰어»; profile = «프로필»; theme = «테마»; settings = «설정»; Home = «홈»; graphics card = «그래픽 카드».
- Remote Play = «리모트 플레이» and rest mode = «대기 모드» (Sony Korea's names); Xbox remote play = «원격 플레이», sleep = «절전» (Microsoft's names).
- Particles after a {placeholder} use both forms, as Korean software usually does («{nombre}을(를)», «{nombre}이(가)», «{nombre}과(와)»); after «Axolot» they follow the final t («Axolot은», «Axolot이»).
- Numbers: Western digits; counters use 대/개 («기기 {n}대»). Units: GB, MB, ms, Mbps; «%» right after the number («50%»).
- PlayStation buttons: 크로스, 서클, 스퀘어, 트라이앵글; OPTIONS and SHARE stay in Latin capitals. The mascot is «아홀로틀»; the sample profile name is «지민».
- Console menus: official Korean names from Sony's Korean help pages, in [brackets] (PS5: [설정] › [시스템] › [리모트 플레이], [리모트 플레이 활성화하기], [기기 페어링하기]; rest mode: [절전 모드] › [대기 모드에서 사용할 수 있는 기능]; PS4: [리모트 플레이 접속 설정], [기기 등록하기]; PS3: 설정 › 디스플레이 설정 › 영상 출력 설정). Xbox: 설정 > 장치 및 연결 > 원격 기능, «원격 기능 사용». Windows paths are in Korean (설정 > 앱), but the Pictures folder keeps its English name.

## Terms

| English | 한국어 | Key |
| --- | --- | --- |
| Home | 홈 | `nav.home` |
| Consoles | 콘솔 | `nav.consoles` |
| Settings | 설정 | `nav.settings` |
| Clips | 클립 | `barra.clips` |
| Add console | 콘솔 추가 | `inicio.agregar_consola` |
| Play | 플레이 | `inicio.jugar` |
| Link | 연결하기 | `inicio.vincular` |
| HDMI capture card | HDMI 캡처 카드 | `inicio.capturadora` |
| Capture card | 캡처 카드 | `ajustes.capturadora` |
| Controller | 컨트롤러 | `ajustes.control` |
| Accounts | 계정 | `ajustes.cuentas` |
| Advanced options ({n}) | 고급 옵션 ({n}) | `ajustes.avanzadas` |
| Main | 기본 | `perfiles.principal` |
| Guest | 게스트 | `perfiles.invitado` |
| TV mode | TV 모드 | `bigpicture.boton` |
| Quick menu | 빠른 메뉴 | `capture.menu.titulo` |
| Vertical | 세로 | `clips.vertical` |
| In rest mode: it turns on when you play | 대기 모드: 플레이하면 켜집니다 | `inicio.linea_reposo` |
| Code | 코드 | `agregar.paso_codigo` |
| Xbox Remote Play | Xbox 원격 플레이 | `settings.extras.section_xbox` |
| Less lag | 지연 감소 | `ajustes.modo_menos_retraso` |
| Streamer mode off | 스트리머 모드 꺼짐 | `plus.streamer.off` |
| It's free and open source. Download it only from its official page … | 무료 오픈 소스입니다. 공식 페이지({url})에서만 다운로드하세요. 돈을 냈다면 사기를 당한 것입니다.… | `info.free_notice` |
