# CHORDIA

**한국어** | [English](README.en.md)

코드 차트를 텍스트로 입력하면 자연스러운 보이스 리딩(voice leading)이 적용된 연주 가능한 보이싱을 생성하고, 피아노 롤에서 각 노트를 편집한 뒤 MIDI로 내보낼 수 있습니다.

![CHORDIA 에디터: 코드 차트, 보이싱된 노트가 표시되는 코드 레인, 피아노 롤 및 벨로시티 레인](docs/chordia-ui.png)

*데모 차트를 적용해 에디터 자체 UI 코드로 렌더링한 이미지입니다.*

## 다운로드

**[최신 릴리스 다운로드](https://github.com/EEF-SOWA/chordia/releases/latest)**

| 플랫폼 | 파일 | 포맷 |
| --- | --- | --- |
| macOS (Apple silicon) | `CHORDIA-macOS.zip` | VST3 |
| Windows x64 | `CHORDIA-Windows-x64.zip` | VST3 |

설치 방법은 ZIP에 들어 있는 `INSTALL.txt`를 참고하세요. macOS 빌드는 ad-hoc 서명만 되어 있고 공증되지 않아 처음 실행할 때 차단될 수 있습니다.

이전 이름의 빌드(`Chord Voicer.vst3`)가 설치되어 있다면 먼저 제거하세요. 플러그인 ID가 같아서 기존 세션은 그대로 유지됩니다.

## 개요

하나의 Rust 워크스페이스에서 동일한 엔진과 에디터를 공유하는 데스크톱 앱, 웹 앱, VST3 MIDI 플러그인을 모두 빌드합니다.

## 주요 기능

- **텍스트 기반 코드 차트**: 텐션, 얼터레이션, 슬래시 베이스를 지원하며 한 마디에 여러 코드를 배치할 수 있습니다.
- **전체 진행 기반 보이스 리딩**: 6가지 프리셋(Jazz rootless, Jazz shell, Jazz drop 2, Pop close, Pop spread, Pop open triad)을 제공합니다.
- **코드당 최대 8개 보이싱**: 코드를 클릭해 보이싱, 베이스 음, 전위(inversion)를 바꾸고 바로 미리 들을 수 있습니다.
- **피아노 롤 및 벨로시티 레인**: 노트 이동, 길이 조절, 그리기, 복사, 조옮김(transpose)과 실행 취소/다시 실행을 지원합니다.
- **코드 진행 아이디어**: 지정한 키와 스타일로 차트를 생성하거나 추천 코드를 하나씩 추가할 수 있습니다.
- **MIDI 가져오기/내보내기** 및 JSON 프로젝트 파일을 지원합니다.
- **음원 분석 (데스크톱 및 웹)**: 오디오 파일을 코드 차트로 채보하고 원곡과 함께 보이싱을 재생합니다. 데스크톱 앱은 링크 입력도 지원하며, YouTube 같은 페이지 링크 분석에는 `yt-dlp`와 `ffmpeg`가 필요합니다.
- **재생 (데스크톱 및 웹)**: 내장 신스 또는 사용자 `.sf2` SoundFont로 재생합니다.

## 타깃

| 타깃 | 설명 | 재생 방식 |
| --- | --- | --- |
| Desktop app | eframe 기반 데스크톱 앱 | 내장 신스, SF2 또는 원곡 오디오 |
| Web app | 동일한 앱을 Trunk로 WebAssembly 컴파일 | 데스크톱과 동일 (링크 분석 제외) |
| VST3 plugin | MIDI 출력 및 무음 스테레오 출력을 가진 악기 플러그인 | 호스트 트랜스포트에 동기화되어 프로젝트를 루프 재생 |

## 코드 문법

마디는 `|`로 구분합니다. 공백으로 구분된 코드들은 한 마디를 균등 분할합니다.

```text
Dm9 | G7(b9) | Cmaj9/E | Dm11 G13
```

| 종류 | 예시 |
| --- | --- |
| 트라이어드, 식스(Triads, sixths) | `C`, `Cm`, `Cdim`, `Caug`, `C6`, `C6/9` |
| 세븐스(Sevenths) | `Cmaj7`, `CM7`, `C7`, `Cm7`, `CmMaj7`, `Cø7`, `Cdim7` |
| 텐션/익스텐션(Extensions) | `Dm9`, `Dm11`, `G13`, `Cmaj9` |
| 얼터레이션(Alterations) | `G7(b9)`, `E7(#9)`, `Fmaj7(#11)`, `A7(b13)`, `C7b5` |
| 서스, 애드, 생략(Sus, add, omit) | `Gsus4`, `G7sus4`, `Cadd9`, `C7no5` |
| 슬래시 베이스(Slash bass) | `Cmaj9/E`, `F/G` |

## 조작법

| 동작 | 입력 |
| --- | --- |
| 차트 적용 및 전체 재보이싱 | 차트 입력란에서 `Enter` |
| 코드의 보이싱, 베이스, 전위 변경 | 코드 레인에서 해당 코드 클릭 |
| 재생 또는 정지 | `Space` (플러그인에서는 호스트 트랜스포트가 재생을 제어) |
| 노트 선택 | 클릭, `Shift`+클릭으로 추가 선택, 또는 빈 공간 드래그 |
| 전체 선택 | `Cmd/Ctrl+A` |
| 노트 이동 또는 길이 조절 | 노트 드래그 또는 오른쪽 끝 드래그 |
| 노트 그리기 | 빈 공간 더블클릭 |
| 선택 노트 조옮김 | `Up` / `Down` (`Shift`와 함께 누르면 옥타브 단위) |
| 복사, 붙여넣기 | `Cmd/Ctrl+C`, `Cmd/Ctrl+V` (플레이헤드 위치 또는 선택 영역 뒤) |
| 선택 노트 삭제 | `Delete` 또는 `Backspace` |
| 실행 취소, 다시 실행 | `Cmd/Ctrl+Z`, `Shift+Cmd/Ctrl+Z` |
| 벨로시티 조절 | 벨로시티 레인의 막대 드래그 (막대가 겹칠 때는 선택된 노트 우선) |

키, 스타일, 프리셋을 바꿔도 수동 편집한 노트는 덮어쓰지 않습니다. **Revoice all**을 누르거나 차트를 새로 적용할 때만 덮어씁니다.

분석한 음원이 차트와 어긋나면 BPM을 맞추고(드래그하거나 비트에 맞춰 **Tap** 클릭) **Bar 1 at**을 지정한 뒤 **Re-split chart**를 누르세요.

## Ableton Live에서 플러그인 사용하기

1. MIDI 트랙에 CHORDIA를 불러옵니다.
2. 두 번째 MIDI 트랙의 **MIDI From**을 첫 번째 트랙(Post FX)으로 설정합니다.
3. 두 번째 트랙을 녹음 대기(Arm) 상태로 두어 MIDI 노트를 녹음하거나 신스를 연주합니다.

Ableton Live는 악기(Instrument) 플러그인에서만 MIDI 출력을 라우팅하므로 이 플러그인은 악기 타입으로 빌드됩니다. Live에서의 종단 간(end-to-end) 라우팅은 아직 테스트되지 않았습니다.

## 빌드

Rust 1.88 이상이 필요합니다. 웹 빌드에는 [Trunk](https://trunkrs.dev)와 `wasm32-unknown-unknown` 타깃도 필요합니다.

```sh
cargo run --release -p chord_voicer_app                   # 데스크톱 앱
(cd app && trunk serve --release)                         # 웹 앱 (출력된 URL 접속)
cargo xtask bundle chord_voicer_plugin --release          # target/bundled/CHORDIA.vst3
scripts/bundle_app.sh                                     # target/standalone에 macOS .app 및 zip 생성
```

macOS 앱은 ad-hoc 서명만 되어 있으며 공증(notarization)되지 않았고 현재 호스트 아키텍처 전용으로 빌드됩니다. 첫 실행 시 macOS에서 차단될 수 있으며, **시스템 설정 › 개인정보 보호 및 보안 › 확인 없이 열기(System Settings › Privacy & Security › Open Anyway)**에서 실행을 허용할 수 있습니다.

Linux에서 데스크톱 앱과 플러그인을 빌드하려면 최소한 `wayland-client`와 ALSA 개발 패키지가 필요합니다. Linux 빌드는 아직 수행되지 않았습니다.

## 테스트

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
pluginval --strictness-level 10 --validate "target/bundled/CHORDIA.vst3"
```

스크린샷은 창이나 GPU 없이 생성할 수 있습니다.

```sh
cargo run -p chord_voicer_ui --example snapshot -- docs/chordia-ui.png 1280 820 2
```

## 검증 현황

현재 에디터 기준으로 macOS arm64 및 Linux x86_64에서 확인했습니다 (2026-12-27):

| 게이트 | 결과 |
| --- | --- |
| `cargo test --workspace` | Passed (macOS arm64) |
| `cargo clippy --workspace --all-targets` | No warnings (macOS arm64) |
| `cargo clippy --target wasm32-unknown-unknown -p chord_voicer_app` | No warnings (Linux x86_64) |
| `pluginval --strictness-level 10` (VST3) | Passed (macOS arm64) |
| Ableton Live 호스트 재생 | Not run for this version (이 버전에서는 미실행) |

## 저장소 구조

| 경로 | 구성 내용 |
| --- | --- |
| `core/` | 코드 파서, 보이싱 엔진, 진행 생성기, 프로젝트 모델, MIDI 파일 입출력, 스케줄러, 프리뷰 신스 |
| `ui/` | 모든 타깃이 공유하는 egui 에디터 |
| `app/` | 데스크톱 및 웹 앱 |
| `plugin/` | VST3 플러그인 (nice-plug) |
| `transcribe/` | 오디오 디코딩, 비트 트래킹 및 코드 인식 |
| `xtask/` | 플러그인 번들러 |

## 라이선스

GNU General Public License v3.0 이상(`GPL-3.0-or-later`) 라이선스를 따릅니다([LICENSE](LICENSE) 참고, `Cargo.toml`에도 명시).
