# 버전·네이티브 manifest

Rust 구현과 패키지 도구가 참조하는 버전과 출처를 관리한다. [계획](../docs/RUST_PORT_PLAN.md) 3장·10장의 "임의 최신 판을 받지 않는다"를 지키는 기준이다.

| 파일 | 내용 | 읽는 쪽 |
| --- | --- | --- |
| [rust.toml](rust.toml) | Rust 툴체인, M0에서 정하고 이후 단계에서 들인 crate의 버전과 feature | workspace의 `rust-toolchain.toml`·`Cargo.toml` |
| [native.toml](native.toml) | ONNX Runtime, Windows ML, FFmpeg, Sparkle, Velopack, 글꼴, 감지 모델의 플랫폼별 버전·URL·SHA-256·라이선스·소스 위치 | 빌드·패키징(M7), 모델 다운로드(engine `model_files`, 같은 값인지 시험), THIRD_PARTY_NOTICES |

- `status = "m0"`은 M0 spike가 그 파일로 결과를 확인한 항목, `"m4"`처럼 다른 단계 이름이면 그 단계에서 다시 정한 항목, `"carried"`는 1.12.1 릴리스 고정값을 이어받아 `stage` 단계에서 다시 정할 항목이다.
- 값을 바꿀 때는 근거 기록(`evidence`)을 함께 갱신한다. ORT·Windows ML을 바꾸면 세 OS의 `api-N`, 감지 fixture 비교, 텔레메트리 감시를 다시 돌린다(계획 3장).
- `use = "build"` 항목(libjpeg-turbo, libwebp)은 crate가 담은 C 소스를 빌드해 정적 링크하므로 따로 내려받지 않는다. URL·해시는 그 crate 파일이다.
- `use = "tool"` 항목(vpk)은 패키지를 만드는 도구이고 그 안의 실행 파일 일부가 설치본에 들어간다.
- `use = "source"` 항목(FFmpeg, x264, x265, NVENC 헤더, libvpl)은 [`tools/ffmpeg`](../tools/ffmpeg)가 FFmpeg를 빌드하는 소스다. 받은 파일을 그대로 대응 소스 묶음에 넣는다([기록](../docs/M7_FFMPEG.md)).
- [`tools/fetch_native.py`](../tools/fetch_native.py) `<id> <platform> <dest>`가 항목을 해시로 받아 풀고 `library` 경로를 출력한다. CI의 engine 시험(`ci.yml`)과 ORT workflow가 쓴다.
- 2026-10-17에 `native.toml`의 모든 URL을, 2026-10-18에 추가한 두 crate 파일을 내려받아 SHA-256이 적힌 값과 같음을 확인했다.

## 플랫폼별 빌드 구성 목록

[생성 도구](../tools/package/sbom.py)는 `Cargo.lock`과 플랫폼별 의존성 트리, `native.toml`의 빌드·번들 항목으로 CycloneDX 파일을 만든다. 네이티브 항목의 해시는 내려받은 원본 아카이브를 가리킨다. 감지 모델, 선택 설치하는 GPU 팩, 패키지 도구는 별도로 추적한다.

- macOS는 수동 업데이트만 지원한다. `native.toml`에 기록된 Sparkle은 앱과 구성 목록에 들어가지 않는다.
- 엔진과 퍼징 도구는 `zip 9.10.0`을 쓴다. Windows·Linux 앱에는 Velopack 1.2.161이 사용하는 `zip 8.6.0`도 포함된다. [의존성 점검 기록](../docs/M7_WINDOWS.md)을 참고한다.
- Linux의 파일 관리자와 AccessKit이 공유하는 `zbus`는 5.19.3이다. [M8 검증 기록](../docs/M8_REVIEW.ko.md)에 5.19.1까지의 보안 권고 검사 결과가 있다.

저장소 루트에서 Python 3.11 이상으로 실행한다. 생성 도구는 Cargo의 로컬 캐시를 읽으므로 대상별 의존성을 먼저 준비한다.

```sh
mkdir -p target/sbom
for triple in x86_64-pc-windows-msvc x86_64-unknown-linux-gnu aarch64-apple-darwin; do
  cargo fetch --locked --target "$triple"
done
for platform in windows-x64 linux-x86_64 macos-arm64; do
  python3 -I tools/package/sbom.py "$platform" target/sbom
done
```

각 파일의 `metadata.component`에서 앱 버전과 대상을 확인하고, `components`에서 패키지 버전과 해시를 대조한다.
Linux 목록의 `zbus`와 `zbus_macros`는 같은 버전이어야 한다. Windows와 macOS 빌드에는 두 패키지가 들어가지 않는다.
