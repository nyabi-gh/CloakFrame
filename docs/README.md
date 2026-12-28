# CloakFrame 문서

[한국어 사용 안내](USAGE.ko.md) · [English guide](../README.md#how-it-works) ·
[정식판 1.12.1](https://github.com/nyabi-gh/CloakFrame/releases/tag/v1.12.1) · [2.0.0-preview.4](https://github.com/nyabi-gh/CloakFrame/releases/tag/v2.0.0-preview.4) · [변경 기록](../CHANGELOG.md#200)

## 사용과 설치

| 하려는 일 | 읽을 문서 |
| --- | --- |
| 처음 실행하고 저장하기 | [설치부터 저장까지](USAGE.ko.md) · [지원 파일 형식](../README.md#supported-files) |
| 설치와 업데이트 | [공개 프리뷰 설치](USAGE.ko.md#설치와-첫-실행) · [프리뷰 이후 변경](PREVIEW_NOTES.md#since-preview4) · [1.12.1과 달라진 동작](CHANGES_FROM_1.12.md) |
| 개인정보 확인하기 | [처리 위치와 네트워크 사용](../README.md#privacy) · [보안 문제 비공개 신고](../SECURITY.md) |
| 검토와 저장 | [검토함에서 이어가기](USAGE.ko.md#나중에-검토-이어가기) · [이름 충돌과 사본 비교](USAGE.ko.md#4-저장과-공유-전-확인) |
| 화면 동작 이해하기 | [작업 공간과 검토 흐름](UI_UX_REDESIGN.ko.md) · [프로젝트 종합 검토](PROJECT_REVIEW.ko.md) |

사용 안내와 [첫 화면](images/start-ko.png)은 `main`의 2.0.0 개발 버전 기준입니다.
아직 2.0.0 정식판은 게시되지 않았습니다. 설치한 버전의 기능은 [배포 목록](https://github.com/nyabi-gh/CloakFrame/releases)에서 확인하세요.

## 개발과 배포

| 작업 | 기준 문서 |
| --- | --- |
| 빌드, 명령줄 사용, 테스트 | [기여 안내](../CONTRIBUTING.md) · [테스트 자료와 회귀 기준](../tests/fixtures/README.md) |
| UI 수정 후 확인 | [화면 검사와 캡처](../CONTRIBUTING.md#desktop-ui-and-screenshots) · [재시작부터 저장 사본 확인까지](M8_REVIEW.ko.md) · [앱 아이콘 생성](../CONTRIBUTING.md#app-icon) |
| 출시 준비 | [남은 작업](ROADMAP.md) · [패키지와 업데이트 배포 절차](RELEASING.md) · [2.0.0 배포 글 초안](RELEASE_NOTES.md) |
| 외부 구성 요소 확인 | [네이티브 의존성](../manifests/README.md) · [고정 버전과 해시](../manifests/native.toml) · [라이선스](../LICENSE) · [외부 구성 요소 고지](../THIRD_PARTY_NOTICES.txt) |

## 설계와 검증 기록

아래 자료는 해당 시점의 실험, 결정과 검증 결과를 보존합니다. 현재 구현과 달라진 부분은
[변경 기록](../CHANGELOG.md)과 [로드맵](ROADMAP.md)을 함께 보세요.

- [1.12.1 코드 분석](REWRITE_ASSESSMENT.ko.md)에서 출발해 [Rust 재작성 계획](RUST_PORT_PLAN.md)에 단계별 목표와 완료 기준을 정리했습니다.
- 단계별 재검토는 [M0~M2](M0_M2_REVIEW.md), [M0~M5](M0_M5_REVIEW.md), [M0~M6](M0_M6_REVIEW.md) 순서입니다.

| 단계 | 설계와 실험 | 검증과 후속 조치 |
| --- | --- | --- |
| M0~M2 기반 기술과 사진 | [egui](M0_EGUI.md) · [EXIF 기록](M0_EXIF_WRITER.md) · [FFmpeg 파이프](M0_FFMPEG_PIPE.md) · [ONNX Runtime](M0_ORT_SPIKE.md) | [Windows·Linux 실행 절차](M0_PLATFORM_RUNBOOK.md) · [플랫폼별 실행 기록](../spikes/platform-runs/README.md) · [JPEG·WebP 인코딩](M2_ENCODE_SPIKE.md) |
| M3 감지 | [모델 관리](M3_MODELS.md) · [감지 설정과 임계값](M3_DETECTION.md) · [실행 장치 선택](M3_EP.md) · [타일](M3_TILES.md) | [탐지 벤치마크](M3_BENCHMARK.md) · [타일 오탐 감소](M3_TILE_FALSE_DETECTIONS.md) |
| M4 영상 입출력 | [외부 프로세스](M4_PROCESS.md) · [시간축 조사](M4_PROBE.md) · [디코딩](M4_DECODE.md) · [인코딩](M4_ENCODE.md) · [영상 처리기](M4_VIDEO.md) | [초기 단계 재검토](M4_REVIEW.md) · [완료 검증](M4_VERIFY.md) |
| M5 영상 분석과 추적 | [계획](M5_PLAN.md) · [추적](M5_TRACK.md) · [분석](M5_ANALYSIS.md) · [출력](M5_RENDER.md) · [검토 세션](M5_REVIEW.md) | [영상 탐지 벤치마크](M5_BENCHMARK.md) · [완료 검증](M5_VERIFY.md) |
| M6 데스크톱 앱 | [계획](M6_PLAN.md) · [초기 화면 설계](M6_UX.md) | [당시 완료 검증](M6_VERIFY.md) · [CoreML 성능](M6_COREML_SPEED.md) · [이후 화면 개편](UI_UX_REDESIGN.ko.md) |
| M7 패키지와 업데이트 | [Windows](M7_WINDOWS.md) · [Linux](M7_LINUX.md) · [가속기](M7_ACCELERATORS.md) · [FFmpeg 빌드](M7_FFMPEG.md) | [릴리스 자동화](M7_RELEASE.md) · [업데이트](M7_UPDATES.md) |
| M8 정식판 검증 | [남은 작업](ROADMAP.md#verification-and-stable-m8) | [검토와 저장, 접근성, 오프라인 동작](M8_REVIEW.ko.md) |
