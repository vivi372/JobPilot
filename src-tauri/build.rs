//! Tauri v2 빌드 스크립트 모듈.

use std::path::PathBuf;

/// Tauri 애플리케이션 빌드 메타데이터 및 리소스 생성을 수행합니다.
///
/// - 목적: `tauri.conf.json`, 아이콘, 권한 스키마를 검증하고 Windows 리소스 및 컴파일 타임 컨텍스트를 생성합니다.
/// - 입력/인자: 없음
/// - 반환값: 없음 (`()` 반환)
/// - 에러: 아이콘 복사, 설정 파일 검증 또는 Tauri 빌드 스크립트 실행 실패 시 패닉이 발생합니다.
fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");

    // 비ASCII 작업 경로에서 GNU windres가 원본 아이콘 경로를 열지 못하는 문제를 피하기 위해 OUT_DIR로 복사해 전달합니다.
    let out_dir = PathBuf::from(
        std::env::var_os("OUT_DIR").expect("OUT_DIR 환경 변수가 설정되어 있어야 합니다"),
    );
    let copied_icon = out_dir.join("icon.ico");
    std::fs::copy("icons/icon.ico", &copied_icon)
        .expect("Windows 리소스 컴파일용 아이콘 파일 복사에 실패했습니다");

    let attrs = tauri_build::Attributes::new().windows_attributes(
        tauri_build::WindowsAttributes::new().window_icon_path(copied_icon),
    );
    tauri_build::try_build(attrs).expect("Tauri 빌드 스크립트 실행 중 오류가 발생했습니다");
}
