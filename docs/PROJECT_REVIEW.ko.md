# CloakFrame 2 프로젝트 종합 분석 및 검토 보고서

> 2026-12-28 갱신. `62f6116` 이후 작업 화면과 검토 흐름은 [최신 UI 분석](UI_UX_REDESIGN.ko.md)과
> [사용 안내](USAGE.ko.md)에 정리했습니다. 4~8장의 코드 링크는 최초 점검 당시의 줄을 가리킵니다.
> 현재 코드는 [작업 화면](../crates/cloakframe-app/src/app)과 [검토 편집기](../crates/cloakframe-app/src/editor)로 나뉩니다.
> 공개 버전은 [1.12.1과 2.0.0-preview.4](USAGE.ko.md#설치와-첫-실행)입니다. 2.0.0은 개발 중입니다.
> [패키지 검증 기록](M7_RELEASE.md), [12월 28일 검토·저장 재검증](M8_REVIEW.ko.md)과 [남은 과제](ROADMAP.md)를 함께 확인하세요.

- **작성일**: 2026-12-11
- **최초 분석 기준**: `main` 브랜치 `b9c8ca8` (워크스페이스 버전 `2.0.0-preview.4`)
- **이전 후속 점검 기준**: `main` 브랜치 `74fbdef` (후속 회귀 수정·하드닝·영상 감지/추적·`CustomImage` 통합·UI 모듈 분할·2.0 문서 개정 전수 반영)
- **당시 검증 결과**:
  - `cargo fmt --check`: 통과
  - `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0건 통과 (`--all-features`는 로컬 Windows 환경에 `nasm`이 없어 `turbojpeg-sys`의 `require-simd` 빌드 단계에서 중단)
  - `cargo test --workspace --locked`: 외부 시험 자산·FFmpeg·ORT·FAT32 환경변수(`CLOAKFRAME_*`)를 요구하는 시험을 제외한 단위·통합·UI 시험 전수 통과 (`cloakframe-core` 113개, `cloakframe-engine` 단위·파이프라인 270+개, `cloakframe-app` 단위 64개·UI 37개 등)
  - GitHub Actions `CI`(Ubuntu/Windows/macOS + `cargo-deny`), `Benchmark`, `Video benchmark` (`tiles-on: 852`, `tiles-off: 5,322`) 통과 확인

---

## 1. 프로젝트 개요 및 아키텍처

**CloakFrame 2**는 사진 및 동영상 속 얼굴과 번호판을 완전히 로컬 환경에서 익명화하는 크로스플랫폼 데스크톱 애플리케이션으로, 기존 1.12.1(C++/Qt)의 **Rust 전면 재작성** 프로젝트입니다(라이선스: Apache-2.0, Rust Edition 2024, 툴체인 `1.98.1` 고정, 워크스페이스 `unsafe_code = "deny"`).

| 크레이트 | 역할 | 주요 기술·제약 |
| --- | --- | --- |
| `crates/cloakframe-core` | 도메인 타입, 기하/NMS, 마스크 렌더러, 양방향 추적·장면 전환(Hungarian 할당), 타임라인(`TimelineSpec`), 검토 규칙 및 게시 권한(`PublishPermit`) | `std` + `serde`만 사용. 파일·네트워크·GUI·ORT 의존성 0개, `unsafe` 0건 |
| `crates/cloakframe-engine` | 스캔, 사진 파이프라인, 추론(`ort` 동적 로드 + CoreML/DirectML/Linux CUDA + CPU 폴백), 타일 피라미드 감지, 영상 파이프라인(외부 번들 FFmpeg/ffprobe 감독), 원자적 게시, 세션 저장, 업데이트 서명 검증, `cloakframe-cli` | `turbojpeg`, `image`, `libwebp-sys`, `tiff`, `moxcms`, `kamadak-exif` + 자체 allowlist EXIF writer, `ureq` + `rustls`, `ring`(Ed25519) |
| `crates/cloakframe-app` | 데스크톱 GUI 앱(`cloakframe`) | `eframe`/`egui 0.37`(`wgpu` 기본 + `glow` 폴백), AccessKit, `muda` 네이티브 메뉴(macOS/Windows), Noto CJK 서브셋 폰트, `fluent-bundle`(en/ko/ja), `velopack`(Windows/Linux) |

---

## 2. 현재 진행 상황

[재작성 계획](RUST_PORT_PLAN.md)의 M0~M6을 완료했습니다. M7의 배포 경로와 M8의 실기기·접근성·번역 검증이 남았습니다.

| 마일스톤 | 상태 | 핵심 달성 내역 |
| --- | --- | --- |
| **M0** 위험 검증·기준선 | 완료 | ORT/CoreML/DML, EXIF, egui IME/AccessKit, FFmpeg 파이프 검증, 1.12.1 기준 fixture 166건 및 벤치마크 세트 구축 |
| **M1** Headless 골격 | 완료 | 작업 실행기, 스캐너, 원자적 게시, 세션 저장, CLI 골격, D4·D10·D12·P-1 검증 |
| **M2** 사진 파이프라인 | 완료 | JPG/PNG/BMP/TIFF/WebP, D2 색 정책(ICC), D3 모자이크 강도, D6 인코딩, D9 원본복사 제거, EXIF allowlist |
| **M3** 모델·GPU·타일 | 완료 | YOLO5Face-n/YuNet/YOLOv9-t, CoreML/DML/CPU 폴백, HTTPS allowlist 다운로드, 타일 피라미드 및 오탐 억제 |
| **M4** 영상 시간축·인코딩 | 완료 | `TimelineSpec`, VFR→CFR 매핑, D1 색 태그, P-3/P-4/P-5 검증, HW→SW 인코더 폴백, ffprobe fuzz |
| **M5** 영상 감지·추적·검토 | 완료 | 스트리밍 양방향 추적(영상 길이와 무관한 RAM), 장면 전환(P-6), 세션 레코드, gap 해결 규칙, 저해상도 미리보기 |
| **M6** 데스크톱 앱(GUI) | 완료 | 파일 작업 공간과 접이식 검토함, 오른쪽 설정 패널, 사진·영상 편집기, 검토 후 저장 결과와 사본 비교, CoreML `batch=1` 최적화 |
| **M7** 패키징·업데이트 | **진행 중** | Windows Velopack 설치본, Linux AppImage, 소스 빌드 FFmpeg `9.0.2-1`, Ed25519 서명 피드(`2.0.0-preview.1`~`preview.4` 배포 완료), Linux CUDA GPU 팩 구현 |
| **M8** 검증·안정화 | **검증 중** | UI/UX 전면 개편(`b9c8ca8`), 회귀·안전성 핫픽스(`be3d0f5`~`5615ea0`), 영상 감지·추적 위험 2건 해소(`4192e04`, `cd23513`), `CustomImage` 전 경로 통합(`a57be23`, `9b76ab1`), 남은 저위험 9건 해소(`707010d`, `16e23fb`), UI 모듈 분할(`79741ba`), 2.0 릴리스 문서 개정(`74fbdef`) 완료 |

---

## 3. 배포와 후속 검증

### M7 마무리 (배포·업데이트)
1. **macOS 배포**. [빌드](../tools/package/macos_bundle.sh)와 [Developer ID 서명·공증](../tools/package/macos_release.sh)을 분리합니다. 공개 프리뷰는 ZIP으로 설치합니다. 2.0.0은 DMG를 수동으로 설치하는 방식으로 준비 중이며 Sparkle 자동 업데이트는 후속 과제입니다.
2. **실기기 및 최소 OS 검증**:
   - 깨끗한 **Windows 10 1903 VM**에서의 설치·오프라인 실행·업데이트·제거 확인.
   - **실제 Linux 데스크톱(Wayland/X11)** 및 구형 NVIDIA GPU에서의 AppImage 실행·업데이트·CUDA GPU 팩 검증.
3. **배포 검증**. [배포 절차](RELEASING.md)에 따라 플랫폼별 CycloneDX 1.5 목록, 태그의 `manifests/native.toml`, FFmpeg 대응 소스, 배포 파일 해시와 업데이트 서명을 확인합니다.
4. **모델 미러 구축**: 현재 모든 모델이 GitHub 단일 URL에 의존([`crates/cloakframe-engine/src/model_files/mod.rs:50-92`](../crates/cloakframe-engine/src/model_files/mod.rs))하여 GitHub 504 장애 시 앱에서 모델을 받을 수 없습니다.
5. **법률 검토**: Linux CUDA GPU 팩의 NVIDIA 약관 동의 흐름 및 AppImage 런타임 정적 링크 `libfuse`(LGPL) 고지 적정성 확인.

### M8 (검증·기능 완성·안정화)
1. [검토·저장 검증](M8_REVIEW.ko.md)에서 macOS의 사진·영상 검토 복원과 저장, 오프라인 실행을 확인했다.
   Linux 가상 화면에서는 Vulkan과 OpenGL 전환, 파일 관리자 호출, AT-SPI를 통한 설정 조작을 확인했다.
2. 기존 영상 기록의 추적 결과가 기준과 일치했다. 사진 감지 품질·속도 비교와 장시간 실행, Windows DirectML(NVIDIA/Intel/AMD) 실기기 검증이 남았다.
3. Windows Narrator와 macOS VoiceOver의 낭독, 실제 Wayland 환경, CJK IME, HiDPI, 원격 데스크톱과 `ja.ftl` 일본어 원어민 검수를 진행해야 한다.

낮은 심각도의 조치 가능 항목 9건은 `707010d`·`16e23fb`에서 완료했고, `app.rs`·`editor.rs` 모듈 분할(`79741ba`)과 2.0 릴리스 문서(`README.md`, `CHANGELOG.md`, `PREVIEW_NOTES.md`) 개정도 완료했다.
macOS Dock Quit은 `winit` 제약으로 [`ROADMAP.md`의 Waiting on upstream](ROADMAP.md#waiting-on-upstream)으로 옮겼다.

### M9 (Stable 이후)
- **HEIC/HEIF 사진 입력 및 10비트/HDR 영상 입력(SDR 톤매핑 출력)**.

---

## 4. 버그 및 회귀(Regression) 점검 결과 (`b9c8ca8` 최초 분석 기록 — A·B·C 전 항목 후속 조치 완료)

> 아래 4~8장은 `b9c8ca8` 시점의 최초 점검 기록이며, A(5건)·B(13건)·C 및 6~8장의 코드·문서 항목은 9장에 기록된 커밋(`be3d0f5`~`74fbdef`)에서 모두 조치 완료되었습니다.

### A. 높음 — 즉시 수정 권장 (모두 완료: `be3d0f5`)

#### 1. [회귀 · 개인정보 위험] `Cmd/Ctrl+Enter` 승인 단축키가 차단 상태에서 얼굴/트랙 마스킹을 해제함
- **위치**: [`crates/cloakframe-app/src/editor.rs:1972-1987`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/editor.rs#L1972-L1987), [`crates/cloakframe-app/src/video_editor.rs:656-671`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/video_editor.rs#L656-L671)
- **원인**: `egui::Key::Enter if m.command && open && can_approve && draft.unresolved() == 0` 조건이 거짓일 때(미해결 문제가 남아 있거나 항목 진입 후 0.5초 승인 대기 중), 바로 아래 `egui::Key::Enter if open` 분기로 **폴스루(fall-through)** 됩니다.
- **영향**: 사용자가 승인하려고 `Cmd/Ctrl+Enter`를 눌렀는데 승인이 막혀 있으면, 선택된 얼굴 또는 추적 대상의 마스킹이 **예기치 않게 해제(`draft.toggle` / `draft.toggle_track`)** 됩니다.
- **수정 방향**: `m.command`가 참인 `Enter`를 별도 분기로 완전히 흡수하거나, 일반 `Enter` 분기에 `!m.command` 조건을 추가해야 합니다.

#### 2. [회귀 · 기능 고장] `F6` 패널 전환 단축키가 인스펙터에서 캔버스로 복귀하지 못함
- **위치**: [`crates/cloakframe-app/src/editor.rs:661-671`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/editor.rs#L661-L671), [`1077-1079`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/editor.rs#L1077-L1079), [`1968-1971`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/editor.rs#L1968-L1971), [`crates/cloakframe-app/src/video_editor.rs:256-262`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/video_editor.rs#L256-L262), [`652-655`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/video_editor.rs#L652-L655)
- **원인**:
  - `inspector()`가 매 프레임 끝에 `if focus_footer { editor.focus_inspector = false; }`로 플래그를 즉시 초기화합니다(`editor.rs:1077`).
  - 이어지는 `editor.rs:661`에서 `key_pressed(F6)`을 검사할 때 `editor.focus_inspector`는 항상 `false`이므로, 인스펙터에 포커스가 있을 때 `F6`을 눌러도 `if editor.focus_inspector` 분기에 들어가지 못하고 `else`만 실행되어 캔버스로 돌아오지 못합니다.
  - 또한 `video_editor.rs:257`은 `focus_inspector`를 아예 참조하지 않으며, 이미 저장된 항목(`!open`)에서는 인스펙터 하단 버튼이 모두 비활성이라 포커스를 받을 위젯이 없어 다음 프레임에 캔버스가 포커스를 되찾아 갑니다.
- **수정 방향**: 현재 포커스 위치(캔버스 vs 인스펙터)를 실제 포커스 상태(`canvas_focused`)로 판별해 전환하고, `video_editor`도 `focus_inspector`를 존중하도록 통일해야 합니다.

#### 3. [회귀 · UI 깨짐] 상단 알림 배너(`notices_band`) 닫기 버튼이 긴 알림에서 화면 밖으로 밀림
- **위치**: [`crates/cloakframe-app/src/app.rs:921-929`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/app.rs#L921-L929)
- **원인**: `ui.horizontal` 안에서 `Label::wrap()`이 닫기 버튼 폭을 남기지 않고 `available_width()` 전체를 차지한 뒤, 그 오른쪽에 `right_to_left`로 닫기 아이콘 버튼을 배치합니다. 경로가 포함된 오류 알림(`shell-failed`, `settings.toml` 저장 오류 등)에서 닫기 버튼이 클리핑되어 보이지 않거나 클릭할 수 없게 됩니다.
- **수정 방향**: 닫기 버튼을 먼저 `right_to_left`로 배치하거나, 라벨에 `available_width() - close_width`로 명시적 폭을 지정해야 합니다.

#### 4. [보안/프라이버시 · 계획 미이행] 릴리스 빌드 크래시 덤프 차단 미구현
- **위치**: [`crates/cloakframe-app/src/main.rs:227-249`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/main.rs#L227-L249), [`crates/cloakframe-engine/src/bin/cloakframe-cli.rs:1087`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-engine/src/bin/cloakframe-cli.rs#L1087)
- **원인**: 계획 5장("릴리스 빌드 크래시 덤프 차단") 및 1.12.0의 프라이버시 원칙과 달리, Unix `RLIMIT_CORE = 0`, Linux `PR_SET_DUMPABLE = 0`, Windows `SetErrorMode` / `WerSetFlags` 호출이 코드베이스 어디에도 구현되어 있지 않습니다.
- **영향**: 릴리스 앱·CLI가 비정상 종료할 경우 OS 크래시 덤프에 복호화된 원본 사진·영상 픽셀 메모리가 기록될 수 있습니다.

#### 5. [잠재적 메모리 안전성 · Windows] 메뉴 교체 실패 또는 종료 시 `accelerators::TABLE`에 해제된 `HACCEL` 잔존
- **위치**: [`crates/cloakframe-app/src/main.rs:50-55`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/main.rs#L50-L55), [`64-75`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/main.rs#L64-L75), [`94-106`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/main.rs#L94-L106), [`219`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/main.rs#L219)
- **원인**: `follow_view_choices()`에서 이전 메뉴를 제거·드롭한 뒤 `attach_menu`가 실패하거나, `on_exit()`으로 `App`이 드롭될 때 전역 `accelerators::TABLE`을 `0`으로 초기화하지 않습니다. `with_msg_hook`가 종료 도중 메시지를 받으면 해제된 `HACCEL`로 `TranslateAcceleratorW`를 호출할 위험이 있습니다.

---

### B. 중간 — 안정성·정확성·데이터 손실 위험

| # | 영역 | 위치 | 내용 |
| --- | --- | --- | --- |
| 1 | 세션 저장 | `crates/cloakframe-engine/src/session.rs:173-181`, `batch.rs:89-93` | rename 이후 Unix 폴더 `sync_all`이 실패하면 `save()`가 에러를 반환하고 `keep_for_review`가 방금 저장한 세션과 영상 레코드를 삭제함 |
| 2 | 세션 저장 | `crates/cloakframe-engine/src/identity.rs:48`, `session.rs:169` | 수정 시각(mtime)이 1970년 이전인 파일이 하나라도 있으면 `SystemTime` 직렬화가 실패해 전체 세션 저장이 무산됨 |
| 3 | 검토 이탈 | `crates/cloakframe-app/src/app.rs:953-967` | 창 닫기(`watch_close`)가 `working()`(렌더 중)만 확인하고 `has_unsaved_edits()`는 확인하지 않아, 사이드바 이동과 달리 창 닫기 시 미저장 편집을 경고 없이 폐기함 |
| 4 | 검토 이탈 | `crates/cloakframe-app/src/app.rs:1020-1033`, `review.rs:328-332` | 렌더 중 검토 이탈을 확인하면 백그라운드 렌더 스레드 종료를 기다리지 않고 `Review`와 `SessionLock`을 즉시 해제해 세션 업데이트가 유실될 수 있음 |
| 5 | 실행 스레드 | `crates/cloakframe-app/src/app.rs:2132-2143`, `run.rs:168-174` | `cloakframe-app-run` 스레드가 패닉하면 `try_iter()`가 채널 단절(`Disconnected`)을 무시해 `board.is_over()`가 영원히 `false`로 남아 "취소하고 종료"가 무한 대기함 |
| 6 | 영상 편집기 | `crates/cloakframe-app/src/video.rs:186` | 일시정지 프레임을 원본 해상도 그대로 텍스처로 올려 `probe` 허용 상한(16,384px) 중 8,192px 초과 영상에서 `wgpu` 텍스처 한도 초과 패닉 발생 |
| 7 | 영상 편집기 | `crates/cloakframe-app/src/video.rs:191-194, 205-216` | 프레임 디코드 실패 시 `asked = None`이 되어 매 UI 프레임마다 실패한 프레임을 무한 재요청(FFmpeg 반복 실행) |
| 8 | 영상 편집기 | `crates/cloakframe-app/src/video.rs:164-171` | `M` 키 마스킹 미리보기 중 편집 시 응답 매칭에 편집 세대(generation)가 없어 이전 편집의 마스킹 이미지가 보일 수 있음 |
| 9 | 코어 마스크 | `crates/cloakframe-core/src/mask.rs:218, 291` | `Overlay::new` 및 `ImageMut::new`에서 `width * height * channels` 곱셈에 `checked_mul` 누락(디버그 패닉 / 릴리스 오버플로우 후 OOB 패닉 위험) |
| 10 | 영상 파이프라인 | `crates/cloakframe-engine/src/video/process.rs:53-65, 540` | `VideoProcessor::new`가 `Method::CustomImage`를 사전에 거부하지 않아 1패스 전체 분석 뒤 2패스에서야 `MissingOverlay`로 실패 |
| 11 | 영상 레코드 | `crates/cloakframe-engine/src/video/record.rs:594-607` | 역방향 읽기에서 손상된 블록 길이(`0..=11`) 검증 누락으로 슬라이스 패닉 가능 |
| 12 | 사진 디코드 | `crates/cloakframe-engine/src/photo/decode.rs:142-147` | `image-webp 0.2.4`의 `ICCP` 청크 사전 할당 문제(100B 악성 파일로 최대 4GiB 메모리 요청 가능) |
| 13 | 영상 미리보기 | `crates/cloakframe-engine/src/video/preview.rs:140-143`, `media/decode.rs:278-296` | `Preview::seconds(k)` 및 `decode::source_frame`의 프레임 인덱스 범위 검증 누락 |

---

### C. 낮음 — 엣지 케이스 및 기존 재검토 미결 항목

- **앱(`cloakframe-app`)**:
  - `app.rs:433-440`: Linux 단축키 가드 `any_modal_open()`에 단축키 도움말 모달(`editor.help`) 누락.
  - `main.rs:115-119`: 저장된 창 위치(`WindowPlace`)가 모니터 분리 등으로 화면 밖 좌표일 때 보정 없이 복원.
  - `editor.rs:1960`: `Delete`/`Backspace`/`Enter`/`PageUp`/`PageDown`에 키 자동 반복(`repeat: false`) 미차단.
  - `draft.rs:132-159`: 드래그 도중 `change()` 호출 시 `end_gesture()` 미호출로 undo 순서 혼선.
  - `shell.rs:53-56`: Windows `explorer.exe <path>`가 쉼표(`,`) 포함 파일명에서 오작동 가능.
  - `tiles.rs:268-273`: 사진 타일 캐시(96개)가 LRU가 아닌 FIFO로 퇴출.
  - `app.rs:500-505`: 편집기 화면(`in_editor`)에서는 새 `notices`가 화면에 표시되지 않음.
- **엔진·코어·CLI**:
  - `session.rs:237-249, 303-318`: 잠금 파일 생성~`try_lock` 사이 다른 프로세스 `sweep()`과 경쟁, 비정상 종료로 남은 `.cloakframe-tmp-<id>.json` 미정리.
  - `output_plan.rs:44-75`: 대소문자/정규화 중복 규칙이 파일명에만 적용되고 상위 폴더명에는 미적용.
  - `photo/process.rs:206-208`: 최대 2GiB 원본 바이트를 메모리 예산 permit 획득 전에 읽고 보유.
  - `photo/encode.rs:150-185`: 90° 회전된 4:2:2 JPEG가 회전 후 크로마 서브샘플링 축을 바꾸지 않음.
  - `run.rs:658-661`, `publish.rs:76-80`: `sync_all` 도중 발생한 취소가 게시를 중단하지 못함.
  - `detect/runtime.rs:240-245`: CoreML 캐시 폴더 생성 실패 시 CoreML 세션 전체가 CPU로 폴백.
  - `detect/yunet.rs:145-163`: `nms_int`의 `i32` 면적 곱셈 오버플로우 가능성.
  - `bin/cloakframe-cli.rs:1194-1202`: `SIGHUP` 핸들러의 `libc::write`가 `errno`를 보존하지 않음; `--version`/`models`/`sessions` 등 일부 경로의 `println!`이 `EPIPE` 시 패닉; `--` 옵션 종료 구분자 미지원.
  - `core/timeline.rs:446-449`: 길이 정보 없는 1프레임 WebM이 출력 프레임 0개로 일반 인코드 오류 발생.
  - `core/review.rs:355-363`: 이미지 밖 수동 영역이 거부되지 않고 가장자리 1px 띠로 클램핑됨.
  - `core/mask.rs:972-1081`: 사용자 이미지 오버레이가 픽셀당 16B 임시 버퍼 여러 벌을 할당해 메모리 예산 추정을 초과할 수 있음.
  - `core/tracking/post.rs:89`: `max_interpolation_gap: 0`일 때 구멍을 채우지도 보고하지도 않음(엔진은 1 이상으로 강제).
- *(기존 재검토 중 이미 수정 확인된 항목: `M0_M5_REVIEW` #11.6 오디오 오류 HW 오귀인, #11.7 미리보기 편집 검증 누락, `M0_M6_REVIEW` 추론 스레드 종료 미대기, `b9c8ca8`의 확대 영상 클리핑 및 저장 항목 undo 차단.)*

---

## 5. 보안 및 개인정보 보호 검토

| 불변식 | 평가 | 근거 및 보완점 |
| --- | --- | --- |
| **메타데이터 제거** | 양호 | 사진은 픽셀 재인코딩 후 allowlist EXIF만 작성(IFD1/썸네일/XMP/IPTC/MakerNote 제거, GPS 별도 동의). 영상은 `-map_metadata -1 -map_chapters -1` + P-4 검증 |
| **게시 게이트 (P-1)** | 양호 | `PublishPermit`은 `Verified` 상태와 미해결 근거 없음(또는 명시적 내보내기)을 강제. 게시 직전 원본 identity 재확인 + no-replace rename. `sync_all` 직후 취소 확인도 `707010d`에서 보완 |
| **업데이트 서명 (P-7)** | 양호 | `ring` Ed25519 고정 공개키 검증, 키 없는 릴리스 빌드 차단, `channel/version/file_name/sha256` 바인딩, Velopack 자동 적용 차단, Linux 패키지 경로 `~/.cache/cloakframe/updates` 격리 |
| **모델 무결성·네트워크** | 양호 | HTTPS 전용 + OS 인증서 저장소 + 리다이렉트 홉마다 호스트 allowlist 검증 + 로드 시마다 SHA-256 검증. (Linux GPU 팩은 설치 시 아카이브 SHA-256 검증, 로드 시 크기만 확인; 스테이징 경로 고정명 충돌 가능) |
| **FFmpeg 인자 안전성** | 양호 | `-nostdin`, `-protocol_whitelist file`/`pipe`, `file:` 입력 접두사, ISO 639 언어 코드 검증 |
| **ORT 텔레메트리 차단** | 양호 | `ORT_DISABLE_TELEMETRY=1` 미설정 시 로드 거부 + `with_telemetry(false)` |
| **크래시 덤프 차단** | 양호 | `be3d0f5`에서 릴리스 빌드 앱·CLI 모두에 Unix `RLIMIT_CORE=0` / Linux `PR_SET_DUMPABLE=0` / Windows `SetErrorMode`·`WerSetFlags` 적용 완료 |

---

## 6. UI/UX, 접근성 및 다국어(i18n) 검토

### UI/UX 개선점
1. **모자이크 강도 수치 불일치**: UI는 `1..=9`(오른쪽=더 강함)로 표시하지만 `settings.toml`과 향후 CLI는 셀 수 `4..=12`(작을수록 강함)를 사용합니다([`crates/cloakframe-app/src/app.rs:1622-1632`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/app.rs#L1622-L1632)). 설정·CLI 문서화 및 단위 통일 검토가 필요합니다.
2. **영상 타임라인 스크롤바 겹침**: [`crates/cloakframe-app/src/video_editor.rs:985-995`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/video_editor.rs#L985-L995)에서 `ScrollArea::vertical` 내부를 `lanes_view.width()` 전체 폭으로 할당해, 트랙이 많아 세로 스크롤바가 나타날 때 타임라인 우측 끝 구간이 스크롤바와 겹칠 수 있습니다.
3. **비메인 화면에서의 메뉴 항목 활성 상태**: `Screen::Run` / `Screen::Review` 상태에서도 `파일 추가` / `폴더 추가` 메뉴가 활성 상태로 남아 클릭 시 조용히 무시됩니다([`crates/cloakframe-app/src/app.rs:1041-1054`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/app.rs#L1041-L1054)).
4. **정보 창(`About`) 크레이트 고지**: 패키지는 `RUST_CRATE_NOTICES.txt`를 동봉하지만, 앱 내 정보 창([`crates/cloakframe-app/src/about.rs:9-10`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/about.rs#L9-L10))은 `THIRD_PARTY_NOTICES.txt`와 `OFL.txt`만 표시합니다.
5. **Linux 데스크톱 통합**: `main.rs`가 `ViewportBuilder`에 `.with_app_id(...)`와 `.with_icon(...)`을 지정하지 않아 Wayland/X11 작업 표시줄 아이콘 그룹핑(`StartupWMClass=CloakFrameApp`)이 어긋날 수 있습니다.

### 다국어(i18n) 점검 (`en.ftl`, `ko.ftl`, `ja.ftl`)
- **구조 정합성**: 3개 언어 모두 정확히 **402개 키**, 누락·중복·플레이스홀더 불일치 **0건**.
- **미사용 키 4개**: `found-summary`, `no-output-folder`, `session-open`, `sample-title` (3개 언어 공통 제거 가능).
- **포맷 표기 누락 (`drop-formats`)**: 3개 언어 모두 `MP4, MOV, WebM`만 표기하고 실제 지원하는 **`M4V`**가 누락됨([`scan.rs:11`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-engine/src/scan.rs#L11)).
- **`ko.ftl` 용어 불일치**:
  - `동영상`(18곳) vs `영상`(11곳 잔존: `ko.ftl:90-94, 210-212, 304, 308, 317, 332, 334`).
  - 출력 폴더 3종 혼용: `저장 위치` / `저장 폴더` / `출력 폴더`.
  - `받기`·`받음`(14곳) vs `다운로드`(`ko.ftl:392-393`).
  - `Shift: 10 px`(`ko.ftl:261`) vs `Shift: 10픽셀`(`ko.ftl:268`), `Space`(`ko.ftl:204`) vs `스페이스`(`ko.ftl:250`).
- **`ja.ftl` 검수 필요 및 불일치**:
  - **346 / 402키(86.1%)가 `## needs review`** 기계 초안 상태.
  - `b9c8ca8`의 `書き出す → 保存` 통일이 `ja.ftl:264, 266`(`confirm-warnings*`)에 미반영되어 `ja.ftl:215`(`警告付きで保存…`)와 충돌.
  - `editor-reopen`과 `editor-undo`가 둘 다 `元に戻す`로 동일(`ja.ftl:207, 209`).
  - 전각/반각 괄호·콜론 혼용, `分析`/`解析`, `更新`/`アップデート`, `隠した結果`/`マスク結果` 혼용.
- **`en.ftl` 사소한 불일치**: `drop-hint`만 `images`(나머지는 `photo(s)`), `face-model-*`의 `·` 앞뒤 이중 공백(3개 언어 공통).

---

## 7. 코드 품질·성능·유지보수성 검토

1. **거대 파일 모듈 분리 필요**:
   - `crates/cloakframe-app/src/app.rs`: **3,403줄**
   - `crates/cloakframe-app/src/editor.rs`: **2,421줄**
   - `crates/cloakframe-core/src/mask.rs`: 1,548줄
   - `crates/cloakframe-engine/src/video/process.rs`: 1,377줄
   - `crates/cloakframe-engine/src/bin/cloakframe-cli.rs`: 1,240줄
   - `crates/cloakframe-app/src/video_editor.rs`: 1,231줄
   - `app.rs`와 `editor.rs`는 화면/컴포넌트 단위로 서브모듈화하면 변경 영향과 회귀 위험을 크게 낮출 수 있습니다.
2. **성능 병목**:
   - **UI 프레임당 O(N²) 진행률 계산**([`crates/cloakframe-app/src/progress.rs:40-63`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/progress.rs#L40-L63)): `average` 클로저가 `items` 루프 안에서 호출되어 대량 배치 시 매 프레임 수백만 회 이상 순회합니다. 루프 전 종류별 평균을 1회만 계산하면 O(N)으로 개선됩니다.
   - **실행 화면 행 검색**([`crates/cloakframe-app/src/app.rs:2240-2243`](https://github.com/nyabi-gh/CloakFrame/blob/b9c8ca8d88fb6a15f9d3befa5c9a6673b16a1197/crates/cloakframe-app/src/app.rs#L2240-L2243)): 보이는 행마다 `found.files.iter().find(...)` 선형 탐색.
   - **엔진 내부**: `video/tracking.rs:180-285`의 정방향 `ByteTracker` 3회 순회 및 O(T²) 요약 조회(`:251-254`), `ordered.rs:72-75`의 head-of-line 블로킹(느린 영상 뒤의 사진들이 유휴 대기), `detect/resize.rs:145`의 행별 `Vec<i32>` 반복 할당, `tracking/stream.rs:323-325`의 `PostProcessor::ended` 누적.
3. **`unsafe` 감사**:
   - `cloakframe-core` 0건, `cloakframe-engine` Win32/Unix/FFI 9개 영역은 모두 안전성 주석과 경계 검사가 적절하며 건전합니다(`cloakframe-cli.rs` `SIGHUP` 핸들러의 `errno` 보존만 보완).
   - `cloakframe-app`은 Windows `accelerators::TABLE` 수명 관리(4장 A-5) 외에는 건전합니다.
4. **CLI 공백**:
   - 앱에 있는 `--method`, `--mosaic-strength`, `--sensitivity`, `--remove-audio`가 CLI에 없어, 앱이 비기본 설정으로 저장한 검토 세션을 `cloakframe-cli review`로 재개할 수 없습니다(`Rejection::SettingsChanged`).
   - 모든 서브커맨드가 단일 `Options` 파서를 공유해 무관한 플래그를 경고 없이 무시합니다.

---

## 8. 패키징·CI/CD·문서 정합성 검토

1. **`Cargo.toml` vs `manifests/rust.toml` 드리프트 (10건)**:
   - `manifests/rust.toml` 누락 크레이트 7개: `base64`, `ring`, `flate2`, `tar`, `zip`, `semver`, `fluent-syntax`.
   - 버전 불일치 1건: `rustix`가 `crates/cloakframe-engine/Cargo.toml:56`에서는 `=1.1.6`(`4ef5e02` 보안 패치)이나 `manifests/rust.toml:132`는 `=1.1.5`로 표기.
   - Feature 불일치 2건: `ort`의 Linux `cuda` feature, `velopack`의 `public-utils` feature 누락.
2. **`deny.toml` 예외** (2026-12-18 갱신) · 라이선스 예외 1건(`webpki-roots`), 보안 권고 예외 12건(`zbus 5` 관련 3건, Windows·Linux의 Velopack에 남은 `zip 8.6.0` 관련 8건과 `derivative` 1건). 엔진과 퍼징 도구는 `zip 9.10.0`을 사용한다. [SDK 재점검 기록](M7_WINDOWS.md)
3. **문서 불일치**:
   - [`README.md`](../README.md): 1.12.1 기준 설명 다수 잔존(Windows 10 `1903` 하한 누락, `Fedora 40` vs 실제 테스트 `Fedora 43`, 사용자 이미지/SCRFD/Redactly 설정 이전 설명, "3종 네트워크 요청"에 Linux GPU 팩 누락, 업데이트 설정 위치 "Settings" vs 실제 Help 메뉴).
   - [`CHANGELOG.md`](../CHANGELOG.md): `## Unreleased` 비어 있음.
   - [`docs/ROADMAP.md`](ROADMAP.md): `b9c8ca8` 개편 미반영, Linux `/var/tmp` 캐시 항목이 [`docs/M7_LINUX.md:36`](M7_LINUX.md)에서 이미 해소되었음에도 미확인으로 잔존, CLI 공백에 `--method` 누락.
   - [`docs/M6_UX.md`](M6_UX.md): `DARK.failed` 색상(`#F87171` vs 실제 `#EF4444`), 설정 모달 최대 높이 상한 제거 기술(실제는 `DIALOG_MAX_HEIGHT = 620.0`), `b9c8ca8` 변경 사항 미반영.
   - [`docs/PREVIEW_NOTES.md`](PREVIEW_NOTES.md): `preview.4` 이후(`b9c8ca8`) 변경점 미기재, Linux NVENC 하드웨어 인코딩 누락.
   - [`CONTRIBUTING.md`](../CONTRIBUTING.md): CLI 섹션에 `--shape`, `--coverage`, `gpu-pack`, Linux CUDA 누락, 1.x 용어 `"activity-log"` 잔존.
   - [`packaging/linux/cloakframe.desktop`](../packaging/linux/cloakframe.desktop): 미사용 파일이며 `Exec=CloakFrame %F`(실제 바이너리 `cloakframe`), `video/webm` 및 `StartupWMClass` 누락.

---

## 9. 권장 우선순위별 실행 로드맵

### 1단계: 즉시 수정 (회귀·안전성 핫픽스 — 다음 프리뷰 전 필수) — **완료 (`be3d0f5`)**
1. [x] `editor.rs` / `video_editor.rs`: `Cmd/Ctrl+Enter`가 일반 `Enter`(마스킹 토글)로 폴스루되지 않도록 수정 + `F6` 양방향 포커스 전환 수정(회귀 테스트 추가).
2. [x] `app.rs`: `notices_band` 닫기 버튼 레이아웃 수정, 창 닫기 시 `has_unsaved_edits()` 확인 일관화, `take_run_messages`의 채널 단절(스레드 패닉) 처리.
3. [x] `main.rs` / `cloakframe-cli.rs`: 릴리스 빌드 크래시 덤프 차단 구현, Windows `accelerators::TABLE` 메뉴 교체/종료 시 `0` 초기화.
4. [x] `progress.rs`: `overall()` O(N²) → O(N) 최적화.
5. [x] `video.rs`: 디코드 실패 프레임 무한 재요청 중단, 일시정지 프레임 텍스처 최대 크기(8,192px) 리사이즈/캡, 마스킹 요청 세대 매칭.
6. [x] `core/mask.rs` & `engine`: `Overlay::new`/`ImageMut::new` `checked_mul`, `VideoProcessor::new`의 `CustomImage` 조기 거부, `session.rs` 폴더 `fsync` 경고 처리 및 `SystemTime` 직렬화 방어, `record.rs` 역방향 블록 길이 검증.

### 후속 완료 내역 (`ec5a003`, `92267f2`, `5615ea0`, CI 수정, `4192e04`·영상 추적 개선)
- [x] **앱 엣지 케이스·i18n·매니페스트(`ec5a003`)**: 렌더 중 검토 이탈 시 취소·완료 대기 후 락 해제, 편집기 키 반복 차단, 타임라인 스크롤바 폭 보정, `Draft::change` 제스처 정리, 사진 타일 캐시 LRU, Linux 단축키 가드 및 `app_id`/아이콘/창 크기 검증, Windows `ShellExecuteW`, 미사용 키 제거 및 3개 국어 용어 정리, `manifests/rust.toml` 동기화.
- [x] **CLI 기능 동등성·파서 견고성(`92267f2`)**: `--method`, `--mosaic-strength`, `--sensitivity`, `--remove-audio`, `--` 구분자, 서브커맨드별 인자 검증, Unix `SIGHUP` `errno` 보존, 파이프 안전 출력, `CONTRIBUTING.md` 갱신.
- [x] **엔진·코어 하드닝 및 EXIF fuzz 타깃(`5615ea0`)**: `SessionLock` 경로 동일성 검증 및 `.cloakframe-tmp-*.json` 정리, 폴더별 `NameRule` 충돌 판정(D10), `publish.rs` `NotFound` 무시, `Preview::seconds`/`decode::source_frame` 범위 방어, 트랙 요약 이진 검색, `PostProcessor::ended` 정리, YuNet `i64` NMS, `resize.rs` 버퍼 재사용, `beside_a_digest` 패닉 취소 가드, EXIF 패딩 크기 보정 및 `fuzz/fuzz_targets/exif_reader.rs` CI 연동.
- [x] **CI 복구 (`8533622`, `f6b4eb3`)**:
  - `serde 1.0.230`, `serde_json 1.0.157`, `url 2.5.9`, `pin-project-lite 0.2.19` 갱신 및 `zip 8.6.0` 신규 권고 4건 사유 기록(`deny.toml`).
  - Windows `test-ffmpeg` URL을 동일 SHA-256의 GitHub 릴리스(`GyanD/codexffmpeg`)로 전환(503 해소).
  - `SessionLock::drop`에서 명시적 `File::unlock()` 호출 추가(Unix에서 FFmpeg `fork`→`execve` 중 복제된 fd로 인해 `flock`이 잠시 남아 `InUse`가 발생하던 경합 해소).
- [x] **영상 감지·추적 위험 2건 해소 (`4192e04`, M0_M5_REVIEW #7·#10)**:
  - #7(`4192e04`): `tiles.rs`의 `Finding::stands`가 성긴 보기 확인 시 해당 종류의 가림 임계값 이상 감지만 인정하도록 정합화(사진 C-run 기준 일치, 임계값 미만 전체 보기 감지는 추적용 유지).
  - #10: `ByteTracker`에 기존 1변 예측 뒤 남은 미매칭 트랙·고신뢰 감지 대상 2차 등속 외삽 재연결(관측 3회 이상, 최대 6배 변, 클램핑 벽 금지, `size_jump_too_large`·`motion_too_fast` 게이트 유지) 추가. 40 px 얼굴 2–4 px/프레임 이동 시 2초(59프레임) 전체 재연결·선형 보간, 영상 추적 벤치마크 `tiles-on` 노출 `912 → 852`(−60프레임, `tiles-off` `5,322` 유지).

- [x] **`"Image"` (`CustomImage`) 가리기 방식 통합**: `a57be23`의 이미지 로더·영상 처리·CLI 연동에 이어 데스크톱 앱의 설정·세션 저장, 이미지 선택과 시작 검증, 샘플 및 사진·영상 검토 미리보기를 연결하고 영어·한국어·일본어 문구를 추가했다.
- [x] **남은 낮은 심각도 검토 항목 9건 완료 (`707010d`, `16e23fb`)**:
  - `707010d`: `sync_all` 중 취소, `process_ordered`의 선두 작업 대기, CoreML 캐시 디렉터리 대체 경로, 재생 시간이 없는 단일 프레임 WebM, 오버레이 크롭 전용 premultiply, 범위를 벗어난 수동 사진 영역을 개선했다.
  - `16e23fb`: WebP `ICCP` 할당 전 검증, 원본 읽기 전 메모리 예약, 사용자 지정 이미지 작업 버퍼 예산 반영, 90° 회전하는 4:2:2 JPEG의 크로마 축 보정을 완료했다.
  - macOS Dock Quit은 `Waiting on upstream`으로 옮겼다. Dock 종료와 macOS 로그아웃은 종료 확인·세션 저장을 건너뛰며, `Cmd+Q`는 정상 동작한다.
- [x] **거대 UI 파일 모듈 분리 (`79741ba`)**: `app.rs`(3,744줄)를 `app/{mod,main_screen,run_screen,settings_dialog}.rs`로, `editor.rs`(2,483줄)를 `editor/{mod,canvas,handles,inspector}.rs`로 동작 변경 없이 분할했다.
- [x] **2.0 릴리스 문서 개정**: `README.md`, `CHANGELOG.md`의 2.0.0 개발 내역, `docs/PREVIEW_NOTES.md`, `docs/ROADMAP.md`를 CloakFrame 2 기준으로 현행화했다.

### 2단계: M7 완료 (배포 체계 완성)
1. [배포 절차](RELEASING.md)에 따라 태그 빌드에서 서명과 공증을 확인하고, 게시 후 실제 다운로드와 업데이트를 검증한다. macOS의 Sparkle 통합은 후속 과제다.
2. Windows 10 1903 VM 및 실제 Linux 데스크톱(Wayland) 검증.
3. 배포본의 SBOM과 `manifests/native.toml` 검증, 모델 미러 구축.

### 3단계: M8 품질·기능·문서 검증
1. [검토와 저장 검증](M8_REVIEW.ko.md)에서 판정을 보류한 Linux 전체 검사와 Windows 빌드, 사진 610장 비교를 마치고 의존성 권고 결과를 재확인한다.
2. 1.12.1과 속도를 비교하고 장시간 실행과 Windows DirectML(NVIDIA·Intel·AMD)을 실제 장치에서 점검한다.
3. 화면 읽기 프로그램의 낭독과 CJK IME, HiDPI, 원격 데스크톱을 확인하고 `ja.ftl` 원어민 검수를 받는다.

### 현재 화면과 패키지의 확인 위치

- [작업 화면](UI_UX_REDESIGN.ko.md)에서 첫 파일 선택, 원본 미리보기, 짧은 창의 검토 설정과 결과 비교를 다룬다.
- [전체 테스트와 화면 캡처](../CONTRIBUTING.md#desktop-ui-and-screenshots)는 개발 빌드에서 재현할 수 있다. [패키지 기록](M7_RELEASE.md)에는 실제로 검사한 빌드와 아직 실행하지 않은 배포 단계를 구분한다.

### 다음 검증을 시작할 때

`gh run list --commit "$(git rev-parse HEAD)"`로 같은 커밋의 CI 실행과 결과를 확인한다.
이전 빌드의 결과는 [12월 28일 기록](M8_REVIEW.ko.md)에 남겨 두고, 새 검사에서는 사용한 OS와 빌드, 완료한 범위를 구분한다.
우선 확인할 항목은 [로드맵](ROADMAP.md#verification-and-stable-m8)의 Linux 의존성 권고와 플랫폼별 검증이다.
